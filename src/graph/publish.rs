//! Turn rule findings into LSP diagnostics, one list per graph file.

use super::rules::{self, Finding, Options, Severity};
use super::Graph;
use crate::config::ServerConfig;
use crate::document::byte_to_lsp_pos;
use ropey::Rope;
use serde_json::json;
use std::collections::HashMap;
use std::ops::Range;
use tower_lsp::lsp_types::*;

/// Run every rule over `g`. The result has an entry (possibly empty) for every
/// file in the graph, so a fixed problem clears.
pub fn analyze(g: &Graph, cfg: &ServerConfig) -> HashMap<Url, Vec<Diagnostic>> {
    let opts = Options {
        external_mcp_servers: cfg.mcp_external_servers.clone(),
    };
    let ropes: Vec<Rope> = g.files.iter().map(|f| Rope::from_str(&f.text)).collect();
    let range = |file: usize, span: &Range<usize>| Range_ {
        start: byte_to_lsp_pos(&ropes[file], span.start),
        end: byte_to_lsp_pos(&ropes[file], span.end),
    };

    let mut out: HashMap<Url, Vec<Diagnostic>> =
        g.files.iter().map(|f| (f.uri.clone(), vec![])).collect();
    for f in rules::run(g, &opts) {
        let Finding {
            rule,
            file,
            span,
            message,
            severity,
            fixes,
            related,
        } = f;
        let Some(sev) = cfg.severity(rule, severity.unwrap_or(rule.default_severity())) else {
            continue;
        };
        let fixes: Vec<_> = fixes
            .iter()
            .map(|x| {
                json!({
                    "title": x.title,
                    "uri": g.files[x.file].uri,
                    "range": range(x.file, &x.span),
                    "newText": x.new_text,
                })
            })
            .collect();
        let related: Vec<DiagnosticRelatedInformation> = related
            .iter()
            .map(|(rf, rs, msg)| DiagnosticRelatedInformation {
                location: Location {
                    uri: g.files[*rf].uri.clone(),
                    range: range(*rf, rs),
                },
                message: msg.clone(),
            })
            .collect();
        let d = Diagnostic {
            range: range(file, &span),
            severity: Some(lsp_severity(sev)),
            code: Some(NumberOrString::String(rule.code().into())),
            source: Some("claude-frontmatter-lsp".into()),
            message: format!("{message} [{}]", rule.slug()),
            related_information: (!related.is_empty()).then_some(related),
            data: (!fixes.is_empty()).then(|| json!({ "fixes": fixes })),
            ..Default::default()
        };
        out.entry(g.files[file].uri.clone()).or_default().push(d);
    }
    out
}

// `Range` is taken by std::ops in this module.
type Range_ = tower_lsp::lsp_types::Range;

fn lsp_severity(s: Severity) -> DiagnosticSeverity {
    match s {
        Severity::Error => DiagnosticSeverity::ERROR,
        Severity::Warning => DiagnosticSeverity::WARNING,
        Severity::Info => DiagnosticSeverity::INFORMATION,
        Severity::Hint => DiagnosticSeverity::HINT,
    }
}

/// Quick fixes carried in a diagnostic's `data`, as code actions.
pub fn code_actions(diagnostics: &[Diagnostic]) -> Vec<CodeActionOrCommand> {
    let mut out = Vec::new();
    for d in diagnostics {
        let Some(fixes) = d
            .data
            .as_ref()
            .and_then(|v| v.get("fixes"))
            .and_then(|v| v.as_array())
        else {
            continue;
        };
        let single = fixes.len() == 1;
        for fx in fixes {
            let (Some(title), Some(uri), Some(range), Some(new_text)) = (
                fx["title"].as_str(),
                fx["uri"].as_str().and_then(|u| Url::parse(u).ok()),
                serde_json::from_value::<Range_>(fx["range"].clone()).ok(),
                fx["newText"].as_str(),
            ) else {
                continue;
            };
            let mut changes = HashMap::new();
            changes.insert(
                uri,
                vec![TextEdit {
                    range,
                    new_text: new_text.to_string(),
                }],
            );
            out.push(CodeActionOrCommand::CodeAction(CodeAction {
                title: title.to_string(),
                kind: Some(CodeActionKind::QUICKFIX),
                diagnostics: Some(vec![d.clone()]),
                edit: Some(WorkspaceEdit {
                    changes: Some(changes),
                    ..Default::default()
                }),
                is_preferred: Some(single),
                ..Default::default()
            }));
        }
    }
    out
}
