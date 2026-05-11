//! Server configuration (wired into Backend in Task 16).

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
