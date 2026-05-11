use claude_frontmatter_lsp::schema::agent::{FIELDS, SCHEMA};
use claude_frontmatter_lsp::schema::Required;

#[test]
fn covers_all_documented_fields() {
    let names: Vec<&str> = FIELDS.iter().map(|f| f.name).collect();
    for required in [
        "name",
        "description",
        "tools",
        "disallowedTools",
        "model",
        "permissionMode",
        "maxTurns",
        "skills",
        "mcpServers",
        "hooks",
        "memory",
        "background",
        "effort",
        "isolation",
        "color",
        "initialPrompt",
    ] {
        assert!(names.contains(&required), "{required} missing");
    }
}

#[test]
fn name_and_description_are_required() {
    assert_eq!(SCHEMA.field("name").unwrap().required, Required::Yes);
    assert_eq!(SCHEMA.field("description").unwrap().required, Required::Yes);
}
