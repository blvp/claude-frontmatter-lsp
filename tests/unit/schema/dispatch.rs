use claude_frontmatter_lsp::file_kind::FileKind;
use claude_frontmatter_lsp::schema::for_kind;

#[test]
fn dispatch_returns_correct_schema() {
    assert_eq!(for_kind(FileKind::Skill).name, "skill");
    assert_eq!(for_kind(FileKind::SlashCommand).name, "command");
    assert_eq!(for_kind(FileKind::Subagent).name, "agent");
    assert_eq!(for_kind(FileKind::OutputStyle).name, "output-style");
}
