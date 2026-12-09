use claude_frontmatter_lsp::diagnostics::{validate, validate_inner};
use claude_frontmatter_lsp::schema::skill;
use claude_frontmatter_lsp::schema::Schema;
use claude_frontmatter_lsp::workspace::WorkspaceIndex;
use ropey::Rope;
use tower_lsp::lsp_types::{Diagnostic, DiagnosticSeverity};

fn run(text: &str) -> Vec<Diagnostic> {
    let rope = Rope::from_str(text);
    validate(text, &rope, skill::SCHEMA)
}

#[test]
fn no_diagnostics_on_minimal_valid_skill() {
    let diags = run("---\nname: foo\ndescription: bar\n---\nbody\n");
    assert!(diags.is_empty(), "got {diags:?}");
}

#[test]
fn unknown_field_reports_warning() {
    let diags = run("---\nfoo: 1\n---\n");
    assert!(diags
        .iter()
        .any(|d| d.message.contains("Unknown field `foo`")
            && d.severity == Some(DiagnosticSeverity::WARNING)));
}

#[test]
fn invalid_enum_value_reports_error() {
    let diags = run("---\neffort: extreme\n---\n");
    assert!(diags
        .iter()
        .any(|d| d.message.contains("effort") && d.message.contains("low")));
}

#[test]
fn invalid_slug_reports_error() {
    let diags = run("---\nname: NotASlug!\n---\n");
    assert!(diags
        .iter()
        .any(|d| d.message.contains("name") && d.message.contains("^[a-z0-9-]")));
}

#[test]
fn missing_recommended_description_is_warning() {
    let diags = run("---\nname: foo\n---\n");
    assert!(diags
        .iter()
        .any(|d| d.message.contains("description")
            && d.severity == Some(DiagnosticSeverity::WARNING)));
}

#[test]
fn missing_required_field_is_error_for_agent() {
    let rope = Rope::from_str("---\ndescription: hi\n---\n");
    let diags = validate(
        "---\ndescription: hi\n---\n",
        &rope,
        claude_frontmatter_lsp::schema::agent::SCHEMA,
    );
    assert!(diags
        .iter()
        .any(|d| d.message.contains("name") && d.severity == Some(DiagnosticSeverity::ERROR)));
}

#[test]
fn over_long_description_warns() {
    let long = "x".repeat(1600);
    let text = format!("---\nname: a\ndescription: {long}\n---\n");
    let rope = Rope::from_str(&text);
    let diags = validate(&text, &rope, skill::SCHEMA);
    assert!(diags.iter().any(
        |d| d.message.contains("truncated") && d.severity == Some(DiagnosticSeverity::WARNING)
    ));
}

#[test]
fn model_accepts_claude_pattern() {
    let diags = run("---\nname: a\ndescription: b\nmodel: claude-opus-4-7\n---\n");
    assert!(!diags.iter().any(|d| d.message.contains("model")));
}

#[test]
fn model_rejects_unknown_string() {
    let diags = run("---\nname: a\ndescription: b\nmodel: foobar\n---\n");
    assert!(diags.iter().any(|d| d.message.contains("model")));
}

#[test]
fn yaml_parse_error_single_diagnostic() {
    // Use invalid YAML that saphyr actually rejects (indented mapping key under a scalar
    // value). The `": oops\n  - bad\n"` input is accepted by saphyr as a null-key mapping.
    let diags = run("---\nfoo: bar\n  bad: indent\n---\n");
    assert_eq!(
        diags
            .iter()
            .filter(|d| d.message.contains("YAML parse error"))
            .count(),
        1
    );
}

/// Helper for the cross-ref test: runs the full validation pipeline (including workspace
/// cross-ref check) against a known root directory.
fn validate_with_workspace(
    text: &str,
    rope: &Rope,
    schema: Schema,
    ws: &WorkspaceIndex,
    root: &std::path::Path,
) -> Vec<Diagnostic> {
    validate_inner(text, rope, schema, Some(ws), Some(root))
}

#[test]
fn unknown_agent_reference_warns() {
    let dir = tempfile::tempdir().unwrap();
    let agents = dir.path().join(".claude/agents");
    std::fs::create_dir_all(&agents).unwrap();
    std::fs::write(
        agents.join("known.md"),
        "---\nname: known\ndescription: x\n---\n",
    )
    .unwrap();

    let ws = WorkspaceIndex::new();
    ws.ensure_indexed(dir.path()).unwrap();

    let text = "---\nname: s\ndescription: d\nagent: missing\n---\n";
    let rope = Rope::from_str(text);
    let diags = validate_with_workspace(
        text,
        &rope,
        claude_frontmatter_lsp::schema::skill::SCHEMA,
        &ws,
        dir.path(),
    );

    assert!(
        diags
            .iter()
            .any(|d| d.message.contains("missing")
                && d.severity == Some(DiagnosticSeverity::WARNING)),
        "expected warning for unknown subagent, got: {diags:?}"
    );
}

fn run_schema(text: &str, schema: Schema) -> Vec<Diagnostic> {
    let rope = Rope::from_str(text);
    validate(text, &rope, schema)
}

#[test]
fn model_accepts_documented_aliases_and_provider_ids() {
    for m in [
        "fable",
        "opus[1m]",
        "opusplan",
        "best",
        "us.anthropic.claude-sonnet-5-5-v1:0",
    ] {
        let diags = run(&format!("---\ndescription: b\nmodel: {m}\n---\n"));
        assert!(
            !diags.iter().any(|d| d.message.contains("model")),
            "{m}: {diags:?}"
        );
    }
}

#[test]
fn model_unknown_string_is_warning_not_error() {
    let diags = run("---\ndescription: b\nmodel: foobar\n---\n");
    assert!(diags
        .iter()
        .any(|d| d.message.contains("model") && d.severity == Some(DiagnosticSeverity::WARNING)));
}

#[test]
fn skill_accepts_current_upstream_fields() {
    let diags = run(
        "---\ndescription: b\ndisallowed-tools: AskUserQuestion\nbackground: false\nlicense: MIT\ncompatibility: Claude Code\n---\n",
    );
    assert!(diags.is_empty(), "got {diags:?}");
}

#[test]
fn agent_accepts_current_upstream_fields_and_non_slug_name() {
    let diags = run_schema(
        "---\nname: Reviewer_v2\ndescription: d\nmodel: fable\nautoCompactWindow: 120000\nomitClaudeMd: true\nexperimental:\n  cacheTtl: 1h\n---\n",
        claude_frontmatter_lsp::schema::agent::SCHEMA,
    );
    assert!(diags.is_empty(), "got {diags:?}");
}

#[test]
fn agent_name_rejects_colon() {
    let diags = run_schema(
        "---\nname: plugin:reviewer\ndescription: d\n---\n",
        claude_frontmatter_lsp::schema::agent::SCHEMA,
    );
    assert!(diags
        .iter()
        .any(|d| d.message.contains("`:`") && d.severity == Some(DiagnosticSeverity::ERROR)));
}

#[test]
fn output_style_without_name_and_with_flags_is_clean() {
    let diags = run_schema(
        "---\ndescription: d\nkeep-coding-instructions: true\nforce-for-plugin: false\n---\n",
        claude_frontmatter_lsp::schema::output_style::SCHEMA,
    );
    assert!(diags.is_empty(), "got {diags:?}");
}
