use claude_frontmatter_lsp::hover::{render_body_var_md, render_field_md};
use claude_frontmatter_lsp::schema::skill;

#[test]
fn render_field_includes_name_and_default() {
    let f = skill::SCHEMA.field("user-invocable").unwrap();
    let md = render_field_md(f);
    assert!(md.contains("**user-invocable**"));
    assert!(md.contains("Default: `true`"));
}

#[test]
fn render_enum_lists_allowed_values() {
    let f = skill::SCHEMA.field("effort").unwrap();
    let md = render_field_md(f);
    assert!(md.contains("`low`"));
    assert!(md.contains("`max`"));
}

#[test]
fn render_body_var_includes_name() {
    let v = &claude_frontmatter_lsp::schema::body_vars::BUILTIN[0];
    let md = render_body_var_md(v);
    assert!(md.starts_with(&format!("**{}**", v.name)));
}
