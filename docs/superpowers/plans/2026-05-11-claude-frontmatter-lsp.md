# claude-frontmatter-lsp Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Build a Rust LSP server (`claude-frontmatter-lsp`) that provides completion, diagnostics, and hover for YAML frontmatter and body substitution variables in Claude Code skill, subagent, slash-command, and output-style files.

**Architecture:** Single-binary tower-lsp server. stdio JSON-RPC; per-document `ropey` rope; `saphyr` for span-aware YAML frontmatter parsing; static schema model with per-file-kind instances; lazy workspace index for cross-references. Distribution and module layout mirror the existing `json-ls` project at `/Users/pborobov/projects/oss/json-ls`.

**Tech Stack:** Rust 2021 · `tower-lsp 0.20` · `tokio 1` · `ropey 1.6` · `dashmap 6` · `saphyr 0.0.6` · `serde`/`serde_json 1.0` · `anyhow 1.0` · `tracing 0.1` / `tracing-subscriber 0.3`.

**Spec:** `docs/superpowers/specs/2026-05-11-claude-frontmatter-lsp-design.md`. Read it before starting.

**Reference project:** `/Users/pborobov/projects/oss/json-ls` (especially `Cargo.toml`, `Makefile`, `src/main.rs`, `src/backend.rs`, `src/document.rs`, `tests/lsp_harness.rs`, `.github/workflows/*`). When unsure, mirror json-ls.

---

## File Map

| File                              | Responsibility                                                                                  |
|-----------------------------------|-------------------------------------------------------------------------------------------------|
| `Cargo.toml`                      | Crate manifest, deps, release profile                                                           |
| `Makefile`                        | `build`, `build-debug`, `install`, `test`, `lint`, `fmt-check`, `ci`                            |
| `src/main.rs`                     | tokio entry; stdio transport; `--version` flag; `tracing` init                                  |
| `src/backend.rs`                  | `LanguageServer` trait dispatch; debounced diagnostics; file-change watcher                     |
| `src/config.rs`                   | `ServerConfig` from `initializationOptions`                                                     |
| `src/document.rs`                 | `DocumentStore` (DashMap<Url, DocumentState>); rope; UTF-16 conversion                          |
| `src/file_kind.rs`                | URI → `FileKind { Skill, SlashCommand, Subagent, OutputStyle }`                                 |
| `src/frontmatter.rs`              | Locate `---…---` block; parse with saphyr; expose span-tracked tree                             |
| `src/position.rs`                 | LSP Position → `PositionContext` (frontmatter key/value, body variable, outside)                |
| `src/hover.rs`                    | `handle_hover()` — look up `FieldDef` or `BodyVarDef`, build Markdown                            |
| `src/completion.rs`               | `handle_completion()` — per-`PositionContext` dispatch                                          |
| `src/diagnostics.rs`              | `validate_document()` — schema rules → `Vec<Diagnostic>`                                        |
| `src/schema/mod.rs`               | Re-exports; `Schema`, `FieldDef`, `ValueKind`, `Required`, `BodyVarDef` definitions             |
| `src/schema/skill.rs`             | Skill (and slash-command) schema instance                                                       |
| `src/schema/agent.rs`             | Subagent schema instance                                                                        |
| `src/schema/output_style.rs`      | Output-style schema instance                                                                    |
| `src/schema/body_vars.rs`         | Built-in body substitution variables                                                            |
| `src/schema/tools.rs`             | Known tool names + parameterized-form snippets                                                  |
| `src/workspace.rs`                | `WorkspaceIndex` — names of subagents/skills/commands per workspace folder                      |
| `tests/lsp_harness.rs`            | Integration tests via raw LSP JSON-RPC (copy + adapt from json-ls)                              |
| `tests/fixtures/**`               | Sample SKILL.md, agent files, etc.                                                              |
| `.github/workflows/ci.yml`        | fmt + clippy + test on ubuntu + macos                                                           |
| `.github/workflows/release.yml`   | Cross-compile 5 targets on tag push; create GitHub Release                                      |
| `README.md`                       | User-facing install + Neovim wiring                                                             |
| `CHANGELOG.md`                    | Keep-a-changelog format                                                                         |
| `CLAUDE.md`                       | Project-level Claude Code instructions (status, layout, commands)                               |

---

## Conventions

- TDD throughout: red → green → refactor. Write the failing test first, then the minimal implementation.
- One module per task family; every task ends with a green test and a commit.
- Commit message style: Conventional Commits (`feat:`, `test:`, `chore:`, `docs:`).
- Run `cargo fmt`, `cargo clippy -- -D warnings`, and the relevant test before each commit. The CI workflow enforces all three.
- For unit tests use `#[cfg(test)] mod tests`. For integration use `tests/lsp_harness.rs`.

---

## Task 1: Project scaffold

**Files:**
- Create: `Cargo.toml`
- Create: `src/main.rs`
- Create: `src/backend.rs` (stub)
- Create: `.gitignore`
- Create: `Makefile`
- Create: `rust-toolchain.toml`

- [ ] **Step 1: Write `Cargo.toml`**

```toml
[package]
name = "claude-frontmatter-lsp"
version = "0.1.0"
edition = "2021"
description = "An LSP server for YAML frontmatter and body substitution variables in Claude Code skill, subagent, slash-command, and output-style files"
license = "MIT"
repository = "https://github.com/blvp/claude-frontmatter-lsp"

[[bin]]
name = "claude-frontmatter-lsp"
path = "src/main.rs"

[dependencies]
tower-lsp = "0.20"
tokio = { version = "1", features = ["full"] }
serde = { version = "1.0", features = ["derive"] }
serde_json = "1.0"
saphyr = "0.0.6"
ropey = "1.6"
dashmap = "6"
anyhow = "1.0"
tracing = "0.1"
tracing-subscriber = { version = "0.3", features = ["env-filter"] }

[profile.release]
lto = true
codegen-units = 1
strip = true
```

- [ ] **Step 2: Write `rust-toolchain.toml`**

```toml
[toolchain]
channel = "stable"
components = ["clippy", "rustfmt"]
```

- [ ] **Step 3: Write `.gitignore`**

```
/target
*.swp
.DS_Store
```

- [ ] **Step 4: Write `src/main.rs`**

```rust
use tower_lsp::{LspService, Server};
use tracing_subscriber::{fmt, EnvFilter};

mod backend;

use backend::Backend;

#[tokio::main]
async fn main() {
    if std::env::args().any(|a| a == "--version" || a == "-V") {
        println!("{}", env!("CARGO_PKG_VERSION"));
        std::process::exit(0);
    }

    fmt()
        .with_env_filter(EnvFilter::from_default_env())
        .with_writer(std::io::stderr)
        .init();

    let stdin = tokio::io::stdin();
    let stdout = tokio::io::stdout();

    let (service, socket) = LspService::new(Backend::new);
    Server::new(stdin, stdout, socket).serve(service).await;
}
```

- [ ] **Step 5: Write `src/backend.rs` stub**

```rust
use tower_lsp::jsonrpc::Result;
use tower_lsp::lsp_types::*;
use tower_lsp::{Client, LanguageServer};

pub struct Backend {
    #[allow(dead_code)]
    client: Client,
}

impl Backend {
    pub fn new(client: Client) -> Self {
        Self { client }
    }
}

#[tower_lsp::async_trait]
impl LanguageServer for Backend {
    async fn initialize(&self, _: InitializeParams) -> Result<InitializeResult> {
        Ok(InitializeResult {
            server_info: Some(ServerInfo {
                name: "claude-frontmatter-lsp".into(),
                version: Some(env!("CARGO_PKG_VERSION").into()),
            }),
            capabilities: ServerCapabilities {
                text_document_sync: Some(TextDocumentSyncCapability::Kind(
                    TextDocumentSyncKind::INCREMENTAL,
                )),
                hover_provider: Some(HoverProviderCapability::Simple(true)),
                completion_provider: Some(CompletionOptions {
                    trigger_characters: Some(vec![":".into(), "$".into()]),
                    ..Default::default()
                }),
                ..Default::default()
            },
        })
    }

    async fn initialized(&self, _: InitializedParams) {}
    async fn shutdown(&self) -> Result<()> { Ok(()) }
}
```

- [ ] **Step 6: Write `Makefile`**

```make
.PHONY: build build-debug install test lint fmt-check ci clean

BIN_NAME = claude-frontmatter-lsp
INSTALL_PREFIX ?= $(HOME)/.local

build:
	cargo build --release

build-debug:
	cargo build

install: build
	install -d $(INSTALL_PREFIX)/bin
	install -m 0755 target/release/$(BIN_NAME) $(INSTALL_PREFIX)/bin/$(BIN_NAME)

test:
	cargo test

lint:
	cargo clippy --all-targets -- -D warnings

fmt-check:
	cargo fmt --check

ci: fmt-check lint test build

clean:
	cargo clean
```

- [ ] **Step 7: Verify it builds**

Run: `cargo build && ./target/debug/claude-frontmatter-lsp --version`
Expected: prints `0.1.0` and exits cleanly.

- [ ] **Step 8: Commit**

```bash
git add Cargo.toml rust-toolchain.toml .gitignore src/main.rs src/backend.rs Makefile
git commit -m "chore: scaffold tower-lsp server with --version flag"
```

---

## Task 2: ServerConfig

**Files:**
- Create: `src/config.rs`
- Modify: `src/main.rs` (add `mod config;`)

- [ ] **Step 1: Write the failing test**

Append to `src/config.rs` (file does not yet exist; create it with this test only):

```rust
use serde::Deserialize;

#[derive(Debug, Clone, Deserialize, PartialEq)]
pub struct ServerConfig {
    #[serde(default = "default_debounce_ms")]
    pub diagnostics_debounce_ms: u64,
    #[serde(default = "default_true")]
    pub diagnostics_enabled: bool,
    #[serde(default = "default_true")]
    pub crossref_personal_scope: bool,
    #[serde(default)]
    pub crossref_extra_dirs: Vec<String>,
    #[serde(default = "default_true")]
    pub body_vars_enabled: bool,
}

fn default_debounce_ms() -> u64 { 300 }
fn default_true() -> bool { true }

impl Default for ServerConfig {
    fn default() -> Self {
        Self {
            diagnostics_debounce_ms: 300,
            diagnostics_enabled: true,
            crossref_personal_scope: true,
            crossref_extra_dirs: vec![],
            body_vars_enabled: true,
        }
    }
}

impl ServerConfig {
    pub fn from_value(value: serde_json::Value) -> Self {
        serde_json::from_value(value).unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_are_sensible() {
        let c = ServerConfig::default();
        assert_eq!(c.diagnostics_debounce_ms, 300);
        assert!(c.diagnostics_enabled);
        assert!(c.crossref_personal_scope);
        assert!(c.crossref_extra_dirs.is_empty());
        assert!(c.body_vars_enabled);
    }

    #[test]
    fn parses_overrides_from_json() {
        let v = serde_json::json!({
            "diagnostics_debounce_ms": 500,
            "diagnostics_enabled": false,
            "crossref_personal_scope": false,
            "crossref_extra_dirs": ["/tmp/foo"],
            "body_vars_enabled": false,
        });
        let c = ServerConfig::from_value(v);
        assert_eq!(c.diagnostics_debounce_ms, 500);
        assert!(!c.diagnostics_enabled);
        assert!(!c.crossref_personal_scope);
        assert_eq!(c.crossref_extra_dirs, vec!["/tmp/foo".to_string()]);
        assert!(!c.body_vars_enabled);
    }

    #[test]
    fn unknown_fields_fall_back_to_defaults() {
        // serde_json::from_value with `#[serde(default)]` accepts unknown keys
        let v = serde_json::json!({ "completely_unknown": 42 });
        let c = ServerConfig::from_value(v);
        assert_eq!(c, ServerConfig::default());
    }
}
```

- [ ] **Step 2: Wire the module in `src/main.rs`**

Add `mod config;` next to `mod backend;`.

- [ ] **Step 3: Run tests**

Run: `cargo test config::tests`
Expected: 3 passed.

- [ ] **Step 4: Commit**

```bash
git add src/config.rs src/main.rs
git commit -m "feat(config): ServerConfig with initializationOptions parsing"
```

---

## Task 3: DocumentStore

**Files:**
- Create: `src/document.rs`
- Modify: `src/main.rs` (add `mod document;`)

- [ ] **Step 1: Write the failing tests**

Create `src/document.rs`:

```rust
use anyhow::{anyhow, Result};
use dashmap::DashMap;
use ropey::Rope;
use tower_lsp::lsp_types::{Position, TextDocumentContentChangeEvent, Url};

pub struct DocumentState {
    pub rope: Rope,
    pub version: i32,
    pub text: String,
}

pub struct DocumentStore {
    inner: DashMap<Url, DocumentState>,
}

impl DocumentStore {
    pub fn new() -> Self {
        Self { inner: DashMap::new() }
    }

    pub fn open(&self, uri: Url, version: i32, text: String) {
        let rope = Rope::from_str(&text);
        self.inner.insert(uri, DocumentState { rope, version, text });
    }

    pub fn update(
        &self,
        uri: &Url,
        version: i32,
        changes: Vec<TextDocumentContentChangeEvent>,
    ) -> Result<()> {
        let mut state = self
            .inner
            .get_mut(uri)
            .ok_or_else(|| anyhow!("Document not found: {uri}"))?;

        for change in changes {
            match change.range {
                None => {
                    state.rope = Rope::from_str(&change.text);
                    state.text = change.text;
                }
                Some(range) => {
                    let start = lsp_pos_to_char_idx(&state.rope, range.start)?;
                    let end = lsp_pos_to_char_idx(&state.rope, range.end)?;
                    state.rope.remove(start..end);
                    state.rope.insert(start, &change.text);
                    state.text = state.rope.to_string();
                }
            }
        }
        state.version = version;
        Ok(())
    }

    pub fn close(&self, uri: &Url) {
        self.inner.remove(uri);
    }

    pub fn get_text(&self, uri: &Url) -> Option<String> {
        self.inner.get(uri).map(|s| s.text.clone())
    }

    pub fn get_rope(&self, uri: &Url) -> Option<Rope> {
        self.inner.get(uri).map(|s| s.rope.clone())
    }
}

impl Default for DocumentStore {
    fn default() -> Self { Self::new() }
}

/// Convert an LSP `Position` (0-based line + UTF-16 character) to a ropey char index.
pub fn lsp_pos_to_char_idx(rope: &Rope, pos: Position) -> Result<usize> {
    let line = pos.line as usize;
    if line >= rope.len_lines() {
        return Err(anyhow!("Line {line} out of range (doc has {} lines)", rope.len_lines()));
    }
    let line_char_start = rope.line_to_char(line);
    let line_slice = rope.line(line);
    let mut utf16_remaining = pos.character as usize;
    let mut char_offset = 0;
    for ch in line_slice.chars() {
        if utf16_remaining == 0 { break; }
        let utf16_len = ch.len_utf16();
        if utf16_remaining < utf16_len { break; }
        utf16_remaining -= utf16_len;
        char_offset += 1;
    }
    Ok(line_char_start + char_offset)
}

/// Convert a byte offset within the document into an LSP `Position` (UTF-16 column).
pub fn byte_to_lsp_pos(rope: &Rope, byte_offset: usize) -> Position {
    let char_idx = rope.byte_to_char(byte_offset);
    let line = rope.char_to_line(char_idx);
    let line_start = rope.line_to_char(line);
    let mut utf16_col = 0u32;
    for ch in rope.slice(line_start..char_idx).chars() {
        utf16_col += ch.len_utf16() as u32;
    }
    Position { line: line as u32, character: utf16_col }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn url() -> Url { Url::parse("file:///tmp/t.md").unwrap() }

    #[test]
    fn open_then_get_text_roundtrips() {
        let store = DocumentStore::new();
        store.open(url(), 1, "hello\nworld".into());
        assert_eq!(store.get_text(&url()).unwrap(), "hello\nworld");
    }

    #[test]
    fn full_replace_via_update() {
        let store = DocumentStore::new();
        store.open(url(), 1, "old".into());
        let change = TextDocumentContentChangeEvent {
            range: None, range_length: None, text: "new".into(),
        };
        store.update(&url(), 2, vec![change]).unwrap();
        assert_eq!(store.get_text(&url()).unwrap(), "new");
    }

    #[test]
    fn incremental_update_inserts_in_middle() {
        let store = DocumentStore::new();
        store.open(url(), 1, "ac".into());
        let change = TextDocumentContentChangeEvent {
            range: Some(tower_lsp::lsp_types::Range {
                start: Position { line: 0, character: 1 },
                end: Position { line: 0, character: 1 },
            }),
            range_length: None,
            text: "b".into(),
        };
        store.update(&url(), 2, vec![change]).unwrap();
        assert_eq!(store.get_text(&url()).unwrap(), "abc");
    }

    #[test]
    fn byte_to_lsp_pos_ascii() {
        let rope = Rope::from_str("hello\nworld");
        // 'w' is at byte 6
        let p = byte_to_lsp_pos(&rope, 6);
        assert_eq!(p, Position { line: 1, character: 0 });
    }

    #[test]
    fn byte_to_lsp_pos_utf8_multibyte() {
        // 😀 is 4 bytes in UTF-8, 2 UTF-16 code units
        let rope = Rope::from_str("a😀b");
        // 'b' is at byte 5
        let p = byte_to_lsp_pos(&rope, 5);
        assert_eq!(p, Position { line: 0, character: 3 });
    }

    #[test]
    fn close_removes_document() {
        let store = DocumentStore::new();
        store.open(url(), 1, "x".into());
        store.close(&url());
        assert!(store.get_text(&url()).is_none());
    }
}
```

- [ ] **Step 2: Wire the module**

Add `mod document;` to `src/main.rs`.

- [ ] **Step 3: Run tests**

Run: `cargo test document::tests`
Expected: 6 passed.

- [ ] **Step 4: Commit**

```bash
git add src/document.rs src/main.rs
git commit -m "feat(document): DocumentStore with rope + UTF-16 conversion"
```

---

## Task 4: File-kind detection

**Files:**
- Create: `src/file_kind.rs`
- Modify: `src/main.rs` (add `mod file_kind;`)

- [ ] **Step 1: Write the failing tests**

Create `src/file_kind.rs`:

```rust
use tower_lsp::lsp_types::Url;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileKind {
    Skill,
    SlashCommand,
    Subagent,
    OutputStyle,
}

/// Detect file kind by URI path shape, regardless of whether the enclosing root
/// is `.claude/`, `~/.claude/`, or a plugin directory.
///
/// Patterns:
/// - Skill:        `…/skills/<name>/SKILL.md`
/// - SlashCommand: `…/commands/<name>.md`
/// - Subagent:     `…/agents/<name>.md`
/// - OutputStyle:  `…/output-styles/<name>.md`
pub fn detect(uri: &Url) -> Option<FileKind> {
    let path = uri.path();
    let segments: Vec<&str> = path.split('/').filter(|s| !s.is_empty()).collect();

    if segments.len() < 2 {
        return None;
    }
    let last = segments[segments.len() - 1];
    let parent = segments[segments.len() - 2];

    // Skill: parent dir, basename SKILL.md
    if last == "SKILL.md" && segments.len() >= 3 {
        // The grand-parent must be "skills"
        if segments[segments.len() - 3] == "skills" {
            return Some(FileKind::Skill);
        }
    }

    if !last.ends_with(".md") {
        return None;
    }

    match parent {
        "commands"      => Some(FileKind::SlashCommand),
        "agents"        => Some(FileKind::Subagent),
        "output-styles" => Some(FileKind::OutputStyle),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn url(p: &str) -> Url { Url::parse(&format!("file://{p}")).unwrap() }

    #[test]
    fn skill_in_dot_claude() {
        let u = url("/proj/.claude/skills/my-skill/SKILL.md");
        assert_eq!(detect(&u), Some(FileKind::Skill));
    }

    #[test]
    fn skill_in_personal_scope() {
        let u = url("/home/me/.claude/skills/foo/SKILL.md");
        assert_eq!(detect(&u), Some(FileKind::Skill));
    }

    #[test]
    fn skill_in_plugin_dir() {
        let u = url("/proj/.claude/plugins/superpowers/skills/brainstorming/SKILL.md");
        assert_eq!(detect(&u), Some(FileKind::Skill));
    }

    #[test]
    fn slash_command() {
        let u = url("/proj/.claude/commands/deploy.md");
        assert_eq!(detect(&u), Some(FileKind::SlashCommand));
    }

    #[test]
    fn subagent() {
        let u = url("/proj/.claude/agents/reviewer.md");
        assert_eq!(detect(&u), Some(FileKind::Subagent));
    }

    #[test]
    fn output_style() {
        let u = url("/proj/.claude/output-styles/terse.md");
        assert_eq!(detect(&u), Some(FileKind::OutputStyle));
    }

    #[test]
    fn unrelated_markdown_returns_none() {
        let u = url("/proj/README.md");
        assert!(detect(&u).is_none());
        let u = url("/proj/.claude/agents/sub/nested.md");
        // "sub" is the parent, not "agents" — so this does NOT match Subagent
        assert!(detect(&u).is_none());
    }

    #[test]
    fn random_skill_md_outside_skills_dir_is_none() {
        let u = url("/proj/docs/SKILL.md");
        assert!(detect(&u).is_none());
    }
}
```

- [ ] **Step 2: Wire the module**

Add `mod file_kind;` to `src/main.rs`.

- [ ] **Step 3: Run tests**

Run: `cargo test file_kind::tests`
Expected: 8 passed.

- [ ] **Step 4: Commit**

```bash
git add src/file_kind.rs src/main.rs
git commit -m "feat(file_kind): detect skill/agent/command/output-style by URI"
```

---

## Task 5: Frontmatter block locator

**Files:**
- Create: `src/frontmatter.rs`
- Modify: `src/main.rs` (add `mod frontmatter;`)

- [ ] **Step 1: Write the failing tests**

Create `src/frontmatter.rs`:

```rust
use std::ops::Range;

/// Result of locating the frontmatter block in a markdown file.
#[derive(Debug, PartialEq)]
pub struct BlockLocation {
    /// Byte range of the entire `---\n…\n---\n` block (including both fences).
    pub block: Range<usize>,
    /// Byte range of just the YAML content between the fences (no trailing newline).
    pub yaml: Range<usize>,
    /// Byte offset where the markdown body begins.
    pub body_start: usize,
    /// Whether the closing fence was found. If false, `block.end == text.len()`
    /// and the locator reports an unterminated block.
    pub terminated: bool,
}

/// Locate the YAML frontmatter block at the start of `text`.
///
/// Rules:
/// - The file must start with `---` on its own line (possibly with trailing whitespace).
///   Leading blank lines are NOT allowed; Claude Code requires the fence to be the first line.
/// - The block ends at the next line that is exactly `---` (possibly with trailing whitespace).
/// - If no closing fence is found, the block is unterminated: `terminated = false`.
pub fn locate(text: &str) -> Option<BlockLocation> {
    let bytes = text.as_bytes();
    if !text.starts_with("---") {
        return None;
    }
    // The opening fence line must end with a newline (or be EOF).
    let first_newline = text.find('\n')?;
    let opening_line = text[..first_newline].trim_end();
    if opening_line != "---" {
        return None;
    }
    let yaml_start = first_newline + 1;

    // Search subsequent lines for a closing `---`.
    let mut cursor = yaml_start;
    while cursor < bytes.len() {
        let next_nl = text[cursor..].find('\n').map(|i| cursor + i);
        let line_end = next_nl.unwrap_or(text.len());
        let line = text[cursor..line_end].trim_end();
        if line == "---" {
            let yaml = yaml_start..cursor.saturating_sub(if cursor > 0 { 1 } else { 0 });
            // body_start: first byte after the closing fence line's newline (or EOF)
            let body_start = match next_nl {
                Some(nl) => nl + 1,
                None => text.len(),
            };
            return Some(BlockLocation {
                block: 0..body_start,
                yaml,
                body_start,
                terminated: true,
            });
        }
        cursor = match next_nl {
            Some(nl) => nl + 1,
            None => text.len(),
        };
    }

    // Unterminated: treat rest of file as block.
    Some(BlockLocation {
        block: 0..text.len(),
        yaml: yaml_start..text.len(),
        body_start: text.len(),
        terminated: false,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_frontmatter() {
        assert_eq!(locate("# Just a body\n"), None);
        assert_eq!(locate("hello"), None);
        assert_eq!(locate(""), None);
    }

    #[test]
    fn simple_block() {
        let text = "---\nname: foo\n---\nbody here\n";
        let loc = locate(text).unwrap();
        assert!(loc.terminated);
        assert_eq!(&text[loc.yaml.clone()], "name: foo");
        assert_eq!(&text[loc.body_start..], "body here\n");
    }

    #[test]
    fn empty_block() {
        let text = "---\n---\nbody\n";
        let loc = locate(text).unwrap();
        assert!(loc.terminated);
        assert_eq!(&text[loc.yaml.clone()], "");
    }

    #[test]
    fn block_at_eof_no_body() {
        let text = "---\nname: foo\n---\n";
        let loc = locate(text).unwrap();
        assert!(loc.terminated);
        assert_eq!(loc.body_start, text.len());
    }

    #[test]
    fn block_at_eof_no_trailing_newline_on_fence() {
        let text = "---\nname: foo\n---";
        let loc = locate(text).unwrap();
        assert!(loc.terminated);
        assert_eq!(loc.body_start, text.len());
    }

    #[test]
    fn unterminated_block() {
        let text = "---\nname: foo\nstuff\n";
        let loc = locate(text).unwrap();
        assert!(!loc.terminated);
        assert_eq!(loc.body_start, text.len());
    }

    #[test]
    fn opening_fence_must_be_first_line() {
        let text = "\n---\nname: foo\n---\n";
        assert_eq!(locate(text), None);
    }

    #[test]
    fn opening_fence_allows_trailing_whitespace() {
        let text = "---  \nname: foo\n---\n";
        let loc = locate(text).unwrap();
        assert!(loc.terminated);
        assert_eq!(&text[loc.yaml.clone()], "name: foo");
    }

    #[test]
    fn closing_fence_allows_trailing_whitespace() {
        let text = "---\nname: foo\n---   \nbody\n";
        let loc = locate(text).unwrap();
        assert!(loc.terminated);
        assert_eq!(&text[loc.body_start..], "body\n");
    }
}
```

- [ ] **Step 2: Wire the module**

Add `mod frontmatter;` to `src/main.rs`.

- [ ] **Step 3: Run tests**

Run: `cargo test frontmatter::tests`
Expected: 9 passed.

- [ ] **Step 4: Commit**

```bash
git add src/frontmatter.rs src/main.rs
git commit -m "feat(frontmatter): locate YAML frontmatter block with span"
```

---

## Task 6: Frontmatter YAML parse with saphyr

**Files:**
- Modify: `src/frontmatter.rs`

**Note on the saphyr API:** Before writing code, open `cargo doc --open` for `saphyr 0.0.6` (or browse `https://docs.rs/saphyr/0.0.6/saphyr/`) to confirm:
- `MarkedYaml::load_from_str(&str)` exists and returns `Result<Vec<MarkedYaml<'_>>, _>`.
- The `data` field is a `YamlData` enum with variants `Value(...)`, `Sequence(...)`, `Mapping(...)`.
- The exact method on the scalar payload to obtain a `&str` (`.as_ref()` vs `.as_str()` vs deref). Adjust `scalar.as_ref()` below if the actual API uses a different accessor — that's the only line likely to need tweaking.

- [ ] **Step 1: Write the failing tests**

Append to `src/frontmatter.rs` (above the existing `#[cfg(test)]` module):

```rust
/// A flat key/value pair parsed out of the frontmatter top-level mapping.
///
/// We deliberately do NOT model nested mappings/sequences here as a tree —
/// validation and completion query specific fields, so a flat list keyed by
/// field name (with the original `saphyr` node retained for nested inspection)
/// is the most ergonomic shape.
#[derive(Debug)]
pub struct ParsedField<'a> {
    pub name: &'a str,
    pub name_span: Range<usize>,
    pub value_span: Range<usize>,
    pub value: saphyr::MarkedYaml<'a>,
}

#[derive(Debug)]
pub struct Parsed<'a> {
    pub location: BlockLocation,
    pub fields: Vec<ParsedField<'a>>,
    /// First parse error, if any. We surface a single diagnostic on parse failure.
    pub error: Option<String>,
}

/// Parse the frontmatter block. Returns `None` if there is no block at all.
/// Adjusts saphyr's byte offsets (which are relative to the YAML slice) to
/// absolute offsets within the full document.
pub fn parse<'a>(text: &'a str) -> Option<Parsed<'a>> {
    let location = locate(text)?;
    let yaml_slice = &text[location.yaml.clone()];
    let offset = location.yaml.start;

    let docs = match saphyr::MarkedYaml::load_from_str(yaml_slice) {
        Ok(d) => d,
        Err(e) => {
            return Some(Parsed {
                location,
                fields: vec![],
                error: Some(format!("YAML parse error: {e}")),
            });
        }
    };

    let mut fields = Vec::new();
    if let Some(doc) = docs.into_iter().next() {
        if let saphyr::YamlData::Mapping(map) = doc.data {
            for (k, v) in map {
                let saphyr::YamlData::Value(scalar) = &k.data else { continue };
                let name: &str = scalar.as_ref();
                let name_span = absolute_span(&k, yaml_slice, offset);
                let value_span = absolute_span(&v, yaml_slice, offset);
                fields.push(ParsedField {
                    name,
                    name_span,
                    value_span,
                    value: v,
                });
            }
        }
    }

    Some(Parsed { location, fields, error: None })
}

/// Convert saphyr's relative byte index into an absolute byte offset in the doc.
/// `_yaml_slice` is unused but kept for future heuristics (e.g. trimming trailing whitespace).
fn absolute_span(node: &saphyr::MarkedYaml<'_>, _yaml_slice: &str, offset: usize) -> Range<usize> {
    let start = node.span.start_mark().index + offset;
    let end   = node.span.end_mark().index   + offset;
    start..end
}
```

Append a `parse_tests` block to the existing `#[cfg(test)] mod tests`:

```rust
#[test]
fn parse_simple_block() {
    let text = "---\nname: foo\ndescription: hi\n---\nbody\n";
    let p = parse(text).unwrap();
    assert!(p.error.is_none());
    assert_eq!(p.fields.len(), 2);
    assert_eq!(p.fields[0].name, "name");
    assert_eq!(p.fields[1].name, "description");
    // name span points at "name" in the source
    assert_eq!(&text[p.fields[0].name_span.clone()], "name");
}

#[test]
fn parse_records_yaml_error() {
    let text = "---\n: unbalanced\n  - oops\n---\nbody\n";
    let p = parse(text).unwrap();
    assert!(p.error.is_some());
}

#[test]
fn parse_returns_none_when_no_block() {
    assert!(parse("just body\n").is_none());
}
```

- [ ] **Step 2: Run tests**

Run: `cargo test frontmatter::tests`
Expected: 12 passed (9 from Task 5 + 3 new).

- [ ] **Step 3: Verify clippy + fmt**

Run: `cargo fmt --check && cargo clippy -- -D warnings`
Expected: no warnings.

- [ ] **Step 4: Commit**

```bash
git add src/frontmatter.rs
git commit -m "feat(frontmatter): parse YAML block with saphyr (span-aware)"
```

---

## Task 7: Schema model types

**Files:**
- Create: `src/schema/mod.rs`
- Modify: `src/main.rs` (add `mod schema;`)

- [ ] **Step 1: Write `src/schema/mod.rs`**

```rust
//! Schema model for Claude Code frontmatter files.
//!
//! Each file kind (Skill, Subagent, OutputStyle) has its own `Schema` instance
//! exposing the list of `FieldDef`s and `BodyVarDef`s applicable to it.

pub mod agent;
pub mod body_vars;
pub mod output_style;
pub mod skill;
pub mod tools;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Required {
    Yes,
    No,
    Recommended,
}

#[derive(Debug, Clone)]
pub enum ValueKind {
    String,
    Bool,
    Int,
    /// Slug pattern `^[a-z0-9-]{1,max_len}$`
    Slug { max_len: usize },
    Enum(&'static [&'static str]),
    /// Enum members plus a regex pattern for free-form variants
    /// (e.g. `model` accepts the enum or any `claude-*` ID).
    EnumOrPattern {
        variants: &'static [&'static str],
        pattern_label: &'static str,
    },
    /// Space-separated string OR YAML list of tool specs.
    ToolList,
    /// Resolves against workspace subagent index + built-in names.
    AgentRef,
    /// List of skill names (resolves against workspace skill index).
    SkillRefList,
    /// List of glob patterns (no value validation; hover docs only).
    GlobList,
    /// Either a string or a YAML list of strings.
    StringOrList,
    /// Free-form (e.g. `metadata`). Not validated.
    Free,
    /// Closed nested object (e.g. `hooks`). For v0.1 we hover on the key only;
    /// nested keys are not validated.
    Object,
}

#[derive(Debug, Clone, Copy)]
pub struct FieldDef {
    pub name: &'static str,
    pub required: Required,
    pub value_kind: ValueKind,
    pub description_md: &'static str,
    pub default: Option<&'static str>,
}

#[derive(Debug, Clone, Copy)]
pub struct BodyVarDef {
    /// Display name including any wrappers — e.g. `$ARGUMENTS`, `${CLAUDE_SESSION_ID}`.
    pub name: &'static str,
    /// Match form (what the user types after `$`).
    pub matcher: &'static str,
    pub description_md: &'static str,
}

#[derive(Debug, Clone, Copy)]
pub struct Schema {
    pub name: &'static str,
    pub fields: &'static [FieldDef],
    pub body_vars: &'static [BodyVarDef],
}

impl Schema {
    pub fn field(&self, name: &str) -> Option<&FieldDef> {
        self.fields.iter().find(|f| f.name == name)
    }
}
```

- [ ] **Step 2: Create empty stubs for the per-kind schema files**

Each stub exposes a `pub const SCHEMA: Schema = …;`. Concrete content is filled in tasks 8–12.

`src/schema/skill.rs`:
```rust
use super::{Schema, FieldDef, BodyVarDef};

pub const FIELDS: &[FieldDef] = &[];
pub const BODY_VARS: &[BodyVarDef] = &[];

pub const SCHEMA: Schema = Schema {
    name: "skill",
    fields: FIELDS,
    body_vars: BODY_VARS,
};
```

`src/schema/agent.rs`, `src/schema/output_style.rs`, `src/schema/body_vars.rs`, `src/schema/tools.rs`: same shape (empty constants for now).

For `body_vars.rs` and `tools.rs` use:

```rust
// body_vars.rs
use super::BodyVarDef;
pub const BUILTIN: &[BodyVarDef] = &[];
```

```rust
// tools.rs
pub const KNOWN_TOOLS: &[&str] = &[];
```

- [ ] **Step 3: Add `mod schema;` to `src/main.rs`**

- [ ] **Step 4: Verify build**

Run: `cargo build && cargo clippy -- -D warnings`
Expected: clean build.

- [ ] **Step 5: Commit**

```bash
git add src/schema/ src/main.rs
git commit -m "feat(schema): introduce Schema/FieldDef/ValueKind types + empty per-kind stubs"
```

---

## Task 8: Tool name list

**Files:**
- Modify: `src/schema/tools.rs`

- [ ] **Step 1: Write the failing test**

Append to `src/schema/tools.rs`:

```rust
/// Names of well-known tools that can appear in `allowed-tools`, `tools`, or `disallowedTools`.
/// The list does not include parameterized forms (e.g. `Bash(git *)`); completion handles those
/// as snippet variants.
pub const KNOWN_TOOLS: &[&str] = &[
    // File I/O
    "Read", "Write", "Edit", "NotebookEdit",
    // Search / shell
    "Bash", "Grep", "Glob",
    // Web
    "WebFetch", "WebSearch",
    // Orchestration
    "Skill", "Agent", "Task",
    // Permissions / planning meta-tools
    "ExitPlanMode",
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn list_is_unique_and_sorted_within_groups() {
        let mut seen = std::collections::HashSet::new();
        for t in KNOWN_TOOLS {
            assert!(seen.insert(*t), "duplicate tool name: {t}");
        }
    }

    #[test]
    fn includes_core_tools() {
        for required in ["Read", "Write", "Edit", "Bash", "Skill"] {
            assert!(KNOWN_TOOLS.contains(&required), "{required} missing");
        }
    }
}
```

- [ ] **Step 2: Run tests**

Run: `cargo test schema::tools`
Expected: 2 passed.

- [ ] **Step 3: Commit**

```bash
git add src/schema/tools.rs
git commit -m "feat(schema): seed known tool list"
```

---

## Task 9: Body substitution variables

**Files:**
- Modify: `src/schema/body_vars.rs`

- [ ] **Step 1: Write the failing test**

Replace `src/schema/body_vars.rs` with:

```rust
use super::BodyVarDef;

pub const BUILTIN: &[BodyVarDef] = &[
    BodyVarDef {
        name: "$ARGUMENTS",
        matcher: "ARGUMENTS",
        description_md: "All arguments passed when invoking the skill. If `$ARGUMENTS` is not present in the body, the arguments are appended as `ARGUMENTS: <value>`.",
    },
    BodyVarDef {
        name: "$ARGUMENTS[N]",
        matcher: "ARGUMENTS[",
        description_md: "Access a specific argument by 0-based index, e.g. `$ARGUMENTS[0]` for the first argument.",
    },
    BodyVarDef {
        name: "$N",
        matcher: "0",
        description_md: "Shorthand for `$ARGUMENTS[N]` (use `$0`, `$1`, …).",
    },
    BodyVarDef {
        name: "${CLAUDE_SESSION_ID}",
        matcher: "{CLAUDE_SESSION_ID}",
        description_md: "The current session ID. Useful for logging, session-specific files, or correlating output across sessions.",
    },
    BodyVarDef {
        name: "${CLAUDE_EFFORT}",
        matcher: "{CLAUDE_EFFORT}",
        description_md: "The current effort level: `low`, `medium`, `high`, `xhigh`, or `max`.",
    },
    BodyVarDef {
        name: "${CLAUDE_SKILL_DIR}",
        matcher: "{CLAUDE_SKILL_DIR}",
        description_md: "The directory containing the skill's `SKILL.md`. Use in bash injections to reference bundled scripts regardless of the user's cwd.",
    },
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn covers_documented_builtins() {
        let names: Vec<&str> = BUILTIN.iter().map(|v| v.name).collect();
        for required in [
            "$ARGUMENTS",
            "$ARGUMENTS[N]",
            "$N",
            "${CLAUDE_SESSION_ID}",
            "${CLAUDE_EFFORT}",
            "${CLAUDE_SKILL_DIR}",
        ] {
            assert!(names.contains(&required), "{required} missing from BUILTIN");
        }
    }
}
```

- [ ] **Step 2: Run tests**

Run: `cargo test schema::body_vars`
Expected: 1 passed.

- [ ] **Step 3: Commit**

```bash
git add src/schema/body_vars.rs
git commit -m "feat(schema): seed built-in body substitution variables"
```

---

## Task 10: Skill schema

**Files:**
- Modify: `src/schema/skill.rs`

- [ ] **Step 1: Write the failing test**

Replace `src/schema/skill.rs` with the full schema. The descriptions below are verbatim from the Claude Code docs (https://code.claude.com/docs/en/skills as fetched 2026-05-11).

```rust
use super::{body_vars, BodyVarDef, FieldDef, Required, Schema, ValueKind};

pub const FIELDS: &[FieldDef] = &[
    FieldDef {
        name: "name",
        required: Required::No,
        value_kind: ValueKind::Slug { max_len: 64 },
        description_md: "Display name for the skill. If omitted, uses the directory name. Lowercase letters, numbers, and hyphens only (max 64 characters).",
        default: None,
    },
    FieldDef {
        name: "description",
        required: Required::Recommended,
        value_kind: ValueKind::String,
        description_md: "What the skill does and when to use it. Claude uses this to decide when to apply the skill. Combined with `when_to_use`, truncated to 1536 characters in the skill listing.",
        default: None,
    },
    FieldDef {
        name: "when_to_use",
        required: Required::No,
        value_kind: ValueKind::String,
        description_md: "Additional trigger context — phrases or example requests. Appended to `description` in the skill listing; counts toward the 1536-character cap.",
        default: None,
    },
    FieldDef {
        name: "argument-hint",
        required: Required::No,
        value_kind: ValueKind::String,
        description_md: "Hint shown during autocomplete to indicate expected arguments. Example: `[issue-number]` or `[filename] [format]`.",
        default: None,
    },
    FieldDef {
        name: "arguments",
        required: Required::No,
        value_kind: ValueKind::StringOrList,
        description_md: "Named positional arguments. Names map to argument positions in order; reference via `$name` in the body.",
        default: None,
    },
    FieldDef {
        name: "disable-model-invocation",
        required: Required::No,
        value_kind: ValueKind::Bool,
        description_md: "Set to `true` to prevent Claude from automatically loading this skill. Default: `false`.",
        default: Some("false"),
    },
    FieldDef {
        name: "user-invocable",
        required: Required::No,
        value_kind: ValueKind::Bool,
        description_md: "Set to `false` to hide from the `/` menu. Default: `true`.",
        default: Some("true"),
    },
    FieldDef {
        name: "allowed-tools",
        required: Required::No,
        value_kind: ValueKind::ToolList,
        description_md: "Tools Claude can use without asking permission when this skill is active. Accepts a space-separated string or a YAML list.",
        default: None,
    },
    FieldDef {
        name: "model",
        required: Required::No,
        value_kind: ValueKind::EnumOrPattern {
            variants: &["sonnet", "opus", "haiku", "inherit"],
            pattern_label: "claude-* model ID",
        },
        description_md: "Model to use when this skill is active. Accepts `sonnet`, `opus`, `haiku`, a full `claude-*` model ID, or `inherit`.",
        default: Some("inherit"),
    },
    FieldDef {
        name: "effort",
        required: Required::No,
        value_kind: ValueKind::Enum(&["low", "medium", "high", "xhigh", "max"]),
        description_md: "Effort level when this skill is active. Overrides the session effort level.",
        default: None,
    },
    FieldDef {
        name: "context",
        required: Required::No,
        value_kind: ValueKind::Enum(&["fork"]),
        description_md: "Set to `fork` to run in a forked subagent context.",
        default: None,
    },
    FieldDef {
        name: "agent",
        required: Required::No,
        value_kind: ValueKind::AgentRef,
        description_md: "Which subagent type to use when `context: fork` is set. Options include built-ins (`general-purpose`, `Explore`, `Plan`) and any subagent under `.claude/agents/`.",
        default: Some("general-purpose"),
    },
    FieldDef {
        name: "hooks",
        required: Required::No,
        value_kind: ValueKind::Object,
        description_md: "Lifecycle hooks scoped to this skill. See the Hooks reference for the nested configuration format.",
        default: None,
    },
    FieldDef {
        name: "paths",
        required: Required::No,
        value_kind: ValueKind::GlobList,
        description_md: "Glob patterns that limit when this skill activates. When set, Claude loads the skill automatically only when working with matching files.",
        default: None,
    },
    FieldDef {
        name: "shell",
        required: Required::No,
        value_kind: ValueKind::Enum(&["bash", "powershell"]),
        description_md: "Shell to use for `!`command`` and ```!`` blocks in this skill. PowerShell requires `CLAUDE_CODE_USE_POWERSHELL_TOOL=1`.",
        default: Some("bash"),
    },
    FieldDef {
        name: "metadata",
        required: Required::No,
        value_kind: ValueKind::Free,
        description_md: "Free-form metadata. Plugin-defined; not validated by the LSP.",
        default: None,
    },
];

pub const BODY_VARS: &[BodyVarDef] = body_vars::BUILTIN;

pub const SCHEMA: Schema = Schema {
    name: "skill",
    fields: FIELDS,
    body_vars: BODY_VARS,
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn covers_all_documented_fields() {
        let names: Vec<&str> = FIELDS.iter().map(|f| f.name).collect();
        for required in [
            "name",
            "description",
            "when_to_use",
            "argument-hint",
            "arguments",
            "disable-model-invocation",
            "user-invocable",
            "allowed-tools",
            "model",
            "effort",
            "context",
            "agent",
            "hooks",
            "paths",
            "shell",
            "metadata",
        ] {
            assert!(names.contains(&required), "{required} missing");
        }
    }

    #[test]
    fn model_field_uses_enum_or_pattern() {
        let f = SCHEMA.field("model").unwrap();
        assert!(matches!(f.value_kind, ValueKind::EnumOrPattern { .. }));
    }

    #[test]
    fn effort_enum_matches_docs() {
        let f = SCHEMA.field("effort").unwrap();
        if let ValueKind::Enum(variants) = f.value_kind {
            assert_eq!(variants, &["low", "medium", "high", "xhigh", "max"]);
        } else {
            panic!("effort should be Enum");
        }
    }
}
```

- [ ] **Step 2: Run tests**

Run: `cargo test schema::skill`
Expected: 3 passed.

- [ ] **Step 3: Commit**

```bash
git add src/schema/skill.rs
git commit -m "feat(schema): populate skill schema from docs"
```

---

## Task 11: Subagent schema

**Files:**
- Modify: `src/schema/agent.rs`

- [ ] **Step 1: Write the failing test**

Replace `src/schema/agent.rs`:

```rust
use super::{body_vars, BodyVarDef, FieldDef, Required, Schema, ValueKind};

pub const BUILTIN_AGENTS: &[&str] = &["general-purpose", "Explore", "Plan"];

pub const FIELDS: &[FieldDef] = &[
    FieldDef {
        name: "name",
        required: Required::Yes,
        value_kind: ValueKind::Slug { max_len: 64 },
        description_md: "Unique identifier using lowercase letters and hyphens.",
        default: None,
    },
    FieldDef {
        name: "description",
        required: Required::Yes,
        value_kind: ValueKind::String,
        description_md: "When Claude should delegate to this subagent.",
        default: None,
    },
    FieldDef {
        name: "tools",
        required: Required::No,
        value_kind: ValueKind::ToolList,
        description_md: "Tools the subagent can use. Inherits all tools if omitted. To preload Skills into context, use the `skills` field rather than listing `Skill` here.",
        default: None,
    },
    FieldDef {
        name: "disallowedTools",
        required: Required::No,
        value_kind: ValueKind::ToolList,
        description_md: "Tools to deny — removed from inherited or specified list.",
        default: None,
    },
    FieldDef {
        name: "model",
        required: Required::No,
        value_kind: ValueKind::EnumOrPattern {
            variants: &["sonnet", "opus", "haiku", "inherit"],
            pattern_label: "claude-* model ID",
        },
        description_md: "Model to use. Accepts `sonnet`, `opus`, `haiku`, a full `claude-*` model ID, or `inherit`. Defaults to `inherit`.",
        default: Some("inherit"),
    },
    FieldDef {
        name: "permissionMode",
        required: Required::No,
        value_kind: ValueKind::Enum(&[
            "default", "acceptEdits", "auto", "dontAsk", "bypassPermissions", "plan",
        ]),
        description_md: "Permission mode. Ignored for plugin subagents.",
        default: Some("default"),
    },
    FieldDef {
        name: "maxTurns",
        required: Required::No,
        value_kind: ValueKind::Int,
        description_md: "Maximum number of agentic turns before the subagent stops.",
        default: None,
    },
    FieldDef {
        name: "skills",
        required: Required::No,
        value_kind: ValueKind::SkillRefList,
        description_md: "Skills to preload into the subagent's context at startup. Full skill content is injected, not just the description.",
        default: None,
    },
    FieldDef {
        name: "mcpServers",
        required: Required::No,
        value_kind: ValueKind::Free,
        description_md: "MCP servers available to this subagent. Each entry is either a server name referencing an already-configured server or an inline definition. Ignored for plugin subagents.",
        default: None,
    },
    FieldDef {
        name: "hooks",
        required: Required::No,
        value_kind: ValueKind::Object,
        description_md: "Lifecycle hooks scoped to this subagent. Ignored for plugin subagents.",
        default: None,
    },
    FieldDef {
        name: "memory",
        required: Required::No,
        value_kind: ValueKind::Enum(&["user", "project", "local"]),
        description_md: "Persistent memory scope. Enables cross-session learning.",
        default: None,
    },
    FieldDef {
        name: "background",
        required: Required::No,
        value_kind: ValueKind::Bool,
        description_md: "Set to `true` to always run this subagent as a background task. Default: `false`.",
        default: Some("false"),
    },
    FieldDef {
        name: "effort",
        required: Required::No,
        value_kind: ValueKind::Enum(&["low", "medium", "high", "xhigh", "max"]),
        description_md: "Effort level when this subagent is active. Overrides the session effort level.",
        default: None,
    },
    FieldDef {
        name: "isolation",
        required: Required::No,
        value_kind: ValueKind::Enum(&["worktree"]),
        description_md: "Set to `worktree` to run the subagent in a temporary git worktree.",
        default: None,
    },
    FieldDef {
        name: "color",
        required: Required::No,
        value_kind: ValueKind::Enum(&[
            "red", "blue", "green", "yellow", "purple", "orange", "pink", "cyan",
        ]),
        description_md: "Display color for the subagent in the task list and transcript.",
        default: None,
    },
    FieldDef {
        name: "initialPrompt",
        required: Required::No,
        value_kind: ValueKind::String,
        description_md: "Auto-submitted as the first user turn when this agent runs as the main session agent. Commands and skills are processed. Prepended to any user-provided prompt.",
        default: None,
    },
];

pub const BODY_VARS: &[BodyVarDef] = body_vars::BUILTIN;

pub const SCHEMA: Schema = Schema {
    name: "agent",
    fields: FIELDS,
    body_vars: BODY_VARS,
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn covers_all_documented_fields() {
        let names: Vec<&str> = FIELDS.iter().map(|f| f.name).collect();
        for required in [
            "name", "description", "tools", "disallowedTools", "model", "permissionMode",
            "maxTurns", "skills", "mcpServers", "hooks", "memory", "background", "effort",
            "isolation", "color", "initialPrompt",
        ] {
            assert!(names.contains(&required), "{required} missing");
        }
    }

    #[test]
    fn name_and_description_are_required() {
        assert_eq!(SCHEMA.field("name").unwrap().required, Required::Yes);
        assert_eq!(SCHEMA.field("description").unwrap().required, Required::Yes);
    }
}
```

- [ ] **Step 2: Run tests**

Run: `cargo test schema::agent`
Expected: 2 passed.

- [ ] **Step 3: Commit**

```bash
git add src/schema/agent.rs
git commit -m "feat(schema): populate subagent schema from docs"
```

---

## Task 12: Output-style schema

**Files:**
- Modify: `src/schema/output_style.rs`

- [ ] **Step 1: Write `src/schema/output_style.rs`**

Output-styles support a small subset: `name` and `description`. We deliberately keep the schema minimal in v0.1.

```rust
use super::{body_vars, BodyVarDef, FieldDef, Required, Schema, ValueKind};

pub const FIELDS: &[FieldDef] = &[
    FieldDef {
        name: "name",
        required: Required::Yes,
        value_kind: ValueKind::Slug { max_len: 64 },
        description_md: "Output-style name. Lowercase letters, numbers, and hyphens only.",
        default: None,
    },
    FieldDef {
        name: "description",
        required: Required::Recommended,
        value_kind: ValueKind::String,
        description_md: "What the output style does and when to use it.",
        default: None,
    },
];

pub const BODY_VARS: &[BodyVarDef] = body_vars::BUILTIN;

pub const SCHEMA: Schema = Schema {
    name: "output-style",
    fields: FIELDS,
    body_vars: BODY_VARS,
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn has_name_and_description() {
        assert!(SCHEMA.field("name").is_some());
        assert!(SCHEMA.field("description").is_some());
    }
}
```

- [ ] **Step 2: Add a dispatch helper in `src/schema/mod.rs`**

Append to `src/schema/mod.rs`:

```rust
use crate::file_kind::FileKind;

pub fn for_kind(kind: FileKind) -> Schema {
    match kind {
        FileKind::Skill | FileKind::SlashCommand => skill::SCHEMA,
        FileKind::Subagent => agent::SCHEMA,
        FileKind::OutputStyle => output_style::SCHEMA,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::file_kind::FileKind;

    #[test]
    fn dispatch_returns_correct_schema() {
        assert_eq!(for_kind(FileKind::Skill).name, "skill");
        assert_eq!(for_kind(FileKind::SlashCommand).name, "skill"); // commands share the skill schema
        assert_eq!(for_kind(FileKind::Subagent).name, "agent");
        assert_eq!(for_kind(FileKind::OutputStyle).name, "output-style");
    }
}
```

- [ ] **Step 3: Run tests**

Run: `cargo test schema::`
Expected: all schema tests pass.

- [ ] **Step 4: Commit**

```bash
git add src/schema/output_style.rs src/schema/mod.rs
git commit -m "feat(schema): output-style schema + per-kind dispatch"
```

---

## Task 13: Position context

**Files:**
- Create: `src/position.rs`
- Modify: `src/main.rs` (add `mod position;`)

- [ ] **Step 1: Write the failing tests**

Create `src/position.rs`:

```rust
use crate::frontmatter::{parse, Parsed};
use std::ops::Range;

#[derive(Debug, PartialEq)]
pub enum PositionContext {
    OutsideFrontmatter,
    /// Cursor sits on a top-level frontmatter key (or where a key would be typed).
    FrontmatterKey { partial: String, span: Range<usize> },
    /// Cursor sits on the value of a top-level frontmatter field.
    FrontmatterValue { field: String, span: Range<usize> },
    /// Cursor sits on a `$` or `${` substitution variable in the body.
    BodyVariable { partial: String, span: Range<usize> },
}

/// Compute the cursor's classification for the document `text` at byte offset `cursor`.
pub fn classify(text: &str, cursor: usize) -> PositionContext {
    let parsed = match parse(text) {
        Some(p) => p,
        None => return body_variable_or_outside(text, cursor),
    };

    if cursor >= parsed.location.body_start {
        return body_variable_or_outside(text, cursor);
    }

    // Cursor is somewhere in the frontmatter block (or its fences).
    // Determine if it falls within a known field's name or value span.
    for f in &parsed.fields {
        if span_contains(&f.name_span, cursor) {
            let partial = text[f.name_span.start..cursor].to_string();
            return PositionContext::FrontmatterKey { partial, span: f.name_span.clone() };
        }
        if span_contains(&f.value_span, cursor) {
            return PositionContext::FrontmatterValue {
                field: f.name.to_string(),
                span: f.value_span.clone(),
            };
        }
    }

    // Cursor is on an empty line / between fields / at end of a key being typed.
    // Treat it as FrontmatterKey with an empty partial pointing at the cursor.
    classify_blank_in_frontmatter(text, cursor, &parsed)
}

fn span_contains(span: &Range<usize>, cursor: usize) -> bool {
    cursor >= span.start && cursor <= span.end
}

fn classify_blank_in_frontmatter(text: &str, cursor: usize, _parsed: &Parsed<'_>) -> PositionContext {
    // Walk back to the start of the current line; collect any identifier chars before the cursor.
    let line_start = text[..cursor].rfind('\n').map(|i| i + 1).unwrap_or(0);
    let prefix = &text[line_start..cursor];
    let stripped = prefix.trim_start();
    // If prefix contains a colon, we're typing a value with no parsed entry yet.
    if let Some(colon) = stripped.find(':') {
        let field = stripped[..colon].trim().to_string();
        let span = (line_start + (prefix.len() - stripped.len()))..cursor;
        return PositionContext::FrontmatterValue { field, span };
    }
    let key_start = line_start + (prefix.len() - stripped.len());
    PositionContext::FrontmatterKey {
        partial: stripped.to_string(),
        span: key_start..cursor,
    }
}

fn body_variable_or_outside(text: &str, cursor: usize) -> PositionContext {
    // Look back up to 32 chars for a `$` or `${` introducer.
    let window_start = cursor.saturating_sub(32);
    let window = &text[window_start..cursor];
    if let Some(rel) = window.rfind('$') {
        let abs = window_start + rel;
        let after_dollar = &text[abs + 1..cursor];
        // Stop if the window between $ and cursor contains whitespace or a newline — that
        // means the user already moved past the variable.
        if !after_dollar.chars().any(char::is_whitespace) {
            return PositionContext::BodyVariable {
                partial: after_dollar.to_string(),
                span: abs..cursor,
            };
        }
    }
    PositionContext::OutsideFrontmatter
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn outside_frontmatter_when_no_block() {
        let text = "just a body\n";
        let ctx = classify(text, 5);
        assert_eq!(ctx, PositionContext::OutsideFrontmatter);
    }

    #[test]
    fn cursor_on_existing_key() {
        let text = "---\nname: foo\n---\n";
        // cursor at byte offset 5 → inside "name"
        let ctx = classify(text, 5);
        match ctx {
            PositionContext::FrontmatterKey { partial, .. } => {
                assert_eq!(partial, "na");
            }
            other => panic!("expected FrontmatterKey, got {other:?}"),
        }
    }

    #[test]
    fn cursor_on_existing_value() {
        let text = "---\nname: foo\n---\n";
        let ctx = classify(text, 11); // inside "foo"
        assert!(matches!(ctx, PositionContext::FrontmatterValue { field, .. } if field == "name"));
    }

    #[test]
    fn cursor_on_blank_line_in_frontmatter() {
        let text = "---\nname: foo\n\n---\n";
        // cursor at the empty line (byte 14)
        let ctx = classify(text, 14);
        match ctx {
            PositionContext::FrontmatterKey { partial, .. } => {
                assert_eq!(partial, "");
            }
            other => panic!("expected FrontmatterKey, got {other:?}"),
        }
    }

    #[test]
    fn cursor_after_colon_with_no_value_typed() {
        let text = "---\nmodel: \n---\n";
        // cursor right after the space, before the newline (byte 11)
        let ctx = classify(text, 11);
        match ctx {
            PositionContext::FrontmatterValue { field, .. } => assert_eq!(field, "model"),
            other => panic!("expected FrontmatterValue, got {other:?}"),
        }
    }

    #[test]
    fn body_variable_after_dollar() {
        let text = "---\nname: foo\n---\nhello $ARG";
        let ctx = classify(text, text.len()); // end of doc
        match ctx {
            PositionContext::BodyVariable { partial, .. } => assert_eq!(partial, "ARG"),
            other => panic!("expected BodyVariable, got {other:?}"),
        }
    }

    #[test]
    fn body_text_without_dollar_is_outside() {
        let text = "---\nname: foo\n---\nhello world";
        let ctx = classify(text, text.len());
        assert_eq!(ctx, PositionContext::OutsideFrontmatter);
    }

    #[test]
    fn body_variable_braced_form() {
        let text = "---\nname: foo\n---\n${CLAUDE_S";
        let ctx = classify(text, text.len());
        match ctx {
            PositionContext::BodyVariable { partial, .. } => assert_eq!(partial, "{CLAUDE_S"),
            other => panic!("expected BodyVariable, got {other:?}"),
        }
    }
}
```

- [ ] **Step 2: Wire the module**

Add `mod position;` to `src/main.rs`.

- [ ] **Step 3: Run tests**

Run: `cargo test position::tests`
Expected: 8 passed.

- [ ] **Step 4: Commit**

```bash
git add src/position.rs src/main.rs
git commit -m "feat(position): classify cursor into frontmatter/body context"
```

---

## Task 14: Hover

**Files:**
- Create: `src/hover.rs`
- Modify: `src/main.rs` (add `mod hover;`)
- Modify: `src/backend.rs` (add `async fn hover`)

- [ ] **Step 1: Write the failing tests**

Create `src/hover.rs`:

```rust
use crate::document::{byte_to_lsp_pos, lsp_pos_to_char_idx, DocumentStore};
use crate::file_kind;
use crate::position::{classify, PositionContext};
use crate::schema;
use crate::schema::{BodyVarDef, FieldDef, ValueKind};
use ropey::Rope;
use tower_lsp::lsp_types::*;

pub async fn handle_hover(
    documents: &DocumentStore,
    params: HoverParams,
) -> Option<Hover> {
    let uri = &params.text_document_position_params.text_document.uri;
    let kind = file_kind::detect(uri)?;
    let schema = schema::for_kind(kind);

    let rope = documents.get_rope(uri)?;
    let text = documents.get_text(uri)?;
    let char_idx = lsp_pos_to_char_idx(&rope, params.text_document_position_params.position).ok()?;
    let byte_offset = rope.char_to_byte(char_idx);

    let ctx = classify(&text, byte_offset);

    let (md, span) = match ctx {
        PositionContext::FrontmatterKey { span, partial: _ } => {
            // Look up by the full key as written in the source
            let key = &text[span.clone()];
            let f = schema.field(key)?;
            (render_field_md(f), span)
        }
        PositionContext::FrontmatterValue { field, span } => {
            let f = schema.field(&field)?;
            (render_field_md(f), span)
        }
        PositionContext::BodyVariable { partial: _, span } => {
            let raw = &text[span.clone()];
            // Strip leading $ for the matcher
            let needle = raw.strip_prefix('$').unwrap_or(raw);
            let v = schema
                .body_vars
                .iter()
                .find(|bv| matches_body_var(needle, bv))?;
            (render_body_var_md(v), span)
        }
        PositionContext::OutsideFrontmatter => return None,
    };

    Some(Hover {
        contents: HoverContents::Markup(MarkupContent {
            kind: MarkupKind::Markdown,
            value: md,
        }),
        range: Some(byte_span_to_range(&rope, span)),
    })
}

fn byte_span_to_range(rope: &Rope, span: std::ops::Range<usize>) -> Range {
    Range {
        start: byte_to_lsp_pos(rope, span.start),
        end:   byte_to_lsp_pos(rope, span.end),
    }
}

fn matches_body_var(needle: &str, bv: &BodyVarDef) -> bool {
    // For `$0`..`$9` the matcher is "0"; allow any single digit.
    if bv.matcher == "0" {
        return needle.chars().next().is_some_and(|c| c.is_ascii_digit());
    }
    needle.starts_with(bv.matcher)
}

pub fn render_field_md(f: &FieldDef) -> String {
    let mut out = String::new();
    out.push_str(&format!("**{}**\n\n", f.name));
    out.push_str(&format!("_{}_\n\n", value_kind_label(&f.value_kind)));
    out.push_str(f.description_md);
    if let Some(default) = f.default {
        out.push_str(&format!("\n\nDefault: `{default}`"));
    }
    if let ValueKind::Enum(variants) = &f.value_kind {
        out.push_str("\n\nAllowed: ");
        out.push_str(
            &variants
                .iter()
                .map(|v| format!("`{v}`"))
                .collect::<Vec<_>>()
                .join(", "),
        );
    }
    if let ValueKind::EnumOrPattern { variants, pattern_label } = &f.value_kind {
        out.push_str("\n\nAllowed: ");
        out.push_str(
            &variants
                .iter()
                .map(|v| format!("`{v}`"))
                .collect::<Vec<_>>()
                .join(", "),
        );
        out.push_str(&format!(", or any {pattern_label}"));
    }
    out
}

pub fn render_body_var_md(v: &BodyVarDef) -> String {
    format!("**{}**\n\n{}", v.name, v.description_md)
}

fn value_kind_label(k: &ValueKind) -> &'static str {
    match k {
        ValueKind::String => "string",
        ValueKind::Bool => "boolean",
        ValueKind::Int => "integer",
        ValueKind::Slug { .. } => "slug (lowercase, hyphens)",
        ValueKind::Enum(_) => "enum",
        ValueKind::EnumOrPattern { .. } => "enum or pattern",
        ValueKind::ToolList => "tool list",
        ValueKind::AgentRef => "subagent name",
        ValueKind::SkillRefList => "list of skill names",
        ValueKind::GlobList => "list of glob patterns",
        ValueKind::StringOrList => "string or list",
        ValueKind::Free => "free-form",
        ValueKind::Object => "object",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::schema::skill;

    #[test]
    fn render_field_includes_name_and_default() {
        let f = skill::SCHEMA.field("user-invocable").unwrap();
        let md = render_field_md(f);
        assert!(md.contains("**user-invocable**"));
        assert!(md.contains("Default: `true`"));
    }

    #[test]
    fn render_enum_lists_allowed_values() {
        let f = skill::SCHEMA.field("effort").unwrap();
        let md = render_field_md(f);
        assert!(md.contains("`low`"));
        assert!(md.contains("`max`"));
    }

    #[test]
    fn render_body_var_includes_name() {
        let v = &crate::schema::body_vars::BUILTIN[0];
        let md = render_body_var_md(v);
        assert!(md.starts_with(&format!("**{}**", v.name)));
    }
}
```

- [ ] **Step 2: Wire the module**

Add `mod hover;` to `src/main.rs`.

- [ ] **Step 3: Wire the LSP method in `src/backend.rs`**

Replace the existing `src/backend.rs` with the version below (this is a partial wire — completion/diagnostics added in later tasks). Add fields/handlers incrementally.

```rust
use crate::document::DocumentStore;
use crate::hover::handle_hover;
use std::sync::Arc;
use tower_lsp::jsonrpc::Result;
use tower_lsp::lsp_types::*;
use tower_lsp::{Client, LanguageServer};
use tracing::{debug, info};

pub struct Backend {
    #[allow(dead_code)]
    client: Client,
    documents: Arc<DocumentStore>,
}

impl Backend {
    pub fn new(client: Client) -> Self {
        Self {
            client,
            documents: Arc::new(DocumentStore::new()),
        }
    }
}

#[tower_lsp::async_trait]
impl LanguageServer for Backend {
    async fn initialize(&self, _: InitializeParams) -> Result<InitializeResult> {
        info!("claude-frontmatter-lsp initializing");
        Ok(InitializeResult {
            server_info: Some(ServerInfo {
                name: "claude-frontmatter-lsp".into(),
                version: Some(env!("CARGO_PKG_VERSION").into()),
            }),
            capabilities: ServerCapabilities {
                text_document_sync: Some(TextDocumentSyncCapability::Kind(
                    TextDocumentSyncKind::INCREMENTAL,
                )),
                hover_provider: Some(HoverProviderCapability::Simple(true)),
                completion_provider: Some(CompletionOptions {
                    trigger_characters: Some(vec![":".into(), "$".into()]),
                    ..Default::default()
                }),
                ..Default::default()
            },
        })
    }

    async fn initialized(&self, _: InitializedParams) {
        info!("claude-frontmatter-lsp server ready");
    }

    async fn shutdown(&self) -> Result<()> { Ok(()) }

    async fn did_open(&self, params: DidOpenTextDocumentParams) {
        let uri = params.text_document.uri.clone();
        debug!("did_open: {uri}");
        self.documents.open(uri, params.text_document.version, params.text_document.text);
    }

    async fn did_change(&self, params: DidChangeTextDocumentParams) {
        let uri = params.text_document.uri.clone();
        let version = params.text_document.version;
        debug!("did_change: {uri} v{version}");
        if let Err(e) = self.documents.update(&uri, version, params.content_changes) {
            self.client
                .log_message(MessageType::ERROR, format!("Failed to update document: {e}"))
                .await;
        }
    }

    async fn did_close(&self, params: DidCloseTextDocumentParams) {
        let uri = &params.text_document.uri;
        debug!("did_close: {uri}");
        self.documents.close(uri);
    }

    async fn hover(&self, params: HoverParams) -> Result<Option<Hover>> {
        Ok(handle_hover(&self.documents, params).await)
    }
}
```

- [ ] **Step 4: Run tests**

Run: `cargo test hover::tests`
Expected: 3 passed.

- [ ] **Step 5: Verify build**

Run: `cargo build && cargo clippy -- -D warnings`
Expected: clean.

- [ ] **Step 6: Commit**

```bash
git add src/hover.rs src/main.rs src/backend.rs
git commit -m "feat(hover): markdown docs for frontmatter fields and body vars"
```

---

## Task 15: Completion

**Files:**
- Create: `src/completion.rs`
- Modify: `src/main.rs` (add `mod completion;`)
- Modify: `src/backend.rs` (wire `async fn completion`)

- [ ] **Step 1: Write the failing tests**

Create `src/completion.rs`:

```rust
use crate::document::{byte_to_lsp_pos, lsp_pos_to_char_idx, DocumentStore};
use crate::file_kind;
use crate::hover::{render_body_var_md, render_field_md};
use crate::position::{classify, PositionContext};
use crate::schema::{self, agent, body_vars, tools, BodyVarDef, FieldDef, ValueKind};
use ropey::Rope;
use tower_lsp::lsp_types::*;

pub async fn handle_completion(
    documents: &DocumentStore,
    params: CompletionParams,
) -> Option<CompletionResponse> {
    let uri = &params.text_document_position.text_document.uri;
    let kind = file_kind::detect(uri)?;
    let schema = schema::for_kind(kind);

    let rope = documents.get_rope(uri)?;
    let text = documents.get_text(uri)?;
    let char_idx = lsp_pos_to_char_idx(&rope, params.text_document_position.position).ok()?;
    let byte_offset = rope.char_to_byte(char_idx);

    let ctx = classify(&text, byte_offset);

    let items: Vec<CompletionItem> = match ctx {
        PositionContext::FrontmatterKey { partial, .. } => key_items(schema, &text, &partial),
        PositionContext::FrontmatterValue { field, .. } => {
            value_items(schema, &field, &text)
        }
        PositionContext::BodyVariable { partial, .. } => body_var_items(schema, &text, &partial),
        PositionContext::OutsideFrontmatter => return None,
    };

    if items.is_empty() {
        return None;
    }
    Some(CompletionResponse::Array(items))
}

fn key_items(schema: schema::Schema, text: &str, partial: &str) -> Vec<CompletionItem> {
    let already_present: std::collections::HashSet<&str> = collect_existing_keys(text);
    schema
        .fields
        .iter()
        .filter(|f| f.name.starts_with(partial) && !already_present.contains(f.name))
        .map(|f| key_item(f))
        .collect()
}

fn key_item(f: &FieldDef) -> CompletionItem {
    let insert_text = match f.value_kind {
        ValueKind::Bool        => format!("{}: ${{1:false}}", f.name),
        ValueKind::ToolList    => format!("{}: ${{1:Read Edit}}", f.name),
        ValueKind::StringOrList => format!("{}: ${{1}}", f.name),
        ValueKind::GlobList    => format!("{}:\n  - ${{1:**/*.md}}", f.name),
        ValueKind::SkillRefList => format!("{}:\n  - ${{1}}", f.name),
        ValueKind::Object      => format!("{}:\n  ${{1}}", f.name),
        _                      => format!("{}: ${{1}}", f.name),
    };
    CompletionItem {
        label: f.name.into(),
        kind: Some(CompletionItemKind::FIELD),
        detail: Some(value_kind_short(&f.value_kind).into()),
        documentation: Some(Documentation::MarkupContent(MarkupContent {
            kind: MarkupKind::Markdown,
            value: render_field_md(f),
        })),
        insert_text: Some(insert_text),
        insert_text_format: Some(InsertTextFormat::SNIPPET),
        ..Default::default()
    }
}

fn value_items(schema: schema::Schema, field: &str, text: &str) -> Vec<CompletionItem> {
    let Some(f) = schema.field(field) else { return vec![] };
    match &f.value_kind {
        ValueKind::Enum(variants) => variants.iter().map(|v| enum_item(v, f)).collect(),
        ValueKind::EnumOrPattern { variants, pattern_label } => {
            let mut items: Vec<CompletionItem> =
                variants.iter().map(|v| enum_item(v, f)).collect();
            items.push(CompletionItem {
                label: format!("claude-…  ({pattern_label})"),
                kind: Some(CompletionItemKind::SNIPPET),
                insert_text: Some("claude-${1:opus-4-7}".into()),
                insert_text_format: Some(InsertTextFormat::SNIPPET),
                detail: Some((*pattern_label).into()),
                ..Default::default()
            });
            items
        }
        ValueKind::ToolList => tools::KNOWN_TOOLS
            .iter()
            .map(|name| CompletionItem {
                label: (*name).into(),
                kind: Some(CompletionItemKind::VALUE),
                insert_text: Some((*name).into()),
                ..Default::default()
            })
            .chain(std::iter::once(CompletionItem {
                label: "Bash(<pattern>)".into(),
                kind: Some(CompletionItemKind::SNIPPET),
                insert_text: Some("Bash(${1:git *})".into()),
                insert_text_format: Some(InsertTextFormat::SNIPPET),
                ..Default::default()
            }))
            .collect(),
        ValueKind::AgentRef => agent::BUILTIN_AGENTS
            .iter()
            .map(|name| CompletionItem {
                label: (*name).into(),
                kind: Some(CompletionItemKind::CLASS),
                insert_text: Some((*name).into()),
                ..Default::default()
            })
            .collect(),
        _ => vec![],
    }
}

fn enum_item(variant: &str, f: &FieldDef) -> CompletionItem {
    CompletionItem {
        label: variant.into(),
        kind: Some(CompletionItemKind::ENUM_MEMBER),
        insert_text: Some(variant.into()),
        documentation: Some(Documentation::MarkupContent(MarkupContent {
            kind: MarkupKind::Markdown,
            value: render_field_md(f),
        })),
        ..Default::default()
    }
}

fn body_var_items(schema: schema::Schema, text: &str, partial: &str) -> Vec<CompletionItem> {
    let user_args = collect_user_declared_arguments(text);
    let mut items: Vec<CompletionItem> = schema
        .body_vars
        .iter()
        .filter(|bv| bv.name.trim_start_matches('$').starts_with(strip_brace(partial)))
        .map(body_var_item)
        .collect();
    for name in user_args {
        items.push(CompletionItem {
            label: format!("${name}"),
            kind: Some(CompletionItemKind::VARIABLE),
            insert_text: Some(name.clone()),
            detail: Some("declared in `arguments:`".into()),
            ..Default::default()
        });
    }
    items
}

fn body_var_item(bv: &BodyVarDef) -> CompletionItem {
    CompletionItem {
        label: bv.name.into(),
        kind: Some(CompletionItemKind::CONSTANT),
        insert_text: Some(bv.name.trim_start_matches('$').into()),
        documentation: Some(Documentation::MarkupContent(MarkupContent {
            kind: MarkupKind::Markdown,
            value: render_body_var_md(bv),
        })),
        ..Default::default()
    }
}

fn strip_brace(s: &str) -> &str {
    s.strip_prefix('{').unwrap_or(s)
}

fn collect_existing_keys(text: &str) -> std::collections::HashSet<&str> {
    use std::collections::HashSet;
    let mut out: HashSet<&str> = HashSet::new();
    let Some(parsed) = crate::frontmatter::parse(text) else { return out };
    for f in &parsed.fields {
        out.insert(f.name);
    }
    out
}

fn collect_user_declared_arguments(text: &str) -> Vec<String> {
    let Some(parsed) = crate::frontmatter::parse(text) else { return vec![] };
    let Some(args_field) = parsed.fields.iter().find(|f| f.name == "arguments") else { return vec![] };
    match &args_field.value.data {
        saphyr::YamlData::Value(scalar) => {
            // Space-separated string form.
            scalar.as_ref()
                .split_whitespace()
                .map(|s| s.to_string())
                .collect()
        }
        saphyr::YamlData::Sequence(seq) => seq
            .iter()
            .filter_map(|n| match &n.data {
                saphyr::YamlData::Value(s) => Some(s.as_ref().to_string()),
                _ => None,
            })
            .collect(),
        _ => vec![],
    }
}

fn value_kind_short(k: &ValueKind) -> &'static str {
    match k {
        ValueKind::String => "string",
        ValueKind::Bool => "boolean",
        ValueKind::Int => "integer",
        ValueKind::Slug { .. } => "slug",
        ValueKind::Enum(_) | ValueKind::EnumOrPattern { .. } => "enum",
        ValueKind::ToolList => "tools",
        ValueKind::AgentRef => "subagent",
        ValueKind::SkillRefList => "skills",
        ValueKind::GlobList => "globs",
        ValueKind::StringOrList => "string|list",
        ValueKind::Free => "free",
        ValueKind::Object => "object",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::schema::skill;

    #[test]
    fn key_items_filter_by_partial() {
        let items = key_items(skill::SCHEMA, "---\n---\n", "us");
        let names: Vec<&str> = items.iter().map(|i| i.label.as_str()).collect();
        assert!(names.contains(&"user-invocable"));
    }

    #[test]
    fn key_items_exclude_already_present_keys() {
        let items = key_items(skill::SCHEMA, "---\nname: foo\n---\n", "");
        let names: Vec<&str> = items.iter().map(|i| i.label.as_str()).collect();
        assert!(!names.contains(&"name"));
    }

    #[test]
    fn enum_value_completion() {
        let items = value_items(skill::SCHEMA, "effort", "---\n---\n");
        let names: Vec<&str> = items.iter().map(|i| i.label.as_str()).collect();
        assert!(names.contains(&"low"));
        assert!(names.contains(&"max"));
    }

    #[test]
    fn enum_or_pattern_value_includes_snippet() {
        let items = value_items(skill::SCHEMA, "model", "---\n---\n");
        assert!(items.iter().any(|i| i.label.contains("claude-")));
        assert!(items.iter().any(|i| i.label == "sonnet"));
    }

    #[test]
    fn body_var_items_from_user_arguments() {
        let text = "---\narguments: issue branch\n---\n";
        let items = body_var_items(skill::SCHEMA, text, "");
        let names: Vec<String> = items.iter().map(|i| i.label.clone()).collect();
        assert!(names.contains(&"$issue".to_string()));
        assert!(names.contains(&"$branch".to_string()));
    }

    #[test]
    fn body_var_items_include_builtins() {
        let items = body_var_items(skill::SCHEMA, "---\n---\n", "");
        let names: Vec<String> = items.iter().map(|i| i.label.clone()).collect();
        assert!(names.contains(&"$ARGUMENTS".to_string()));
        assert!(names.contains(&"${CLAUDE_SKILL_DIR}".to_string()));
    }
}
```

- [ ] **Step 2: Wire the module**

Add `mod completion;` to `src/main.rs`.

- [ ] **Step 3: Add the LSP method in `src/backend.rs`**

At the bottom of the `impl LanguageServer for Backend` block, add:

```rust
    async fn completion(&self, params: CompletionParams) -> Result<Option<CompletionResponse>> {
        Ok(crate::completion::handle_completion(&self.documents, params).await)
    }
```

- [ ] **Step 4: Run tests**

Run: `cargo test completion::tests`
Expected: 6 passed.

- [ ] **Step 5: Commit**

```bash
git add src/completion.rs src/main.rs src/backend.rs
git commit -m "feat(completion): keys, enum values, tools, agents, body vars"
```

---

## Task 16: Diagnostics

**Files:**
- Create: `src/diagnostics.rs`
- Modify: `src/main.rs` (add `mod diagnostics;`)
- Modify: `src/backend.rs` (debounced diagnostics on `did_open` and `did_change`)

- [ ] **Step 1: Write the failing tests**

Create `src/diagnostics.rs`:

```rust
use crate::document::{byte_to_lsp_pos, DocumentStore};
use crate::file_kind;
use crate::frontmatter::{parse, Parsed};
use crate::schema::{self, FieldDef, Required, Schema, ValueKind};
use ropey::Rope;
use std::collections::HashSet;
use std::ops::Range;
use tower_lsp::lsp_types::*;

pub async fn validate_document(uri: &Url, documents: &DocumentStore) -> Vec<Diagnostic> {
    let Some(kind) = file_kind::detect(uri) else { return vec![] };
    let Some(text) = documents.get_text(uri) else { return vec![] };
    let Some(rope) = documents.get_rope(uri) else { return vec![] };
    let schema = schema::for_kind(kind);
    validate(&text, &rope, schema)
}

pub fn validate(text: &str, rope: &Rope, schema: Schema) -> Vec<Diagnostic> {
    let mut out = Vec::new();
    let Some(parsed) = parse(text) else {
        // No frontmatter at all — that's not an error.
        return out;
    };

    // 1. YAML parse error → single diagnostic at block range.
    if let Some(err) = &parsed.error {
        out.push(diagnostic(
            rope,
            parsed.location.block.clone(),
            DiagnosticSeverity::ERROR,
            format!("Failed to parse YAML frontmatter: {err}"),
        ));
        return out;
    }

    // 2. Unknown fields and per-field rules.
    let known: HashSet<&str> = schema.fields.iter().map(|f| f.name).collect();
    let mut seen: HashSet<&str> = HashSet::new();

    for field in &parsed.fields {
        seen.insert(field.name);
        if !known.contains(field.name) {
            out.push(diagnostic(
                rope,
                field.name_span.clone(),
                DiagnosticSeverity::ERROR,
                format!("Unknown field `{}`", field.name),
            ));
            continue;
        }
        let f = schema.field(field.name).unwrap();
        validate_field_value(rope, text, f, field, &mut out);
    }

    // 3. Required fields.
    for f in schema.fields {
        if !seen.contains(f.name) {
            let severity = match f.required {
                Required::Yes => Some(DiagnosticSeverity::ERROR),
                Required::Recommended => Some(DiagnosticSeverity::WARNING),
                Required::No => None,
            };
            if let Some(sev) = severity {
                out.push(diagnostic(
                    rope,
                    parsed.location.yaml.start..parsed.location.yaml.start,
                    sev,
                    format!("Missing field `{}`", f.name),
                ));
            }
        }
    }

    // 4. Description + when_to_use length.
    let combined_len = combined_description_len(&parsed);
    if combined_len > 1536 {
        if let Some(desc) = parsed.fields.iter().find(|f| f.name == "description") {
            out.push(diagnostic(
                rope,
                desc.value_span.clone(),
                DiagnosticSeverity::WARNING,
                format!("`description` + `when_to_use` is {combined_len} chars; truncated at 1536 in the skill listing"),
            ));
        }
    }

    // 5. Skill body line count.
    if matches!(schema.name, "skill") {
        let body = &text[parsed.location.body_start..];
        let line_count = body.lines().count();
        if line_count > 500 {
            out.push(Diagnostic {
                range: Range {
                    start: byte_to_lsp_pos(rope, parsed.location.body_start),
                    end: byte_to_lsp_pos(rope, text.len()),
                },
                severity: Some(DiagnosticSeverity::INFORMATION),
                source: Some("claude-frontmatter-lsp".into()),
                message: format!("Skill body has {line_count} lines; the docs recommend keeping SKILL.md under 500 lines."),
                ..Default::default()
            });
        }
    }

    out
}

fn validate_field_value(
    rope: &Rope,
    text: &str,
    f: &FieldDef,
    field: &crate::frontmatter::ParsedField<'_>,
    out: &mut Vec<Diagnostic>,
) {
    let raw = &text[field.value_span.clone()];
    let scalar: Option<&str> = match &field.value.data {
        saphyr::YamlData::Value(s) => Some(s.as_ref()),
        _ => None,
    };

    match &f.value_kind {
        ValueKind::Slug { max_len } => {
            if let Some(v) = scalar {
                let valid = !v.is_empty()
                    && v.len() <= *max_len
                    && v.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-');
                if !valid {
                    out.push(diagnostic(
                        rope,
                        field.value_span.clone(),
                        DiagnosticSeverity::ERROR,
                        format!("`{}` must match ^[a-z0-9-]{{1,{}}}$", f.name, max_len),
                    ));
                }
            }
        }
        ValueKind::Bool => {
            if let Some(v) = scalar {
                if !matches!(v, "true" | "false") {
                    out.push(diagnostic(
                        rope,
                        field.value_span.clone(),
                        DiagnosticSeverity::ERROR,
                        format!("`{}` must be `true` or `false`", f.name),
                    ));
                }
            }
        }
        ValueKind::Int => {
            if let Some(v) = scalar {
                if v.parse::<i64>().is_err() {
                    out.push(diagnostic(
                        rope,
                        field.value_span.clone(),
                        DiagnosticSeverity::ERROR,
                        format!("`{}` must be an integer", f.name),
                    ));
                }
            }
        }
        ValueKind::Enum(variants) => {
            if let Some(v) = scalar {
                if !variants.contains(&v) {
                    out.push(diagnostic(
                        rope,
                        field.value_span.clone(),
                        DiagnosticSeverity::ERROR,
                        format!(
                            "`{}` must be one of: {}",
                            f.name,
                            variants.iter().map(|x| format!("`{x}`")).collect::<Vec<_>>().join(", ")
                        ),
                    ));
                }
            }
        }
        ValueKind::EnumOrPattern { variants, pattern_label } => {
            if let Some(v) = scalar {
                let ok = variants.contains(&v) || v.starts_with("claude-");
                if !ok {
                    out.push(diagnostic(
                        rope,
                        field.value_span.clone(),
                        DiagnosticSeverity::ERROR,
                        format!(
                            "`{}` must be one of: {}; or any {}",
                            f.name,
                            variants.iter().map(|x| format!("`{x}`")).collect::<Vec<_>>().join(", "),
                            pattern_label
                        ),
                    ));
                }
            }
        }
        // ToolList / AgentRef / SkillRefList / GlobList / StringOrList / Object / Free / String:
        // not validated beyond shape in v0.1.
        _ => {
            let _ = raw;
        }
    }
}

fn combined_description_len(parsed: &Parsed<'_>) -> usize {
    let mut total = 0usize;
    for f in &parsed.fields {
        if f.name == "description" || f.name == "when_to_use" {
            if let saphyr::YamlData::Value(s) = &f.value.data {
                total += s.as_ref().chars().count();
            }
        }
    }
    total
}

fn diagnostic(rope: &Rope, span: Range<usize>, severity: DiagnosticSeverity, message: String) -> Diagnostic {
    Diagnostic {
        range: Range {
            start: byte_to_lsp_pos(rope, span.start),
            end: byte_to_lsp_pos(rope, span.end),
        },
        severity: Some(severity),
        source: Some("claude-frontmatter-lsp".into()),
        message,
        ..Default::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::schema::skill;

    fn run(text: &str) -> Vec<Diagnostic> {
        let rope = Rope::from_str(text);
        validate(text, &rope, skill::SCHEMA)
    }

    #[test]
    fn no_diagnostics_on_minimal_valid_skill() {
        let diags = run("---\nname: foo\ndescription: bar\n---\nbody\n");
        assert!(diags.is_empty(), "got {diags:?}");
    }

    #[test]
    fn unknown_field_reports_error() {
        let diags = run("---\nfoo: 1\n---\n");
        assert!(diags.iter().any(|d| d.message.contains("Unknown field `foo`")
            && d.severity == Some(DiagnosticSeverity::ERROR)));
    }

    #[test]
    fn invalid_enum_value_reports_error() {
        let diags = run("---\neffort: extreme\n---\n");
        assert!(diags.iter().any(|d| d.message.contains("effort") && d.message.contains("low")));
    }

    #[test]
    fn invalid_slug_reports_error() {
        let diags = run("---\nname: NotASlug!\n---\n");
        assert!(diags.iter().any(|d| d.message.contains("name") && d.message.contains("^[a-z0-9-]")));
    }

    #[test]
    fn missing_recommended_description_is_warning() {
        let diags = run("---\nname: foo\n---\n");
        assert!(diags.iter().any(|d| d.message.contains("description")
            && d.severity == Some(DiagnosticSeverity::WARNING)));
    }

    #[test]
    fn missing_required_field_is_error_for_agent() {
        let rope = Rope::from_str("---\ndescription: hi\n---\n");
        let diags = validate("---\ndescription: hi\n---\n", &rope, crate::schema::agent::SCHEMA);
        assert!(diags.iter().any(|d| d.message.contains("name")
            && d.severity == Some(DiagnosticSeverity::ERROR)));
    }

    #[test]
    fn over_long_description_warns() {
        let long = "x".repeat(1600);
        let text = format!("---\nname: a\ndescription: {long}\n---\n");
        let rope = Rope::from_str(&text);
        let diags = validate(&text, &rope, skill::SCHEMA);
        assert!(diags.iter().any(|d| d.message.contains("truncated")
            && d.severity == Some(DiagnosticSeverity::WARNING)));
    }

    #[test]
    fn model_accepts_claude_pattern() {
        let diags = run("---\nname: a\ndescription: b\nmodel: claude-opus-4-7\n---\n");
        assert!(!diags.iter().any(|d| d.message.contains("model")));
    }

    #[test]
    fn model_rejects_unknown_string() {
        let diags = run("---\nname: a\ndescription: b\nmodel: foobar\n---\n");
        assert!(diags.iter().any(|d| d.message.contains("model")));
    }

    #[test]
    fn yaml_parse_error_single_diagnostic() {
        let diags = run("---\n: oops\n  - bad\n---\n");
        assert_eq!(diags.iter().filter(|d| d.message.contains("YAML parse error")).count(), 1);
    }
}
```

- [ ] **Step 2: Wire the module**

Add `mod diagnostics;` to `src/main.rs`.

- [ ] **Step 3: Wire debounced diagnostics into `src/backend.rs`**

Replace the `Backend` struct body and `impl Backend` block with:

```rust
use crate::diagnostics::validate_document;
use dashmap::DashMap;
use tokio::task::JoinHandle;

const DEBOUNCE_MS: u64 = 300;

pub struct Backend {
    client: Client,
    documents: Arc<DocumentStore>,
    pending_diagnostics: Arc<DashMap<Url, JoinHandle<()>>>,
}

impl Backend {
    pub fn new(client: Client) -> Self {
        Self {
            client,
            documents: Arc::new(DocumentStore::new()),
            pending_diagnostics: Arc::new(DashMap::new()),
        }
    }

    fn schedule_diagnostics(&self, uri: Url) {
        if let Some((_, handle)) = self.pending_diagnostics.remove(&uri) {
            handle.abort();
        }
        let client = self.client.clone();
        let documents = self.documents.clone();
        let pending = self.pending_diagnostics.clone();
        let task_uri = uri.clone();

        let handle = tokio::spawn(async move {
            tokio::time::sleep(tokio::time::Duration::from_millis(DEBOUNCE_MS)).await;
            let diags = validate_document(&task_uri, &documents).await;
            client.publish_diagnostics(task_uri.clone(), diags, None).await;
            pending.remove(&task_uri);
        });

        self.pending_diagnostics.insert(uri, handle);
    }
}
```

Update `did_open` to call `self.schedule_diagnostics(uri)` after `documents.open`. Update `did_change` the same way. Update `did_close` to abort pending and clear diagnostics:

```rust
    async fn did_close(&self, params: DidCloseTextDocumentParams) {
        let uri = &params.text_document.uri;
        debug!("did_close: {uri}");
        if let Some((_, handle)) = self.pending_diagnostics.remove(uri) {
            handle.abort();
        }
        self.documents.close(uri);
        self.client.publish_diagnostics(uri.clone(), vec![], None).await;
    }
```

- [ ] **Step 4: Run tests**

Run: `cargo test diagnostics::tests`
Expected: 10 passed.

- [ ] **Step 5: Commit**

```bash
git add src/diagnostics.rs src/main.rs src/backend.rs
git commit -m "feat(diagnostics): schema-driven validation with 300ms debounce"
```

---

## Task 17: Workspace cross-reference index

**Files:**
- Create: `src/workspace.rs`
- Modify: `src/main.rs` (add `mod workspace;`)
- Modify: `src/completion.rs` (use index in `AgentRef` and `SkillRefList` value completion)
- Modify: `src/diagnostics.rs` (warn on unresolved `agent:` ref)

- [ ] **Step 1: Write the failing tests**

Create `src/workspace.rs`:

```rust
use anyhow::Result;
use dashmap::DashMap;
use std::collections::HashSet;
use std::path::{Path, PathBuf};

pub struct WorkspaceIndex {
    /// Each value: names of `.md` files under `<root>/.claude/agents/`.
    subagents: DashMap<PathBuf, HashSet<String>>,
    skills:    DashMap<PathBuf, HashSet<String>>,
    commands:  DashMap<PathBuf, HashSet<String>>,
}

impl WorkspaceIndex {
    pub fn new() -> Self {
        Self {
            subagents: DashMap::new(),
            skills:    DashMap::new(),
            commands:  DashMap::new(),
        }
    }

    /// Ensure the given workspace root has been indexed. Idempotent.
    pub fn ensure_indexed(&self, root: &Path) -> Result<()> {
        if !self.subagents.contains_key(root) {
            let agents = scan_md_basenames(&root.join(".claude").join("agents"))?;
            self.subagents.insert(root.to_path_buf(), agents);
        }
        if !self.skills.contains_key(root) {
            let skills = scan_skill_dirnames(&root.join(".claude").join("skills"))?;
            self.skills.insert(root.to_path_buf(), skills);
        }
        if !self.commands.contains_key(root) {
            let commands = scan_md_basenames(&root.join(".claude").join("commands"))?;
            self.commands.insert(root.to_path_buf(), commands);
        }
        Ok(())
    }

    pub fn refresh(&self, root: &Path) -> Result<()> {
        self.subagents.remove(root);
        self.skills.remove(root);
        self.commands.remove(root);
        self.ensure_indexed(root)
    }

    pub fn subagents(&self, root: &Path) -> Vec<String> {
        self.subagents.get(root).map(|s| s.iter().cloned().collect()).unwrap_or_default()
    }

    pub fn skills(&self, root: &Path) -> Vec<String> {
        self.skills.get(root).map(|s| s.iter().cloned().collect()).unwrap_or_default()
    }
}

impl Default for WorkspaceIndex {
    fn default() -> Self { Self::new() }
}

/// Scan a directory for `*.md` files; return the stem of each.
fn scan_md_basenames(dir: &Path) -> Result<HashSet<String>> {
    let mut out = HashSet::new();
    let entries = match std::fs::read_dir(dir) {
        Ok(e) => e,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(out),
        Err(e) => return Err(e.into()),
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|s| s.to_str()) == Some("md") {
            if let Some(stem) = path.file_stem().and_then(|s| s.to_str()) {
                out.insert(stem.to_string());
            }
        }
    }
    Ok(out)
}

/// Scan a directory for subdirectories containing `SKILL.md`; return the dir name.
fn scan_skill_dirnames(dir: &Path) -> Result<HashSet<String>> {
    let mut out = HashSet::new();
    let entries = match std::fs::read_dir(dir) {
        Ok(e) => e,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(out),
        Err(e) => return Err(e.into()),
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() && path.join("SKILL.md").is_file() {
            if let Some(name) = path.file_name().and_then(|s| s.to_str()) {
                out.insert(name.to_string());
            }
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmpdir() -> tempfile::TempDir { tempfile::tempdir().unwrap() }

    #[test]
    fn indexes_subagent_md_files() {
        let dir = tmpdir();
        let agents = dir.path().join(".claude/agents");
        std::fs::create_dir_all(&agents).unwrap();
        std::fs::write(agents.join("foo.md"), "x").unwrap();
        std::fs::write(agents.join("bar.md"), "x").unwrap();

        let idx = WorkspaceIndex::new();
        idx.ensure_indexed(dir.path()).unwrap();
        let mut names = idx.subagents(dir.path());
        names.sort();
        assert_eq!(names, vec!["bar".to_string(), "foo".to_string()]);
    }

    #[test]
    fn indexes_skill_directories() {
        let dir = tmpdir();
        let skills = dir.path().join(".claude/skills");
        std::fs::create_dir_all(skills.join("alpha")).unwrap();
        std::fs::write(skills.join("alpha/SKILL.md"), "x").unwrap();
        std::fs::create_dir_all(skills.join("beta")).unwrap();
        // beta has no SKILL.md → not indexed
        let idx = WorkspaceIndex::new();
        idx.ensure_indexed(dir.path()).unwrap();
        assert_eq!(idx.skills(dir.path()), vec!["alpha".to_string()]);
    }

    #[test]
    fn missing_claude_dir_yields_empty() {
        let dir = tmpdir();
        let idx = WorkspaceIndex::new();
        idx.ensure_indexed(dir.path()).unwrap();
        assert!(idx.subagents(dir.path()).is_empty());
        assert!(idx.skills(dir.path()).is_empty());
    }

    #[test]
    fn refresh_picks_up_new_files() {
        let dir = tmpdir();
        let agents = dir.path().join(".claude/agents");
        std::fs::create_dir_all(&agents).unwrap();
        let idx = WorkspaceIndex::new();
        idx.ensure_indexed(dir.path()).unwrap();
        assert!(idx.subagents(dir.path()).is_empty());

        std::fs::write(agents.join("new.md"), "x").unwrap();
        idx.refresh(dir.path()).unwrap();
        assert_eq!(idx.subagents(dir.path()), vec!["new".to_string()]);
    }
}
```

- [ ] **Step 2: Add `tempfile` dev-dependency**

In `Cargo.toml`:

```toml
[dev-dependencies]
tempfile = "3"
```

- [ ] **Step 3: Wire the module**

Add `mod workspace;` to `src/main.rs`.

- [ ] **Step 4: Plumb workspace into completion**

Add a constructor on `WorkspaceIndex` is already done. Modify `handle_completion` in `src/completion.rs` to accept `&WorkspaceIndex` and use it in the `AgentRef` / `SkillRefList` cases. The function signature becomes:

```rust
pub async fn handle_completion(
    documents: &DocumentStore,
    workspace: &crate::workspace::WorkspaceIndex,
    params: CompletionParams,
) -> Option<CompletionResponse> { … }
```

In the `AgentRef` arm, merge built-ins with `workspace.subagents(root)` where `root` is derived from the URI's workspace folder (use the deepest ancestor directory that contains `.claude/` as the root; fall back to the URI's parent if none).

Add a helper `fn find_workspace_root(uri: &Url) -> Option<PathBuf>` to `src/workspace.rs`:

```rust
pub fn find_workspace_root(uri: &tower_lsp::lsp_types::Url) -> Option<PathBuf> {
    let path = uri.to_file_path().ok()?;
    let mut cur = path.parent()?.to_path_buf();
    loop {
        if cur.join(".claude").is_dir() {
            return Some(cur);
        }
        if !cur.pop() {
            break;
        }
    }
    None
}
```

In `handle_completion` for the `AgentRef` arm:

```rust
ValueKind::AgentRef => {
    let mut names: Vec<String> =
        agent::BUILTIN_AGENTS.iter().map(|s| s.to_string()).collect();
    if let Some(root) = crate::workspace::find_workspace_root(uri) {
        let _ = workspace.ensure_indexed(&root);
        names.extend(workspace.subagents(&root));
    }
    names.sort();
    names.dedup();
    names.iter().map(|n| CompletionItem {
        label: n.clone(),
        kind: Some(CompletionItemKind::CLASS),
        insert_text: Some(n.clone()),
        ..Default::default()
    }).collect()
}
```

Do the same for `SkillRefList`.

- [ ] **Step 5: Plumb workspace into diagnostics**

Extend `validate_document` to accept a `&WorkspaceIndex` and warn when `agent: foo` is neither a built-in nor a workspace-indexed name:

```rust
pub async fn validate_document(
    uri: &Url,
    documents: &DocumentStore,
    workspace: &crate::workspace::WorkspaceIndex,
) -> Vec<Diagnostic> { … }
```

After existing rules, add a final pass over `parsed.fields` checking the `agent` field (if present, kind = Skill).

- [ ] **Step 6: Update `backend.rs`**

Add `workspace: Arc<WorkspaceIndex>` to the `Backend` struct, initialize it in `new`, and thread it through the three handlers. Concrete diff to apply:

```rust
// At the top of backend.rs:
use crate::workspace::{find_workspace_root, WorkspaceIndex};

// Field on Backend:
pub struct Backend {
    client: Client,
    documents: Arc<DocumentStore>,
    workspace: Arc<WorkspaceIndex>,
    pending_diagnostics: Arc<DashMap<Url, JoinHandle<()>>>,
}

// In Backend::new, initialize:
workspace: Arc::new(WorkspaceIndex::new()),

// New helper on Backend:
fn ensure_workspace_indexed(&self, uri: &Url) {
    if let Some(root) = find_workspace_root(uri) {
        let ws = self.workspace.clone();
        tokio::task::spawn_blocking(move || {
            let _ = ws.ensure_indexed(&root);
        });
    }
}

// In did_open, after self.documents.open(...):
self.ensure_workspace_indexed(&uri);
self.schedule_diagnostics(uri);

// In schedule_diagnostics, pass workspace:
let workspace = self.workspace.clone();
// ... inside spawn:
let diags = validate_document(&task_uri, &documents, &workspace).await;

// In completion handler:
async fn completion(&self, params: CompletionParams) -> Result<Option<CompletionResponse>> {
    Ok(handle_completion(&self.documents, &self.workspace, params).await)
}
```

- [ ] **Step 7: Run tests**

Run: `cargo test`
Expected: all suites pass (existing 50+ tests + 4 new workspace tests).

- [ ] **Step 8: Commit**

```bash
git add src/workspace.rs src/main.rs src/completion.rs src/diagnostics.rs src/backend.rs Cargo.toml Cargo.lock
git commit -m "feat(workspace): cross-ref index for subagents and skills"
```

---

## Task 18: LSP integration harness

**Files:**
- Create: `tests/lsp_harness.rs` (copy from `/Users/pborobov/projects/oss/json-ls/tests/lsp_harness.rs` and adapt)
- Create: `tests/fixtures/skills/good/SKILL.md`
- Create: `tests/fixtures/skills/bad-enum/SKILL.md`
- Create: `tests/fixtures/agents/good.md`
- Create: `tests/fixtures/agents/missing-name.md`
- Create: `tests/fixtures/commands/good.md`
- Create: `tests/fixtures/output-styles/good.md`
- Create: `tests/fixtures/body/with-vars/SKILL.md`

- [ ] **Step 1: Copy + adapt the LSP client harness**

Use json-ls's `tests/lsp_harness.rs` as the starting point. The transport scaffolding (Content-Length framing, request/response routing, notification queue) carries over verbatim. Change:

- `BINARY` const → `concat!(env!("CARGO_MANIFEST_DIR"), "/target/debug/claude-frontmatter-lsp")`
- `FIXTURES` const → unchanged path
- Drop `schema_file_url()` (we don't fetch schemas).

- [ ] **Step 2: Write fixtures**

`tests/fixtures/skills/good/SKILL.md`:
```markdown
---
name: good-skill
description: A skill that should produce zero diagnostics.
allowed-tools: Read Edit Bash
---

Body here.
```

`tests/fixtures/skills/bad-enum/SKILL.md`:
```markdown
---
name: bad-enum
description: This skill has an invalid effort value.
effort: extreme
---
```

`tests/fixtures/agents/good.md`:
```markdown
---
name: good-agent
description: A subagent that should produce zero diagnostics.
model: opus
color: blue
---

Body.
```

`tests/fixtures/agents/missing-name.md`:
```markdown
---
description: Missing required name field.
---
```

`tests/fixtures/commands/good.md`:
```markdown
---
description: Test command.
---

Run $ARGUMENTS.
```

`tests/fixtures/output-styles/good.md`:
```markdown
---
name: good-style
description: Test output style.
---

Body.
```

`tests/fixtures/body/with-vars/SKILL.md`:
```markdown
---
name: body-vars
description: Tests body substitution completion.
arguments: issue branch
---

Fix $issue on $branch using ${CLAUDE_SKILL_DIR}/scripts/run.sh
```

- [ ] **Step 3: Write the integration tests**

In `tests/lsp_harness.rs`, append tests that:

1. Spawn the server, send `initialize`, `initialized`.
2. `did_open` for `skills/good/SKILL.md`. Drain notifications. Expect `publishDiagnostics` with `diagnostics == []`.
3. `did_open` for `skills/bad-enum/SKILL.md`. Expect one diagnostic whose message contains `effort`.
4. `did_open` for `agents/missing-name.md`. Expect an error-severity diagnostic referencing `name`.
5. `textDocument/hover` at the `name` key in `skills/good/SKILL.md`. Expect the response markdown to contain `Display name for the skill`.
6. `textDocument/completion` immediately after `effort: ` in a freshly-constructed document body. Expect items including `low` and `max`.
7. `textDocument/completion` after typing `$` in the body of `body/with-vars/SKILL.md`. Expect items including `$ARGUMENTS`, `${CLAUDE_SKILL_DIR}`, `$issue`, `$branch`.

Each test should follow this template:

```rust
#[tokio::test]
async fn diagnostics_good_skill_is_empty() {
    let client = LspClient::spawn().await;
    client.initialize().await;

    let uri = format!("file://{FIXTURES}/skills/good/SKILL.md");
    let text = std::fs::read_to_string(format!("{FIXTURES}/skills/good/SKILL.md")).unwrap();
    client.did_open(&uri, &text).await;

    let diags = client
        .wait_for_diagnostics(&uri, std::time::Duration::from_secs(DIAG_TIMEOUT_SECS))
        .await
        .expect("no diagnostics published");
    assert!(diags.is_empty(), "got {diags:?}");
}
```

Helper methods `initialize`, `did_open`, `wait_for_diagnostics`, `hover`, `completion` live on `LspClient`. Mirror json-ls's implementations.

- [ ] **Step 4: Run integration tests**

Run: `cargo build && cargo test --test lsp_harness -- --nocapture`
Expected: all integration tests pass.

- [ ] **Step 5: Commit**

```bash
git add tests/
git commit -m "test: LSP integration harness + fixtures for all file kinds"
```

---

## Task 19: README and CLAUDE.md

**Files:**
- Create: `README.md`
- Create: `CHANGELOG.md`
- Create: `CLAUDE.md`

- [ ] **Step 1: Write `README.md`**

Mirror the json-ls README structure (install / Neovim setup / capabilities / configuration). Cover:

- One-paragraph elevator pitch.
- Install options: Homebrew tap, prebuilt binary, `cargo install --git`, build from source.
- Neovim setup using `vim.lsp.config` (Neovim ≥ 0.11).
- Optional snippets for nvim-cmp / blink.cmp (extended capabilities).
- Configuration table (the `initializationOptions` keys from the spec).
- Capabilities table (Hover, Completion, Diagnostics, file kinds supported).
- Troubleshooting (RUST_LOG=claude_frontmatter_lsp=debug, common issues).
- Roadmap (Known TODOs section in the spec).

- [ ] **Step 2: Write `CHANGELOG.md`** (keep-a-changelog format)

```markdown
# Changelog

All notable changes to this project will be documented here.
The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and this
project adheres to [Semantic Versioning](https://semver.org/).

## [Unreleased]

### Added
- LSP server for Claude Code skill, subagent, slash-command, and output-style files.
- Frontmatter completion for keys, enum values, tool names, subagent names.
- Body completion for built-in substitution variables and user-declared arguments.
- Schema-driven diagnostics: malformed YAML, unknown fields, invalid enums, bad slugs, oversized descriptions, unresolved agent refs.
- Hover docs (Markdown) on every supported field and built-in variable.
- Workspace-aware cross-reference index for `.claude/agents/` and `.claude/skills/`.
```

- [ ] **Step 3: Write `CLAUDE.md`** (project-level Claude Code instructions; mirror json-ls's)

Include: project status, overview pointer to README, repo layout, build commands, single-test invocations, configuration reference, known TODOs.

- [ ] **Step 4: Commit**

```bash
git add README.md CHANGELOG.md CLAUDE.md
git commit -m "docs: README, CHANGELOG, CLAUDE.md"
```

---

## Task 20: GitHub Actions CI

**Files:**
- Create: `.github/workflows/ci.yml`

- [ ] **Step 1: Write `.github/workflows/ci.yml`**

```yaml
name: CI

on:
  push:
    branches: [main]
  pull_request:

env:
  CARGO_TERM_COLOR: always
  RUSTFLAGS: "-D warnings"

jobs:
  test:
    strategy:
      fail-fast: false
      matrix:
        os: [ubuntu-latest, macos-latest]
    runs-on: ${{ matrix.os }}
    steps:
      - uses: actions/checkout@v4
      - uses: dtolnay/rust-toolchain@stable
        with:
          components: clippy, rustfmt
      - uses: Swatinem/rust-cache@v2
      - name: fmt
        run: cargo fmt --check
      - name: clippy
        run: cargo clippy --all-targets -- -D warnings
      - name: test
        run: cargo test
      - name: build (release)
        run: cargo build --release
```

- [ ] **Step 2: Commit**

```bash
git add .github/workflows/ci.yml
git commit -m "ci: fmt + clippy + test on ubuntu + macos"
```

---

## Task 21: GitHub Actions release workflow

**Files:**
- Create: `.github/workflows/release.yml`

- [ ] **Step 1: Write `.github/workflows/release.yml`**

Cross-compile five targets on a `v*` tag push, producing tar.gz / zip archives uploaded to a GitHub Release. Use `cross` for Linux targets to handle glibc compatibility.

```yaml
name: Release

on:
  push:
    tags: ['v*']

permissions:
  contents: write

jobs:
  build:
    strategy:
      fail-fast: false
      matrix:
        include:
          - target: aarch64-apple-darwin
            os: macos-latest
            archive: tar.gz
          - target: x86_64-apple-darwin
            os: macos-latest
            archive: tar.gz
          - target: aarch64-unknown-linux-gnu
            os: ubuntu-latest
            archive: tar.gz
            use_cross: true
          - target: x86_64-unknown-linux-gnu
            os: ubuntu-latest
            archive: tar.gz
            use_cross: true
          - target: x86_64-pc-windows-msvc
            os: windows-latest
            archive: zip
    runs-on: ${{ matrix.os }}
    steps:
      - uses: actions/checkout@v4
      - uses: dtolnay/rust-toolchain@stable
        with:
          targets: ${{ matrix.target }}
      - uses: Swatinem/rust-cache@v2
      - name: Install cross
        if: matrix.use_cross
        run: cargo install cross --locked
      - name: Build
        shell: bash
        run: |
          if [ "${{ matrix.use_cross }}" = "true" ]; then
            cross build --release --target ${{ matrix.target }}
          else
            cargo build --release --target ${{ matrix.target }}
          fi
      - name: Package
        id: package
        shell: bash
        run: |
          VERSION=${GITHUB_REF_NAME#v}
          NAME=claude-frontmatter-lsp-${VERSION}-${{ matrix.target }}
          mkdir -p dist
          if [ "${{ matrix.archive }}" = "zip" ]; then
            7z a dist/${NAME}.zip ./target/${{ matrix.target }}/release/claude-frontmatter-lsp.exe
            echo "asset=dist/${NAME}.zip" >> "$GITHUB_OUTPUT"
          else
            tar -C ./target/${{ matrix.target }}/release -czf dist/${NAME}.tar.gz claude-frontmatter-lsp
            echo "asset=dist/${NAME}.tar.gz" >> "$GITHUB_OUTPUT"
          fi
      - name: Upload asset
        uses: softprops/action-gh-release@v2
        with:
          files: ${{ steps.package.outputs.asset }}
```

- [ ] **Step 2: Commit**

```bash
git add .github/workflows/release.yml
git commit -m "ci: release workflow for 5 cross-compiled targets"
```

---

## Task 22: Homebrew tap formula

**Files:**
- (In a separate repo `blvp/homebrew-tap`) Create `Formula/claude-frontmatter-lsp.rb`.

This task happens outside this repo. Document it here so it isn't forgotten.

- [ ] **Step 1: After the first `v0.1.0` release is published, fetch the SHA256 of each macOS/linux archive from the Release page**

Run: `gh release view v0.1.0 --json assets`

- [ ] **Step 2: Add the formula to `blvp/homebrew-tap`**

```ruby
class ClaudeFrontmatterLsp < Formula
  desc "LSP for YAML frontmatter in Claude Code skill/agent files"
  homepage "https://github.com/blvp/claude-frontmatter-lsp"
  version "0.1.0"
  license "MIT"

  on_macos do
    if Hardware::CPU.arm?
      url "https://github.com/blvp/claude-frontmatter-lsp/releases/download/v#{version}/claude-frontmatter-lsp-#{version}-aarch64-apple-darwin.tar.gz"
      sha256 "REPLACE_WITH_SHA"
    else
      url "https://github.com/blvp/claude-frontmatter-lsp/releases/download/v#{version}/claude-frontmatter-lsp-#{version}-x86_64-apple-darwin.tar.gz"
      sha256 "REPLACE_WITH_SHA"
    end
  end

  on_linux do
    if Hardware::CPU.arm?
      url "https://github.com/blvp/claude-frontmatter-lsp/releases/download/v#{version}/claude-frontmatter-lsp-#{version}-aarch64-unknown-linux-gnu.tar.gz"
      sha256 "REPLACE_WITH_SHA"
    else
      url "https://github.com/blvp/claude-frontmatter-lsp/releases/download/v#{version}/claude-frontmatter-lsp-#{version}-x86_64-unknown-linux-gnu.tar.gz"
      sha256 "REPLACE_WITH_SHA"
    end
  end

  def install
    bin.install "claude-frontmatter-lsp"
  end

  test do
    assert_match version.to_s, shell_output("#{bin}/claude-frontmatter-lsp --version")
  end
end
```

- [ ] **Step 3: Verify**

Run (in a fresh terminal): `brew tap blvp/tap && brew install claude-frontmatter-lsp && claude-frontmatter-lsp --version`
Expected: prints `0.1.0`.

---

## Task 23: Cut v0.1.0

- [ ] **Step 1: Update `Cargo.toml` version if it has drifted; rerun CI locally**

Run: `make ci`
Expected: all green.

- [ ] **Step 2: Promote unreleased changelog entries**

Edit `CHANGELOG.md`:
- Replace the `## [Unreleased]` header with `## [0.1.0] - 2026-05-11`.
- Add a fresh `## [Unreleased]` placeholder above it.

- [ ] **Step 3: Commit + tag**

```bash
git add Cargo.toml CHANGELOG.md
git commit -m "release: v0.1.0"
git tag -a v0.1.0 -m "v0.1.0"
git push origin main --tags
```

- [ ] **Step 4: Verify release workflow ran**

Run: `gh run watch` (or `gh release view v0.1.0`)
Expected: 5 archive assets attached to the release.

---

## Spec Coverage Check

| Spec section            | Implementing task(s)               |
|-------------------------|------------------------------------|
| §1 Summary              | Task 1 (scaffold)                  |
| §2 Goals (completion)   | Task 15                            |
| §2 Goals (body vars)    | Task 9 + Task 15                   |
| §2 Goals (diagnostics)  | Task 16                            |
| §2 Goals (hover)        | Task 14                            |
| §2 Goals (distribution) | Tasks 20, 21, 22, 23               |
| §3 Non-goals            | Captured in spec; not coded        |
| §4 Supported file kinds | Task 4                             |
| §5 Stack                | Task 1 (Cargo.toml)                |
| §6 Repo layout          | Tasks 1–17 each add their module   |
| §7 Architecture         | Task 16 (backend wiring)           |
| §8 Frontmatter parsing  | Tasks 5, 6                         |
| §9 Position context     | Task 13                            |
| §10 Schema model        | Tasks 7–12                         |
| §11.1 Completion        | Task 15                            |
| §11.2 Diagnostics       | Task 16                            |
| §11.3 Hover             | Task 14                            |
| §12 Workspace cross-ref | Task 17                            |
| §13 Configuration       | Task 2 (ServerConfig)              |
| §14 Error handling      | Tasks 5, 16 (parse error → 1 diag) |
| §15 Testing             | Each task includes unit tests; Task 18 adds integration tests |
| §16 Distribution        | Tasks 20, 21, 22, 23               |
| §17 Known TODOs         | Tracked in spec; not implemented   |
