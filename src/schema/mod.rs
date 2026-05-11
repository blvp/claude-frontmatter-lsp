//! Schema model for Claude Code frontmatter files.
//!
//! Each file kind (Skill, Subagent, OutputStyle) has its own `Schema` instance
//! exposing the list of `FieldDef`s and `BodyVarDef`s applicable to it.

pub mod agent;
pub mod body_vars;
pub mod output_style;
pub mod skill;
pub mod tools;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Required {
    Yes,
    No,
    Recommended,
}

#[derive(Debug, Clone)]
pub enum ValueKind {
    String,
    Bool,
    Int,
    /// Slug pattern `^[a-z0-9-]{1,max_len}$`
    Slug {
        #[allow(dead_code)] // used in Task 15+ (diagnostics)
        max_len: usize,
    },
    Enum(&'static [&'static str]),
    /// Enum members plus a regex pattern for free-form variants
    /// (e.g. `model` accepts the enum or any `claude-*` ID).
    EnumOrPattern {
        variants: &'static [&'static str],
        pattern_label: &'static str,
    },
    /// Space-separated string OR YAML list of tool specs.
    ToolList,
    /// Resolves against workspace subagent index + built-in names.
    AgentRef,
    /// List of skill names (resolves against workspace skill index).
    SkillRefList,
    /// List of glob patterns (no value validation; hover docs only).
    GlobList,
    /// Either a string or a YAML list of strings.
    StringOrList,
    /// Free-form (e.g. `metadata`). Not validated.
    Free,
    /// Closed nested object (e.g. `hooks`). For v0.1 we hover on the key only;
    /// nested keys are not validated.
    Object,
}

#[derive(Debug, Clone)]
pub struct FieldDef {
    pub name: &'static str,
    #[allow(dead_code)] // used in Task 15+ (diagnostics/completion)
    pub required: Required,
    pub value_kind: ValueKind,
    pub description_md: &'static str,
    pub default: Option<&'static str>,
}

#[derive(Debug, Clone, Copy)]
pub struct BodyVarDef {
    pub name: &'static str,
    pub matcher: &'static str,
    pub description_md: &'static str,
}

#[derive(Debug, Clone, Copy)]
pub struct Schema {
    #[allow(dead_code)] // used in Task 15+ (tests/diagnostics)
    pub name: &'static str,
    pub fields: &'static [FieldDef],
    pub body_vars: &'static [BodyVarDef],
}

impl Schema {
    pub fn field(&self, name: &str) -> Option<&FieldDef> {
        self.fields.iter().find(|f| f.name == name)
    }
}

use crate::file_kind::FileKind;

pub fn for_kind(kind: FileKind) -> Schema {
    match kind {
        FileKind::Skill | FileKind::SlashCommand => skill::SCHEMA,
        FileKind::Subagent => agent::SCHEMA,
        FileKind::OutputStyle => output_style::SCHEMA,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::file_kind::FileKind;

    #[test]
    fn dispatch_returns_correct_schema() {
        assert_eq!(for_kind(FileKind::Skill).name, "skill");
        assert_eq!(for_kind(FileKind::SlashCommand).name, "skill");
        assert_eq!(for_kind(FileKind::Subagent).name, "agent");
        assert_eq!(for_kind(FileKind::OutputStyle).name, "output-style");
    }
}
