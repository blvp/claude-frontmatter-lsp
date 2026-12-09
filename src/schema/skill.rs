//! Skill (`SKILL.md`) schema.
//!
//! Source: https://code.claude.com/docs/en/skills#frontmatter-reference
//! Each field is a standalone `const` so `command.rs` can reuse them
//! (command files accept the same fields except `name` and `paths`).

use super::{body_vars, BodyVarDef, FieldDef, Required, Schema, ValueKind};

/// Values `/model` accepts, plus `inherit`.
/// Source: https://code.claude.com/docs/en/model-config#model-aliases
pub const MODEL_VALUES: &[&str] = &[
    "inherit",
    "default",
    "best",
    "fable",
    "sonnet",
    "opus",
    "haiku",
    "sonnet[1m]",
    "opus[1m]",
    "opusplan",
];

pub const EFFORT_VALUES: &[&str] = &["low", "medium", "high", "xhigh", "max"];

pub const NAME: FieldDef = FieldDef {
    name: "name",
    required: Required::No,
    value_kind: ValueKind::Slug { max_len: 64 },
    description_md: "Command name shown in the `/` menu. Defaults to the directory name. In a plugin skill, `name` replaces the last segment of the command (`/my-plugin:<name>`).\n\nThe Agent Skills spec (required for claude.ai uploads and the Skills API) limits it to 1–64 lowercase letters, digits, and single hyphens, not starting or ending with `-`. Claude Code refuses names containing `<`, `>`, control or zero-width characters.",
    default: None,
};

pub const DESCRIPTION: FieldDef = FieldDef {
    name: "description",
    required: Required::Recommended,
    value_kind: ValueKind::String,
    description_md: "What the skill does and when to use it. Claude uses this to decide when to apply the skill. If omitted, uses the first non-empty line of the markdown content. Combined with `when_to_use`, truncated at 1,536 characters in the skill listing.",
    default: None,
};

pub const WHEN_TO_USE: FieldDef = FieldDef {
    name: "when_to_use",
    required: Required::No,
    value_kind: ValueKind::String,
    description_md: "Additional context for when Claude should invoke the skill, such as trigger phrases or example requests. Appended to `description` in the skill listing; counts toward the 1,536-character cap.",
    default: None,
};

pub const ARGUMENT_HINT: FieldDef = FieldDef {
    name: "argument-hint",
    required: Required::No,
    value_kind: ValueKind::String,
    description_md: "Hint shown during autocomplete to indicate expected arguments. Example: `[issue-number]` or `[filename] [format]`.",
    default: None,
};

pub const ARGUMENTS: FieldDef = FieldDef {
    name: "arguments",
    required: Required::No,
    value_kind: ValueKind::StringOrList,
    description_md: "Named positional arguments for `$name` substitution in the skill content. Accepts a space-separated string or a YAML list. Names map to argument positions in order.",
    default: None,
};

pub const DISABLE_MODEL_INVOCATION: FieldDef = FieldDef {
    name: "disable-model-invocation",
    required: Required::No,
    value_kind: ValueKind::Bool,
    description_md: "Set to `true` to prevent Claude from automatically loading this skill; trigger it manually with `/name`. Also prevents preloading into subagents and running from a session-scoped scheduled task. Default: `false`.",
    default: Some("false"),
};

pub const USER_INVOCABLE: FieldDef = FieldDef {
    name: "user-invocable",
    required: Required::No,
    value_kind: ValueKind::Bool,
    description_md: "Set to `false` when only Claude should invoke the skill: hidden from the `/` menu and typing `/name` doesn't run it. Default: `true`.",
    default: Some("true"),
};

pub const ALLOWED_TOOLS: FieldDef = FieldDef {
    name: "allowed-tools",
    required: Required::No,
    value_kind: ValueKind::ToolList,
    description_md: "Tools Claude can temporarily use without asking permission once this skill is invoked. Accepts a space- or comma-separated string, or a YAML list. `${CLAUDE_SKILL_DIR}` and `${CLAUDE_PROJECT_DIR}` are substituted in Bash rules.",
    default: None,
};

pub const DISALLOWED_TOOLS: FieldDef = FieldDef {
    name: "disallowed-tools",
    required: Required::No,
    value_kind: ValueKind::ToolList,
    description_md: "Tools removed from Claude's available pool while this skill is active, such as `AskUserQuestion` for a background loop. Accepts a space- or comma-separated string, or a YAML list. In the main conversation, the restriction clears when you send a message after the invoking turn ends.",
    default: None,
};

pub const MODEL: FieldDef = FieldDef {
    name: "model",
    required: Required::No,
    value_kind: ValueKind::EnumOrPattern {
        variants: MODEL_VALUES,
        pattern_label: "full model ID (e.g. `claude-opus-5-5`)",
    },
    description_md: "Model for the turn when you run this skill with `/name`. Accepts `/model` values (aliases such as `sonnet`, `opus`, `haiku`, `fable`, `opusplan`, `sonnet[1m]`, or a full model ID), or `inherit` for the active model. When Claude runs the skill, the session keeps its model. With `context: fork`, sets the forked subagent's model.",
    default: Some("inherit"),
};

pub const EFFORT: FieldDef = FieldDef {
    name: "effort",
    required: Required::No,
    value_kind: ValueKind::Enum(EFFORT_VALUES),
    description_md: "Effort level for the rest of the current turn. Overrides the session effort level, but not `CLAUDE_CODE_EFFORT_LEVEL`. With `context: fork`, sets the forked subagent's effort instead. Available levels depend on the model.",
    default: None,
};

pub const CONTEXT: FieldDef = FieldDef {
    name: "context",
    required: Required::No,
    value_kind: ValueKind::Enum(&["fork"]),
    description_md: "Set to `fork` to run in a forked subagent context. The subagent doesn't see your conversation history.",
    default: None,
};

pub const AGENT: FieldDef = FieldDef {
    name: "agent",
    required: Required::No,
    value_kind: ValueKind::AgentRef,
    description_md: "Which subagent type to use when `context: fork` is set. Built-ins (`general-purpose`, `Explore`, `Plan`, …) or any subagent under `.claude/agents/`.",
    default: Some("general-purpose"),
};

pub const BACKGROUND: FieldDef = FieldDef {
    name: "background",
    required: Required::No,
    value_kind: ValueKind::Bool,
    description_md: "Only applies with `context: fork`. Set to `false` to wait for the forked subagent's result in the invoking turn instead of running it in the background. Default: `true`.",
    default: Some("true"),
};

pub const HOOKS: FieldDef = FieldDef {
    name: "hooks",
    required: Required::No,
    value_kind: ValueKind::Object,
    description_md: "Hook definitions as a YAML map keyed by event name, such as `PreToolUse`. Supports the `once` option (removed after first successful run). Ignored under managed `strictPluginOnlyCustomization` for `hooks`.",
    default: None,
};

pub const PATHS: FieldDef = FieldDef {
    name: "paths",
    required: Required::No,
    value_kind: ValueKind::GlobList,
    description_md: "Glob patterns for the files that activate this skill, as a comma-separated string or a YAML list. Same format as path-specific rules, relative to the primary working directory.",
    default: None,
};

pub const SHELL: FieldDef = FieldDef {
    name: "shell",
    required: Required::No,
    value_kind: ValueKind::Enum(&["bash", "powershell"]),
    description_md: "Shell for `` !`command` `` and ` ```! ` blocks in this skill. Defaults to `bash`, or `powershell` on Windows without Git Bash. `powershell` runs via the PowerShell tool when it is enabled.",
    default: Some("bash"),
};

pub const METADATA: FieldDef = FieldDef {
    name: "metadata",
    required: Required::No,
    value_kind: ValueKind::Object,
    description_md: "Free-form YAML map for your own key-value data, read by your own tooling. Claude Code doesn't act on it and drops a value that isn't a map. Agent Skills spec: string keys to string values.",
    default: None,
};

pub const LICENSE: FieldDef = FieldDef {
    name: "license",
    required: Required::No,
    value_kind: ValueKind::String,
    description_md: "License covering the skill (Agent Skills spec). Claude Code accepts the field but doesn't act on it.",
    default: None,
};

pub const COMPATIBILITY: FieldDef = FieldDef {
    name: "compatibility",
    required: Required::No,
    value_kind: ValueKind::BoundedString { max_len: 500 },
    description_md: "Environment requirements, such as intended products or system prerequisites (Agent Skills spec). Up to 500 characters. Claude Code accepts the field but doesn't act on it.",
    default: None,
};

pub const FIELDS: &[FieldDef] = &[
    NAME,
    DESCRIPTION,
    WHEN_TO_USE,
    ARGUMENT_HINT,
    ARGUMENTS,
    DISABLE_MODEL_INVOCATION,
    USER_INVOCABLE,
    ALLOWED_TOOLS,
    DISALLOWED_TOOLS,
    MODEL,
    EFFORT,
    CONTEXT,
    AGENT,
    BACKGROUND,
    HOOKS,
    PATHS,
    SHELL,
    METADATA,
    LICENSE,
    COMPATIBILITY,
];

pub const BODY_VARS: &[BodyVarDef] = body_vars::BUILTIN;

pub const SCHEMA: Schema = Schema {
    name: "skill",
    fields: FIELDS,
    body_vars: BODY_VARS,
};
