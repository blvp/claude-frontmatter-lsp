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
        "autoCompactWindow",
        "omitClaudeMd",
        "experimental",
    ] {
        assert!(names.contains(&required), "{required} missing");
    }
}

#[test]
fn name_and_description_are_required() {
    assert_eq!(SCHEMA.field("name").unwrap().required, Required::Yes);
    assert_eq!(SCHEMA.field("description").unwrap().required, Required::Yes);
}

#[test]
fn builtin_agents_match_docs() {
    use claude_frontmatter_lsp::schema::agent::BUILTIN_AGENTS;
    for a in [
        "general-purpose",
        "Explore",
        "Plan",
        "claude",
        "statusline-setup",
        "claude-code-guide",
        "web-fetch",
    ] {
        assert!(BUILTIN_AGENTS.contains(&a), "{a} missing");
    }
}

#[test]
fn model_has_no_default() {
    // Omitted `model` follows the subagent model order, not `inherit`.
    assert_eq!(SCHEMA.field("model").unwrap().default, None);
}
