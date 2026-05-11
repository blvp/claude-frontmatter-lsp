use claude_frontmatter_lsp::completion::{body_var_items, key_items, value_items};
use claude_frontmatter_lsp::schema::skill;
use claude_frontmatter_lsp::workspace::WorkspaceIndex;
use tower_lsp::lsp_types::{CompletionItem, Url};

/// Helper: call value_items with a dummy URI and empty workspace index.
fn value_items_test(
    schema: claude_frontmatter_lsp::schema::Schema,
    field: &str,
    text: &str,
) -> Vec<CompletionItem> {
    let uri = Url::parse("file:///tmp/test.md").unwrap();
    let ws = WorkspaceIndex::new();
    value_items(schema, field, text, &uri, &ws)
}

#[test]
fn key_items_filter_by_partial() {
    let items = key_items(skill::SCHEMA, "---\n---\n", "us");
    let names: Vec<&str> = items.iter().map(|i| i.label.as_str()).collect();
    assert!(names.contains(&"user-invocable"));
}

#[test]
fn key_items_exclude_already_present_keys() {
    let items = key_items(skill::SCHEMA, "---\nname: foo\n---\n", "");
    let names: Vec<&str> = items.iter().map(|i| i.label.as_str()).collect();
    assert!(!names.contains(&"name"));
}

#[test]
fn enum_value_completion() {
    let items = value_items_test(skill::SCHEMA, "effort", "---\n---\n");
    let names: Vec<&str> = items.iter().map(|i| i.label.as_str()).collect();
    assert!(names.contains(&"low"));
    assert!(names.contains(&"max"));
}

#[test]
fn enum_or_pattern_value_includes_snippet() {
    let items = value_items_test(skill::SCHEMA, "model", "---\n---\n");
    assert!(items.iter().any(|i| i.label.contains("claude-")));
    assert!(items.iter().any(|i| i.label == "sonnet"));
}

#[test]
fn body_var_items_from_user_arguments() {
    let text = "---\narguments: issue branch\n---\n";
    let items = body_var_items(skill::SCHEMA, text, "");
    let names: Vec<String> = items.iter().map(|i| i.label.clone()).collect();
    assert!(names.contains(&"$issue".to_string()));
    assert!(names.contains(&"$branch".to_string()));
}

#[test]
fn body_var_items_include_builtins() {
    let items = body_var_items(skill::SCHEMA, "---\n---\n", "");
    let names: Vec<String> = items.iter().map(|i| i.label.clone()).collect();
    assert!(names.contains(&"$ARGUMENTS".to_string()));
    assert!(names.contains(&"${CLAUDE_SKILL_DIR}".to_string()));
}
