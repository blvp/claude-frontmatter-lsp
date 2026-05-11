use anyhow::Result;
use dashmap::DashMap;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use tower_lsp::lsp_types::Url;

pub struct WorkspaceIndex {
    /// Each value: names of `.md` files under `<root>/.claude/agents/`.
    subagents: DashMap<PathBuf, HashSet<String>>,
    skills: DashMap<PathBuf, HashSet<String>>,
    commands: DashMap<PathBuf, HashSet<String>>,
}

impl WorkspaceIndex {
    pub fn new() -> Self {
        Self {
            subagents: DashMap::new(),
            skills: DashMap::new(),
            commands: DashMap::new(),
        }
    }

    /// Ensure the given workspace root has been indexed. Idempotent.
    pub fn ensure_indexed(&self, root: &Path) -> Result<()> {
        if !self.subagents.contains_key(root) {
            let agents = scan_md_basenames(&root.join(".claude").join("agents"))?;
            self.subagents.insert(root.to_path_buf(), agents);
        }
        if !self.skills.contains_key(root) {
            let skills = scan_skill_dirnames(&root.join(".claude").join("skills"))?;
            self.skills.insert(root.to_path_buf(), skills);
        }
        if !self.commands.contains_key(root) {
            let commands = scan_md_basenames(&root.join(".claude").join("commands"))?;
            self.commands.insert(root.to_path_buf(), commands);
        }
        Ok(())
    }

    #[allow(dead_code)] // part of public API; used in tests and future watchdog support
    pub fn refresh(&self, root: &Path) -> Result<()> {
        self.subagents.remove(root);
        self.skills.remove(root);
        self.commands.remove(root);
        self.ensure_indexed(root)
    }

    pub fn subagents(&self, root: &Path) -> Vec<String> {
        self.subagents
            .get(root)
            .map(|s| s.iter().cloned().collect())
            .unwrap_or_default()
    }

    pub fn skills(&self, root: &Path) -> Vec<String> {
        self.skills
            .get(root)
            .map(|s| s.iter().cloned().collect())
            .unwrap_or_default()
    }
}

impl Default for WorkspaceIndex {
    fn default() -> Self {
        Self::new()
    }
}

/// Walk ancestors of the file URI looking for a directory that contains `.claude/`.
pub fn find_workspace_root(uri: &Url) -> Option<PathBuf> {
    let path = uri.to_file_path().ok()?;
    let mut cur = path.parent()?.to_path_buf();
    loop {
        if cur.join(".claude").is_dir() {
            return Some(cur);
        }
        if !cur.pop() {
            break;
        }
    }
    None
}

/// Scan a directory for `*.md` files; return the stem of each.
fn scan_md_basenames(dir: &Path) -> Result<HashSet<String>> {
    let mut out = HashSet::new();
    let entries = match std::fs::read_dir(dir) {
        Ok(e) => e,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(out),
        Err(e) => return Err(e.into()),
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|s| s.to_str()) == Some("md") {
            if let Some(stem) = path.file_stem().and_then(|s| s.to_str()) {
                out.insert(stem.to_string());
            }
        }
    }
    Ok(out)
}

/// Scan a directory for subdirectories containing `SKILL.md`; return the dir name.
fn scan_skill_dirnames(dir: &Path) -> Result<HashSet<String>> {
    let mut out = HashSet::new();
    let entries = match std::fs::read_dir(dir) {
        Ok(e) => e,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(out),
        Err(e) => return Err(e.into()),
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() && path.join("SKILL.md").is_file() {
            if let Some(name) = path.file_name().and_then(|s| s.to_str()) {
                out.insert(name.to_string());
            }
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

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
}
