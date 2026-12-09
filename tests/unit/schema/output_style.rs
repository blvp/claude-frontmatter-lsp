use claude_frontmatter_lsp::schema::output_style::SCHEMA;
use claude_frontmatter_lsp::schema::Required;

#[test]
fn name_is_optional_defaults_to_filename() {
    assert_eq!(SCHEMA.field("name").unwrap().required, Required::No);
    assert_eq!(
        SCHEMA.field("description").unwrap().required,
        Required::Recommended
    );
}
