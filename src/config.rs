//! Server configuration (wired into Backend in Task 16).
#![allow(dead_code)]

use serde::Deserialize;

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
}

fn default_debounce_ms() -> u64 {
    300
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
        }
    }
}

impl ServerConfig {
    pub fn from_value(value: serde_json::Value) -> Self {
        serde_json::from_value(value).unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
}
