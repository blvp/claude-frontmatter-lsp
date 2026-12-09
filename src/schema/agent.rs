//! Subagent (`.claude/agents/*.md`) schema.
//!
//! Source: https://code.claude.com/docs/en/sub-agents#frontmatter-reference

use super::{body_vars, BodyVarDef, FieldDef, Required, Schema, ValueKind};

/// Built-in subagent types. Source: https://code.claude.com/docs/en/sub-agents#built-in-subagents
pub const BUILTIN_AGENTS: &[&str] = &[
    "general-purpose",
    "Explore",
    "Plan",
    "claude",
    "statusline-setup",
    "claude-code-guide",
    "web-fetch",
];

pub const FIELDS: &[FieldDef] = &[
    FieldDef {
        name: "name",
        required: Required::Yes,
        value_kind: ValueKind::Name {
            max_len: 256,
            forbidden: &[':'],
        },
        description_md: "Unique identifier of at most 256 characters, such as `code-reviewer` or `reviewer-v2`. Hooks receive it as `agent_type`. The filename doesn't have to match. Can't contain `:` (reserved for plugin-scoped identifiers) or start with `-`; Claude Code skips such files.",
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
        description_md: "Tools the subagent can use, as a comma-separated string such as `Read, Grep, Bash` or a YAML list. Inherits every tool available to subagents if omitted. If no entry resolves to a tool, the subagent usually fails to launch. To preload Skills into context, use the `skills` field rather than listing `Skill` here.",
        default: None,
    },
    FieldDef {
        name: "disallowedTools",
        required: Required::No,
        value_kind: ValueKind::ToolList,
        description_md: "Tools to deny, removed from the inherited or specified list. Same format as `tools`. An entry with a specifier, such as `Bash(git push *)`, still removes the whole tool.",
        default: None,
    },
    FieldDef {
        name: "model",
        required: Required::No,
        value_kind: ValueKind::EnumOrPattern {
            variants: &["sonnet", "opus", "haiku", "fable", "inherit"],
            pattern_label: "full model ID (e.g. `claude-opus-5-5`)",
        },
        description_md: "Model to use: `sonnet`, `opus`, `haiku`, `fable`, a full model ID such as `claude-opus-5-5`, or `inherit`. When omitted, Claude Code follows the subagent model order (per-invocation parameter → this field → `CLAUDE_CODE_SUBAGENT_MODEL` → parent conversation's model).",
        default: None,
    },
    FieldDef {
        name: "permissionMode",
        required: Required::No,
        value_kind: ValueKind::Enum(&[
            "default",
            "acceptEdits",
            "auto",
            "dontAsk",
            "bypassPermissions",
            "plan",
            "manual",
        ]),
        description_md: "Permission mode: `default`, `acceptEdits`, `auto`, `dontAsk`, `bypassPermissions`, `plan`, or `manual` (alias for `default`). Inherits the main conversation's mode when unset; the main conversation's mode can override it. Ignored for plugin subagents.",
        default: None,
    },
    FieldDef {
        name: "maxTurns",
        required: Required::No,
        value_kind: ValueKind::Int,
        description_md: "Maximum number of agentic turns before the subagent stops. At the limit, the output is returned marked as partial and Claude can resume it.",
        default: None,
    },
    FieldDef {
        name: "autoCompactWindow",
        required: Required::No,
        value_kind: ValueKind::IntAtLeast(100_000),
        description_md: "Lower the auto-compact window for this subagent to a token count of `100000` or more. Requires Claude Code v2.1.296+.",
        default: None,
    },
    FieldDef {
        name: "skills",
        required: Required::No,
        value_kind: ValueKind::SkillRefList,
        description_md: "Skills to preload into the subagent's context at startup (first 32 distinct names). Full skill content is injected, not only the description. Skills with `disable-model-invocation: true` can't be preloaded. The subagent can still invoke unlisted skills through the Skill tool.",
        default: None,
    },
    FieldDef {
        name: "mcpServers",
        required: Required::No,
        value_kind: ValueKind::Free,
        description_md: "MCP servers to add to any that this subagent inherits. Each entry is the name of an already-configured server, such as `\"slack\"`, or an inline definition with the server name as key and a full MCP server config as value. Ignored for plugin subagents.",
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
        description_md: "Persistent memory scope: `user` (`~/.claude/agent-memory/<name>/`), `project` (`.claude/agent-memory/<name>/`), or `local` (`.claude/agent-memory-local/<name>/`). Enables cross-session learning; no effect when auto memory is off.",
        default: None,
    },
    FieldDef {
        name: "background",
        required: Required::No,
        value_kind: ValueKind::Bool,
        description_md: "Set to `true` to keep this subagent in the background even when Claude asks to wait for it. Custom subagents spawned from the main conversation already start in the background by default.",
        default: None,
    },
    FieldDef {
        name: "omitClaudeMd",
        required: Required::No,
        value_kind: ValueKind::Bool,
        description_md: "Set to `true` to start this subagent without the user, project, and local CLAUDE.md files in its initial context (managed policy files still load). Ignored when the agent runs as the main session agent. Requires Claude Code v2.1.271+.",
        default: Some("false"),
    },
    FieldDef {
        name: "effort",
        required: Required::No,
        value_kind: ValueKind::Enum(&["low", "medium", "high", "xhigh", "max"]),
        description_md: "Effort level when this subagent is active. Overrides the session effort level, but not `CLAUDE_CODE_EFFORT_LEVEL`. Available levels depend on the model.",
        default: None,
    },
    FieldDef {
        name: "isolation",
        required: Required::No,
        value_kind: ValueKind::Enum(&["worktree"]),
        description_md: "Set to `worktree` to run the subagent in a temporary git worktree, an isolated copy of the repository. By default the copy branches from your default branch, not the parent session's `HEAD`. The worktree can be removed if the subagent makes no changes.",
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
        description_md: "Auto-submitted as the first user turn when this agent runs as the main session agent. Commands and skills are processed. Prepended to any user-provided prompt. Ignored for plugin subagents.",
        default: None,
    },
    FieldDef {
        name: "experimental",
        required: Required::No,
        value_kind: ValueKind::Object,
        description_md: "Map of experimental options. `cacheTtl: 5m | 1h` sets the prompt cache lifetime for this subagent's requests. Read only from subagent files. Requires Claude Code v2.1.248+.",
        default: None,
    },
];

pub const BODY_VARS: &[BodyVarDef] = body_vars::BUILTIN;

pub const SCHEMA: Schema = Schema {
    name: "agent",
    fields: FIELDS,
    body_vars: BODY_VARS,
};
