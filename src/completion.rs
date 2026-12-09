use crate::document::{lsp_pos_to_char_idx, DocumentStore};
use crate::file_kind;
use crate::hover::{render_body_var_md, render_field_md};
use crate::position::{classify, PositionContext};
use crate::schema::{self, agent, tools, BodyVarDef, FieldDef, ValueKind};
use tower_lsp::lsp_types::*;

pub async fn handle_completion(
    documents: &DocumentStore,
    workspace: &crate::workspace::WorkspaceIndex,
    params: CompletionParams,
) -> Option<CompletionResponse> {
    let uri = &params.text_document_position.text_document.uri;
    let kind = file_kind::detect(uri)?;
    let schema = schema::for_kind(kind);

    let rope = documents.get_rope(uri)?;
    let text = documents.get_text(uri)?;
    let char_idx = lsp_pos_to_char_idx(&rope, params.text_document_position.position).ok()?;
    let byte_offset = rope.char_to_byte(char_idx);

    let ctx = classify(&text, byte_offset);

    let items: Vec<CompletionItem> = match ctx {
        PositionContext::FrontmatterKey { partial, .. } => key_items(schema, &text, &partial),
        PositionContext::FrontmatterValue { field, .. } => {
            value_items(schema, &field, &text, uri, workspace)
        }
        PositionContext::BodyVariable { partial, .. } => body_var_items(schema, &text, &partial),
        PositionContext::OutsideFrontmatter => return None,
    };

    if items.is_empty() {
        return None;
    }
    Some(CompletionResponse::Array(items))
}

pub fn key_items(schema: schema::Schema, text: &str, partial: &str) -> Vec<CompletionItem> {
    let already_present = collect_existing_keys(text);
    schema
        .fields
        .iter()
        .filter(|f| f.name.starts_with(partial) && !already_present.contains(f.name))
        .map(key_item)
        .collect()
}

fn key_item(f: &FieldDef) -> CompletionItem {
    let insert_text = match f.value_kind {
        ValueKind::Bool => format!("{}: ${{1:false}}", f.name),
        ValueKind::ToolList => format!("{}: ${{1:Read Edit}}", f.name),
        ValueKind::StringOrList => format!("{}: ${{1}}", f.name),
        ValueKind::GlobList => format!("{}:\n  - ${{1:**/*.md}}", f.name),
        ValueKind::SkillRefList => format!("{}:\n  - ${{1}}", f.name),
        ValueKind::Object => format!("{}:\n  ${{1}}", f.name),
        _ => format!("{}: ${{1}}", f.name),
    };
    CompletionItem {
        label: f.name.into(),
        kind: Some(CompletionItemKind::FIELD),
        detail: Some(value_kind_short(&f.value_kind).into()),
        documentation: Some(Documentation::MarkupContent(MarkupContent {
            kind: MarkupKind::Markdown,
            value: render_field_md(f),
        })),
        insert_text: Some(insert_text),
        insert_text_format: Some(InsertTextFormat::SNIPPET),
        ..Default::default()
    }
}

pub fn value_items(
    schema: schema::Schema,
    field: &str,
    _text: &str,
    uri: &Url,
    workspace: &crate::workspace::WorkspaceIndex,
) -> Vec<CompletionItem> {
    let Some(f) = schema.field(field) else {
        return vec![];
    };
    match &f.value_kind {
        ValueKind::Enum(variants) => variants.iter().map(|v| enum_item(v, f)).collect(),
        ValueKind::EnumOrPattern {
            variants,
            pattern_label,
        } => {
            let mut items: Vec<CompletionItem> = variants.iter().map(|v| enum_item(v, f)).collect();
            items.push(CompletionItem {
                label: format!("claude-…  ({pattern_label})"),
                kind: Some(CompletionItemKind::SNIPPET),
                insert_text: Some("claude-${1:sonnet-5-5}".into()),
                insert_text_format: Some(InsertTextFormat::SNIPPET),
                detail: Some((*pattern_label).into()),
                ..Default::default()
            });
            items
        }
        ValueKind::ToolList => tools::KNOWN_TOOLS
            .iter()
            .map(|name| CompletionItem {
                label: (*name).into(),
                kind: Some(CompletionItemKind::VALUE),
                insert_text: Some((*name).into()),
                ..Default::default()
            })
            .chain(std::iter::once(CompletionItem {
                label: "Bash(<pattern>)".into(),
                kind: Some(CompletionItemKind::SNIPPET),
                insert_text: Some("Bash(${1:git *})".into()),
                insert_text_format: Some(InsertTextFormat::SNIPPET),
                ..Default::default()
            }))
            .collect(),
        ValueKind::AgentRef => {
            let mut names: Vec<String> = agent::BUILTIN_AGENTS
                .iter()
                .map(|s| s.to_string())
                .collect();
            if let Some(root) = crate::workspace::find_workspace_root(uri) {
                let _ = workspace.ensure_indexed(&root);
                names.extend(workspace.subagents(&root));
            }
            names.sort();
            names.dedup();
            names
                .into_iter()
                .map(|n| CompletionItem {
                    label: n.clone(),
                    kind: Some(CompletionItemKind::CLASS),
                    insert_text: Some(n),
                    ..Default::default()
                })
                .collect()
        }
        ValueKind::SkillRefList => {
            let mut names: Vec<String> = Vec::new();
            if let Some(root) = crate::workspace::find_workspace_root(uri) {
                let _ = workspace.ensure_indexed(&root);
                names.extend(workspace.skills(&root));
            }
            names.sort();
            names.dedup();
            names
                .into_iter()
                .map(|n| CompletionItem {
                    label: n.clone(),
                    kind: Some(CompletionItemKind::MODULE),
                    insert_text: Some(n),
                    ..Default::default()
                })
                .collect()
        }
        _ => vec![],
    }
}

fn enum_item(variant: &str, f: &FieldDef) -> CompletionItem {
    CompletionItem {
        label: variant.into(),
        kind: Some(CompletionItemKind::ENUM_MEMBER),
        insert_text: Some(variant.into()),
        documentation: Some(Documentation::MarkupContent(MarkupContent {
            kind: MarkupKind::Markdown,
            value: render_field_md(f),
        })),
        ..Default::default()
    }
}

pub fn body_var_items(schema: schema::Schema, text: &str, partial: &str) -> Vec<CompletionItem> {
    let user_args = collect_user_declared_arguments(text);
    let mut items: Vec<CompletionItem> = schema
        .body_vars
        .iter()
        .filter(|bv| {
            bv.name
                .trim_start_matches('$')
                .starts_with(strip_brace(partial))
        })
        .map(body_var_item)
        .collect();
    for name in user_args {
        items.push(CompletionItem {
            label: format!("${name}"),
            kind: Some(CompletionItemKind::VARIABLE),
            insert_text: Some(name.clone()),
            detail: Some("declared in `arguments:`".into()),
            ..Default::default()
        });
    }
    items
}

fn body_var_item(bv: &BodyVarDef) -> CompletionItem {
    CompletionItem {
        label: bv.name.into(),
        kind: Some(CompletionItemKind::CONSTANT),
        insert_text: Some(bv.name.trim_start_matches('$').into()),
        documentation: Some(Documentation::MarkupContent(MarkupContent {
            kind: MarkupKind::Markdown,
            value: render_body_var_md(bv),
        })),
        ..Default::default()
    }
}

fn strip_brace(s: &str) -> &str {
    s.strip_prefix('{').unwrap_or(s)
}

fn collect_existing_keys(text: &str) -> std::collections::HashSet<String> {
    use std::collections::HashSet;
    let mut out: HashSet<String> = HashSet::new();
    let Some(parsed) = crate::frontmatter::parse(text) else {
        return out;
    };
    for f in &parsed.fields {
        out.insert(f.name.clone());
    }
    out
}

fn collect_user_declared_arguments(text: &str) -> Vec<String> {
    let Some(parsed) = crate::frontmatter::parse(text) else {
        return vec![];
    };
    let Some(args_field) = parsed.fields.iter().find(|f| f.name == "arguments") else {
        return vec![];
    };
    // Try scalar (space-separated string) form first.
    if let Some(s) = args_field.value.data.as_str() {
        return s.split_whitespace().map(|s| s.to_string()).collect();
    }
    // Try YAML sequence form.
    if let Some(seq) = args_field.value.data.as_vec() {
        return seq
            .iter()
            .filter_map(|n| n.data.as_str().map(|s| s.to_string()))
            .collect();
    }
    vec![]
}

fn value_kind_short(k: &ValueKind) -> &'static str {
    match k {
        ValueKind::String => "string",
        ValueKind::Bool => "boolean",
        ValueKind::Int => "integer",
        ValueKind::Slug { .. } => "slug",
        ValueKind::Name { .. } => "string",
        ValueKind::IntAtLeast(_) => "integer",
        ValueKind::BoundedString { .. } => "string",
        ValueKind::Enum(_) | ValueKind::EnumOrPattern { .. } => "enum",
        ValueKind::ToolList => "tools",
        ValueKind::AgentRef => "subagent",
        ValueKind::SkillRefList => "skills",
        ValueKind::GlobList => "globs",
        ValueKind::StringOrList => "string|list",
        ValueKind::Free => "free",
        ValueKind::Object => "object",
    }
}
