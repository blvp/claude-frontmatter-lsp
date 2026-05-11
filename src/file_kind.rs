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
