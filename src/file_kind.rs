use tower_lsp::lsp_types::Url;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileKind {
    Skill,
    SlashCommand,
    Subagent,
    OutputStyle,
}

/// Detect file kind by URI path shape, regardless of whether the enclosing root
/// is `.claude/`, `~/.claude/`, or a plugin directory.
///
/// Patterns:
/// - Skill:        `…/skills/<name>/SKILL.md`
/// - SlashCommand: `…/commands/<name>.md`
/// - Subagent:     `…/agents/<name>.md`
/// - OutputStyle:  `…/output-styles/<name>.md`
pub fn detect(uri: &Url) -> Option<FileKind> {
    let path = uri.path();
    let segments: Vec<&str> = path.split('/').filter(|s| !s.is_empty()).collect();

    if segments.len() < 2 {
        return None;
    }
    let last = segments[segments.len() - 1];
    let parent = segments[segments.len() - 2];

    if last == "SKILL.md" && segments.len() >= 3 && segments[segments.len() - 3] == "skills" {
        return Some(FileKind::Skill);
    }

    if !last.ends_with(".md") {
        return None;
    }

    match parent {
        "commands" => Some(FileKind::SlashCommand),
        "agents" => Some(FileKind::Subagent),
        "output-styles" => Some(FileKind::OutputStyle),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn url(p: &str) -> Url {
        Url::parse(&format!("file://{p}")).unwrap()
    }

    #[test]
    fn skill_in_dot_claude() {
        let u = url("/proj/.claude/skills/my-skill/SKILL.md");
        assert_eq!(detect(&u), Some(FileKind::Skill));
    }

    #[test]
    fn skill_in_personal_scope() {
        let u = url("/home/me/.claude/skills/foo/SKILL.md");
        assert_eq!(detect(&u), Some(FileKind::Skill));
    }

    #[test]
    fn skill_in_plugin_dir() {
        let u = url("/proj/.claude/plugins/superpowers/skills/brainstorming/SKILL.md");
        assert_eq!(detect(&u), Some(FileKind::Skill));
    }

    #[test]
    fn slash_command() {
        let u = url("/proj/.claude/commands/deploy.md");
        assert_eq!(detect(&u), Some(FileKind::SlashCommand));
    }

    #[test]
    fn subagent() {
        let u = url("/proj/.claude/agents/reviewer.md");
        assert_eq!(detect(&u), Some(FileKind::Subagent));
    }

    #[test]
    fn output_style() {
        let u = url("/proj/.claude/output-styles/terse.md");
        assert_eq!(detect(&u), Some(FileKind::OutputStyle));
    }

    #[test]
    fn unrelated_markdown_returns_none() {
        let u = url("/proj/README.md");
        assert!(detect(&u).is_none());
        let u = url("/proj/.claude/agents/sub/nested.md");
        assert!(detect(&u).is_none());
    }

    #[test]
    fn random_skill_md_outside_skills_dir_is_none() {
        let u = url("/proj/docs/SKILL.md");
        assert!(detect(&u).is_none());
    }
}
