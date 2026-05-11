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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn outside_frontmatter_when_no_block() {
        let text = "just a body\n";
        let ctx = classify(text, 5);
        assert_eq!(ctx, PositionContext::OutsideFrontmatter);
    }

    #[test]
    fn cursor_on_existing_key() {
        let text = "---\nname: foo\n---\n";
        // cursor at byte offset 6 → inside "name" (after "na")
        let ctx = classify(text, 6);
        match ctx {
            PositionContext::FrontmatterKey { partial, .. } => {
                assert_eq!(partial, "na");
            }
            other => panic!("expected FrontmatterKey, got {other:?}"),
        }
    }

    #[test]
    fn cursor_on_existing_value() {
        let text = "---\nname: foo\n---\n";
        // "foo" starts at byte 10; cursor at 11 → inside "foo"
        let ctx = classify(text, 11);
        assert!(matches!(ctx, PositionContext::FrontmatterValue { field, .. } if field == "name"));
    }

    #[test]
    fn cursor_on_blank_line_in_frontmatter() {
        let text = "---\nname: foo\n\n---\n";
        // The empty line is byte 14 (after the second '\n')
        let ctx = classify(text, 14);
        match ctx {
            PositionContext::FrontmatterKey { partial, .. } => {
                assert_eq!(partial, "");
            }
            other => panic!("expected FrontmatterKey, got {other:?}"),
        }
    }

    #[test]
    fn cursor_after_colon_with_no_value_typed() {
        let text = "---\nmodel: \n---\n";
        // cursor right after the space, before the newline (byte 11)
        let ctx = classify(text, 11);
        match ctx {
            PositionContext::FrontmatterValue { field, .. } => assert_eq!(field, "model"),
            other => panic!("expected FrontmatterValue, got {other:?}"),
        }
    }

    #[test]
    fn body_variable_after_dollar() {
        let text = "---\nname: foo\n---\nhello $ARG";
        let ctx = classify(text, text.len());
        match ctx {
            PositionContext::BodyVariable { partial, .. } => assert_eq!(partial, "ARG"),
            other => panic!("expected BodyVariable, got {other:?}"),
        }
    }

    #[test]
    fn body_text_without_dollar_is_outside() {
        let text = "---\nname: foo\n---\nhello world";
        let ctx = classify(text, text.len());
        assert_eq!(ctx, PositionContext::OutsideFrontmatter);
    }

    #[test]
    fn body_variable_braced_form() {
        let text = "---\nname: foo\n---\n${CLAUDE_S";
        let ctx = classify(text, text.len());
        match ctx {
            PositionContext::BodyVariable { partial, .. } => assert_eq!(partial, "{CLAUDE_S"),
            other => panic!("expected BodyVariable, got {other:?}"),
        }
    }

    #[test]
    fn body_variable_after_emoji_in_body() {
        // 😀 is 4 UTF-8 bytes. Place a $VAR after some emoji in the body to
        // confirm the 32-byte backward scan handles char boundaries correctly.
        let text = "---\nname: foo\n---\n😀😀😀😀😀 $ARG";
        // Cursor at the end of the document.
        let ctx = classify(text, text.len());
        match ctx {
            PositionContext::BodyVariable { partial, .. } => assert_eq!(partial, "ARG"),
            other => panic!("expected BodyVariable, got {other:?}"),
        }
    }

    #[test]
    fn cursor_clamped_when_out_of_bounds() {
        // Cursor beyond text.len() should be clamped, not panic.
        let text = "---\nname: foo\n---\n";
        let ctx = classify(text, text.len() + 100);
        // Whatever the result, it must not panic. Asserting it's outside body or no body var.
        assert_eq!(ctx, PositionContext::OutsideFrontmatter);
    }

    #[test]
    fn cursor_mid_codepoint_clamps_to_boundary() {
        // Body contains a 4-byte emoji at bytes 18..22. A "mid-codepoint" cursor
        // like 19 (inside 😀) must be clamped down to 18 before slicing.
        let text = "---\nname: foo\n---\n😀ARG";
        // Should not panic.
        let _ = classify(text, 19);
    }
}
