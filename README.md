# claude-frontmatter-lsp

A Rust LSP server for Claude Code skill, subagent, slash-command, and output-style files. It
inspects the URI of every opened Markdown file, identifies the file kind from the path shape, and
provides schema-driven diagnostics, hover documentation, and intelligent completion for the YAML
frontmatter block and body substitution variables — all without requiring any Lua plugin.

## Features

- **Diagnostics** — Schema validation (unknown fields, invalid enums, bad slugs, oversized
  descriptions, unresolved agent refs), 300 ms debounced
- **Hover** — Field description, type, required status, allowed values, and default value for every
  supported frontmatter key; description for every built-in body variable
- **Completion** — Frontmatter keys (with value snippets), enum values, known tool names with
  parameterized snippets, subagent names from the workspace index, skill names from the workspace
  index, and body substitution variables (built-ins + user-declared `arguments:` entries)

## Supported Files

| Kind | Match pattern |
|------|---------------|
| Skill | `…/skills/<name>/SKILL.md` |
| Subagent | `…/agents/<name>.md` |
| SlashCommand | `…/commands/<name>.md` |
| OutputStyle | `…/output-styles/<name>.md` |

Files that do not match any pattern are ignored; the server registers for all `markdown` filetypes
and filters internally.

## Installation

### Homebrew (macOS / Linux)

```sh
brew tap blvp/tap
brew install claude-frontmatter-lsp
```

> **Note:** The `blvp/tap` Homebrew tap is not yet published; this command is documented here for
> the v0.1.x release. Until it is available, use one of the methods below.

### Pre-built binaries

Download from [GitHub Releases](https://github.com/blvp/claude-frontmatter-lsp/releases/latest):

| Platform | Asset |
|----------|-------|
| macOS ARM | `claude-frontmatter-lsp-*-aarch64-apple-darwin.tar.gz` |
| macOS Intel | `claude-frontmatter-lsp-*-x86_64-apple-darwin.tar.gz` |
| Linux ARM | `claude-frontmatter-lsp-*-aarch64-unknown-linux-gnu.tar.gz` |
| Linux x86_64 | `claude-frontmatter-lsp-*-x86_64-unknown-linux-gnu.tar.gz` |
| Windows x86_64 | `claude-frontmatter-lsp-*-x86_64-pc-windows-msvc.zip` |

Extract and place the `claude-frontmatter-lsp` binary somewhere on your `$PATH`.

### Cargo

```sh
cargo install --git https://github.com/blvp/claude-frontmatter-lsp
```

### Build from source

```sh
make build
make install   # installs to ~/.local/bin/claude-frontmatter-lsp
```

## Neovim Setup

Requires Neovim ≥ 0.11. Add to your config:

```lua
vim.lsp.config["claude-frontmatter-lsp"] = {
  cmd       = { "claude-frontmatter-lsp" },
  filetypes = { "markdown" },
  root_markers = { ".claude", ".git" },
  single_file_support = true,
}
vim.lsp.enable("claude-frontmatter-lsp")
```

### With nvim-cmp / blink.cmp

Pass extended capabilities before calling `vim.lsp.enable`:

```lua
vim.lsp.config["claude-frontmatter-lsp"] = {
  cmd       = { "claude-frontmatter-lsp" },
  filetypes = { "markdown" },
  root_markers = { ".claude", ".git" },
  single_file_support = true,
  capabilities = require("cmp_nvim_lsp").default_capabilities(),
}
vim.lsp.enable("claude-frontmatter-lsp")
```

### Other LSP clients

`claude-frontmatter-lsp` speaks standard LSP over stdio. Point any LSP client at the binary.

## Configuration (`initializationOptions`)

> **v0.1.0 status:** These options are documented as the intended configuration surface. In the
> current release the server hardcodes all defaults (300 ms debounce, diagnostics enabled,
> personal-scope indexing on). None of the keys below are read from `initializationOptions` yet;
> they will be wired through in a v0.1.x patch.

| Key | Type | Default | Notes |
|-----|------|---------|-------|
| `diagnostics_debounce_ms` | u64 | 300 | Diagnostic publish debounce in milliseconds |
| `diagnostics_enabled` | bool | true | Set to `false` to disable diagnostics and keep only completion + hover |
| `crossref_personal_scope` | bool | true | Index `~/.claude/{agents,skills,commands}/` at startup |
| `crossref_extra_dirs` | string[] | `[]` | Additional roots to index (e.g., plugin directories under development) |
| `body_vars_enabled` | bool | true | Set to `false` to disable body-variable completion |

## Troubleshooting

**Debug logging** — Pass `RUST_LOG=claude_frontmatter_lsp=debug` before launching Neovim to write
structured log output to stderr:

```sh
RUST_LOG=claude_frontmatter_lsp=debug nvim foo.md
```

**Server not attaching** — Confirm the file is under a directory tree containing `.claude/` (the
server uses this as the workspace root). The `root_markers = { ".claude", ".git" }` in the Neovim
config above is a client-side hint that tells Neovim when to launch the server; `.git/` is not used
by the server itself to locate the workspace root. Setting `single_file_support = true` (shown
above) enables the server even when no root marker is found.

## Roadmap

Post-v0.1 items tracked in the design spec:

- Go-to-definition for `agent:` / `skills:` values (jump to the referenced `.md` file)
- Code action: "fix this enum value" (offer the closest match)
- Code action: "remove unknown field"
- Validate `hooks:` nested object beyond hover docs on the key itself
- JSON config files (`settings.json`, `plugin.json`, `.mcp.json`)
- Disk-persisted cross-reference cache across server restarts

## License

MIT
