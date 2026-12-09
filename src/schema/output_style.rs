//! Output-style schema.
//!
//! Source: https://code.claude.com/docs/en/output-styles#frontmatter-reference

use super::{BodyVarDef, FieldDef, Required, Schema, ValueKind};

pub const FIELDS: &[FieldDef] = &[
    FieldDef {
        name: "name",
        required: Required::No,
        value_kind: ValueKind::String,
        description_md: "Name of the output style, shown in the `/config` picker. Default: the file name.",
        default: None,
    },
    FieldDef {
        name: "description",
        required: Required::No,
        value_kind: ValueKind::String,
        description_md: "Description of the output style, shown in the `/config` picker.",
        default: None,
    },
    FieldDef {
        name: "keep-coding-instructions",
        required: Required::No,
        value_kind: ValueKind::Bool,
        description_md: "Set to `true` to keep Claude Code's built-in software engineering instructions alongside your style. Default: `false`.",
        default: Some("false"),
    },
    FieldDef {
        name: "force-for-plugin",
        required: Required::No,
        value_kind: ValueKind::Bool,
        description_md: "Plugin output styles only. Set to `true` to apply this style automatically whenever the plugin is enabled, overriding the user's `outputStyle` setting. If several enabled plugins set it, the first loaded wins. Default: `false`.",
        default: Some("false"),
    },
];

/// Output styles don't document any body substitutions.
pub const BODY_VARS: &[BodyVarDef] = &[];

pub const SCHEMA: Schema = Schema {
    name: "output-style",
    fields: FIELDS,
    body_vars: BODY_VARS,
};
