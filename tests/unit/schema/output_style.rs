use claude_frontmatter_lsp::schema::output_style::SCHEMA;
use claude_frontmatter_lsp::schema::Required;

#[test]
fn all_fields_optional() {
    // https://code.claude.com/docs/en/output-styles#frontmatter-reference: "All fields are optional"
    for f in SCHEMA.fields {
        assert_eq!(f.required, Required::No, "{} should be optional", f.name);
    }
}

#[test]
fn no_body_substitutions() {
    assert!(SCHEMA.body_vars.is_empty());
}
