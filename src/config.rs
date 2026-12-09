//! Server configuration, read from `initializationOptions` and
//! `workspace/didChangeConfiguration`. Only `rules` and `diagnostics_mode` are wired so far; the rest are documented defaults.

use crate::graph::rules::{Rule, Severity};
use serde::Deserialize;
use std::collections::HashMap;

#[derive(Debug, Clone, Deserialize, PartialEq)]
pub struct ServerConfig {
    #[serde(default = "default_debounce_ms")]
    pub diagnostics_debounce_ms: u64,
    #[serde(default = "default_true")]
    pub diagnostics_enabled: bool,
    #[serde(default = "default_true")]
    pub crossref_personal_scope: bool,
    #[serde(default)]
    pub crossref_extra_dirs: Vec<String>,
    #[serde(default = "default_true")]
    pub body_vars_enabled: bool,
    /// Per-rule severity, keyed by code (`CFL101`) or slug (`unresolved-skill`):
    /// `error`, `warning`, `info`, `hint`, or `off`.
    #[serde(default)]
    pub rules: HashMap<String, String>,
    /// `push` (default): publish diagnostics for every file. `pull`: when the
    /// client supports it, answer `textDocument/diagnostic` and
    /// `workspace/diagnostic` instead and never push.
    #[serde(default = "default_mode")]
    pub diagnostics_mode: String,
}

fn default_debounce_ms() -> u64 {
    300
}
fn default_mode() -> String {
    "push".into()
}
fn default_true() -> bool {
    true
}

impl Default for ServerConfig {
    fn default() -> Self {
        Self {
            diagnostics_debounce_ms: 300,
            diagnostics_enabled: true,
            crossref_personal_scope: true,
            crossref_extra_dirs: vec![],
            body_vars_enabled: true,
            rules: HashMap::new(),
            diagnostics_mode: default_mode(),
        }
    }
}

impl ServerConfig {
    /// Accepts the options object itself, or one nested under the server's name
    /// (the shape `workspace/didChangeConfiguration` settings usually take).
    pub fn from_value(value: serde_json::Value) -> Self {
        let inner = ["claude-frontmatter-lsp", "claudeFrontmatterLsp"]
            .iter()
            .find_map(|k| value.get(k).cloned());
        serde_json::from_value(inner.unwrap_or(value)).unwrap_or_default()
    }

    /// Effective severity for `rule`; `None` means the rule is off.
    /// `fallback` is the finding's own default (some rules vary by case).
    pub fn severity(&self, rule: Rule, fallback: Severity) -> Option<Severity> {
        let configured = self
            .rules
            .iter()
            .find(|(k, _)| Rule::from_key(k) == Some(rule))
            .map(|(_, v)| v.to_ascii_lowercase());
        match configured.as_deref() {
            Some("off" | "none" | "false") => None,
            Some("error") => Some(Severity::Error),
            Some("warning" | "warn") => Some(Severity::Warning),
            Some("info" | "information") => Some(Severity::Info),
            Some("hint") => Some(Severity::Hint),
            _ => Some(fallback),
        }
    }
}
