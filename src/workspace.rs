use anyhow::Result;
use dashmap::DashMap;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use tower_lsp::lsp_types::Url;

pub struct WorkspaceIndex {
    /// Each value: subagent names under `<root>/.claude/agents/` — the frontmatter
    /// `name:` (what Claude Code resolves against), falling back to the file stem.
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
            let agents = scan_agent_names(&root.join(".claude").join("agents"))?;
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

    /// Rescan `root`. Builds the new sets first and then swaps them in, so a
    /// concurrent reader never observes an empty index mid-refresh.
    pub fn refresh(&self, root: &Path) -> Result<()> {
        let dot = root.join(".claude");
        let agents = scan_agent_names(&dot.join("agents"))?;
        let skills = scan_skill_dirnames(&dot.join("skills"))?;
        let commands = scan_md_basenames(&dot.join("commands"))?;
        self.subagents.insert(root.to_path_buf(), agents);
        self.skills.insert(root.to_path_buf(), skills);
        self.commands.insert(root.to_path_buf(), commands);
        Ok(())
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

/// Scan a directory, recursively (as Claude Code does), for `*.md` subagent
/// files; return each one's frontmatter `name:`, or the file stem when the file
/// has no usable `name:`.
fn scan_agent_names(dir: &Path) -> Result<HashSet<String>> {
    let mut out = HashSet::new();
    let entries = match std::fs::read_dir(dir) {
        Ok(e) => e,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(out),
        Err(e) => return Err(e.into()),
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            out.extend(scan_agent_names(&path)?);
            continue;
        }
        if path.extension().and_then(|s| s.to_str()) != Some("md") {
            continue;
        }
        let from_frontmatter = std::fs::read_to_string(&path).ok().and_then(|text| {
            crate::frontmatter::parse(&text)?
                .fields
                .into_iter()
                .find(|f| f.name == "name")
                .and_then(|f| f.value.data.as_str().map(str::to_owned))
                .filter(|n| !n.trim().is_empty())
        });
        let name = from_frontmatter
            .or_else(|| path.file_stem().and_then(|s| s.to_str()).map(str::to_owned));
        if let Some(name) = name {
            out.insert(name);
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
