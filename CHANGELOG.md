# Changelog

All notable changes to this project will be documented here.
The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and this
project adheres to [Semantic Versioning](https://semver.org/).

## [Unreleased]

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
