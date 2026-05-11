use saphyr::LoadableYamlNode as _;
use std::ops::Range;

/// Result of locating the frontmatter block in a markdown file.
#[derive(Debug, PartialEq)]
pub struct BlockLocation {
    /// Byte range of the entire `---\n…\n---\n` block (including both fences).
    pub block: Range<usize>,
    /// Byte range of just the YAML content between the fences (no trailing newline).
    pub yaml: Range<usize>,
    /// Byte offset where the markdown body begins.
    pub body_start: usize,
    /// Whether the closing fence was found. If false, `block.end == text.len()`
    /// and the locator reports an unterminated block.
    pub terminated: bool,
}

/// Locate the YAML frontmatter block at the start of `text`.
///
/// Rules:
/// - The file must start with `---` on its own line (possibly with trailing whitespace).
///   Leading blank lines are NOT allowed; Claude Code requires the fence to be the first line.
/// - The block ends at the next line that is exactly `---` (possibly with trailing whitespace).
/// - If no closing fence is found, the block is unterminated: `terminated = false`.
pub fn locate(text: &str) -> Option<BlockLocation> {
    let bytes = text.as_bytes();
    if !text.starts_with("---") {
        return None;
    }
    let first_newline = text.find('\n')?;
    let opening_line = text[..first_newline].trim_end();
    if opening_line != "---" {
        return None;
    }
    let yaml_start = first_newline + 1;

    let mut cursor = yaml_start;
    while cursor < bytes.len() {
        let next_nl = text[cursor..].find('\n').map(|i| cursor + i);
        let line_end = next_nl.unwrap_or(text.len());
        let line = text[cursor..line_end].trim_end();
        if line == "---" {
            let yaml_end = if cursor > yaml_start {
                cursor - 1
            } else {
                yaml_start
            };
            let yaml = yaml_start..yaml_end;
            let body_start = match next_nl {
                Some(nl) => nl + 1,
                None => text.len(),
            };
            return Some(BlockLocation {
                block: 0..body_start,
                yaml,
                body_start,
                terminated: true,
            });
        }
        cursor = match next_nl {
            Some(nl) => nl + 1,
            None => text.len(),
        };
    }

    Some(BlockLocation {
        block: 0..text.len(),
        yaml: yaml_start..text.len(),
        body_start: text.len(),
        terminated: false,
    })
}

/// A flat key/value pair parsed out of the frontmatter top-level mapping.
///
/// `name` is a clone of the key string (cloned to avoid lifetime conflict with the owned
/// `value` node). `name_span` and `value_span` are absolute byte ranges into the original
/// `text` passed to `parse()`.
#[derive(Debug)]
pub struct ParsedField {
    pub name: String,
    pub name_span: Range<usize>,
    pub value_span: Range<usize>,
    #[allow(dead_code)] // used in Task 15+ (completion/diagnostics)
    pub value: saphyr::MarkedYaml<'static>,
}

#[derive(Debug)]
pub struct Parsed {
    pub location: BlockLocation,
    pub fields: Vec<ParsedField>,
    #[allow(dead_code)] // used in Task 15+ (diagnostics)
    pub error: Option<String>,
}

/// Parse the frontmatter block. Returns `None` if there is no block at all.
///
/// Spans are absolute byte offsets into the original `text` string.
///
/// Note: `MarkedYaml` borrows from its source string. To avoid tying the returned
/// `Parsed` to the lifetime of `text`, scalar string data is cloned into owned
/// `MarkedYaml<'static>` nodes. The `name` field is likewise a `String`.
pub fn parse(text: &str) -> Option<Parsed> {
    let location = locate(text)?;
    let yaml_slice = &text[location.yaml.clone()];
    let offset = location.yaml.start;

    let docs = match saphyr::MarkedYaml::load_from_str(yaml_slice) {
        Ok(d) => d,
        Err(e) => {
            return Some(Parsed {
                location,
                fields: vec![],
                error: Some(format!("YAML parse error: {e}")),
            });
        }
    };

    let mut fields = Vec::new();
    if let Some(doc) = docs.into_iter().next() {
        if let saphyr::YamlData::Mapping(map) = doc.data {
            for (k, v) in map {
                // Only process string keys (typical for frontmatter).
                let Some(name_str) = k.data.as_str() else {
                    continue;
                };
                let name = name_str.to_owned();
                let name_span = absolute_span(&k, yaml_slice, offset);
                let value_span = absolute_span(&v, yaml_slice, offset);
                // Convert to a 'static node so Parsed doesn't borrow from `text`.
                let value = into_static(v);
                fields.push(ParsedField {
                    name,
                    name_span,
                    value_span,
                    value,
                });
            }
        }
    }

    Some(Parsed {
        location,
        fields,
        error: None,
    })
}

/// Convert a borrowed `MarkedYaml<'_>` into an owned `MarkedYaml<'static>` by cloning
/// string content. Non-string scalars (integers, booleans, floats, null) are value types
/// and don't borrow, so they are simply re-wrapped.
fn into_static(node: saphyr::MarkedYaml<'_>) -> saphyr::MarkedYaml<'static> {
    use saphyr::{MarkedYaml, YamlData};
    let data: YamlData<'static, MarkedYaml<'static>> = match node.data {
        YamlData::Value(scalar) => YamlData::Value(scalar_into_static(scalar)),
        YamlData::Sequence(seq) => YamlData::Sequence(seq.into_iter().map(into_static).collect()),
        YamlData::Mapping(map) => YamlData::Mapping(
            map.into_iter()
                .map(|(k, v)| (into_static(k), into_static(v)))
                .collect(),
        ),
        YamlData::Alias(i) => YamlData::Alias(i),
        YamlData::BadValue => YamlData::BadValue,
        YamlData::Representation(cow, style, tag) => YamlData::Representation(
            std::borrow::Cow::Owned(cow.into_owned()),
            style,
            tag.map(|t| std::borrow::Cow::Owned(t.into_owned())),
        ),
        YamlData::Tagged(tag, boxed) => YamlData::Tagged(
            std::borrow::Cow::Owned(tag.into_owned()),
            Box::new(into_static(*boxed)),
        ),
    };
    MarkedYaml {
        span: node.span,
        data,
    }
}

fn scalar_into_static(scalar: saphyr::Scalar<'_>) -> saphyr::Scalar<'static> {
    use saphyr::Scalar;
    match scalar {
        Scalar::Null => Scalar::Null,
        Scalar::Boolean(b) => Scalar::Boolean(b),
        Scalar::Integer(i) => Scalar::Integer(i),
        Scalar::FloatingPoint(f) => Scalar::FloatingPoint(f),
        Scalar::String(cow) => Scalar::String(std::borrow::Cow::Owned(cow.into_owned())),
    }
}

/// Convert saphyr's char-indexed Marker positions into absolute byte offsets
/// in the full document. Saphyr's Marker::index() returns a *char* index
/// (verified against saphyr 0.0.6 source); leaving it as bytes would crash
/// on any multibyte character in a key or value (e.g. emoji in a description).
fn absolute_span(node: &saphyr::MarkedYaml<'_>, yaml_slice: &str, offset: usize) -> Range<usize> {
    let start = char_to_byte(yaml_slice, node.span.start.index()) + offset;
    let end = char_to_byte(yaml_slice, node.span.end.index()) + offset;
    start..end
}

/// Walk char boundaries to convert a char index into a byte offset.
/// Clamps to `s.len()` if `char_idx` is past the end (matches saphyr behavior
/// for EOF markers).
fn char_to_byte(s: &str, char_idx: usize) -> usize {
    s.char_indices()
        .nth(char_idx)
        .map(|(b, _)| b)
        .unwrap_or(s.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_frontmatter() {
        assert_eq!(locate("# Just a body\n"), None);
        assert_eq!(locate("hello"), None);
        assert_eq!(locate(""), None);
    }

    #[test]
    fn simple_block() {
        let text = "---\nname: foo\n---\nbody here\n";
        let loc = locate(text).unwrap();
        assert!(loc.terminated);
        assert_eq!(&text[loc.yaml.clone()], "name: foo");
        assert_eq!(&text[loc.body_start..], "body here\n");
    }

    #[test]
    fn empty_block() {
        let text = "---\n---\nbody\n";
        let loc = locate(text).unwrap();
        assert!(loc.terminated);
        assert_eq!(&text[loc.yaml.clone()], "");
    }

    #[test]
    fn block_at_eof_no_body() {
        let text = "---\nname: foo\n---\n";
        let loc = locate(text).unwrap();
        assert!(loc.terminated);
        assert_eq!(loc.body_start, text.len());
    }

    #[test]
    fn block_at_eof_no_trailing_newline_on_fence() {
        let text = "---\nname: foo\n---";
        let loc = locate(text).unwrap();
        assert!(loc.terminated);
        assert_eq!(loc.body_start, text.len());
    }

    #[test]
    fn unterminated_block() {
        let text = "---\nname: foo\nstuff\n";
        let loc = locate(text).unwrap();
        assert!(!loc.terminated);
        assert_eq!(loc.body_start, text.len());
    }

    #[test]
    fn opening_fence_must_be_first_line() {
        let text = "\n---\nname: foo\n---\n";
        assert_eq!(locate(text), None);
    }

    #[test]
    fn opening_fence_allows_trailing_whitespace() {
        let text = "---  \nname: foo\n---\n";
        let loc = locate(text).unwrap();
        assert!(loc.terminated);
        assert_eq!(&text[loc.yaml.clone()], "name: foo");
    }

    #[test]
    fn closing_fence_allows_trailing_whitespace() {
        let text = "---\nname: foo\n---   \nbody\n";
        let loc = locate(text).unwrap();
        assert!(loc.terminated);
        assert_eq!(&text[loc.body_start..], "body\n");
    }

    #[test]
    fn parse_simple_block() {
        let text = "---\nname: foo\ndescription: hi\n---\nbody\n";
        let p = parse(text).unwrap();
        assert!(p.error.is_none());
        assert_eq!(p.fields.len(), 2);
        assert_eq!(p.fields[0].name, "name");
        assert_eq!(p.fields[1].name, "description");
        assert_eq!(&text[p.fields[0].name_span.clone()], "name");
    }

    #[test]
    fn parse_records_yaml_error() {
        // Saphyr rejects mapping values in invalid indentation contexts.
        let text = "---\nfoo: bar\n  bad: indent\n---\nbody\n";
        let p = parse(text).unwrap();
        assert!(p.error.is_some());
    }

    #[test]
    fn parse_returns_none_when_no_block() {
        assert!(parse("just body\n").is_none());
    }

    #[test]
    fn parse_handles_multibyte_value() {
        // Emoji in description: 😀 is 4 UTF-8 bytes / 1 char / 2 UTF-16 code units.
        let text = "---\nname: foo\ndescription: hi 😀 bye\n---\nbody\n";
        let p = parse(text).unwrap();
        assert!(p.error.is_none(), "got error: {:?}", p.error);

        // Find the description field and slice the full text by its value_span.
        // If absolute_span didn't convert char→byte, this slice would panic or
        // produce garbage on the multibyte character.
        let desc = p.fields.iter().find(|f| f.name == "description").unwrap();
        let value = &text[desc.value_span.clone()];
        assert!(
            value.contains("😀"),
            "value_span slice should contain the emoji, got {value:?}",
        );

        // Slicing must land on char boundaries.
        let _ = &text[desc.name_span.clone()];
    }
}
