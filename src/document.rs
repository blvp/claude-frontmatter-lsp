use anyhow::{anyhow, Result};
use dashmap::DashMap;
use ropey::Rope;
use tower_lsp::lsp_types::{Position, TextDocumentContentChangeEvent, Url};

pub struct DocumentState {
    pub rope: Rope,
    pub version: i32,
    pub text: String,
}

pub struct DocumentStore {
    inner: DashMap<Url, DocumentState>,
}

impl DocumentStore {
    pub fn new() -> Self {
        Self {
            inner: DashMap::new(),
        }
    }

    pub fn open(&self, uri: Url, version: i32, text: String) {
        let rope = Rope::from_str(&text);
        self.inner.insert(
            uri,
            DocumentState {
                rope,
                version,
                text,
            },
        );
    }

    pub fn update(
        &self,
        uri: &Url,
        version: i32,
        changes: Vec<TextDocumentContentChangeEvent>,
    ) -> Result<()> {
        let mut state = self
            .inner
            .get_mut(uri)
            .ok_or_else(|| anyhow!("Document not found: {uri}"))?;

        for change in changes {
            match change.range {
                None => {
                    state.rope = Rope::from_str(&change.text);
                    state.text = change.text;
                }
                Some(range) => {
                    let start = lsp_pos_to_char_idx(&state.rope, range.start)?;
                    let end = lsp_pos_to_char_idx(&state.rope, range.end)?;
                    state.rope.remove(start..end);
                    state.rope.insert(start, &change.text);
                    state.text = state.rope.to_string();
                }
            }
        }
        state.version = version;
        Ok(())
    }

    pub fn close(&self, uri: &Url) {
        self.inner.remove(uri);
    }

    pub fn get_text(&self, uri: &Url) -> Option<String> {
        self.inner.get(uri).map(|s| s.text.clone())
    }

    pub fn get_rope(&self, uri: &Url) -> Option<Rope> {
        self.inner.get(uri).map(|s| s.rope.clone())
    }
}

impl Default for DocumentStore {
    fn default() -> Self {
        Self::new()
    }
}

/// Convert an LSP `Position` (0-based line + UTF-16 character) to a ropey char index.
pub fn lsp_pos_to_char_idx(rope: &Rope, pos: Position) -> Result<usize> {
    let line = pos.line as usize;
    if line >= rope.len_lines() {
        return Err(anyhow!(
            "Line {line} out of range (doc has {} lines)",
            rope.len_lines()
        ));
    }
    let line_char_start = rope.line_to_char(line);
    let line_slice = rope.line(line);
    let mut utf16_remaining = pos.character as usize;
    let mut char_offset = 0;
    for ch in line_slice.chars() {
        if utf16_remaining == 0 {
            break;
        }
        let utf16_len = ch.len_utf16();
        if utf16_remaining < utf16_len {
            break;
        }
        utf16_remaining -= utf16_len;
        char_offset += 1;
    }
    Ok(line_char_start + char_offset)
}

/// Convert a byte offset within the document into an LSP `Position` (UTF-16 column).
pub fn byte_to_lsp_pos(rope: &Rope, byte_offset: usize) -> Position {
    let char_idx = rope.byte_to_char(byte_offset);
    let line = rope.char_to_line(char_idx);
    let line_start = rope.line_to_char(line);
    let mut utf16_col = 0u32;
    for ch in rope.slice(line_start..char_idx).chars() {
        utf16_col += ch.len_utf16() as u32;
    }
    Position {
        line: line as u32,
        character: utf16_col,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn url() -> Url {
        Url::parse("file:///tmp/t.md").unwrap()
    }

    #[test]
    fn open_then_get_text_roundtrips() {
        let store = DocumentStore::new();
        store.open(url(), 1, "hello\nworld".into());
        assert_eq!(store.get_text(&url()).unwrap(), "hello\nworld");
    }

    #[test]
    fn full_replace_via_update() {
        let store = DocumentStore::new();
        store.open(url(), 1, "old".into());
        let change = TextDocumentContentChangeEvent {
            range: None,
            range_length: None,
            text: "new".into(),
        };
        store.update(&url(), 2, vec![change]).unwrap();
        assert_eq!(store.get_text(&url()).unwrap(), "new");
    }

    #[test]
    fn incremental_update_inserts_in_middle() {
        let store = DocumentStore::new();
        store.open(url(), 1, "ac".into());
        let change = TextDocumentContentChangeEvent {
            range: Some(tower_lsp::lsp_types::Range {
                start: Position {
                    line: 0,
                    character: 1,
                },
                end: Position {
                    line: 0,
                    character: 1,
                },
            }),
            range_length: None,
            text: "b".into(),
        };
        store.update(&url(), 2, vec![change]).unwrap();
        assert_eq!(store.get_text(&url()).unwrap(), "abc");
    }

    #[test]
    fn byte_to_lsp_pos_ascii() {
        let rope = Rope::from_str("hello\nworld");
        let p = byte_to_lsp_pos(&rope, 6);
        assert_eq!(
            p,
            Position {
                line: 1,
                character: 0
            }
        );
    }

    #[test]
    fn byte_to_lsp_pos_utf8_multibyte() {
        let rope = Rope::from_str("a😀b");
        let p = byte_to_lsp_pos(&rope, 5);
        assert_eq!(
            p,
            Position {
                line: 0,
                character: 3
            }
        );
    }

    #[test]
    fn close_removes_document() {
        let store = DocumentStore::new();
        store.open(url(), 1, "x".into());
        store.close(&url());
        assert!(store.get_text(&url()).is_none());
    }
}
