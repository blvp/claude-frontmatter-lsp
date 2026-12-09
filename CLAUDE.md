# claude-frontmatter-lsp — CLAUDE.md

## Project Status

**v0.2.0 — released.** Distributed via GitHub Releases and the `blvp/tap` Homebrew tap.
Rust LSP server binary only. No Lua plugin — users wire it up via Neovim's native `vim.lsp.config`.
All 23 planned implementation tasks complete. 128 tests pass (unit + LSP harness + stdio e2e).

### Distribution To-Do

| # | Task | Status |
|---|------|--------|
| 19 | README, CHANGELOG, CLAUDE.md | ✅ done |
| 20 | GitHub Actions CI workflow (fmt + clippy + test, ubuntu + macos) | ✅ done |
| 21 | GitHub Actions release workflow (5-target cross-compile + GitHub Release) | ✅ done |
| 22 | Create `blvp/homebrew-tap` repo + `Formula/claude-frontmatter-lsp.rb` | ✅ done |
| 23 | Tag `v0.1.0` and push — triggers release workflow | ✅ done |

---

## Project Overview

A Rust LSP server binary (`claude-frontmatter-lsp`). Identifies opened Markdown files by URI path
shape (skill / subagent / slash-command / output-style) and provides schema-driven diagnostics,
hover, and completion for the YAML frontmatter block and body substitution variables.

See `README.md` for user-facing documentation.

---

## Repository Layout

```
Cargo.toml               Rust workspace (single binary: claude-frontmatter-lsp)
Makefile                 build / install / test / lint / fmt-check / ci targets
rust-toolchain.toml      pinned toolchain
src/
  main.rs                Tokio entry point; stdio LSP transport
  backend.rs             LanguageServer trait — dispatches all LSP methods
  config.rs              ServerConfig parsed from initializationOptions
  document.rs            DocumentStore: DashMap<Url, DocumentState> + ropey rope
  file_kind.rs           detect Skill | Subagent | SlashCommand | OutputStyle from URI
  frontmatter.rs         locate the YAML block in a markdown rope; saphyr parse → spans
  position.rs            PositionContext { FrontmatterKey | FrontmatterValue | BodyVariable | Outside }
  hover.rs               hover() — looks up FieldDef → markdown blob
  completion.rs          completion() — key/enum/cross-ref/body-var dispatch
  diagnostics.rs         validate against schema; debounced 300 ms
  workspace.rs           name index of .claude/{agents,skills,commands} for completion
  graph/
    mod.rs               workspace graph: nodes (agent/skill/command/MCP) + typed edges
    tools.rs             tool-list parsing (`Bash(git *)`, mcp__ patterns)
    rules.rs             rule engine: CFL1xx unresolved refs, CFL2xx capability checks
    publish.rs           findings → per-file Diagnostics (+ quick fixes in `data`)
    suggest.rs           did-you-mean
  schema/
    mod.rs               pub structs: Schema, FieldDef, ValueKind
    skill.rs             skill schema instance (+ slash-command alias)
    agent.rs             subagent schema instance
    output_style.rs      output-style schema instance
    body_vars.rs         built-in substitution variables
    tools.rs             known tool names + parameterized snippets
tests/
  fixtures/
    skills/              good/SKILL.md, bad-enum/SKILL.md, unknown-field/SKILL.md
    agents/              good.md, missing-name.md, bad-color.md
    commands/            good.md
    output-styles/       good.md
    body/                with-vars.md
  lsp_harness.rs         integration tests via real LSP traffic (original smoke set)
  e2e.rs                 editor-style JSON-RPC e2e: UTF-16, EOLs, debounce, cross-refs;
                         `should_panic(expected = "KNOWN BUG")` = strict xfail
  common/mod.rs          shared stdio JSON-RPC LspClient for e2e.rs
docs/
  superpowers/specs/     design docs
  plans/                 implementation plans
```

---

## Architecture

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
    ├── diagnostics (debounced 300 ms)     →  diagnostics.rs (schema validate)
    │                                         + graph/ (rebuild root graph, run rules,
    │                                           publish every file whose findings changed)
    └── codeAction                         →  graph/publish.rs (fixes from Diagnostic.data)

workspace/didChangeWatchedFiles  →  workspace.rs.refresh() + graph rerun
initialized                      →  graph run for each workspace folder (workspace-wide publish)
```

**Critical paths:**

- `frontmatter.rs` — locating the leading `---\n…\n---\n` block in the markdown source and
  returning a span. Handles: no frontmatter, unterminated blocks, trailing whitespace before `---`.

- `position.rs` — mapping LSP UTF-16 `Position` → byte offset → which frontmatter node (or body
  variable) the cursor lands on. Uses spans from saphyr; body-variable case is a regex scan around
  the cursor position.

- `workspace.rs` — keeping the cross-reference index consistent without blocking requests. Lazy
  initialization on first request per workspace folder; updated via `workspace/didChangeWatchedFiles`.

---

## Build & Common Commands

```sh
make build        # cargo build --release
make build-debug  # cargo build (debug binary — required for integration tests)
make install      # installs target/release/claude-frontmatter-lsp → ~/.local/bin/
make test         # cargo test (unit + integration)
make test-e2e     # only the stdio JSON-RPC end-to-end suites
make lint         # cargo clippy --all-targets -- -D warnings
make fmt-check    # cargo fmt --check
make ci           # fmt-check + lint + test + build
make clean        # cargo clean
```

Single test invocations:

```sh
# Unit tests by module
cargo test config::tests
cargo test frontmatter::tests
cargo test position::tests

# Full LSP harness (integration)
cargo test --test lsp_harness
cargo test --test e2e

# Single harness test with output
cargo test --test lsp_harness diagnostics_good_skill_is_empty -- --nocapture
```

---

## Neovim Setup (for manual testing)

```lua
vim.lsp.config["claude-frontmatter-lsp"] = {
  cmd          = { "/path/to/target/debug/claude-frontmatter-lsp" },
  filetypes    = { "markdown" },
  root_markers = { ".claude", ".git" },
  single_file_support = true,
}
vim.lsp.enable("claude-frontmatter-lsp")
```

Debug tracing: `RUST_LOG=claude_frontmatter_lsp=debug nvim myfile.md`

---

## Configuration Reference (initializationOptions)

> **v0.2.0:** All values below are hardcoded defaults. The keys are not yet read from
> `initializationOptions`; config plumbing is deferred to a later release.

| Key | Type | Default | Notes |
|-----|------|---------|-------|
| `diagnostics_debounce_ms` | u64 | 300 | Diagnostic publish debounce in milliseconds |
| `diagnostics_enabled` | bool | true | Off-switch for diagnostics |
| `body_vars_enabled` | bool | true | Disable body-variable completion |
| `diagnostics_mode` | string | `push` | **Wired.** `pull` = serve textDocument/workspace diagnostic, never push (fixed at initialize) |
| `rules` | map | `{}` | **Wired.** Rule severity by code/slug; `off` disables |

---

## Implementation Notes

- `saphyr`'s `Marker::index()` returns **char indices**, not byte indices.
  `frontmatter::char_to_byte` converts using the rope's char-to-byte API.

- LSP positions use **UTF-16 columns**. `document::byte_to_lsp_pos` and
  `document::lsp_pos_to_char_idx` handle the ropey-char ↔ UTF-16 unit conversion.

- `position::classify` clamps the cursor to a char boundary before indexing into saphyr spans to
  avoid panics on out-of-bounds or mid-codepoint inputs.

- Diagnostics are debounced 300 ms via `DashMap<Url, JoinHandle<()>>` — abort + respawn on each
  `did_change`, so only the final edit in a burst triggers validation.

- `WorkspaceIndex` is lazily populated; the workspace root is determined as the nearest ancestor
  directory that contains a `.claude/` subdirectory. There is no `.git/` fallback in the server —
  `.git` appears only in the Neovim `root_markers` config as a client-side attach hint.

- Workspace graph policy: the repo is the source of truth. Never index `~/.claude`, plugins, or
  `settings.local.json`; a ref resolving only there is a real defect for cloud sessions.
  claude.ai connectors are declared per agent via `mcpServers: ["claude.ai <Name>"]` (Pavel's
  call); skills can't declare them, so connector tools in skills stay flagged.
  The graph is rebuilt per analysis (cheap); `Engine::analyze_root` serializes per root and only
  republishes files whose graph diagnostics changed (plus the triggering document).

- `Schema::field()` does a linear scan over the field list. This is intentional — field lists are
  ~16 entries; a hash map would be premature optimization and harder to read.

---

## Known TODOs

Items deliberately deferred post-v0.1:

| File | Item |
|------|------|
| `backend.rs` | Go-to-definition for `agent:` / `skills:` values |
| `backend.rs` | Code action: "fix this enum value" (closest match) |
| `backend.rs` | Code action: "remove unknown field" |
| `schema/agent.rs` | Validate `hooks:` nested object beyond hover docs on the key |
| `file_kind.rs` | JSON config files (`settings.json`, `plugin.json`, `.mcp.json`) |
| `workspace.rs` | Disk-persisted cross-reference cache across server restarts |
