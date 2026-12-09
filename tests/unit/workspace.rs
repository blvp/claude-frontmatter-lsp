use claude_frontmatter_lsp::workspace::WorkspaceIndex;

fn tmpdir() -> tempfile::TempDir {
    tempfile::tempdir().unwrap()
}

#[test]
fn indexes_subagent_md_files() {
    let dir = tmpdir();
    let agents = dir.path().join(".claude/agents");
    std::fs::create_dir_all(&agents).unwrap();
    std::fs::write(agents.join("foo.md"), "x").unwrap();
    std::fs::write(agents.join("bar.md"), "x").unwrap();

    let idx = WorkspaceIndex::new();
    idx.ensure_indexed(dir.path()).unwrap();
    let mut names = idx.subagents(dir.path());
    names.sort();
    assert_eq!(names, vec!["bar".to_string(), "foo".to_string()]);
}

#[test]
fn indexes_skill_directories() {
    let dir = tmpdir();
    let skills = dir.path().join(".claude/skills");
    std::fs::create_dir_all(skills.join("alpha")).unwrap();
    std::fs::write(skills.join("alpha/SKILL.md"), "x").unwrap();
    std::fs::create_dir_all(skills.join("beta")).unwrap();
    // beta has no SKILL.md → not indexed
    let idx = WorkspaceIndex::new();
    idx.ensure_indexed(dir.path()).unwrap();
    assert_eq!(idx.skills(dir.path()), vec!["alpha".to_string()]);
}

#[test]
fn missing_claude_dir_yields_empty() {
    let dir = tmpdir();
    let idx = WorkspaceIndex::new();
    idx.ensure_indexed(dir.path()).unwrap();
    assert!(idx.subagents(dir.path()).is_empty());
    assert!(idx.skills(dir.path()).is_empty());
}

#[test]
fn refresh_picks_up_new_files() {
    let dir = tmpdir();
    let agents = dir.path().join(".claude/agents");
    std::fs::create_dir_all(&agents).unwrap();
    let idx = WorkspaceIndex::new();
    idx.ensure_indexed(dir.path()).unwrap();
    assert!(idx.subagents(dir.path()).is_empty());

    std::fs::write(agents.join("new.md"), "x").unwrap();
    idx.refresh(dir.path()).unwrap();
    assert_eq!(idx.subagents(dir.path()), vec!["new".to_string()]);
}

#[test]
fn agents_indexed_by_frontmatter_name_with_stem_fallback() {
    let dir = tempfile::tempdir().unwrap();
    let agents = dir.path().join(".claude/agents");
    std::fs::create_dir_all(&agents).unwrap();
    std::fs::write(
        agents.join("reviewer.md"),
        "---\nname: code-reviewer\ndescription: x\n---\n",
    )
    .unwrap();
    std::fs::write(agents.join("bare.md"), "no frontmatter\n").unwrap();
    let idx = WorkspaceIndex::new();
    idx.ensure_indexed(dir.path()).unwrap();
    let mut names = idx.subagents(dir.path());
    names.sort();
    assert_eq!(names, vec!["bare".to_string(), "code-reviewer".to_string()]);
}
