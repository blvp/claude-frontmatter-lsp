# Changelog

All notable changes to this project will be documented here.
The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and this
project adheres to [Semantic Versioning](https://semver.org/).

## [Unreleased]

## [0.3.0] - 2026-12-09

### Added
- Workspace graph rules across `.claude/` files, published for every file (#8): unresolved references (CFL101–CFL111: `skills:`, `agent:`, `Skill(x)`/`Agent(x)`, `mcp__` servers, duplicate names, shadowed commands, built-in overrides, non-preloadable skills, the 32-preload limit) and capability mismatches (CFL201–CFL206: tool gaps between a skill's `allowed-tools` and its agent, `disallowedTools` cancellations, `permissionMode` conflicts, background-fork tool gaps). The repo is the source of truth; nothing outside it is indexed.
- Quick fixes as code actions: did-you-mean, add missing tools to `tools:`, add `context: fork`, add `background: false` (#8).
- `initializationOptions` / `didChangeConfiguration`: `rules` (per-rule severity or `off`) and `diagnostics_mode: "pull"` for `textDocument/diagnostic` + `workspace/diagnostic` (#8).
- claude.ai connectors are declared per agent with `mcpServers: ["claude.ai <Name>"]` (#8).

### Changed
- The `agent:` cross-ref check is now rule CFL102; agents are scanned recursively; watched files also cover commands, `.mcp.json` and `.claude/settings.json` (#8).

## [0.2.0] - 2026-12-09

### Changed
- **Unknown frontmatter fields are now warnings, not errors.** Claude Code ignores unknown keys, and upstream adds fields faster than this server ships (#3).
- Skill `name` is checked against the Agent Skills spec as a warning instead of a hard `^[a-z0-9-]{1,64}$` error. Claude Code still loads non-spec names such as plugin `ns:name` (#4).
- Unrecognised `model` values are a warning. All `/model` aliases (`fable`, `best`, `opus[1m]`, `opusplan`, Bedrock IDs, ...) are accepted (#3).
- Subagent `name` is free-form up to 256 chars. It can't contain `:` or start with `-` (#3, #4).
- Output styles: every field is optional (`name` defaults to the file name), and no body substitutions are offered (#3, #4).
- Slash commands have their own schema: skill fields minus `name` and `paths` (#4).
- Subagent `model` and `permissionMode` no longer claim a default. Both inherit (#4).
- Hover text was rewritten from the current Claude Code docs (#4).
- Subagent cross-references resolve by frontmatter `name:`, falling back to the file stem (#7).

### Added
- Skill fields `disallowed-tools`, `background`, `license` and `compatibility` (≤ 500 chars) (#3, #4).
- Subagent fields `autoCompactWindow` (≥ 100000), `omitClaudeMd` and `experimental` (#3, #4).
- Output-style fields `keep-coding-instructions` and `force-for-plugin` (#3).
- `permissionMode: manual`, and built-in agents `claude`, `statusline-setup`, `claude-code-guide` and `web-fetch` (#4).
- Body variables `${CLAUDE_PROJECT_DIR}`, `${CLAUDE_PLUGIN_ROOT}` and `${CLAUDE_PLUGIN_DATA}` (#3).
- Skill/command booleans accept YAML 1.1 forms (`yes/no/on/off/1/0`). `metadata`, `hooks` and `experimental` must be maps (#4).
- Known tools synced with the tools reference: 53 tools. `Task` and `TaskOutput` are dropped in favour of `Agent` (#4).
- `workspace/didChangeWatchedFiles`: the server registers watchers for `.claude/agents/*.md` and `.claude/skills/*/SKILL.md` when the client supports dynamic registration. It refreshes the cross-ref index and re-runs diagnostics for affected open documents (#7).
- Editor-style stdio JSON-RPC end-to-end test suite (`tests/e2e.rs`), run as its own CI step (#6).

### Fixed
- U+2028, U+0085 and other Unicode separators no longer count as line breaks. Before this fix they shifted every later LSP line number (#3).
- A position past the end of a line clamps to the line end instead of spilling onto the next line (#3).
- Debounce race: a finishing diagnostics task could drop the handle of a newer task, leaving it un-abortable (#3).
- `publishDiagnostics` carries the document version (#3).
- An agent created mid-session no longer stays "Unknown subagent" until restart (#7).

## [0.1.0] - 2026-05-11

### Added
- LSP server for Claude Code skill, subagent, slash-command, and output-style files.
- Frontmatter completion for keys, enum values, tool names, subagent names.
- Body completion for built-in substitution variables and user-declared arguments.
- Schema-driven diagnostics: malformed YAML, unknown fields, invalid enums, bad slugs, oversized descriptions, unresolved agent refs.
- Hover docs (Markdown) on every supported field and built-in variable.
- Workspace-aware cross-reference index for `.claude/agents/` and `.claude/skills/`.
- 300 ms debounced diagnostic publishing.
- UTF-16 LSP position ↔ rope byte offset conversion (handles emoji and surrogate pairs).
