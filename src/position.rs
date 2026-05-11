use crate::frontmatter::{parse, Parsed};
use std::ops::Range;

#[derive(Debug, PartialEq)]
pub enum PositionContext {
    OutsideFrontmatter,
    /// Cursor sits on a top-level frontmatter key (or where a key would be typed).
    FrontmatterKey {
        partial: String,
        span: Range<usize>,
    },
    /// Cursor sits on the value of a top-level frontmatter field.
    FrontmatterValue {
        field: String,
        span: Range<usize>,
    },
    /// Cursor sits on a `$` or `${` substitution variable in the body.
    BodyVariable {
        partial: String,
        span: Range<usize>,
    },
}

/// Walk `byte_idx` backward until it lands on a UTF-8 char boundary.
/// Returns `byte_idx` if it is already on a boundary or 0 if no boundary is found.
fn floor_char_boundary(text: &str, byte_idx: usize) -> usize {
    let mut i = byte_idx.min(text.len());
    while i > 0 && !text.is_char_boundary(i) {
        i -= 1;
    }
    i
}

/// Compute the cursor's classification for the document `text` at byte offset `cursor`.
pub fn classify(text: &str, cursor: usize) -> PositionContext {
    let cursor = floor_char_boundary(text, cursor.min(text.len()));
    let parsed = match parse(text) {
        Some(p) => p,
        None => return body_variable_or_outside(text, cursor),
    };

    if cursor >= parsed.location.body_start {
        return body_variable_or_outside(text, cursor);
    }

    for f in &parsed.fields {
        if span_contains(&f.name_span, cursor) {
            let partial = text[f.name_span.start..cursor].to_string();
            return PositionContext::FrontmatterKey {
                partial,
                span: f.name_span.clone(),
            };
        }
        if span_contains(&f.value_span, cursor) {
            return PositionContext::FrontmatterValue {
                field: f.name.to_string(),
                span: f.value_span.clone(),
            };
        }
    }

    classify_blank_in_frontmatter(text, cursor, &parsed)
}

fn span_contains(span: &Range<usize>, cursor: usize) -> bool {
    cursor >= span.start && cursor <= span.end
}

fn classify_blank_in_frontmatter(text: &str, cursor: usize, _parsed: &Parsed) -> PositionContext {
    let line_start = text[..cursor].rfind('\n').map(|i| i + 1).unwrap_or(0);
    let prefix = &text[line_start..cursor];
    let stripped = prefix.trim_start();
    if let Some(colon) = stripped.find(':') {
        let field = stripped[..colon].trim().to_string();
        let span = (line_start + (prefix.len() - stripped.len()))..cursor;
        return PositionContext::FrontmatterValue { field, span };
    }
    let key_start = line_start + (prefix.len() - stripped.len());
    PositionContext::FrontmatterKey {
        partial: stripped.to_string(),
        span: key_start..cursor,
    }
}

fn body_variable_or_outside(text: &str, cursor: usize) -> PositionContext {
    let raw = cursor.saturating_sub(32);
    let window_start = floor_char_boundary(text, raw);
    let window = &text[window_start..cursor];
    if let Some(rel) = window.rfind('$') {
        let abs = window_start + rel;
        let after_dollar = &text[abs + 1..cursor];
        if !after_dollar.chars().any(char::is_whitespace) {
            return PositionContext::BodyVariable {
                partial: after_dollar.to_string(),
                span: abs..cursor,
            };
        }
    }
    PositionContext::OutsideFrontmatter
}
