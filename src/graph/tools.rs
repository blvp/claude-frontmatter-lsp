//! Tool-list parsing: `tools`, `disallowedTools`, `allowed-tools`, `disallowed-tools`,
//! and `skills` all accept a comma/space-separated string or a YAML list, with
//! permission-rule entries such as `Bash(git add *)` whose parentheses may hold
//! spaces and commas.

use crate::frontmatter::{Parsed, ParsedField};
use std::ops::Range;

/// One entry of a tool list, e.g. `Bash(git push *)` → base `Bash`, spec `git push *`.
#[derive(Debug, Clone)]
pub struct ToolEntry {
    pub raw: String,
    pub base: String,
    pub spec: Option<String>,
    /// Absolute byte span of `raw` in the file.
    pub span: Range<usize>,
}

impl ToolEntry {
    fn new(raw: &str, span: Range<usize>) -> Self {
        let (base, spec) = match raw.find('(') {
            Some(i) if raw.ends_with(')') => (
                raw[..i].trim().to_string(),
                Some(raw[i + 1..raw.len() - 1].trim().to_string()),
            ),
            _ => (raw.to_string(), None),
        };
        Self {
            raw: raw.to_string(),
            base,
            spec,
            span,
        }
    }

    /// Parse a standalone permission rule such as `Bash(git add *)`.
    pub fn parse_rule(rule: &str) -> Self {
        Self::new(rule.trim(), 0..0)
    }

    pub fn is_mcp(&self) -> bool {
        self.base.starts_with("mcp__")
    }

    /// Whether this entry, used as an allow/deny pattern, covers the tool `tool`
    /// (a bare tool name such as `Bash` or `mcp__github__create_issue`).
    /// `mcp__*` covers every MCP tool, `mcp__srv` and `mcp__srv__*` every tool of `srv`.
    pub fn covers(&self, tool: &str) -> bool {
        if self.base == tool {
            return true;
        }
        if !tool.starts_with("mcp__") || !self.is_mcp() {
            return false;
        }
        let pat = self.base.as_str();
        if pat == "mcp__*" {
            return true;
        }
        let server = pat.strip_suffix("__*").unwrap_or(pat);
        if server.trim_start_matches("mcp__").contains("__") {
            // A specific tool, not a server-wide pattern.
            return false;
        }
        tool.starts_with(&format!("{server}__"))
    }

    /// For `mcp__srv`, `mcp__srv__*` or `mcp__srv__tool`: `srv`. None for `mcp__*`.
    pub fn mcp_server(&self) -> Option<&str> {
        let rest = self.base.strip_prefix("mcp__")?;
        let server = rest.split("__").next().unwrap_or(rest);
        if server.is_empty() || server == "*" {
            return None;
        }
        Some(server)
    }
}

/// A tool-list field, with its entries and the spans a quick fix needs.
#[derive(Debug, Clone)]
pub struct ToolList {
    pub entries: Vec<ToolEntry>,
    pub value_span: Range<usize>,
    pub shape: ListShape,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ListShape {
    /// `tools: Read, Grep` (possibly quoted).
    Scalar { quoted: bool },
    /// `tools: [Read, Grep]`.
    Flow,
    /// `tools:\n  - Read`.
    Block,
}

impl ToolList {
    pub fn covers(&self, tool: &str) -> Option<&ToolEntry> {
        self.entries.iter().find(|e| e.covers(tool))
    }
}

/// Parse a tool-list field. Returns `None` for null/empty-mapping shapes.
pub fn parse_list(text: &str, parsed: &Parsed, field: &ParsedField) -> Option<ToolList> {
    let value_span = field.value_span.clone();
    if let Some(seq) = field.value.data.as_vec() {
        let mut entries = Vec::new();
        for item in seq {
            if item.data.as_str().is_none() {
                continue;
            }
            let span = parsed.span_of(text, item);
            entries.extend(split_entries(text, trim_quotes(text, span)));
        }
        let flow = text[value_span.clone()].trim_start().starts_with('[');
        return Some(ToolList {
            entries,
            value_span,
            shape: if flow {
                ListShape::Flow
            } else {
                ListShape::Block
            },
        });
    }
    field.value.data.as_str()?;
    let raw = &text[value_span.clone()];
    let quoted = raw.starts_with('"') || raw.starts_with('\'');
    let inner = trim_quotes(text, value_span.clone());
    Some(ToolList {
        entries: split_entries(text, inner),
        value_span,
        shape: ListShape::Scalar { quoted },
    })
}

fn trim_quotes(text: &str, span: Range<usize>) -> Range<usize> {
    let raw = &text[span.clone()];
    let q = raw.chars().next();
    if matches!(q, Some('"') | Some('\'')) && raw.len() >= 2 && raw.ends_with(q.unwrap()) {
        span.start + 1..span.end - 1
    } else {
        span
    }
}

/// Split `text[span]` on commas and whitespace outside parentheses.
fn split_entries(text: &str, span: Range<usize>) -> Vec<ToolEntry> {
    let s = &text[span.clone()];
    let mut out = Vec::new();
    let mut depth = 0i32;
    let mut start: Option<usize> = None;
    let push = |a: usize, b: usize, out: &mut Vec<ToolEntry>| {
        let raw = &s[a..b];
        if !raw.is_empty() {
            out.push(ToolEntry::new(raw, span.start + a..span.start + b));
        }
    };
    for (i, c) in s.char_indices() {
        match c {
            '(' => {
                depth += 1;
                start.get_or_insert(i);
            }
            ')' => depth = (depth - 1).max(0),
            c if depth == 0 && (c == ',' || c.is_whitespace()) => {
                if let Some(a) = start.take() {
                    push(a, i, &mut out);
                }
            }
            _ => {
                start.get_or_insert(i);
            }
        }
    }
    if let Some(a) = start {
        push(a, s.len(), &mut out);
    }
    out
}

/// Claude Code exposes MCP tools as `mcp__<server>__<tool>` with characters outside
/// `[A-Za-z0-9_-]` in the server name replaced by `_`.
pub fn normalize_server(name: &str) -> String {
    name.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
                c
            } else {
                '_'
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entries(s: &str) -> Vec<(String, Option<String>)> {
        split_entries(s, 0..s.len())
            .into_iter()
            .map(|e| (e.base, e.spec))
            .collect()
    }

    #[test]
    fn splits_commas_spaces_and_keeps_parens() {
        assert_eq!(
            entries("Read, Bash(git add *) Agent(a, b),Grep"),
            vec![
                ("Read".into(), None),
                ("Bash".into(), Some("git add *".into())),
                ("Agent".into(), Some("a, b".into())),
                ("Grep".into(), None),
            ]
        );
    }

    #[test]
    fn mcp_patterns() {
        let e = |s: &str| ToolEntry::new(s, 0..0);
        assert!(e("mcp__*").covers("mcp__gh__x"));
        assert!(e("mcp__gh").covers("mcp__gh__x"));
        assert!(e("mcp__gh__*").covers("mcp__gh__x"));
        assert!(!e("mcp__gh").covers("mcp__ghx__x"));
        assert!(!e("mcp__gh__y").covers("mcp__gh__x"));
        assert_eq!(e("mcp__gh__y").mcp_server(), Some("gh"));
        assert_eq!(e("mcp__*").mcp_server(), None);
    }
}
