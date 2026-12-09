# claude-frontmatter-lsp

A Rust LSP server for Claude Code skill, subagent, slash-command, and output-style files. It
inspects the URI of every opened Markdown file, identifies the file kind from the path shape, and
provides schema-driven diagnostics, hover documentation, and intelligent completion for the YAML
frontmatter block and body substitution variables — all without requiring any Lua plugin.

## Features

- **Diagnostics** — Schema validation (unknown fields, invalid enums, bad slugs, oversized
  descriptions), 300 ms debounced
- **Workspace rules** — A graph of the repo's agents, skills, commands and MCP servers, checked
  for unresolved references and capability mismatches across files (see
  [Workspace rules](#workspace-rules)); published for every file, opened or not
- **Code actions** — Did-you-mean fixes for unresolved names, "add missing tools to `tools:`",
  "add `context: fork`", "add `background: false`"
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

## Workspace rules

Every `.claude/` root is read as a graph: agents (`.claude/agents/**/*.md`, identified by `name:`),
skills (`.claude/skills/*/SKILL.md`, by directory name or `name:`), commands
(`.claude/commands/**/*.md`), and MCP servers (`.mcp.json`, `mcpServers` in `.claude/settings.json`,
and an agent's inline `mcpServers`). Open buffers count over their saved copy, so a change in one
file republishes the files it affects.

**The repository is the source of truth.** Nothing in `~/.claude`, plugins, or
`settings.local.json` is read: a cloud session sees only what is committed, so a reference that
resolves only on your machine is reported. Bundled skills and built-in subagents ship with Claude
Code and always resolve.

Each diagnostic carries its rule code; the message ends with the rule's slug.

| Code | Slug | Default | Reports |
|------|------|---------|---------|
| CFL101 | `unresolved-skill` | warning | `skills:` entry not defined in the repo |
| CFL102 | `unresolved-agent` | warning | `agent:` not a built-in and not defined in the repo |
| CFL103 | `agent-without-fork` | warning | `agent:` without `context: fork` (ignored by Claude Code) |
| CFL104 | `unresolved-tool-ref` | warning | `Skill(x)` / `Agent(x)` in a tool list that doesn't resolve |
| CFL105 | `unresolved-mcp-server` | warning | `mcp__srv…` or an `mcpServers:` name not declared in the repo |
| CFL106 | `duplicate-name` | error (agents) / warning (skills) | Two agents or skills with the same name |
| CFL107 | `command-shadowed` | warning | A command a same-named skill hides |
| CFL108 | `overrides-builtin` | hint | A project agent replacing a built-in one |
| CFL109 | `preload-not-invocable` | error | Preloading a `disable-model-invocation: true` skill |
| CFL110 | `too-many-preloads` | warning | `skills:` entries past the 32-skill preload limit |
| CFL111 | `agent-type-list-ignored` | info | `Agent(types)` in a subagent (only honored under `claude --agent`) |
| CFL201 | `tool-gap` | warning | A preloaded skill, or a forked skill's agent, lacks tools the skill's `allowed-tools` lists |
| CFL202 | `disallowed-cancels` | warning | `disallowedTools` removes a tool a skill relies on |
| CFL203 | `tool-allowed-and-denied` | warning | A tool in both `tools` and `disallowedTools` |
| CFL204 | `specifier-removes-tool` | warning | `disallowedTools: Bash(git push *)` removes all of `Bash` |
| CFL205 | `permission-mode-conflict` | warning (`plan`) / info (`dontAsk`) | `permissionMode` that blocks what the skills need |
| CFL206 | `background-fork-tool-gap` | warning | A background `context: fork` skill needing tools background subagents don't get |

**claude.ai connectors** live outside the repo by definition. An agent declares the ones it depends
on with a string entry in its own `mcpServers`, using the connector's display name, the same form
Claude Code uses for any already-configured server:

```yaml
mcpServers:
  - "claude.ai Slack"   # makes mcp__claude_ai_Slack__* resolve for this agent
```

Skills have no `mcpServers` field, so a skill calling connector tools directly is reported.

A skill's `allowed-tools` only pre-approves tools; it never adds one to an agent's pool. The tier 2
rules (CFL2xx) use it as the statement of what the skill needs.

## Configuration (`initializationOptions`)

Read from `initializationOptions` and from `workspace/didChangeConfiguration` (either the object
itself or nested under `"claude-frontmatter-lsp"`). Only `rules` and `diagnostics_mode` are wired
so far; the other keys are documented defaults.

| Key | Type | Default | Notes |
|-----|------|---------|-------|
| `diagnostics_debounce_ms` | u64 | 300 | Diagnostic publish debounce in milliseconds |
| `diagnostics_enabled` | bool | true | Set to `false` to disable diagnostics and keep only completion + hover |
| `body_vars_enabled` | bool | true | Set to `false` to disable body-variable completion |
| `diagnostics_mode` | `"push"` \| `"pull"` | `"push"` | `push` publishes every file in the workspace, opened or not. `pull` (if the client supports LSP 3.17 pull diagnostics) answers `textDocument/diagnostic` and `workspace/diagnostic`, sends `workspace/diagnostic/refresh` when the graph changes, and never pushes |
| `rules` | map | `{}` | Per-rule severity by code or slug: `error`, `warning`, `info`, `hint`, `off` |

```lua
vim.lsp.config["claude-frontmatter-lsp"] = {
  -- …
  init_options = {
    rules = { ["overrides-builtin"] = "off", CFL105 = "error" },
    -- diagnostics_mode = "pull",  -- then run vim.lsp.buf.workspace_diagnostics() (nvim 0.11+)
  },
}
```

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
- JSON config files (`settings.json`, `plugin.json`, `.mcp.json`) as documents with their own diagnostics
- Workspace rules for nested `.claude/` directories in a monorepo, and for built-in agents' tool sets
- Disk-persisted cross-reference cache across server restarts

## License

MIT
