//! Rule engine over the workspace [`Graph`]. Each rule has a stable code
//! (`CFL1xx` unresolved references, `CFL2xx` capability mismatches), a slug,
//! and a default severity the user can override or turn off.

use super::tools::{normalize_server, ListShape, ToolEntry, ToolList};
use super::{
    suggest::did_you_mean, AgentNode, EdgeKind, FileId, Graph, NodeId, SkillNode, Target,
    BUNDLED_NOT_PRELOADABLE,
};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::ops::Range;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Rule {
    UnresolvedSkill,
    UnresolvedAgent,
    AgentWithoutFork,
    UnresolvedToolRef,
    UnresolvedMcpServer,
    DuplicateName,
    CommandShadowed,
    OverridesBuiltin,
    PreloadNotInvocable,
    TooManyPreloads,
    AgentTypeListIgnored,
    ToolGap,
    DisallowedCancels,
    ToolAllowedAndDenied,
    SpecifierRemovesTool,
    PermissionModeConflict,
    BackgroundForkToolGap,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Severity {
    Error,
    Warning,
    Info,
    Hint,
}

impl Rule {
    pub const ALL: &'static [Rule] = &[
        Rule::UnresolvedSkill,
        Rule::UnresolvedAgent,
        Rule::AgentWithoutFork,
        Rule::UnresolvedToolRef,
        Rule::UnresolvedMcpServer,
        Rule::DuplicateName,
        Rule::CommandShadowed,
        Rule::OverridesBuiltin,
        Rule::PreloadNotInvocable,
        Rule::TooManyPreloads,
        Rule::AgentTypeListIgnored,
        Rule::ToolGap,
        Rule::DisallowedCancels,
        Rule::ToolAllowedAndDenied,
        Rule::SpecifierRemovesTool,
        Rule::PermissionModeConflict,
        Rule::BackgroundForkToolGap,
    ];

    pub fn code(self) -> &'static str {
        match self {
            Rule::UnresolvedSkill => "CFL101",
            Rule::UnresolvedAgent => "CFL102",
            Rule::AgentWithoutFork => "CFL103",
            Rule::UnresolvedToolRef => "CFL104",
            Rule::UnresolvedMcpServer => "CFL105",
            Rule::DuplicateName => "CFL106",
            Rule::CommandShadowed => "CFL107",
            Rule::OverridesBuiltin => "CFL108",
            Rule::PreloadNotInvocable => "CFL109",
            Rule::TooManyPreloads => "CFL110",
            Rule::AgentTypeListIgnored => "CFL111",
            Rule::ToolGap => "CFL201",
            Rule::DisallowedCancels => "CFL202",
            Rule::ToolAllowedAndDenied => "CFL203",
            Rule::SpecifierRemovesTool => "CFL204",
            Rule::PermissionModeConflict => "CFL205",
            Rule::BackgroundForkToolGap => "CFL206",
        }
    }

    pub fn slug(self) -> &'static str {
        match self {
            Rule::UnresolvedSkill => "unresolved-skill",
            Rule::UnresolvedAgent => "unresolved-agent",
            Rule::AgentWithoutFork => "agent-without-fork",
            Rule::UnresolvedToolRef => "unresolved-tool-ref",
            Rule::UnresolvedMcpServer => "unresolved-mcp-server",
            Rule::DuplicateName => "duplicate-name",
            Rule::CommandShadowed => "command-shadowed",
            Rule::OverridesBuiltin => "overrides-builtin",
            Rule::PreloadNotInvocable => "preload-not-invocable",
            Rule::TooManyPreloads => "too-many-preloads",
            Rule::AgentTypeListIgnored => "agent-type-list-ignored",
            Rule::ToolGap => "tool-gap",
            Rule::DisallowedCancels => "disallowed-cancels",
            Rule::ToolAllowedAndDenied => "tool-allowed-and-denied",
            Rule::SpecifierRemovesTool => "specifier-removes-tool",
            Rule::PermissionModeConflict => "permission-mode-conflict",
            Rule::BackgroundForkToolGap => "background-fork-tool-gap",
        }
    }

    pub fn default_severity(self) -> Severity {
        match self {
            Rule::PreloadNotInvocable => Severity::Error,
            Rule::OverridesBuiltin => Severity::Hint,
            Rule::AgentTypeListIgnored => Severity::Info,
            _ => Severity::Warning,
        }
    }

    pub fn from_key(key: &str) -> Option<Rule> {
        Rule::ALL
            .iter()
            .copied()
            .find(|r| r.code().eq_ignore_ascii_case(key) || r.slug() == key)
    }
}

/// An edit offered as a quick fix.
#[derive(Debug, Clone, PartialEq)]
pub struct Fix {
    pub title: String,
    pub file: FileId,
    pub span: Range<usize>,
    pub new_text: String,
}

#[derive(Debug, Clone)]
pub struct Finding {
    pub rule: Rule,
    pub file: FileId,
    pub span: Range<usize>,
    pub message: String,
    /// Overrides the rule's default severity (when the user hasn't).
    pub severity: Option<Severity>,
    pub fixes: Vec<Fix>,
    pub related: Vec<(FileId, Range<usize>, String)>,
}

impl Finding {
    fn new(rule: Rule, file: FileId, span: Range<usize>, message: String) -> Self {
        Self {
            rule,
            file,
            span,
            message,
            severity: None,
            fixes: vec![],
            related: vec![],
        }
    }
}

#[derive(Debug, Default, Clone)]
pub struct Options {
    /// MCP servers that exist outside the repo on purpose (e.g. claude.ai connectors).
    pub external_mcp_servers: Vec<String>,
}

/// Subagents never get these, whatever `tools` says.
/// https://code.claude.com/docs/en/sub-agents#available-tools
const SUBAGENT_EXCLUDED: &[&str] = &[
    "AskUserQuestion",
    "EndConversation",
    "EnterPlanMode",
    "propose_skills",
    "ScheduleWakeup",
    "WaitForMcpServers",
    "Workflow",
];

/// The built-in tools a background subagent keeps (plus every MCP tool).
const BACKGROUND_TOOLS: &[&str] = &[
    "Agent",
    "Read",
    "Grep",
    "Glob",
    "LSP",
    "Bash",
    "PowerShell",
    "Edit",
    "Write",
    "NotebookEdit",
    "WebFetch",
    "WebSearch",
    "TodoWrite",
    "Skill",
    "ToolSearch",
    "EnterWorktree",
    "ExitWorktree",
    "Monitor",
    "TaskStop",
    "SendMessage",
    "Artifact",
    "ListPlugins",
    "ListSkills",
    "SearchPlugins",
    "SearchSkills",
    "REPL",
    "SubagentHandback",
];

/// Tools that edit files: plan mode won't run them.
const WRITE_TOOLS: &[&str] = &["Edit", "Write", "NotebookEdit"];

/// Tools whose calls prompt for permission unless allowed.
fn prompts(tool: &str) -> bool {
    matches!(
        tool,
        "Bash" | "PowerShell" | "Edit" | "Write" | "NotebookEdit" | "WebFetch"
    ) || tool.starts_with("mcp__")
}

pub fn run(g: &Graph, opts: &Options) -> Vec<Finding> {
    let mut out = Vec::new();
    unresolved(g, opts, &mut out);
    names(g, &mut out);
    preload_limits(g, &mut out);
    agent_tool_lists(g, &mut out);
    capability(g, &mut out);
    background_forks(g, &mut out);
    out
}

// ---------------------------------------------------------------------------
// Tier 1
// ---------------------------------------------------------------------------

fn replace_fixes(file: FileId, span: &Range<usize>, names: Vec<String>) -> Vec<Fix> {
    names
        .into_iter()
        .map(|n| Fix {
            title: format!("Change to `{n}`"),
            file,
            span: span.clone(),
            new_text: n,
        })
        .collect()
}

fn hint(names: &[String]) -> String {
    match names {
        [] => String::new(),
        [one] => format!(". Did you mean `{one}`?"),
        many => format!(
            ". Did you mean one of {}?",
            many.iter()
                .map(|n| format!("`{n}`"))
                .collect::<Vec<_>>()
                .join(", ")
        ),
    }
}

fn unresolved(g: &Graph, opts: &Options, out: &mut Vec<Finding>) {
    let skills = g.skill_names();
    let agents = g.agent_names();
    let external: HashSet<String> = opts
        .external_mcp_servers
        .iter()
        .map(|s| normalize_server(s))
        .collect();
    let mut servers: Vec<String> = g.mcp_servers.iter().cloned().collect();
    servers.sort();

    for e in &g.edges {
        let Target::Missing(name) = &e.to else {
            continue;
        };
        let (rule, msg, candidates) = match e.kind {
            EdgeKind::Preloads => (
                Rule::UnresolvedSkill,
                format!("Skill `{name}` isn't defined in this repository (`.claude/skills/` or `.claude/commands/`), so sessions that only see the repo can't preload it"),
                &skills,
            ),
            EdgeKind::ForksInto => (
                Rule::UnresolvedAgent,
                format!("Unknown subagent `{name}`: not a built-in and not defined in this repository's `.claude/agents/`"),
                &agents,
            ),
            EdgeKind::RefSkill => (
                Rule::UnresolvedToolRef,
                format!("`Skill({name})` names a skill that isn't defined in this repository"),
                &skills,
            ),
            EdgeKind::RefAgent => (
                Rule::UnresolvedToolRef,
                format!("`Agent({name})` names a subagent that isn't a built-in or defined in this repository"),
                &agents,
            ),
            EdgeKind::UsesMcp => {
                if external.contains(&normalize_server(name)) {
                    continue;
                }
                (
                    Rule::UnresolvedMcpServer,
                    format!("MCP server `{name}` isn't declared in `.mcp.json`, `.claude/settings.json`, or this agent's inline `mcpServers`"),
                    &servers,
                )
            }
        };
        let sugg = did_you_mean(name, candidates);
        let mut f = Finding::new(
            rule,
            e.file,
            e.span.clone(),
            format!("{msg}{}", hint(&sugg)),
        );
        f.fixes = replace_fixes(e.file, &e.span, sugg);
        out.push(f);
    }

    // `agent:` without `context: fork` does nothing.
    for s in &g.skills {
        if let (Some(ag), None) = (&s.agent, &s.context_fork) {
            let text = &g.files[s.file].text;
            let line_start = text[..ag.span.start].rfind('\n').map_or(0, |i| i + 1);
            let mut f = Finding::new(
                Rule::AgentWithoutFork,
                s.file,
                ag.span.clone(),
                "`agent` only takes effect with `context: fork`; without it the skill runs inline and this field is ignored".into(),
            );
            if s.context_span.is_none() {
                f.fixes.push(Fix {
                    title: "Add `context: fork`".into(),
                    file: s.file,
                    span: line_start..line_start,
                    new_text: "context: fork\n".into(),
                });
            }
            out.push(f);
        }
    }

    // Preloading a skill Claude can't invoke.
    for e in &g.edges {
        if e.kind != EdgeKind::Preloads {
            continue;
        }
        let blocked = match &e.to {
            Target::Node(NodeId::Skill(i)) => g.skills[*i].disable_model_invocation,
            Target::Builtin(n) => BUNDLED_NOT_PRELOADABLE.contains(&n.as_str()),
            _ => false,
        };
        if blocked {
            out.push(Finding::new(
                Rule::PreloadNotInvocable,
                e.file,
                e.span.clone(),
                format!("Skill `{}` sets `disable-model-invocation: true`, so it can't be preloaded into a subagent", e.name),
            ));
        }
    }
}

fn names(g: &Graph, out: &mut Vec<Finding>) {
    let fence = 0..3;
    // Agents: identity is `name`; duplicates load only one.
    let mut by_name: BTreeMap<&str, Vec<&AgentNode>> = BTreeMap::new();
    for a in &g.agents {
        by_name.entry(a.name.as_str()).or_default().push(a);
    }
    for (name, group) in &by_name {
        if group.len() > 1 {
            for a in group {
                let others: Vec<&&AgentNode> = group.iter().filter(|b| b.file != a.file).collect();
                let span = a.name_span.clone().unwrap_or(fence.clone());
                let mut f = Finding::new(
                    Rule::DuplicateName,
                    a.file,
                    span,
                    format!(
                        "Subagent name `{name}` is also defined in {}; Claude Code loads only one of them",
                        others
                            .iter()
                            .map(|b| format!("`{}`", rel(g, b.file)))
                            .collect::<Vec<_>>()
                            .join(", ")
                    ),
                );
                f.severity = Some(Severity::Error);
                f.related = others
                    .iter()
                    .map(|b| {
                        (
                            b.file,
                            b.name_span.clone().unwrap_or(fence.clone()),
                            "also defined here".into(),
                        )
                    })
                    .collect();
                out.push(f);
            }
        }
        if crate::schema::agent::BUILTIN_AGENTS.contains(name) {
            for a in group {
                out.push(Finding::new(
                    Rule::OverridesBuiltin,
                    a.file,
                    a.name_span.clone().unwrap_or(fence.clone()),
                    format!("Overrides the built-in `{name}` subagent for this project"),
                ));
            }
        }
    }

    // Skills: any alias shared (case-insensitively) between two skill directories.
    let mut by_alias: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    for (i, s) in g.skills.iter().enumerate().filter(|(_, s)| !s.is_command) {
        for a in &s.aliases {
            by_alias.entry(a.to_lowercase()).or_default().push(i);
        }
    }
    let mut reported: HashSet<usize> = HashSet::new();
    for (alias, idx) in &by_alias {
        if idx.len() < 2 {
            continue;
        }
        for &i in idx {
            if !reported.insert(i) {
                continue;
            }
            let s = &g.skills[i];
            let others: Vec<usize> = idx.iter().copied().filter(|&j| j != i).collect();
            let mut f = Finding::new(
                Rule::DuplicateName,
                s.file,
                s.name_span.clone().unwrap_or(fence.clone()),
                format!(
                    "Skill name `{alias}` is also used by {}; `/{alias}` runs only one of them",
                    others
                        .iter()
                        .map(|&j| format!("`{}`", rel(g, g.skills[j].file)))
                        .collect::<Vec<_>>()
                        .join(", ")
                ),
            );
            f.related = others
                .iter()
                .map(|&j| (g.skills[j].file, fence.clone(), "also defined here".into()))
                .collect();
            out.push(f);
        }
    }

    // Commands shadowed by a skill of the same name.
    for c in g.skills.iter().filter(|s| s.is_command) {
        let name = c.aliases[0].to_lowercase();
        if let Some(idx) = by_alias.get(&name) {
            let s = &g.skills[idx[0]];
            let mut f = Finding::new(
                Rule::CommandShadowed,
                c.file,
                if g.files[c.file].text.starts_with("---") {
                    fence.clone()
                } else {
                    0..0
                },
                format!(
                    "Skill `{}` has the same name, so `/{name}` runs the skill and this command never does",
                    rel(g, s.file)
                ),
            );
            f.related = vec![(s.file, fence.clone(), "the skill that wins".into())];
            out.push(f);
        }
    }
}

fn preload_limits(g: &Graph, out: &mut Vec<Finding>) {
    for a in &g.agents {
        let Some(skills) = &a.skills else { continue };
        let mut seen = HashSet::new();
        for e in &skills.entries {
            if seen.insert(e.raw.as_str()) && seen.len() > 32 {
                out.push(Finding::new(
                    Rule::TooManyPreloads,
                    a.file,
                    e.span.clone(),
                    format!(
                        "Only the first 32 distinct skills are preloaded; `{}` is dropped",
                        e.raw
                    ),
                ));
            }
        }
    }
}

fn agent_tool_lists(g: &Graph, out: &mut Vec<Finding>) {
    for a in &g.agents {
        if let Some(tools) = &a.tools {
            for e in &tools.entries {
                if e.base == "Agent" && e.spec.is_some() {
                    out.push(Finding::new(
                        Rule::AgentTypeListIgnored,
                        a.file,
                        e.span.clone(),
                        "The `Agent(...)` type list only applies when this agent runs as the main thread (`claude --agent`); as a subagent it can spawn any type".into(),
                    ));
                }
            }
        }
        let Some(dis) = &a.disallowed else { continue };
        for e in &dis.entries {
            if let Some(spec) = &e.spec {
                if e.base != "Agent" {
                    out.push(Finding::new(
                        Rule::SpecifierRemovesTool,
                        a.file,
                        e.span.clone(),
                        format!(
                            "`{}` removes the whole `{}` tool, not only `{spec}`; to block just those calls, add a deny rule to `permissions.deny` in settings",
                            e.raw, e.base
                        ),
                    ));
                }
            }
            if let Some(t) = a
                .tools
                .as_ref()
                .and_then(|t| t.entries.iter().find(|t| e.covers(&t.base)))
            {
                let mut f = Finding::new(
                    Rule::ToolAllowedAndDenied,
                    a.file,
                    t.span.clone(),
                    format!(
                        "`{}` is also in `disallowedTools`, which wins: the tool is removed",
                        t.raw
                    ),
                );
                f.related = vec![(a.file, e.span.clone(), "removed here".into())];
                out.push(f);
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Tier 2
// ---------------------------------------------------------------------------

enum Avail<'a> {
    Granted,
    NotInTools,
    Disallowed(&'a ToolEntry),
    Excluded,
}

fn avail<'a>(a: &'a AgentNode, tool: &str) -> Avail<'a> {
    let plan = a
        .permission_mode
        .as_ref()
        .is_some_and(|p| p.value == "plan");
    if SUBAGENT_EXCLUDED.contains(&tool) || (tool == "ExitPlanMode" && !plan) {
        return Avail::Excluded;
    }
    if let Some(e) = a.disallowed.as_ref().and_then(|d| d.covers(tool)) {
        return Avail::Disallowed(e);
    }
    let memory_grant = a.memory && matches!(tool, "Read" | "Write" | "Edit");
    match &a.tools {
        Some(t) if t.covers(tool).is_none() && !memory_grant => Avail::NotInTools,
        _ => Avail::Granted,
    }
}

/// The tools a skill relies on: the bases of its `allowed-tools`, deduplicated.
fn needs(s: &SkillNode) -> Vec<String> {
    let mut v: Vec<String> = Vec::new();
    for e in s.allowed.iter().flat_map(|l| l.entries.iter()) {
        if !v.contains(&e.base) {
            v.push(e.base.clone());
        }
    }
    v
}

fn ticks(v: &[String]) -> String {
    v.iter()
        .map(|t| format!("`{t}`"))
        .collect::<Vec<_>>()
        .join(", ")
}

/// Where a skill meets an agent: a `skills:` entry in the agent file, or the
/// `agent:` value in a forked skill.
struct Host<'a> {
    agent: &'a AgentNode,
    skill: &'a SkillNode,
    file: FileId,
    span: Range<usize>,
    preload: bool,
}

fn hosts(g: &Graph) -> Vec<Host<'_>> {
    let mut v = Vec::new();
    for e in &g.edges {
        match (e.kind, &e.from, &e.to) {
            (EdgeKind::Preloads, NodeId::Agent(a), Target::Node(NodeId::Skill(s))) => {
                v.push(Host {
                    agent: &g.agents[*a],
                    skill: &g.skills[*s],
                    file: e.file,
                    span: e.span.clone(),
                    preload: true,
                })
            }
            (EdgeKind::ForksInto, NodeId::Skill(s), Target::Node(NodeId::Agent(a)))
                if g.skills[*s].context_fork.is_some() =>
            {
                v.push(Host {
                    agent: &g.agents[*a],
                    skill: &g.skills[*s],
                    file: e.file,
                    span: e.span.clone(),
                    preload: false,
                })
            }
            _ => {}
        }
    }
    v
}

fn capability(g: &Graph, out: &mut Vec<Finding>) {
    let allow: Vec<ToolEntry> = g
        .settings_allow
        .iter()
        .map(|r| ToolEntry::parse_rule(r))
        .collect();
    for h in hosts(g) {
        let need = needs(h.skill);
        if need.is_empty() {
            continue;
        }
        let sname = &h.skill.display_name;
        let aname = &h.agent.name;
        let who = if h.preload {
            format!("Preloaded skill `{sname}`")
        } else {
            format!("This skill forks into `{aname}`, which")
        };

        let mut missing = Vec::new();
        let mut excluded = Vec::new();
        for t in &need {
            match avail(h.agent, t) {
                Avail::Granted => {}
                Avail::NotInTools => missing.push(t.clone()),
                Avail::Excluded => excluded.push(t.clone()),
                Avail::Disallowed(entry) => {
                    // Report next to the entry that removes it when it's in the same file.
                    let (file, span) = if h.preload {
                        (h.agent.file, entry.span.clone())
                    } else {
                        (h.file, h.span.clone())
                    };
                    let mut f = Finding::new(
                        Rule::DisallowedCancels,
                        file,
                        span,
                        format!(
                            "`disallowedTools` entry `{}` removes `{t}`, which skill `{sname}` pre-approves in `allowed-tools`",
                            entry.raw
                        ),
                    );
                    f.related = vec![(
                        h.file,
                        h.span.clone(),
                        format!("`{sname}` runs in `{aname}` here"),
                    )];
                    out.push(f);
                }
            }
        }
        if !missing.is_empty() {
            let msg = if h.preload {
                format!("{who} pre-approves {}, but this agent's `tools` doesn't grant them, so the subagent can't call them", ticks(&missing))
            } else {
                format!(
                    "{who} doesn't grant {} in its `tools`, though this skill pre-approves them",
                    ticks(&missing)
                )
            };
            let mut f = Finding::new(Rule::ToolGap, h.file, h.span.clone(), msg);
            if let Some(fix) = add_tools_fix(g, h.agent, &missing) {
                f.fixes.push(fix);
            }
            out.push(f);
        }
        if !excluded.is_empty() {
            out.push(Finding::new(
                Rule::ToolGap,
                h.file,
                h.span.clone(),
                format!(
                    "Skill `{sname}` pre-approves {}, which subagents never get",
                    ticks(&excluded)
                ),
            ));
        }

        // permissionMode vs what the skill needs.
        let Some(pm) = &h.agent.permission_mode else {
            continue;
        };
        let (file, span) = if h.preload {
            (h.agent.file, pm.span.clone())
        } else {
            (h.file, h.span.clone())
        };
        match pm.value.as_str() {
            "plan" => {
                let w: Vec<String> = need
                    .iter()
                    .filter(|t| WRITE_TOOLS.contains(&t.as_str()))
                    .cloned()
                    .collect();
                if !w.is_empty() {
                    out.push(Finding::new(
                        Rule::PermissionModeConflict,
                        file,
                        span,
                        format!("`{aname}` runs in `plan` mode, which doesn't edit files, but skill `{sname}` pre-approves {}", ticks(&w)),
                    ));
                }
            }
            "dontAsk" => {
                let raw: Vec<&str> = h
                    .skill
                    .allowed
                    .iter()
                    .flat_map(|l| l.entries.iter())
                    .filter(|e| prompts(&e.base))
                    .filter(|e| {
                        !allow
                            .iter()
                            .any(|r| r.raw == e.raw || (r.spec.is_none() && r.covers(&e.base)))
                    })
                    .map(|e| e.raw.as_str())
                    .collect();
                if !raw.is_empty() {
                    let mut f = Finding::new(
                        Rule::PermissionModeConflict,
                        file,
                        span,
                        format!(
                            "`{aname}` runs in `dontAsk` mode, which denies any call that would prompt; skill `{sname}` relies on {} and the committed `permissions.allow` doesn't allow {}",
                            raw.iter().map(|r| format!("`{r}`")).collect::<Vec<_>>().join(", "),
                            if raw.len() == 1 { "it" } else { "them" }
                        ),
                    );
                    f.severity = Some(Severity::Info);
                    out.push(f);
                }
            }
            _ => {}
        }
    }
}

fn background_forks(g: &Graph, out: &mut Vec<Finding>) {
    for s in &g.skills {
        let Some(ctx) = &s.context_fork else { continue };
        if s.foreground {
            continue;
        }
        let gap: Vec<String> = needs(s)
            .into_iter()
            .filter(|t| !t.starts_with("mcp__") && !BACKGROUND_TOOLS.contains(&t.as_str()))
            .collect();
        if gap.is_empty() {
            continue;
        }
        let text = &g.files[s.file].text;
        let eol = text[ctx.end..]
            .find('\n')
            .map_or(text.len(), |i| ctx.end + i);
        let mut f = Finding::new(
            Rule::BackgroundForkToolGap,
            s.file,
            ctx.clone(),
            format!(
                "A forked skill runs in the background by default, where {} isn't available; set `background: false` to keep the full tool set",
                ticks(&gap)
            ),
        );
        f.fixes.push(Fix {
            title: "Add `background: false`".into(),
            file: s.file,
            span: eol..eol,
            new_text: "\nbackground: false".into(),
        });
        out.push(f);
    }
}

/// Quick fix: append `missing` to the agent's `tools` list, keeping its style.
fn add_tools_fix(g: &Graph, a: &AgentNode, missing: &[String]) -> Option<Fix> {
    let list: &ToolList = a.tools.as_ref()?;
    let text = &g.files[a.file].text;
    let vs = list.value_span.clone();
    let (at, new_text) = match list.shape {
        ListShape::Scalar { quoted } => {
            let at = if quoted { vs.end - 1 } else { vs.end };
            let sep = if list.entries.is_empty() { "" } else { ", " };
            (at, format!("{sep}{}", missing.join(", ")))
        }
        ListShape::Flow => {
            let at = vs.start + text[vs.clone()].rfind(']')?;
            let sep = if list.entries.is_empty() { "" } else { ", " };
            (at, format!("{sep}{}", missing.join(", ")))
        }
        ListShape::Block => {
            let last = list.entries.last()?;
            let line_start = text[..last.span.start].rfind('\n').map_or(0, |i| i + 1);
            let prefix = &text[line_start..last.span.start];
            let indent = &prefix[..prefix.find('-')?];
            let eol = text[last.span.end..]
                .find('\n')
                .map_or(text.len(), |i| last.span.end + i);
            let add: String = missing.iter().map(|t| format!("\n{indent}- {t}")).collect();
            (eol, add)
        }
    };
    Some(Fix {
        title: format!("Add {} to `{}`'s `tools`", ticks(missing), a.name),
        file: a.file,
        span: at..at,
        new_text,
    })
}

fn rel(g: &Graph, f: FileId) -> String {
    let p = &g.files[f].path;
    p.strip_prefix(&g.root)
        .unwrap_or(p)
        .to_string_lossy()
        .into_owned()
}

/// Findings grouped by file.
pub fn by_file(findings: Vec<Finding>) -> HashMap<FileId, Vec<Finding>> {
    let mut m: HashMap<FileId, Vec<Finding>> = HashMap::new();
    for f in findings {
        m.entry(f.file).or_default().push(f);
    }
    m
}
