use claude_frontmatter_lsp::frontmatter::{locate, parse};

#[test]
fn no_frontmatter() {
    assert_eq!(locate("# Just a body\n"), None);
    assert_eq!(locate("hello"), None);
    assert_eq!(locate(""), None);
}

#[test]
fn simple_block() {
    let text = "---\nname: foo\n---\nbody here\n";
    let loc = locate(text).unwrap();
    assert!(loc.terminated);
    assert_eq!(&text[loc.yaml.clone()], "name: foo");
    assert_eq!(&text[loc.body_start..], "body here\n");
}

#[test]
fn empty_block() {
    let text = "---\n---\nbody\n";
    let loc = locate(text).unwrap();
    assert!(loc.terminated);
    assert_eq!(&text[loc.yaml.clone()], "");
}

#[test]
fn block_at_eof_no_body() {
    let text = "---\nname: foo\n---\n";
    let loc = locate(text).unwrap();
    assert!(loc.terminated);
    assert_eq!(loc.body_start, text.len());
}

#[test]
fn block_at_eof_no_trailing_newline_on_fence() {
    let text = "---\nname: foo\n---";
    let loc = locate(text).unwrap();
    assert!(loc.terminated);
    assert_eq!(loc.body_start, text.len());
}

#[test]
fn unterminated_block() {
    let text = "---\nname: foo\nstuff\n";
    let loc = locate(text).unwrap();
    assert!(!loc.terminated);
    assert_eq!(loc.body_start, text.len());
}

#[test]
fn opening_fence_must_be_first_line() {
    let text = "\n---\nname: foo\n---\n";
    assert_eq!(locate(text), None);
}

#[test]
fn opening_fence_allows_trailing_whitespace() {
    let text = "---  \nname: foo\n---\n";
    let loc = locate(text).unwrap();
    assert!(loc.terminated);
    assert_eq!(&text[loc.yaml.clone()], "name: foo");
}

#[test]
fn closing_fence_allows_trailing_whitespace() {
    let text = "---\nname: foo\n---   \nbody\n";
    let loc = locate(text).unwrap();
    assert!(loc.terminated);
    assert_eq!(&text[loc.body_start..], "body\n");
}

#[test]
fn parse_simple_block() {
    let text = "---\nname: foo\ndescription: hi\n---\nbody\n";
    let p = parse(text).unwrap();
    assert!(p.error.is_none());
    assert_eq!(p.fields.len(), 2);
    assert_eq!(p.fields[0].name, "name");
    assert_eq!(p.fields[1].name, "description");
    assert_eq!(&text[p.fields[0].name_span.clone()], "name");
}

#[test]
fn parse_records_yaml_error() {
    // Saphyr rejects mapping values in invalid indentation contexts.
    let text = "---\nfoo: bar\n  bad: indent\n---\nbody\n";
    let p = parse(text).unwrap();
    assert!(p.error.is_some());
}

#[test]
fn parse_returns_none_when_no_block() {
    assert!(parse("just body\n").is_none());
}

#[test]
fn parse_handles_multibyte_value() {
    // Emoji in description: 😀 is 4 UTF-8 bytes / 1 char / 2 UTF-16 code units.
    let text = "---\nname: foo\ndescription: hi 😀 bye\n---\nbody\n";
    let p = parse(text).unwrap();
    assert!(p.error.is_none(), "got error: {:?}", p.error);

    // Find the description field and slice the full text by its value_span.
    // If absolute_span didn't convert char→byte, this slice would panic or
    // produce garbage on the multibyte character.
    let desc = p.fields.iter().find(|f| f.name == "description").unwrap();
    let value = &text[desc.value_span.clone()];
    assert!(
        value.contains("😀"),
        "value_span slice should contain the emoji, got {value:?}",
    );

    // Slicing must land on char boundaries.
    let _ = &text[desc.name_span.clone()];
}
