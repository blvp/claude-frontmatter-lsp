use claude_frontmatter_lsp::position::{classify, PositionContext};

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
