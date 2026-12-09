//! Workspace graph: every agent, skill, command and MCP server a repository
//! defines under its `.claude/` root, with typed reference edges between them.
//!
//! The repository is the source of truth: nothing from `~/.claude`, plugins or
//! `settings.local.json` is read, because a cloud session sees only what is
//! committed. A reference that resolves only outside the repo is reported.
//!
//! The graph is rebuilt from scratch on each analysis (repos hold tens to
//! hundreds of these files); open editor buffers override their on-disk copy.

pub mod publish;
pub mod rules;
pub mod suggest;
pub mod tools;

use crate::frontmatter::{self, Parsed, ParsedField};
use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tools::{normalize_server, parse_list, ToolList};
use tower_lsp::lsp_types::Url;

pub type FileId = usize;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SourceKind {
    Agent,
    Skill,
    Command,
    McpJson,
    Settings,
}

#[derive(Debug)]
pub struct SourceFile {
    pub path: PathBuf,
    pub uri: Url,
    pub text: Arc<str>,
    pub kind: SourceKind,
}

/// A string value with the byte span it came from.
#[derive(Debug, Clone)]
pub struct Spanned {
    pub value: String,
    pub span: Range<usize>,
}

#[derive(Debug)]
pub struct AgentNode {
    pub file: FileId,
    /// Frontmatter `name:`, else the file stem.
    pub name: String,
    pub name_span: Option<Range<usize>>,
    pub tools: Option<ToolList>,
    pub disallowed: Option<ToolList>,
    pub skills: Option<ToolList>,
    pub permission_mode: Option<Spanned>,
    /// `mcpServers` entries that reference an already-configured server by name.
    pub mcp_refs: Vec<Spanned>,
    /// `mcpServers` entries defined inline (server names), plus declared connectors.
    pub mcp_inline: HashSet<String>,
    /// `memory:` set: Claude Code adds Read, Write and Edit to the tool pool.
    pub memory: bool,
}

#[derive(Debug)]
pub struct SkillNode {
    pub file: FileId,
    pub is_command: bool,
    /// Names that invoke it: the directory name (or command stem) and `name:`.
    pub aliases: Vec<String>,
    pub display_name: String,
    pub name_span: Option<Range<usize>>,
    pub allowed: Option<ToolList>,
    pub disallowed: Option<ToolList>,
    pub context_fork: Option<Range<usize>>,
    pub context_span: Option<Range<usize>>,
    pub agent: Option<Spanned>,
    pub disable_model_invocation: bool,
    /// `background: false`: a forked run keeps the full tool set.
    pub foreground: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum NodeId {
    Agent(usize),
    Skill(usize),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Target {
    Node(NodeId),
    /// A built-in subagent or bundled skill shipped with Claude Code.
    Builtin(String),
    Mcp(String),
    Missing(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EdgeKind {
    /// Agent `skills:` entry.
    Preloads,
    /// Skill/command `agent:` (with or without `context: fork`).
    ForksInto,
    /// `Skill(x)` in a tool list.
    RefSkill,
    /// `Agent(x)` in a tool list.
    RefAgent,
    /// `mcp__srv…` in a tool list, or an `mcpServers:` string ref.
    UsesMcp,
}

#[derive(Debug, Clone)]
pub struct Edge {
    pub kind: EdgeKind,
    pub from: NodeId,
    pub name: String,
    pub to: Target,
    pub file: FileId,
    pub span: Range<usize>,
}

#[derive(Debug, Default)]
pub struct Graph {
    pub root: PathBuf,
    pub files: Vec<SourceFile>,
    pub agents: Vec<AgentNode>,
    pub skills: Vec<SkillNode>,
    /// Normalized MCP server names declared in committed config.
    pub mcp_servers: HashSet<String>,
    /// `permissions.allow` from `.claude/settings.json`.
    pub settings_allow: Vec<String>,
    pub edges: Vec<Edge>,
}

/// Parsed text of every file in the graph that failed YAML parsing is skipped
/// silently: the per-document schema pass already reports it.
impl Graph {
    /// Build the graph for `root` (a directory that holds `.claude/`). `overlay`
    /// returns the editor buffer for a path when one is open.
    pub fn build(
        root: &Path,
        overlay: &dyn Fn(&Path) -> Option<String>,
        extra: &[PathBuf],
    ) -> Graph {
        let mut g = Graph {
            root: root.to_path_buf(),
            ..Default::default()
        };
        let dot = root.join(".claude");

        let mut paths: Vec<(PathBuf, SourceKind)> = Vec::new();
        walk_md(&dot.join("agents"), true, &mut |p| {
            paths.push((p, SourceKind::Agent))
        });
        if let Ok(rd) = std::fs::read_dir(dot.join("skills")) {
            for e in rd.flatten() {
                let p = e.path().join("SKILL.md");
                if p.is_file() {
                    paths.push((p, SourceKind::Skill));
                }
            }
        }
        walk_md(&dot.join("commands"), true, &mut |p| {
            paths.push((p, SourceKind::Command))
        });
        for (p, k) in [
            (root.join(".mcp.json"), SourceKind::McpJson),
            (dot.join("settings.json"), SourceKind::Settings),
        ] {
            if p.is_file() {
                paths.push((p, k));
            }
        }
        // Open buffers not yet saved to disk.
        for p in extra {
            if let Some(k) = kind_of(root, p) {
                if !paths.iter().any(|(q, _)| q == p) {
                    paths.push((p.clone(), k));
                }
            }
        }
        paths.sort_by(|a, b| a.0.cmp(&b.0));

        for (path, kind) in paths {
            let Some(text) = overlay(&path).or_else(|| std::fs::read_to_string(&path).ok()) else {
                continue;
            };
            let Ok(uri) = Url::from_file_path(&path) else {
                continue;
            };
            let id = g.files.len();
            g.files.push(SourceFile {
                path: path.clone(),
                uri,
                text: text.into(),
                kind,
            });
            let text = g.files[id].text.clone();
            match kind {
                SourceKind::Agent => g.add_agent(id, &path, &text),
                SourceKind::Skill | SourceKind::Command => g.add_skill(id, &path, &text, kind),
                SourceKind::McpJson => g.add_mcp_json(&text),
                SourceKind::Settings => g.add_settings(&text),
            }
        }
        g.link();
        g
    }

    fn add_agent(&mut self, file: FileId, path: &Path, text: &str) {
        let Some(parsed) = frontmatter::parse(text).filter(|p| p.error.is_none()) else {
            return;
        };
        let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("");
        let name_field = parsed
            .field("name")
            .filter(|f| f.value.data.as_str().is_some_and(|s| !s.trim().is_empty()));
        let list = |n: &str| parsed.field(n).and_then(|f| parse_list(text, &parsed, f));
        let mut mcp_refs = Vec::new();
        let mut mcp_inline = HashSet::new();
        if let Some(f) = parsed.field("mcpServers") {
            collect_mcp_servers(text, &parsed, f, &mut mcp_refs, &mut mcp_inline);
        }
        // A string ref naming a claude.ai connector (`"claude.ai Slack"`) is how an
        // agent declares that it depends on one: connectors live outside the repo
        // by definition, so the declaration itself is what the repo commits to.
        for r in &mcp_refs {
            if r.value.starts_with(CONNECTOR_PREFIX) {
                mcp_inline.insert(r.value.clone());
            }
        }
        self.agents.push(AgentNode {
            file,
            name: name_field
                .and_then(|f| f.value.data.as_str())
                .unwrap_or(stem)
                .to_string(),
            name_span: name_field.map(|f| f.value_span.clone()),
            tools: list("tools"),
            disallowed: list("disallowedTools"),
            skills: list("skills"),
            permission_mode: scalar(&parsed, "permissionMode"),
            mcp_refs,
            mcp_inline,
            memory: parsed.field("memory").is_some(),
        });
    }

    fn add_skill(&mut self, file: FileId, path: &Path, text: &str, kind: SourceKind) {
        let parsed = match frontmatter::parse(text) {
            Some(p) if p.error.is_some() => return,
            p => p,
        };
        let is_command = kind == SourceKind::Command;
        let primary = if is_command {
            path.file_stem().and_then(|s| s.to_str())
        } else {
            path.parent()
                .and_then(|d| d.file_name())
                .and_then(|s| s.to_str())
        }
        .unwrap_or("")
        .to_string();
        let mut aliases = vec![primary.clone()];
        let mut node = SkillNode {
            file,
            is_command,
            aliases: vec![],
            display_name: primary,
            name_span: None,
            allowed: None,
            disallowed: None,
            context_fork: None,
            context_span: None,
            agent: None,
            disable_model_invocation: false,
            foreground: false,
        };
        if let Some(parsed) = parsed {
            if !is_command {
                if let Some(n) = scalar(&parsed, "name").filter(|n| !n.value.trim().is_empty()) {
                    if !aliases.iter().any(|a| a.eq_ignore_ascii_case(&n.value)) {
                        aliases.push(n.value.clone());
                    }
                    node.display_name = n.value;
                    node.name_span = Some(n.span);
                }
            }
            let list = |n: &str| parsed.field(n).and_then(|f| parse_list(text, &parsed, f));
            node.allowed = list("allowed-tools");
            node.disallowed = list("disallowed-tools");
            if let Some(c) = scalar(&parsed, "context") {
                node.context_span = Some(c.span.clone());
                if c.value == "fork" {
                    node.context_fork = Some(c.span);
                }
            }
            node.agent = scalar(&parsed, "agent");
            node.disable_model_invocation = parsed
                .field("disable-model-invocation")
                .is_some_and(|f| truthy(f) == Some(true));
            node.foreground = parsed
                .field("background")
                .is_some_and(|f| truthy(f) == Some(false));
        }
        node.aliases = aliases;
        self.skills.push(node);
    }

    fn add_mcp_json(&mut self, text: &str) {
        if let Ok(v) = serde_json::from_str::<serde_json::Value>(text) {
            if let Some(m) = v.get("mcpServers").and_then(|m| m.as_object()) {
                self.mcp_servers
                    .extend(m.keys().map(|k| normalize_server(k)));
            }
        }
    }

    fn add_settings(&mut self, text: &str) {
        let Ok(v) = serde_json::from_str::<serde_json::Value>(text) else {
            return;
        };
        if let Some(m) = v.get("mcpServers").and_then(|m| m.as_object()) {
            self.mcp_servers
                .extend(m.keys().map(|k| normalize_server(k)));
        }
        if let Some(a) = v.pointer("/permissions/allow").and_then(|a| a.as_array()) {
            self.settings_allow
                .extend(a.iter().filter_map(|s| s.as_str().map(str::to_owned)));
        }
    }

    /// Resolve every reference into an edge.
    fn link(&mut self) {
        let mut edges = Vec::new();
        for (i, a) in self.agents.iter().enumerate() {
            let from = NodeId::Agent(i);
            if let Some(skills) = &a.skills {
                for e in &skills.entries {
                    edges.push(Edge {
                        kind: EdgeKind::Preloads,
                        from,
                        name: e.raw.clone(),
                        to: self.resolve_skill(&e.raw),
                        file: a.file,
                        span: e.span.clone(),
                    });
                }
            }
            for list in [&a.tools, &a.disallowed].into_iter().flatten() {
                self.tool_edges(from, a.file, list, Some(a), &mut edges);
            }
            for r in &a.mcp_refs {
                edges.push(Edge {
                    kind: EdgeKind::UsesMcp,
                    from,
                    name: r.value.clone(),
                    to: self.resolve_mcp(&r.value, Some(a)),
                    file: a.file,
                    span: r.span.clone(),
                });
            }
        }
        for (i, s) in self.skills.iter().enumerate() {
            let from = NodeId::Skill(i);
            if let Some(ag) = &s.agent {
                edges.push(Edge {
                    kind: EdgeKind::ForksInto,
                    from,
                    name: ag.value.clone(),
                    to: self.resolve_agent(&ag.value),
                    file: s.file,
                    span: ag.span.clone(),
                });
            }
            for list in [&s.allowed, &s.disallowed].into_iter().flatten() {
                self.tool_edges(from, s.file, list, None, &mut edges);
            }
        }
        self.edges = edges;
    }

    fn tool_edges(
        &self,
        from: NodeId,
        file: FileId,
        list: &ToolList,
        agent: Option<&AgentNode>,
        out: &mut Vec<Edge>,
    ) {
        for e in &list.entries {
            match e.base.as_str() {
                "Skill" | "Agent" => {
                    let Some(spec) = &e.spec else { continue };
                    // `Agent(a, b)` lists several types; `Skill(name *)` takes args.
                    let names: Vec<&str> = if e.base == "Agent" {
                        spec.split(',').map(str::trim).collect()
                    } else {
                        vec![spec
                            .split(|c: char| c.is_whitespace() || c == ':')
                            .next()
                            .unwrap_or("")]
                    };
                    let inner_off = e.raw.find('(').map(|i| i + 1).unwrap_or(0);
                    for n in names {
                        if n.is_empty() || n.contains('*') {
                            continue;
                        }
                        let rel = e.raw[inner_off..].find(n).map(|i| i + inner_off);
                        let span = rel
                            .map(|r| e.span.start + r..e.span.start + r + n.len())
                            .unwrap_or_else(|| e.span.clone());
                        let (kind, to) = if e.base == "Skill" {
                            (EdgeKind::RefSkill, self.resolve_skill(n))
                        } else {
                            (EdgeKind::RefAgent, self.resolve_agent(n))
                        };
                        out.push(Edge {
                            kind,
                            from,
                            name: n.to_string(),
                            to,
                            file,
                            span,
                        });
                    }
                }
                _ => {
                    if let Some(server) = e.mcp_server() {
                        let start = e.span.start + "mcp__".len();
                        out.push(Edge {
                            kind: EdgeKind::UsesMcp,
                            from,
                            name: server.to_string(),
                            to: self.resolve_mcp(server, agent),
                            file,
                            span: start..start + server.len(),
                        });
                    }
                }
            }
        }
    }

    pub fn resolve_skill(&self, name: &str) -> Target {
        let hit = self
            .skills
            .iter()
            .position(|s| s.aliases.iter().any(|a| a.eq_ignore_ascii_case(name)));
        match hit {
            Some(i) => Target::Node(NodeId::Skill(i)),
            None if BUNDLED_SKILLS.contains(&name) => Target::Builtin(name.to_string()),
            None => Target::Missing(name.to_string()),
        }
    }

    pub fn resolve_agent(&self, name: &str) -> Target {
        match self.agents.iter().position(|a| a.name == name) {
            Some(i) => Target::Node(NodeId::Agent(i)),
            None if crate::schema::agent::BUILTIN_AGENTS.contains(&name) => {
                Target::Builtin(name.to_string())
            }
            None => Target::Missing(name.to_string()),
        }
    }

    fn resolve_mcp(&self, server: &str, agent: Option<&AgentNode>) -> Target {
        let n = normalize_server(server);
        let declared = self.mcp_servers.contains(&n)
            || agent.is_some_and(|a| a.mcp_inline.iter().any(|s| normalize_server(s) == n));
        if declared {
            Target::Mcp(n)
        } else {
            Target::Missing(server.to_string())
        }
    }

    /// Every skill alias and agent name, for did-you-mean.
    pub fn skill_names(&self) -> Vec<String> {
        let mut v: Vec<String> = self
            .skills
            .iter()
            .flat_map(|s| s.aliases.iter().cloned())
            .chain(BUNDLED_SKILLS.iter().map(|s| s.to_string()))
            .collect();
        v.sort();
        v.dedup();
        v
    }

    pub fn agent_names(&self) -> Vec<String> {
        let mut v: Vec<String> = self
            .agents
            .iter()
            .map(|a| a.name.clone())
            .chain(
                crate::schema::agent::BUILTIN_AGENTS
                    .iter()
                    .map(|s| s.to_string()),
            )
            .collect();
        v.sort();
        v.dedup();
        v
    }

    pub fn file_of(&self, id: NodeId) -> FileId {
        match id {
            NodeId::Agent(i) => self.agents[i].file,
            NodeId::Skill(i) => self.skills[i].file,
        }
    }
}

/// Display-name prefix of claude.ai connectors in Claude Code (`claude.ai Slack`,
/// tools `mcp__claude_ai_Slack__…`).
pub const CONNECTOR_PREFIX: &str = "claude.ai ";

/// Bundled skills ship inside Claude Code, so they resolve in every session.
/// Source: https://code.claude.com/docs/en/commands (entries marked **Skill**).
pub const BUNDLED_SKILLS: &[&str] = &[
    "artifact-capabilities",
    "artifact-diagramming",
    "batch",
    "claude-api",
    "claude-approvals",
    "claude-in-chrome",
    "code-review",
    "dataviz",
    "debug",
    "design",
    "design-sync",
    "doctor",
    "fewer-permission-prompts",
    "loop",
    "motion",
    "run",
    "run-skill-generator",
    "ship",
    "simplify",
    "slides",
    "steward",
    "update-config",
    "verify",
    "whiteboard",
    "workflow-authoring",
];

/// Bundled skills Claude can't invoke on its own, so they can't be preloaded.
pub const BUNDLED_NOT_PRELOADABLE: &[&str] = &["verify"];

fn kind_of(root: &Path, p: &Path) -> Option<SourceKind> {
    let rel = p.strip_prefix(root.join(".claude")).ok()?;
    let mut comps = rel
        .components()
        .map(|c| c.as_os_str().to_str().unwrap_or(""));
    let first = comps.next()?;
    let rest: Vec<&str> = comps.collect();
    let md = p.extension().and_then(|e| e.to_str()) == Some("md");
    match first {
        "agents" if md => Some(SourceKind::Agent),
        "commands" if md => Some(SourceKind::Command),
        "skills" if rest.len() == 2 && rest[1] == "SKILL.md" => Some(SourceKind::Skill),
        _ => None,
    }
}

fn walk_md(dir: &Path, recursive: bool, f: &mut dyn FnMut(PathBuf)) {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    for e in rd.flatten() {
        let p = e.path();
        if p.is_dir() {
            if recursive {
                walk_md(&p, recursive, f);
            }
        } else if p.extension().and_then(|s| s.to_str()) == Some("md") {
            f(p);
        }
    }
}

fn scalar(parsed: &Parsed, name: &str) -> Option<Spanned> {
    let f = parsed.field(name)?;
    Some(Spanned {
        value: f.value.data.as_str()?.to_string(),
        span: f.value_span.clone(),
    })
}

/// YAML 1.1-style booleans, as skills accept them.
fn truthy(f: &ParsedField) -> Option<bool> {
    if let Some(b) = f.value.data.as_bool() {
        return Some(b);
    }
    if let Some(i) = f.value.data.as_integer() {
        return Some(i != 0);
    }
    match f.value.data.as_str()?.to_ascii_lowercase().as_str() {
        "true" | "yes" | "on" | "1" => Some(true),
        "false" | "no" | "off" | "0" => Some(false),
        _ => None,
    }
}

fn collect_mcp_servers(
    text: &str,
    parsed: &Parsed,
    f: &ParsedField,
    refs: &mut Vec<Spanned>,
    inline: &mut HashSet<String>,
) {
    fn inline_names(node: &saphyr::MarkedYaml<'_>, inline: &mut HashSet<String>) {
        if let Some(m) = node.data.as_mapping() {
            for (k, _) in m.iter() {
                if let Some(s) = k.data.as_str() {
                    inline.insert(s.to_string());
                }
            }
        }
    }
    if f.value.data.is_mapping() {
        inline_names(&f.value, inline);
    } else if let Some(seq) = f.value.data.as_vec() {
        for item in seq {
            if let Some(s) = item.data.as_str() {
                refs.push(Spanned {
                    value: s.to_string(),
                    span: parsed.span_of(text, item),
                });
            } else {
                inline_names(item, inline);
            }
        }
    }
}

/// Group helper used by rules.
pub fn group_by<K: std::hash::Hash + Eq, T>(
    items: impl Iterator<Item = (K, T)>,
) -> HashMap<K, Vec<T>> {
    let mut m: HashMap<K, Vec<T>> = HashMap::new();
    for (k, v) in items {
        m.entry(k).or_default().push(v);
    }
    m
}
