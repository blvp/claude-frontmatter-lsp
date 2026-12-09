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
pub fn validate(text: &str, rope: &Rope, schema: Schema) -> Vec<Diagnostic> {
    validate_inner(text, rope, schema, None, None)
}

pub fn validate_inner(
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
                // Claude Code ignores unknown keys, and the upstream schema grows
                // faster than this server ships; flag, don't fail.
                DiagnosticSeverity::WARNING,
                format!("Unknown field `{}`", field.name),
            ));
            continue;
        }
        let f = schema.field(&field.name).unwrap();
        let lenient_bool = matches!(schema.name, "skill" | "command");
        validate_field_value(rope, text, f, field, lenient_bool, &mut out);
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

    // 6. Cross-ref: warn on unresolved `agent:` field in skill and command files.
    if matches!(schema.name, "skill" | "command") {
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
    lenient_bool: bool,
    out: &mut Vec<Diagnostic>,
) {
    let raw = &text[field.value_span.clone()];
    let scalar: Option<&str> = field.value.data.as_str();

    match &f.value_kind {
        ValueKind::Slug { max_len } => {
            if let Some(v) = scalar {
                if !is_spec_slug(v, *max_len) {
                    // Claude Code loads non-spec names (e.g. plugin `ns:name`), but
                    // claude.ai uploads and the Skills API reject them.
                    out.push(diagnostic(
                        rope,
                        field.value_span.clone(),
                        DiagnosticSeverity::WARNING,
                        format!(
                            "`{}` doesn't follow the Agent Skills spec (^[a-z0-9]+(-[a-z0-9]+)*$, max {} chars); claude.ai uploads and the Skills API will reject it",
                            f.name, max_len
                        ),
                    ));
                }
            }
        }
        ValueKind::Name { max_len, forbidden } => {
            if let Some(v) = scalar {
                let len = v.chars().count();
                let bad = v.chars().find(|c| forbidden.contains(c));
                let msg = if v.trim().is_empty() {
                    Some(format!("`{}` must not be empty", f.name))
                } else if v.starts_with('-') {
                    Some(format!("`{}` must not start with `-`", f.name))
                } else if len > *max_len {
                    Some(format!(
                        "`{}` is {len} characters; the limit is {max_len}",
                        f.name
                    ))
                } else {
                    bad.map(|c| format!("`{}` must not contain `{c}`", f.name))
                };
                if let Some(msg) = msg {
                    out.push(diagnostic(
                        rope,
                        field.value_span.clone(),
                        DiagnosticSeverity::ERROR,
                        msg,
                    ));
                }
            }
        }
        ValueKind::Bool => {
            if let Some(v) = scalar {
                // Skills/commands also accept yes/no/on/off/1/0 in any case
                // (https://code.claude.com/docs/en/skills#frontmatter-reference).
                let ok = if lenient_bool {
                    matches!(
                        v.to_ascii_lowercase().as_str(),
                        "true" | "false" | "yes" | "no" | "on" | "off" | "1" | "0"
                    )
                } else {
                    matches!(v, "true" | "false")
                };
                if !ok {
                    let msg = if lenient_bool {
                        format!(
                            "`{}` must be a boolean (`true`/`false`, `yes`/`no`, `on`/`off`, `1`/`0`)",
                            f.name
                        )
                    } else {
                        format!("`{}` must be `true` or `false`", f.name)
                    };
                    out.push(diagnostic(
                        rope,
                        field.value_span.clone(),
                        DiagnosticSeverity::ERROR,
                        msg,
                    ));
                }
            }
        }
        ValueKind::IntAtLeast(min) => {
            let n = field
                .value
                .data
                .as_integer()
                .or_else(|| scalar.and_then(|v| v.parse::<i64>().ok()));
            let msg = match n {
                Some(n) if n >= *min => None,
                Some(n) => Some(format!("`{}` is {n}; the minimum is {min}", f.name)),
                None => Some(format!("`{}` must be an integer", f.name)),
            };
            if let Some(msg) = msg {
                out.push(diagnostic(
                    rope,
                    field.value_span.clone(),
                    DiagnosticSeverity::ERROR,
                    msg,
                ));
            }
        }
        ValueKind::BoundedString { max_len } => {
            if let Some(v) = scalar {
                let len = v.chars().count();
                if len > *max_len {
                    out.push(diagnostic(
                        rope,
                        field.value_span.clone(),
                        DiagnosticSeverity::WARNING,
                        format!("`{}` is {len} characters; the limit is {max_len}", f.name),
                    ));
                }
            }
        }
        ValueKind::Object => {
            if !field.value.data.is_mapping() {
                out.push(diagnostic(
                    rope,
                    field.value_span.clone(),
                    DiagnosticSeverity::WARNING,
                    format!(
                        "`{}` must be a YAML map; Claude Code ignores other values",
                        f.name
                    ),
                ));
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
                // Provider-specific IDs (Bedrock `us.anthropic.claude-…`, Vertex
                // `claude-…@date`) don't share a prefix; accept anything naming claude.
                // Claude Code doesn't reject unknown model strings, so this is a warning.
                let ok = variants.contains(&v) || v.contains("claude");
                if !ok {
                    out.push(diagnostic(
                        rope,
                        field.value_span.clone(),
                        DiagnosticSeverity::WARNING,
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

/// Agent Skills spec `name`: 1..=max_len of `[a-z0-9-]`, no leading/trailing
/// hyphen, no `--`. https://agentskills.io/specification#name-field
fn is_spec_slug(v: &str, max_len: usize) -> bool {
    !v.is_empty()
        && v.chars().count() <= max_len
        && v.chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
        && !v.starts_with('-')
        && !v.ends_with('-')
        && !v.contains("--")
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
