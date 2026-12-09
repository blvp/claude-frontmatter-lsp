use claude_frontmatter_lsp::schema::tools::KNOWN_TOOLS;

#[test]
fn list_is_unique() {
    let mut seen = std::collections::HashSet::new();
    for t in KNOWN_TOOLS {
        assert!(seen.insert(*t), "duplicate tool name: {t}");
    }
}

#[test]
fn includes_core_tools() {
    for required in ["Read", "Write", "Edit", "Bash", "Skill"] {
        assert!(KNOWN_TOOLS.contains(&required), "{required} missing");
    }
}

#[test]
fn tracks_tools_reference() {
    for t in ["Agent", "AskUserQuestion", "PowerShell", "Monitor", "LSP"] {
        assert!(KNOWN_TOOLS.contains(&t), "{t} missing");
    }
    for gone in ["Task", "TaskOutput"] {
        assert!(!KNOWN_TOOLS.contains(&gone), "{gone} should be absent");
    }
}
