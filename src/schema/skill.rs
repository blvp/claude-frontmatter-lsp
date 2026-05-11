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
