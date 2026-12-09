use claude_frontmatter_lsp::schema::body_vars::BUILTIN;

#[test]
fn covers_documented_builtins() {
    let names: Vec<&str> = BUILTIN.iter().map(|v| v.name).collect();
    for required in [
        "$ARGUMENTS",
        "$ARGUMENTS[N]",
        "$N",
        "${CLAUDE_SESSION_ID}",
        "${CLAUDE_EFFORT}",
        "${CLAUDE_SKILL_DIR}",
        "${CLAUDE_PROJECT_DIR}",
        "${CLAUDE_PLUGIN_ROOT}",
        "${CLAUDE_PLUGIN_DATA}",
    ] {
        assert!(names.contains(&required), "{required} missing from BUILTIN");
    }
}
