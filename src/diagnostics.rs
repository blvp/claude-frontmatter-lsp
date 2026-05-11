use crate::document::{byte_to_lsp_pos, DocumentStore};
use crate::file_kind;
use crate::frontmatter::{parse, Parsed};
use crate::schema::{self, FieldDef, Required, Schema, ValueKind};
use ropey::Rope;
use std::collections::HashSet;
use std::ops::Range;
use std::path::Path;
use tower_lsp::lsp_types::*;

pub async fn validate_document(
    uri: &Url,
    documents: &DocumentStore,
    workspace: &crate::workspace::WorkspaceIndex,
) -> Vec<Diagnostic> {
    let Some(kind) = file_kind::detect(uri) else {
        return vec![];
    };
    let Some(text) = documents.get_text(uri) else {
        return vec![];
    };
    let Some(rope) = documents.get_rope(uri) else {
        return vec![];
    };
    let schema = schema::for_kind(kind);
    let root = crate::workspace::find_workspace_root(uri);
    validate_inner(&text, &rope, schema, Some(workspace), root.as_deref())
}

/// Public interface for tests: no workspace cross-ref checking.
#[cfg(test)]
pub fn validate(text: &str, rope: &Rope, schema: Schema) -> Vec<Diagnostic> {
    validate_inner(text, rope, schema, None, None)
}

fn validate_inner(
    text: &str,
    rope: &Rope,
    schema: Schema,
    workspace: Option<&crate::workspace::WorkspaceIndex>,
    root: Option<&Path>,
) -> Vec<Diagnostic> {
    let mut out = Vec::new();
    let Some(parsed) = parse(text) else {
        // No frontmatter at all — that's not an error.
        return out;
    };

    // 1. YAML parse error → single diagnostic at block range.
    if let Some(err) = &parsed.error {
        out.push(diagnostic(
            rope,
            parsed.location.block.clone(),
            DiagnosticSeverity::ERROR,
            format!("Failed to parse YAML frontmatter: {err}"),
        ));
        return out;
    }

    // 2. Unknown fields and per-field rules.
    let known: HashSet<&str> = schema.fields.iter().map(|f| f.name).collect();
    let mut seen: HashSet<&str> = HashSet::new();

    for field in &parsed.fields {
        seen.insert(field.name.as_str());
        if !known.contains(field.name.as_str()) {
            out.push(diagnostic(
                rope,
                field.name_span.clone(),
                DiagnosticSeverity::ERROR,
                format!("Unknown field `{}`", field.name),
            ));
            continue;
        }
        let f = schema.field(&field.name).unwrap();
        validate_field_value(rope, text, f, field, &mut out);
    }

    // 3. Required fields.
    for f in schema.fields {
        if !seen.contains(f.name) {
            let severity = match f.required {
                Required::Yes => Some(DiagnosticSeverity::ERROR),
                Required::Recommended => Some(DiagnosticSeverity::WARNING),
                Required::No => None,
            };
            if let Some(sev) = severity {
                out.push(diagnostic(
                    rope,
                    parsed.location.yaml.start..parsed.location.yaml.start,
                    sev,
                    format!("Missing field `{}`", f.name),
                ));
            }
        }
    }

    // 4. Description + when_to_use length.
    let combined_len = combined_description_len(&parsed);
    if combined_len > 1536 {
        if let Some(desc) = parsed.fields.iter().find(|f| f.name == "description") {
            out.push(diagnostic(
                rope,
                desc.value_span.clone(),
                DiagnosticSeverity::WARNING,
                format!(
                    "`description` + `when_to_use` is {combined_len} chars; truncated at 1536 in the skill listing"
                ),
            ));
        }
    }

    // 5. Skill body line count.
    if schema.name == "skill" {
        let body = &text[parsed.location.body_start..];
        let line_count = body.lines().count();
        if line_count > 500 {
            out.push(Diagnostic {
                range: tower_lsp::lsp_types::Range {
                    start: byte_to_lsp_pos(rope, parsed.location.body_start),
                    end: byte_to_lsp_pos(rope, text.len()),
                },
                severity: Some(DiagnosticSeverity::INFORMATION),
                source: Some("claude-frontmatter-lsp".into()),
                message: format!(
                    "Skill body has {line_count} lines; the docs recommend keeping SKILL.md under 500 lines."
                ),
                ..Default::default()
            });
        }
    }

    // 6. Cross-ref: warn on unresolved `agent:` field in skill files.
    if schema.name == "skill" {
        if let (Some(ws), Some(root)) = (workspace, root) {
            let _ = ws.ensure_indexed(root);
            let indexed = ws.subagents(root);
            let builtins = crate::schema::agent::BUILTIN_AGENTS;
            if let Some(agent_field) = parsed.fields.iter().find(|f| f.name == "agent") {
                if let Some(name) = agent_field.value.data.as_str() {
                    let known_agent = builtins.contains(&name) || indexed.iter().any(|s| s == name);
                    if !known_agent {
                        out.push(diagnostic(
                            rope,
                            agent_field.value_span.clone(),
                            DiagnosticSeverity::WARNING,
                            format!("Unknown subagent `{name}`"),
                        ));
                    }
                }
            }
        }
    }

    out
}

fn validate_field_value(
    rope: &Rope,
    text: &str,
    f: &FieldDef,
    field: &crate::frontmatter::ParsedField,
    out: &mut Vec<Diagnostic>,
) {
    let raw = &text[field.value_span.clone()];
    let scalar: Option<&str> = field.value.data.as_str();

    match &f.value_kind {
        ValueKind::Slug { max_len } => {
            if let Some(v) = scalar {
                let valid = !v.is_empty()
                    && v.len() <= *max_len
                    && v.chars()
                        .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-');
                if !valid {
                    out.push(diagnostic(
                        rope,
                        field.value_span.clone(),
                        DiagnosticSeverity::ERROR,
                        format!("`{}` must match ^[a-z0-9-]{{1,{}}}$", f.name, max_len),
                    ));
                }
            }
        }
        ValueKind::Bool => {
            if let Some(v) = scalar {
                if !matches!(v, "true" | "false") {
                    out.push(diagnostic(
                        rope,
                        field.value_span.clone(),
                        DiagnosticSeverity::ERROR,
                        format!("`{}` must be `true` or `false`", f.name),
                    ));
                }
            }
        }
        ValueKind::Int => {
            if let Some(v) = scalar {
                if v.parse::<i64>().is_err() {
                    out.push(diagnostic(
                        rope,
                        field.value_span.clone(),
                        DiagnosticSeverity::ERROR,
                        format!("`{}` must be an integer", f.name),
                    ));
                }
            }
        }
        ValueKind::Enum(variants) => {
            if let Some(v) = scalar {
                if !variants.contains(&v) {
                    out.push(diagnostic(
                        rope,
                        field.value_span.clone(),
                        DiagnosticSeverity::ERROR,
                        format!(
                            "`{}` must be one of: {}",
                            f.name,
                            variants
                                .iter()
                                .map(|x| format!("`{x}`"))
                                .collect::<Vec<_>>()
                                .join(", ")
                        ),
                    ));
                }
            }
        }
        ValueKind::EnumOrPattern {
            variants,
            pattern_label,
        } => {
            if let Some(v) = scalar {
                let ok = variants.contains(&v) || v.starts_with("claude-");
                if !ok {
                    out.push(diagnostic(
                        rope,
                        field.value_span.clone(),
                        DiagnosticSeverity::ERROR,
                        format!(
                            "`{}` must be one of: {}; or any {}",
                            f.name,
                            variants
                                .iter()
                                .map(|x| format!("`{x}`"))
                                .collect::<Vec<_>>()
                                .join(", "),
                            pattern_label
                        ),
                    ));
                }
            }
        }
        // ToolList / AgentRef / SkillRefList / GlobList / StringOrList / Object / Free / String:
        // not validated beyond shape in v0.1.
        _ => {
            let _ = raw;
        }
    }
}

fn combined_description_len(parsed: &Parsed) -> usize {
    let mut total = 0usize;
    for f in &parsed.fields {
        if f.name == "description" || f.name == "when_to_use" {
            if let Some(s) = f.value.data.as_str() {
                total += s.chars().count();
            }
        }
    }
    total
}

fn diagnostic(
    rope: &Rope,
    span: Range<usize>,
    severity: DiagnosticSeverity,
    message: String,
) -> Diagnostic {
    Diagnostic {
        range: tower_lsp::lsp_types::Range {
            start: byte_to_lsp_pos(rope, span.start),
            end: byte_to_lsp_pos(rope, span.end),
        },
        severity: Some(severity),
        source: Some("claude-frontmatter-lsp".into()),
        message,
        ..Default::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::schema::skill;

    fn run(text: &str) -> Vec<Diagnostic> {
        let rope = Rope::from_str(text);
        validate(text, &rope, skill::SCHEMA)
    }

    #[test]
    fn no_diagnostics_on_minimal_valid_skill() {
        let diags = run("---\nname: foo\ndescription: bar\n---\nbody\n");
        assert!(diags.is_empty(), "got {diags:?}");
    }

    #[test]
    fn unknown_field_reports_error() {
        let diags = run("---\nfoo: 1\n---\n");
        assert!(diags
            .iter()
            .any(|d| d.message.contains("Unknown field `foo`")
                && d.severity == Some(DiagnosticSeverity::ERROR)));
    }

    #[test]
    fn invalid_enum_value_reports_error() {
        let diags = run("---\neffort: extreme\n---\n");
        assert!(diags
            .iter()
            .any(|d| d.message.contains("effort") && d.message.contains("low")));
    }

    #[test]
    fn invalid_slug_reports_error() {
        let diags = run("---\nname: NotASlug!\n---\n");
        assert!(diags
            .iter()
            .any(|d| d.message.contains("name") && d.message.contains("^[a-z0-9-]")));
    }

    #[test]
    fn missing_recommended_description_is_warning() {
        let diags = run("---\nname: foo\n---\n");
        assert!(diags.iter().any(|d| d.message.contains("description")
            && d.severity == Some(DiagnosticSeverity::WARNING)));
    }

    #[test]
    fn missing_required_field_is_error_for_agent() {
        let rope = Rope::from_str("---\ndescription: hi\n---\n");
        let diags = validate(
            "---\ndescription: hi\n---\n",
            &rope,
            crate::schema::agent::SCHEMA,
        );
        assert!(diags
            .iter()
            .any(|d| d.message.contains("name") && d.severity == Some(DiagnosticSeverity::ERROR)));
    }

    #[test]
    fn over_long_description_warns() {
        let long = "x".repeat(1600);
        let text = format!("---\nname: a\ndescription: {long}\n---\n");
        let rope = Rope::from_str(&text);
        let diags = validate(&text, &rope, skill::SCHEMA);
        assert!(diags
            .iter()
            .any(|d| d.message.contains("truncated")
                && d.severity == Some(DiagnosticSeverity::WARNING)));
    }

    #[test]
    fn model_accepts_claude_pattern() {
        let diags = run("---\nname: a\ndescription: b\nmodel: claude-opus-4-7\n---\n");
        assert!(!diags.iter().any(|d| d.message.contains("model")));
    }

    #[test]
    fn model_rejects_unknown_string() {
        let diags = run("---\nname: a\ndescription: b\nmodel: foobar\n---\n");
        assert!(diags.iter().any(|d| d.message.contains("model")));
    }

    #[test]
    fn yaml_parse_error_single_diagnostic() {
        // Use invalid YAML that saphyr actually rejects (indented mapping key under a scalar
        // value). The `": oops\n  - bad\n"` input is accepted by saphyr as a null-key mapping.
        let diags = run("---\nfoo: bar\n  bad: indent\n---\n");
        assert_eq!(
            diags
                .iter()
                .filter(|d| d.message.contains("YAML parse error"))
                .count(),
            1
        );
    }

    /// Helper for the cross-ref test: runs the full validation pipeline (including workspace
    /// cross-ref check) against a known root directory.
    fn validate_with_workspace(
        text: &str,
        rope: &Rope,
        schema: Schema,
        ws: &crate::workspace::WorkspaceIndex,
        root: &std::path::Path,
    ) -> Vec<Diagnostic> {
        validate_inner(text, rope, schema, Some(ws), Some(root))
    }

    #[test]
    fn unknown_agent_reference_warns() {
        let dir = tempfile::tempdir().unwrap();
        let agents = dir.path().join(".claude/agents");
        std::fs::create_dir_all(&agents).unwrap();
        std::fs::write(
            agents.join("known.md"),
            "---\nname: known\ndescription: x\n---\n",
        )
        .unwrap();

        let ws = crate::workspace::WorkspaceIndex::new();
        ws.ensure_indexed(dir.path()).unwrap();

        let text = "---\nname: s\ndescription: d\nagent: missing\n---\n";
        let rope = Rope::from_str(text);
        let diags =
            validate_with_workspace(text, &rope, crate::schema::skill::SCHEMA, &ws, dir.path());

        assert!(
            diags.iter().any(|d| d.message.contains("missing")
                && d.severity == Some(DiagnosticSeverity::WARNING)),
            "expected warning for unknown subagent, got: {diags:?}"
        );
    }
}
