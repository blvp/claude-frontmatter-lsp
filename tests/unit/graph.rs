//! Rule-level tests for the workspace graph: build a temp repo, run the rules,
//! assert on codes and messages per file.

use claude_frontmatter_lsp::config::ServerConfig;
use claude_frontmatter_lsp::graph::{publish, Graph};
use std::collections::HashMap;
use tower_lsp::lsp_types::{Diagnostic, DiagnosticSeverity, NumberOrString};

struct Repo {
    dir: tempfile::TempDir,
}

impl Repo {
    fn new(files: &[(&str, &str)]) -> Self {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join(".claude")).unwrap();
        for (rel, text) in files {
            let p = dir.path().join(rel);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, text).unwrap();
        }
        Self { dir }
    }

    fn analyze_with(&self, cfg: &ServerConfig) -> HashMap<String, Vec<Diagnostic>> {
        let g = Graph::build(self.dir.path(), &|_| None, &[]);
        publish::analyze(&g, cfg)
            .into_iter()
            .map(|(u, d)| {
                let p = u.to_file_path().unwrap();
                let rel = p.strip_prefix(self.dir.path()).unwrap();
                (rel.to_string_lossy().into_owned(), d)
            })
            .collect()
    }

    fn analyze(&self) -> HashMap<String, Vec<Diagnostic>> {
        self.analyze_with(&ServerConfig::default())
    }
}

fn codes(d: &[Diagnostic]) -> Vec<String> {
    let mut v: Vec<String> = d
        .iter()
        .map(|d| match &d.code {
            Some(NumberOrString::String(s)) => s.clone(),
            _ => String::new(),
        })
        .collect();
    v.sort();
    v
}

fn with_code(d: &[Diagnostic], code: &str) -> Vec<Diagnostic> {
    d.iter()
        .filter(|d| d.code == Some(NumberOrString::String(code.into())))
        .cloned()
        .collect()
}

fn agent(name: &str, extra: &str) -> String {
    format!("---\nname: {name}\ndescription: d\n{extra}---\n\nBody.\n")
}

fn skill(extra: &str) -> String {
    format!("---\ndescription: d\n{extra}---\n\nDo the task.\n")
}

const A: &str = ".claude/agents/a.md";

// --- Tier 1 -----------------------------------------------------------------

#[test]
fn clean_repo_has_no_findings() {
    let r = Repo::new(&[
        (A, &agent("a", "tools: Read, Bash\nskills: lint\n")),
        (
            ".claude/skills/lint/SKILL.md",
            &skill("allowed-tools: Bash(npm run lint)\n"),
        ),
    ]);
    for (f, d) in r.analyze() {
        assert!(d.is_empty(), "{f}: {d:?}");
    }
}

#[test]
fn unresolved_preload_with_did_you_mean() {
    let r = Repo::new(&[
        (A, &agent("a", "skills:\n  - deplyo\n  - lint\n")),
        (".claude/skills/deploy/SKILL.md", &skill("")),
        (".claude/skills/lint/SKILL.md", &skill("")),
    ]);
    let d = &r.analyze()[A];
    let hits = with_code(d, "CFL101");
    assert_eq!(hits.len(), 1, "{d:?}");
    assert!(
        hits[0].message.contains("`deplyo`") && hits[0].message.contains("Did you mean `deploy`")
    );
    let fixes = &hits[0].data.as_ref().unwrap()["fixes"];
    assert_eq!(fixes[0]["newText"], "deploy");
}

#[test]
fn skill_resolves_by_name_field_or_dir_case_insensitively() {
    let r = Repo::new(&[
        (A, &agent("a", "skills: [ship-it, Linting]\n")),
        (
            ".claude/skills/ship/SKILL.md",
            "---\nname: ship-it\ndescription: d\n---\n",
        ),
        (".claude/skills/linting/SKILL.md", &skill("")),
    ]);
    assert!(with_code(&r.analyze()[A], "CFL101").is_empty());
}

#[test]
fn bundled_skill_and_builtin_agent_resolve() {
    let r = Repo::new(&[
        (
            A,
            &agent(
                "a",
                "skills: simplify\ntools: Agent(Explore), Skill(code-review)\n",
            ),
        ),
        (
            ".claude/skills/s/SKILL.md",
            &skill("context: fork\nagent: Plan\n"),
        ),
    ]);
    let all = r.analyze();
    assert!(with_code(&all[A], "CFL101").is_empty());
    assert!(with_code(&all[A], "CFL104").is_empty());
    assert!(all[".claude/skills/s/SKILL.md"].is_empty());
}

#[test]
fn unresolved_fork_agent_and_agent_without_fork() {
    let r = Repo::new(&[
        (
            ".claude/skills/a/SKILL.md",
            &skill("context: fork\nagent: ghost\n"),
        ),
        (".claude/skills/b/SKILL.md", &skill("agent: Explore\n")),
    ]);
    let all = r.analyze();
    let a = &all[".claude/skills/a/SKILL.md"];
    assert_eq!(codes(a), vec!["CFL102"]);
    assert!(a[0].message.starts_with("Unknown subagent `ghost`"));
    let b = &all[".claude/skills/b/SKILL.md"];
    assert_eq!(codes(b), vec!["CFL103"]);
    let fix = &b[0].data.as_ref().unwrap()["fixes"][0];
    assert_eq!(fix["newText"], "context: fork\n");
    assert_eq!(fix["range"]["start"]["line"], 2);
}

#[test]
fn unresolved_skill_and_agent_tool_refs() {
    let r = Repo::new(&[
        (A, &agent("a", "tools: Read, Skill(nope), Agent(b, gone)\n")),
        (".claude/agents/b.md", &agent("b", "")),
        (
            ".claude/skills/s/SKILL.md",
            &skill("allowed-tools: Skill(missing *)\n"),
        ),
    ]);
    let all = r.analyze();
    let hits = with_code(&all[A], "CFL104");
    let msgs: Vec<&str> = hits.iter().map(|d| d.message.as_str()).collect();
    assert_eq!(hits.len(), 2, "{msgs:?}");
    assert!(msgs.iter().any(|m| m.contains("`Skill(nope)`")));
    assert!(msgs.iter().any(|m| m.contains("`Agent(gone)`")));
    // Span is the name inside the parens.
    let gone = hits.iter().find(|d| d.message.contains("gone")).unwrap();
    assert_eq!(gone.range.end.character - gone.range.start.character, 4);
    assert_eq!(codes(&all[".claude/skills/s/SKILL.md"]), vec!["CFL104"]);
}

#[test]
fn mcp_server_must_be_declared_in_repo() {
    let r = Repo::new(&[
        (
            A,
            &agent(
                "a",
                "tools: mcp__github__create_issue, mcp__jira, mcp__local__q, mcp__*\nmcpServers:\n  - slack\n  - local:\n      command: x\n",
            ),
        ),
        (".mcp.json", r#"{"mcpServers": {"github": {"command": "gh"}}}"#),
        (".claude/settings.json", r#"{"mcpServers": {"slack": {"url": "https://x"}}}"#),
        (".claude/skills/s/SKILL.md", &skill("allowed-tools: mcp__local__q\n")),
    ]);
    let all = r.analyze();
    let hits = with_code(&all[A], "CFL105");
    assert_eq!(hits.len(), 1, "{hits:?}");
    assert!(hits[0].message.contains("`jira`"));
    // Inline servers belong to that agent only.
    assert_eq!(codes(&all[".claude/skills/s/SKILL.md"]), vec!["CFL105"]);
}

#[test]
fn connector_declared_by_agent_mcp_servers_ref() {
    let r = Repo::new(&[
        (
            A,
            &agent(
                "a",
                "tools: mcp__claude_ai_Slack__send\nmcpServers:\n  - \"claude.ai Slack\"\n",
            ),
        ),
        (
            ".claude/agents/b.md",
            &agent("b", "tools: mcp__claude_ai_Slack__send\n"),
        ),
        (
            ".claude/skills/s/SKILL.md",
            &skill("allowed-tools: mcp__claude_ai_Slack__send\n"),
        ),
    ]);
    let all = r.analyze();
    assert!(all[A].is_empty(), "{:?}", all[A]);
    // Undeclared in another agent, and skills have no way to declare it.
    let b = with_code(&all[".claude/agents/b.md"], "CFL105");
    assert_eq!(b.len(), 1);
    assert!(
        b[0].message
            .contains("add `\"claude.ai Slack\"` to this agent's `mcpServers`"),
        "{}",
        b[0].message
    );
    assert_eq!(codes(&all[".claude/skills/s/SKILL.md"]), vec!["CFL105"]);
}

#[test]
fn duplicate_agent_names_are_errors_including_subfolders() {
    let r = Repo::new(&[
        (A, &agent("dup", "")),
        (".claude/agents/review/b.md", &agent("dup", "")),
    ]);
    let all = r.analyze();
    for f in [A, ".claude/agents/review/b.md"] {
        let d = with_code(&all[f], "CFL106");
        assert_eq!(d.len(), 1, "{f}");
        assert_eq!(d[0].severity, Some(DiagnosticSeverity::ERROR));
        assert!(d[0].related_information.is_some());
    }
}

#[test]
fn duplicate_skill_names_and_shadowed_command() {
    let r = Repo::new(&[
        (".claude/skills/deploy/SKILL.md", &skill("")),
        (
            ".claude/skills/release/SKILL.md",
            "---\nname: deploy\ndescription: d\n---\n",
        ),
        (".claude/commands/deploy.md", "---\ndescription: d\n---\n"),
        (".claude/commands/other.md", "---\ndescription: d\n---\n"),
    ]);
    let all = r.analyze();
    assert_eq!(
        codes(&all[".claude/skills/deploy/SKILL.md"]),
        vec!["CFL106"]
    );
    assert_eq!(
        codes(&all[".claude/skills/release/SKILL.md"]),
        vec!["CFL106"]
    );
    assert_eq!(codes(&all[".claude/commands/deploy.md"]), vec!["CFL107"]);
    assert!(all[".claude/commands/other.md"].is_empty());
}

#[test]
fn overriding_builtin_is_a_hint() {
    let r = Repo::new(&[(
        ".claude/agents/explore.md",
        &agent("Explore", "model: haiku\n"),
    )]);
    let d = &r.analyze()[".claude/agents/explore.md"];
    assert_eq!(codes(d), vec!["CFL108"]);
    assert_eq!(d[0].severity, Some(DiagnosticSeverity::HINT));
}

#[test]
fn preloading_manual_only_skill_is_error() {
    let r = Repo::new(&[
        (A, &agent("a", "skills: [deploy, verify]\n")),
        (
            ".claude/skills/deploy/SKILL.md",
            &skill("disable-model-invocation: yes\n"),
        ),
    ]);
    let d = with_code(&r.analyze()[A], "CFL109");
    assert_eq!(d.len(), 2, "{d:?}");
    assert_eq!(d[0].severity, Some(DiagnosticSeverity::ERROR));
}

#[test]
fn more_than_32_preloads_flags_the_rest() {
    let names: Vec<String> = (0..34).map(|i| format!("s{i}")).collect();
    let mut files: Vec<(String, String)> = names
        .iter()
        .map(|n| (format!(".claude/skills/{n}/SKILL.md"), skill("")))
        .collect();
    files.push((
        A.into(),
        agent("a", &format!("skills: {}\n", names.join(", "))),
    ));
    let refs: Vec<(&str, &str)> = files
        .iter()
        .map(|(a, b)| (a.as_str(), b.as_str()))
        .collect();
    let r = Repo::new(&refs);
    let d = with_code(&r.analyze()[A], "CFL110");
    assert_eq!(d.len(), 2);
    assert!(d[0].message.contains("`s32`"));
}

#[test]
fn agent_type_list_in_subagent_is_info() {
    let r = Repo::new(&[
        (A, &agent("a", "tools: Agent(b), Read\n")),
        (".claude/agents/b.md", &agent("b", "")),
    ]);
    let d = &r.analyze()[A];
    assert_eq!(codes(d), vec!["CFL111"]);
    assert_eq!(d[0].severity, Some(DiagnosticSeverity::INFORMATION));
}

// --- Tier 2 -----------------------------------------------------------------

#[test]
fn preloaded_skill_needs_tools_agent_lacks() {
    let r = Repo::new(&[
        (A, &agent("a", "tools: Read, Grep\nskills: ship\n")),
        (
            ".claude/skills/ship/SKILL.md",
            &skill("allowed-tools: Bash(git push *) Read Write AskUserQuestion\n"),
        ),
    ]);
    let d = with_code(&r.analyze()[A], "CFL201");
    let msgs: Vec<&str> = d.iter().map(|d| d.message.as_str()).collect();
    assert_eq!(d.len(), 2, "{msgs:?}");
    let gap = d.iter().find(|d| d.message.contains("`Bash`")).unwrap();
    assert!(gap.message.contains("`Write`") && !gap.message.contains("`Read`"));
    assert!(d.iter().any(|d| d
        .message
        .contains("`AskUserQuestion`, which subagents never get")));
    let fix = &gap.data.as_ref().unwrap()["fixes"][0];
    assert_eq!(fix["newText"], ", Bash, Write");
    assert_eq!(
        fix["range"]["start"],
        serde_json::json!({"line": 3, "character": 17})
    );
}

#[test]
fn tool_gap_fix_keeps_block_list_style() {
    let r = Repo::new(&[
        (A, &agent("a", "tools:\n  - Read\nskills: [s]\n")),
        (
            ".claude/skills/s/SKILL.md",
            &skill("allowed-tools: [Edit]\n"),
        ),
    ]);
    let d = with_code(&r.analyze()[A], "CFL201");
    let fix = &d[0].data.as_ref().unwrap()["fixes"][0];
    assert_eq!(fix["newText"], "\n  - Edit");
    assert_eq!(
        fix["range"]["start"],
        serde_json::json!({"line": 4, "character": 8})
    );
}

#[test]
fn no_tools_field_inherits_everything_and_memory_grants_rwe() {
    let r = Repo::new(&[
        (A, &agent("a", "skills: s\n")),
        (
            ".claude/agents/m.md",
            &agent("m", "tools: Bash\nmemory: project\nskills: s\n"),
        ),
        (
            ".claude/skills/s/SKILL.md",
            &skill("allowed-tools: Bash Edit Write\n"),
        ),
    ]);
    let all = r.analyze();
    assert!(all[A].is_empty(), "{:?}", all[A]);
    assert!(
        all[".claude/agents/m.md"].is_empty(),
        "{:?}",
        all[".claude/agents/m.md"]
    );
}

#[test]
fn forked_skill_checks_target_agent_tools_with_cross_file_fix() {
    let r = Repo::new(&[
        (A, &agent("a", "tools: Read\n")),
        (
            ".claude/skills/s/SKILL.md",
            &skill("context: fork\nagent: a\nbackground: false\nallowed-tools: Edit\n"),
        ),
    ]);
    let all = r.analyze();
    let d = with_code(&all[".claude/skills/s/SKILL.md"], "CFL201");
    assert_eq!(d.len(), 1, "{all:?}");
    assert!(d[0].message.contains("forks into `a`"));
    let fix = &d[0].data.as_ref().unwrap()["fixes"][0];
    assert!(fix["uri"]
        .as_str()
        .unwrap()
        .ends_with("/.claude/agents/a.md"));
}

#[test]
fn disallowed_tools_cancel_skill_needs() {
    let r = Repo::new(&[
        (
            A,
            &agent("a", "disallowedTools: Bash(git push *), Write\nskills: s\n"),
        ),
        (
            ".claude/skills/s/SKILL.md",
            &skill("allowed-tools: Bash(git status) Write\n"),
        ),
    ]);
    let d = &r.analyze()[A];
    assert_eq!(with_code(d, "CFL202").len(), 2, "{d:?}");
    // The specifier entry also removes all of Bash.
    assert_eq!(with_code(d, "CFL204").len(), 1);
}

#[test]
fn tool_in_both_lists() {
    let r = Repo::new(&[(A, &agent("a", "tools: Read, Bash\ndisallowedTools: Bash\n"))]);
    assert_eq!(codes(&r.analyze()[A]), vec!["CFL203"]);
}

#[test]
fn permission_mode_conflicts() {
    let r = Repo::new(&[
        (A, &agent("a", "permissionMode: plan\nskills: s\n")),
        (
            ".claude/agents/d.md",
            &agent("d", "permissionMode: dontAsk\nskills: s\n"),
        ),
        (
            ".claude/settings.json",
            r#"{"permissions": {"allow": ["Edit"]}}"#,
        ),
        (
            ".claude/skills/s/SKILL.md",
            &skill("allowed-tools: Edit Bash(make *) Read\n"),
        ),
    ]);
    let all = r.analyze();
    let p = with_code(&all[A], "CFL205");
    assert_eq!(p.len(), 1);
    assert!(p[0].message.contains("`plan`") && p[0].message.contains("`Edit`"));
    let d = with_code(&all[".claude/agents/d.md"], "CFL205");
    assert_eq!(d.len(), 1);
    assert_eq!(d[0].severity, Some(DiagnosticSeverity::INFORMATION));
    assert!(d[0].message.contains("`Bash(make *)`") && !d[0].message.contains("`Edit`"));
}

#[test]
fn background_fork_tool_gap_offers_background_false() {
    let r = Repo::new(&[(
        ".claude/skills/s/SKILL.md",
        &skill("context: fork\nallowed-tools: CronCreate Read\n"),
    )]);
    let d = &r.analyze()[".claude/skills/s/SKILL.md"];
    assert_eq!(codes(d), vec!["CFL206"]);
    assert!(d[0].message.contains("`CronCreate`"));
    assert_eq!(
        d[0].data.as_ref().unwrap()["fixes"][0]["newText"],
        "\nbackground: false"
    );
}

#[test]
fn severity_overrides_by_code_or_slug_and_off() {
    let r = Repo::new(&[(
        ".claude/skills/s/SKILL.md",
        &skill("context: fork\nagent: ghost\n"),
    )]);
    let mut cfg = ServerConfig::default();
    cfg.rules.insert("unresolved-agent".into(), "error".into());
    let d = &r.analyze_with(&cfg)[".claude/skills/s/SKILL.md"];
    assert_eq!(d[0].severity, Some(DiagnosticSeverity::ERROR));
    cfg.rules.insert("CFL102".into(), "off".into());
    cfg.rules.remove("unresolved-agent");
    assert!(r.analyze_with(&cfg)[".claude/skills/s/SKILL.md"].is_empty());
}

#[test]
fn config_reads_nested_settings_shape() {
    let c = ServerConfig::from_value(serde_json::json!({
        "claude-frontmatter-lsp": { "rules": { "CFL108": "off" } }
    }));
    assert_eq!(c.rules["CFL108"], "off");
}
