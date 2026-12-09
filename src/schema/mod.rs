//! Schema model for Claude Code frontmatter files.
//!
//! Each file kind (Skill, SlashCommand, Subagent, OutputStyle) has its own `Schema` instance
//! exposing the list of `FieldDef`s and `BodyVarDef`s applicable to it.

pub mod agent;
pub mod body_vars;
pub mod command;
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
    /// Integer with an inclusive lower bound (e.g. `autoCompactWindow >= 100000`).
    IntAtLeast(i64),
    /// String with a maximum length in characters (e.g. `compatibility`, max 500).
    BoundedString {
        max_len: usize,
    },
    /// Agent Skills spec name: `^[a-z0-9]+(-[a-z0-9]+)*$`, 1..=max_len chars.
    /// Claude Code itself accepts other names, so violations are warnings
    /// (portability to claude.ai uploads / Skills API), not errors.
    Slug {
        max_len: usize,
    },
    /// Free-form identifier: non-empty, at most `max_len` chars, none of `forbidden`,
    /// must not start with `-`. Used for subagent `name` (≤256 chars, no `:`);
    /// Claude Code skips agent files that violate these rules.
    Name {
        max_len: usize,
        forbidden: &'static [char],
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
    /// YAML mapping (e.g. `hooks`, `metadata`, `experimental`). Non-map values
    /// are flagged; nested keys are not validated.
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
        FileKind::Skill => skill::SCHEMA,
        FileKind::SlashCommand => command::SCHEMA,
        FileKind::Subagent => agent::SCHEMA,
        FileKind::OutputStyle => output_style::SCHEMA,
    }
}
