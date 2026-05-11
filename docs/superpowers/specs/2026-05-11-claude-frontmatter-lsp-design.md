# claude-frontmatter-lsp — Design

**Date:** 2026-05-11
**Status:** Approved (pre-implementation)
**Author:** Pavel Borobov
**Reference project:** [`json-ls`](https://github.com/blvp/json-ls.nvim) — architecture and distribution model mirrored

## 1. Summary

A standalone Rust LSP server that provides completion, diagnostics, and hover for YAML frontmatter and body substitution variables in Claude Code skill, subagent, slash-command, and output-style files. Distributed as a single static binary; wired into Neovim ≥ 0.11 via the native `vim.lsp.config` API. No editor-specific plugin code.

## 2. Goals

- Completion of frontmatter keys, enum values, and cross-referenced names (subagent names, tool names).
- Completion of body substitution variables (`$ARGUMENTS`, `${CLAUDE_SKILL_DIR}`, etc.) and any user-declared argument names from the file's own `arguments:` field.
- Diagnostics on malformed YAML, unknown fields, invalid enum values, bad slug names, oversized descriptions, and unresolved cross-references.
- Hover docs derived from the Claude Code documentation, attached to every supported field and built-in variable.
- Distribution parity with `json-ls`: homebrew tap, prebuilt GitHub Release binaries, `cargo install`, Mason registry.

## 3. Non-goals (v0.1)

- JSON configuration files (`settings.json`, `plugin.json`, `.mcp.json`).
- Go-to-definition, rename, code actions, formatting.
- Validation of the `metadata:` field (intentionally free-form, plugin-defined).
- Schema for the nested `hooks:` object beyond hover docs on the key itself.
- Live schema reload — the schema ships with the binary and is updated via release.

## 4. Supported file kinds

The server inspects a markdown file's URI and dispatches to one of four schemas. Files that match none are ignored.

| Kind          | URI patterns                                                                                                          | Schema source                                              |
|---------------|-----------------------------------------------------------------------------------------------------------------------|-----------------------------------------------------------|
| Skill         | basename `SKILL.md` *and* parent is `.claude/skills/<name>/` or `<plugin>/skills/<name>/`                              | [Claude Code — Skills](https://code.claude.com/docs/en/skills) |
| SlashCommand  | `(.claude\|<plugin>)/commands/<name>.md` — same frontmatter spec as Skill                                              | Skills doc (commands merged into skills)                  |
| Subagent      | `(.claude\|<plugin>)/agents/<name>.md`                                                                                | [Claude Code — Subagents](https://code.claude.com/docs/en/sub-agents) |
| OutputStyle   | `(.claude\|<plugin>)/output-styles/<name>.md`                                                                          | Claude Code output-styles doc                             |

The Neovim client registers the LSP for `filetype = "markdown"`; the server filters internally.

`<plugin>` in the patterns above is descriptive intent, not a literal directory check. The implementation matches by path-shape only — i.e. the parent chain ends in `…/agents/<name>.md`, `…/skills/<name>/SKILL.md`, etc. — regardless of whether the enclosing root is `.claude/`, `~/.claude/`, or a plugin directory.

## 5. Stack

Mirrored from `json-ls` except where noted.

| Crate                      | Version | Purpose                                                |
|----------------------------|---------|--------------------------------------------------------|
| `tower-lsp`                | 0.20    | LSP protocol surface, `LanguageServer` trait           |
| `tokio`                    | 1       | Async runtime, stdio transport                         |
| `ropey`                    | 1.6     | Document rope; UTF-16 ↔ byte conversion                |
| `dashmap`                  | 6       | Concurrent maps (document store, workspace index)      |
| `serde` / `serde_json`     | 1.0     | Hover/completion item serialization                    |
| `saphyr` (yaml-rust2)      | latest  | Position-aware YAML parser for frontmatter             |
| `anyhow`                   | 1.0     | Error handling at boundaries                           |
| `tracing` + subscriber     | 0.1/0.3 | Structured logging via `RUST_LOG`                      |

Dropped vs. `json-ls`: `reqwest`, `moka`, `jsonschema` (no remote schemas, schema-as-code).

Release profile: `lto = true`, `codegen-units = 1`, `strip = true`.

## 6. Repository layout

```
Cargo.toml
src/
  main.rs              tokio entry; stdio LSP transport
  backend.rs           LanguageServer trait — dispatches all LSP methods
  config.rs            ServerConfig parsed from initializationOptions
  document.rs          DocumentStore: DashMap<Url, DocumentState> + ropey rope
  file_kind.rs         detect Skill | Subagent | SlashCommand | OutputStyle from URI
  frontmatter.rs       locate the YAML block in a markdown rope; saphyr parse → spans
  position.rs          PositionContext { FrontmatterKey | FrontmatterValue | BodyVariable | Outside }
  hover.rs             hover() — looks up FieldDef → markdown blob
  completion.rs        completion() — key/enum/cross-ref/body-var dispatch
  diagnostics.rs       validate against schema; debounced 300 ms
  schema/
    mod.rs             pub structs: Schema, FieldDef, ValueKind
    skill.rs           skill schema instance (+ slash-command alias)
    agent.rs           subagent schema instance
    output_style.rs    output-style schema instance
    body_vars.rs       built-in substitution variables
    tools.rs           known tool names + parameterized snippets
  workspace.rs         indexes .claude/{agents,skills,commands} for cross-refs
tests/
  fixtures/
    skills/good/SKILL.md
    skills/bad-enum/SKILL.md
    skills/unknown-field/SKILL.md
    agents/good.md
    agents/missing-name.md
    agents/bad-color.md
    commands/good.md
    output-styles/good.md
    body/with-vars.md
  lsp_harness.rs       integration tests via real LSP traffic
docs/
  superpowers/specs/   design docs
  plans/               implementation plans (created by writing-plans)
```

## 7. Architecture

```
Neovim (client)
    │  stdio JSON-RPC
    ▼
backend.rs  (tower-lsp LanguageServer trait)
    ├── did_open / did_change / did_close  →  document.rs (DocumentStore)
    │                                         └── frontmatter.rs (locate + parse)
    ├── hover                              →  position.rs → schema/* → hover.rs
    ├── completion                         →  position.rs → schema/* → completion.rs
    │                                         (cross-refs consult workspace.rs)
    └── diagnostics (debounced 300 ms)     →  diagnostics.rs (schema validate)
                                              (cross-refs consult workspace.rs)

workspace/didChangeWatchedFiles  →  workspace.rs.refresh()
```

**Critical paths:**

- `frontmatter.rs` — locating the leading `---\n…\n---\n` block in the markdown source and returning a span. Must handle: no frontmatter (file starts with body), unterminated frontmatter (treat the rest as block, parse-error diagnostic), trailing whitespace/blank lines before the opening `---`.
- `position.rs` — mapping LSP UTF-16 `Position` → byte offset → which frontmatter node (or body variable) the cursor lands on. Uses spans from saphyr; the body-variable case is a small regex scan in a window around the cursor.
- `workspace.rs` — keeping the cross-reference index consistent without blocking requests. Lazy initialization on first request per workspace folder; subsequent updates via `workspace/didChangeWatchedFiles`.

## 8. Frontmatter parsing

Strategy: **use `saphyr` (yaml-rust2 successor) with span-tracking**, not a hand-rolled scanner. YAML is too irregular for the json-ls byte-scanner approach to scale to the nested `hooks:` object; saphyr is mature, used by `taplo`, and exposes start/end marks per node.

`frontmatter.rs` returns:

```rust
struct ParsedFrontmatter {
    block_span: Range<usize>,          // byte range of the entire `---…---` block
    body_start: usize,                 // byte offset where the body begins
    root: Option<saphyr::MarkedYaml>,  // None if parse failed
    parse_error: Option<saphyr::ScanError>,
}
```

A missing or malformed block produces a single Diagnostic at `block_span` with severity Error.

## 9. Position context

```rust
enum PositionContext {
    OutsideFrontmatter,
    FrontmatterKey {
        path: Vec<String>,       // JSON-pointer-style breadcrumb, e.g. ["hooks", "PreToolUse"]
        partial: String,         // text already typed
        span: Range<usize>,
    },
    FrontmatterValue {
        path: Vec<String>,
        value: ScalarKind,       // String | Bool | Int | Null | Sequence | Mapping
        span: Range<usize>,
    },
    FrontmatterValueListItem {
        path: Vec<String>,
        index: usize,
        span: Range<usize>,
    },
    BodyVariable {
        partial: String,         // text after the `$` or `${`
        span: Range<usize>,
    },
}
```

## 10. Schema model

```rust
struct Schema {
    name: &'static str,
    fields: &'static [FieldDef],
    body_vars: &'static [BodyVarDef],
}

struct FieldDef {
    name: &'static str,
    required: Required,           // Yes | No | Recommended
    value_kind: ValueKind,
    description_md: &'static str, // exact prose from the docs
    default: Option<&'static str>,
}

enum ValueKind {
    String,
    Bool,
    Int,
    Slug { max_len: usize },                              // ^[a-z0-9-]{1,N}$
    Enum(&'static [&'static str]),
    EnumOrPattern { variants: &'static [&'static str], pattern: &'static str },  // model: sonnet|opus|haiku|inherit|claude-*
    ToolList,                                              // space-separated or YAML list
    AgentRef,                                              // resolved against workspace + built-ins
    SkillRefList,
    GlobList,
    StringOrList,
    Object { fields: &'static [FieldDef], free_form: bool }, // hooks: free_form=false, metadata: free_form=true
}
```

Three schema instances live in `schema/skill.rs`, `schema/agent.rs`, `schema/output_style.rs`. Skill schema is reused for slash commands.

## 11. Features

### 11.1 Completion

Dispatched on `PositionContext`:

| Context                              | Behavior                                                                                                              |
|--------------------------------------|-----------------------------------------------------------------------------------------------------------------------|
| `FrontmatterKey`                     | Fields whose name starts with `partial` and aren't already present; `insertText` snippets per `ValueKind`.            |
| `FrontmatterValue` (Enum)            | Enum members verbatim.                                                                                                |
| `FrontmatterValue` (EnumOrPattern)   | Enum members + a snippet for the pattern (e.g., `claude-${1:opus-4-7}`).                                              |
| `FrontmatterValue` (AgentRef)        | Workspace-indexed subagent names + built-ins (`general-purpose`, `Explore`, `Plan`).                                  |
| `FrontmatterValue` (ToolList)        | Known tool names with parameterized-form snippets (`Bash(${1:git *})`).                                               |
| `FrontmatterValue` (SkillRefList)    | Workspace-indexed skill names.                                                                                        |
| `BodyVariable`                       | Built-ins from `schema/body_vars.rs` **plus** any `$name` derived from the file's own `arguments:` field.             |
| `OutsideFrontmatter`                 | No completion.                                                                                                        |

Each completion item carries `detail` (type), `documentation` (the same markdown used for hover), and an insertion snippet sized to the context (key vs value, inline vs new line).

### 11.2 Diagnostics

Debounced 300 ms via a `DashMap<Url, JoinHandle<()>>` (abort-respawn on `did_change`).

| Rule                                                                                                | Severity      |
|-----------------------------------------------------------------------------------------------------|---------------|
| Malformed YAML in frontmatter block                                                                 | Error         |
| Unknown field at frontmatter root (relative to file kind)                                           | Error         |
| Required field missing                                                                              | Error         |
| `description` missing on a Skill                                                                    | Warning       |
| Wrong value type (string where list expected, etc.)                                                 | Error         |
| Enum value not in the allowed set                                                                   | Error         |
| `name` not matching `^[a-z0-9-]{1,64}$`                                                             | Error         |
| Combined `description + when_to_use` > 1536 characters                                              | Warning       |
| `agent:` references an unknown subagent (after workspace index resolution and built-in check)       | Warning       |
| Body substitution `$undeclared` or `${UNKNOWN_VAR}` (not built-in, not in frontmatter `arguments`)  | Information   |
| Skill body > 500 lines                                                                              | Information   |

`metadata:` is **not validated**.

### 11.3 Hover

A markdown blob with **Field name**, **Type**, **Required?**, **Description** (exact prose from the docs), **Allowed values** (for enums), **Default** (when defined). Same blob used as `CompletionItem.documentation`. Body variables hover with the matching `BodyVarDef.description_md`.

## 12. Workspace cross-references

```rust
struct WorkspaceIndex {
    subagents:  DashMap<WorkspaceFolder, HashSet<String>>,
    skills:     DashMap<WorkspaceFolder, HashSet<String>>,
    slash_cmds: DashMap<WorkspaceFolder, HashSet<String>>,
}
```

- Lazy initialization on first request that needs the index per workspace folder.
- Refreshed on `workspace/didChangeWatchedFiles` for `**/.claude/{agents,skills,commands}/**`.
- Personal scope (`~/.claude/{agents,skills,commands}/`) is indexed at server startup when `crossref.personal_scope = true`.
- The index stores **names only**, never file contents — keeps it cheap.
- A cross-reference miss yields a Warning (not Error), since the user may target a plugin-supplied or yet-to-be-created entity. Built-in subagent names (`general-purpose`, `Explore`, `Plan`) live as a constant and are always considered valid.

## 13. Configuration

`initializationOptions`:

| Key                       | Type      | Default | Notes                                                                |
|---------------------------|-----------|---------|----------------------------------------------------------------------|
| `diagnostics.debounce_ms` | u64       | 300     | Matches `json-ls`.                                                   |
| `diagnostics.enabled`     | bool      | true    | Off-switch for users who only want completion + hover.               |
| `crossref.personal_scope` | bool      | true    | Index `~/.claude/{agents,skills,commands}/` at startup.              |
| `crossref.extra_dirs`     | string[]  | `[]`    | Additional roots to index (e.g., plugins under development).         |
| `body_vars.enabled`       | bool      | true    | Disable body-variable completion if it gets in the way.              |

## 14. Error handling

- All I/O (workspace indexing, file watching) returns `anyhow::Result`; failures are logged at `warn` and never crash the server.
- A malformed frontmatter block produces **one** Diagnostic at the block range; subsequent feature paths see `root: None` and skip.
- Cross-ref lookups failing (index not yet built, dir unreadable) silently skip the cross-ref Warning — never a false positive.
- Panics in saphyr (should be impossible; documented as safe) are caught by `tokio::task` boundaries and logged at `error`.

## 15. Testing

- **Unit tests** per module: `frontmatter::tests` (locate + span correctness on the fixtures), `position::tests` (cursor classification), `schema::*` (enum membership, slug regex, value-kind validation).
- **LSP harness** (`tests/lsp_harness.rs`, copied from `json-ls`): spawns the binary and drives it over stdio with synthetic LSP messages; asserts diagnostics, hover content, and completion items per fixture.
- Coverage target per project convention: 80%+ on unit-test surface; LSP harness covers critical-path features end-to-end for each file kind.

## 16. Distribution

Mirrors `json-ls` exactly:

- `Makefile` with `build`, `build-debug`, `install`, `test`, `lint`, `fmt-check`, `ci`.
- GitHub Actions CI (fmt + clippy + test, ubuntu + macos).
- GitHub Actions release workflow producing five targets on tag push: `aarch64-apple-darwin`, `x86_64-apple-darwin`, `aarch64-unknown-linux-gnu`, `x86_64-unknown-linux-gnu`, `x86_64-pc-windows-msvc`.
- Homebrew tap (`blvp/tap`) with `Formula/claude-frontmatter-lsp.rb`.
- `cargo install --git` fallback.
- Mason registry PR after v0.1.0.

Neovim wiring shipped in `README.md`:

```lua
vim.lsp.config["claude-frontmatter-lsp"] = {
  cmd       = { "claude-frontmatter-lsp" },
  filetypes = { "markdown" },
  root_markers = { ".claude", ".git" },
  single_file_support = true,
}
vim.lsp.enable("claude-frontmatter-lsp")
```

## 17. Known TODOs (post-v0.1)

| File              | Item                                                                  |
|-------------------|-----------------------------------------------------------------------|
| `backend.rs`      | Go-to-definition for `agent:` / `skills:` (jump to the referenced .md)|
| `backend.rs`      | Code action: "fix this enum value" (offer the closest match)          |
| `backend.rs`      | Code action: "remove unknown field"                                   |
| `schema/agent.rs` | Validate `hooks:` nested object beyond hover docs on the key          |
| `file_kind.rs`    | JSON config files (`settings.json`, `plugin.json`, `.mcp.json`)       |
| `workspace.rs`    | Disk-persisted cross-reference cache across restarts                  |
