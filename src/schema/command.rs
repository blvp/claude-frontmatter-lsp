//! Legacy slash-command (`.claude/commands/*.md`) schema.
//!
//! Source: https://code.claude.com/docs/en/skills#frontmatter-reference
//! "A command file in `.claude/commands/` accepts the same fields except `name` and `paths`."

use super::skill::*;
use super::{FieldDef, Schema};

pub const FIELDS: &[FieldDef] = &[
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
    SHELL,
    METADATA,
    LICENSE,
    COMPATIBILITY,
];

pub const SCHEMA: Schema = Schema {
    name: "command",
    fields: FIELDS,
    body_vars: BODY_VARS,
};
