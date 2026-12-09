use super::{body_vars, BodyVarDef, FieldDef, Required, Schema, ValueKind};

pub const BUILTIN_AGENTS: &[&str] = &["general-purpose", "Explore", "Plan"];

pub const FIELDS: &[FieldDef] = &[
    FieldDef {
        name: "name",
        required: Required::Yes,
        value_kind: ValueKind::Name {
            max_len: 256,
            forbidden: &[':'],
        },
        description_md: "Unique identifier of at most 256 characters, such as `code-reviewer` or `reviewer-v2`. The filename doesn't have to match. Can't contain `:` (reserved for plugin-scoped identifiers like `my-plugin:reviewer`).",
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
            variants: &["inherit", "fable", "opus", "sonnet", "haiku"],
            pattern_label: "full model ID",
        },
        description_md: "Model to use. Accepts `sonnet`, `opus`, `haiku`, `fable`, a full model ID, or `inherit`.",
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
        name: "autoCompactWindow",
        required: Required::No,
        value_kind: ValueKind::Int,
        description_md: "Lower the auto-compact window for this subagent to a token count of `100000` or more.",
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
        name: "omitClaudeMd",
        required: Required::No,
        value_kind: ValueKind::Bool,
        description_md: "Set to `true` to start this subagent without the user, project, and local CLAUDE.md files in its initial context. Managed policy files still load.",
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
    FieldDef {
        name: "experimental",
        required: Required::No,
        value_kind: ValueKind::Object,
        description_md: "Map of experimental options. `cacheTtl: 5m | 1h` chooses the prompt cache lifetime for this subagent's requests.",
        default: None,
    },
];

pub const BODY_VARS: &[BodyVarDef] = body_vars::BUILTIN;

pub const SCHEMA: Schema = Schema {
    name: "agent",
    fields: FIELDS,
    body_vars: BODY_VARS,
};
