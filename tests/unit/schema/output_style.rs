use claude_frontmatter_lsp::schema::output_style::SCHEMA;
use claude_frontmatter_lsp::schema::Required;

#[test]
fn has_name_and_description() {
    assert_eq!(SCHEMA.field("name").unwrap().required, Required::Yes);
    assert_eq!(
        SCHEMA.field("description").unwrap().required,
        Required::Recommended
    );
}
