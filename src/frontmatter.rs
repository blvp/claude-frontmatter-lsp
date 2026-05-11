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
}
