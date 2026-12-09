use claude_frontmatter_lsp::schema::skill::{FIELDS, SCHEMA};
use claude_frontmatter_lsp::schema::ValueKind;

#[test]
fn covers_all_documented_fields() {
    let names: Vec<&str> = FIELDS.iter().map(|f| f.name).collect();
    for required in [
        "name",
        "description",
        "when_to_use",
        "argument-hint",
        "arguments",
        "disable-model-invocation",
        "user-invocable",
        "allowed-tools",
        "model",
        "effort",
        "context",
        "agent",
        "hooks",
        "paths",
        "shell",
        "metadata",
        "disallowed-tools",
        "background",
        "license",
        "compatibility",
    ] {
        assert!(names.contains(&required), "{required} missing");
    }
}

#[test]
fn model_field_uses_enum_or_pattern() {
    let f = SCHEMA.field("model").unwrap();
    assert!(matches!(f.value_kind, ValueKind::EnumOrPattern { .. }));
}

#[test]
fn effort_enum_matches_docs() {
    let f = SCHEMA.field("effort").unwrap();
    if let ValueKind::Enum(variants) = f.value_kind {
        assert_eq!(variants, &["low", "medium", "high", "xhigh", "max"]);
    } else {
        panic!("effort should be Enum");
    }
}

#[test]
fn model_accepts_model_config_aliases() {
    // https://code.claude.com/docs/en/model-config#model-aliases
    let f = SCHEMA.field("model").unwrap();
    let ValueKind::EnumOrPattern { variants, .. } = f.value_kind else {
        panic!("model should be EnumOrPattern");
    };
    for a in [
        "inherit",
        "default",
        "best",
        "fable",
        "opusplan",
        "sonnet[1m]",
        "opus[1m]",
    ] {
        assert!(variants.contains(&a), "{a} missing");
    }
}
