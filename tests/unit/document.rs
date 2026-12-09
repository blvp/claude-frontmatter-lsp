use claude_frontmatter_lsp::document::{byte_to_lsp_pos, DocumentStore};
use ropey::Rope;
use tower_lsp::lsp_types::{Position, TextDocumentContentChangeEvent, Url};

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

#[test]
fn position_past_line_end_clamps_to_line_end() {
    use claude_frontmatter_lsp::document::lsp_pos_to_char_idx;
    let rope = Rope::from_str("ab\ncd\r\nef");
    let p = |line, character| lsp_pos_to_char_idx(&rope, Position { line, character }).unwrap();
    assert_eq!(p(0, 99), 2); // before "\n", not start of line 1
    assert_eq!(p(1, 99), 5); // before "\r\n"
    assert_eq!(p(2, 99), 9);
}

#[test]
fn unicode_line_separators_are_not_lsp_line_breaks() {
    // U+2028 and U+0085 are not line terminators in LSP; line 1 must be "x".
    let rope = Rope::from_str("a\u{2028}b\u{85}c\nx");
    assert_eq!(rope.len_lines(), 2);
    let pos = byte_to_lsp_pos(&rope, rope.len_bytes() - 1);
    assert_eq!(
        pos,
        Position {
            line: 1,
            character: 0
        }
    );
}
