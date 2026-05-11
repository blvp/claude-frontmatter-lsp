use crate::document::{byte_to_lsp_pos, lsp_pos_to_char_idx, DocumentStore};
use crate::file_kind;
use crate::position::{classify, PositionContext};
use crate::schema;
use crate::schema::{BodyVarDef, FieldDef, ValueKind};
use ropey::Rope;
use tower_lsp::lsp_types::*;

pub async fn handle_hover(documents: &DocumentStore, params: HoverParams) -> Option<Hover> {
    let uri = &params.text_document_position_params.text_document.uri;
    let kind = file_kind::detect(uri)?;
    let schema = schema::for_kind(kind);

    let rope = documents.get_rope(uri)?;
    let text = documents.get_text(uri)?;
    let char_idx =
        lsp_pos_to_char_idx(&rope, params.text_document_position_params.position).ok()?;
    let byte_offset = rope.char_to_byte(char_idx);

    let ctx = classify(&text, byte_offset);

    let (md, span) = match ctx {
        PositionContext::FrontmatterKey { span, partial: _ } => {
            let key = &text[span.clone()];
            let f = schema.field(key)?;
            (render_field_md(f), span)
        }
        PositionContext::FrontmatterValue { field, span } => {
            let f = schema.field(&field)?;
            (render_field_md(f), span)
        }
        PositionContext::BodyVariable { partial: _, span } => {
            let raw = &text[span.clone()];
            let needle = raw.strip_prefix('$').unwrap_or(raw);
            let v = schema
                .body_vars
                .iter()
                .find(|bv| matches_body_var(needle, bv))?;
            (render_body_var_md(v), span)
        }
        PositionContext::OutsideFrontmatter => return None,
    };

    Some(Hover {
        contents: HoverContents::Markup(MarkupContent {
            kind: MarkupKind::Markdown,
            value: md,
        }),
        range: Some(byte_span_to_range(&rope, span)),
    })
}

fn byte_span_to_range(rope: &Rope, span: std::ops::Range<usize>) -> Range {
    Range {
        start: byte_to_lsp_pos(rope, span.start),
        end: byte_to_lsp_pos(rope, span.end),
    }
}

fn matches_body_var(needle: &str, bv: &BodyVarDef) -> bool {
    // Sentinel: matcher "0" means any single ASCII digit ($0..$9).
    if bv.matcher == "0" {
        return needle.chars().next().is_some_and(|c| c.is_ascii_digit());
    }
    needle.starts_with(bv.matcher)
}

pub fn render_field_md(f: &FieldDef) -> String {
    let mut out = String::new();
    out.push_str(&format!("**{}**\n\n", f.name));
    out.push_str(&format!("_{}_\n\n", value_kind_label(&f.value_kind)));
    out.push_str(f.description_md);
    if let Some(default) = f.default {
        out.push_str(&format!("\n\nDefault: `{default}`"));
    }
    if let ValueKind::Enum(variants) = &f.value_kind {
        out.push_str("\n\nAllowed: ");
        out.push_str(
            &variants
                .iter()
                .map(|v| format!("`{v}`"))
                .collect::<Vec<_>>()
                .join(", "),
        );
    }
    if let ValueKind::EnumOrPattern {
        variants,
        pattern_label,
    } = &f.value_kind
    {
        out.push_str("\n\nAllowed: ");
        out.push_str(
            &variants
                .iter()
                .map(|v| format!("`{v}`"))
                .collect::<Vec<_>>()
                .join(", "),
        );
        out.push_str(&format!(", or any {pattern_label}"));
    }
    out
}

pub fn render_body_var_md(v: &BodyVarDef) -> String {
    format!("**{}**\n\n{}", v.name, v.description_md)
}

fn value_kind_label(k: &ValueKind) -> &'static str {
    match k {
        ValueKind::String => "string",
        ValueKind::Bool => "boolean",
        ValueKind::Int => "integer",
        ValueKind::Slug { .. } => "slug (lowercase, hyphens)",
        ValueKind::Enum(_) => "enum",
        ValueKind::EnumOrPattern { .. } => "enum or pattern",
        ValueKind::ToolList => "tool list",
        ValueKind::AgentRef => "subagent name",
        ValueKind::SkillRefList => "list of skill names",
        ValueKind::GlobList => "list of glob patterns",
        ValueKind::StringOrList => "string or list",
        ValueKind::Free => "free-form",
        ValueKind::Object => "object",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::schema::skill;

    #[test]
    fn render_field_includes_name_and_default() {
        let f = skill::SCHEMA.field("user-invocable").unwrap();
        let md = render_field_md(f);
        assert!(md.contains("**user-invocable**"));
        assert!(md.contains("Default: `true`"));
    }

    #[test]
    fn render_enum_lists_allowed_values() {
        let f = skill::SCHEMA.field("effort").unwrap();
        let md = render_field_md(f);
        assert!(md.contains("`low`"));
        assert!(md.contains("`max`"));
    }

    #[test]
    fn render_body_var_includes_name() {
        let v = &crate::schema::body_vars::BUILTIN[0];
        let md = render_body_var_md(v);
        assert!(md.starts_with(&format!("**{}**", v.name)));
    }
}
