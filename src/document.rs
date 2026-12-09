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

    pub fn uris(&self) -> Vec<Url> {
        self.inner.iter().map(|e| e.key().clone()).collect()
    }

    pub fn get_version(&self, uri: &Url) -> Option<i32> {
        self.inner.get(uri).map(|s| s.version)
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
        // Per spec, a character past the line length clamps to the line end;
        // never step over the terminator onto the next line.
        if utf16_remaining == 0 || ch == '\n' || ch == '\r' {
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
