use claude_frontmatter_lsp::config::ServerConfig;

#[test]
fn defaults_are_sensible() {
    let c = ServerConfig::default();
    assert_eq!(c.diagnostics_debounce_ms, 300);
    assert!(c.diagnostics_enabled);
    assert!(c.crossref_personal_scope);
    assert!(c.crossref_extra_dirs.is_empty());
    assert!(c.body_vars_enabled);
}

#[test]
fn parses_overrides_from_json() {
    let v = serde_json::json!({
        "diagnostics_debounce_ms": 500,
        "diagnostics_enabled": false,
        "crossref_personal_scope": false,
        "crossref_extra_dirs": ["/tmp/foo"],
        "body_vars_enabled": false,
    });
    let c = ServerConfig::from_value(v);
    assert_eq!(c.diagnostics_debounce_ms, 500);
    assert!(!c.diagnostics_enabled);
    assert!(!c.crossref_personal_scope);
    assert_eq!(c.crossref_extra_dirs, vec!["/tmp/foo".to_string()]);
    assert!(!c.body_vars_enabled);
}

#[test]
fn unknown_fields_fall_back_to_defaults() {
    let v = serde_json::json!({ "completely_unknown": 42 });
    let c = ServerConfig::from_value(v);
    assert_eq!(c, ServerConfig::default());
}
