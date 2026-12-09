//! End-to-end LSP tests: drive the real server binary over stdio JSON-RPC with
//! the same message sequences an editor sends (initialize → didOpen →
//! didChange* → hover/completion → didChangeWatchedFiles → didClose →
//! shutdown/exit), and assert on what comes back over the wire.
//!
//! Positions are UTF-16 code units, as in every LSP client that doesn't
//! negotiate `positionEncoding` (the server doesn't advertise one).
//!
//! Tests marked `#[should_panic(expected = "KNOWN BUG")]` are strict
//! expected-failures: they pass while the defect exists and start failing the
//! moment it's fixed, so the fixing PR must drop the attribute (each one names
//! the PR that fixes it, where one exists). Keep the assertion message
//! prefixed with "KNOWN BUG" so an unrelated panic doesn't count as the xfail.

mod common;

use common::*;
use serde_json::{json, Value};
use std::time::Duration;
use tempfile::TempDir;
use tokio::time::Instant;

// ---------------------------------------------------------------------------
// Workspace scaffolding
// ---------------------------------------------------------------------------

/// A throwaway project root with a `.claude/` dir, so the server's workspace
/// root detection and cross-ref index kick in.
struct Workspace {
    dir: TempDir,
}

impl Workspace {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join(".claude")).unwrap();
        Self { dir }
    }

    /// Canonical: macOS tempdirs sit behind a `/var` → `/private/var` symlink,
    /// and the server walks real paths when looking for `.claude/`.
    fn root(&self) -> std::path::PathBuf {
        self.dir.path().canonicalize().unwrap()
    }

    fn write(&self, rel: &str, text: &str) -> String {
        let p = self.root().join(rel);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(&p, text).unwrap();
        file_uri(&p)
    }
}

fn agent_md(name: &str) -> String {
    format!("---\nname: {name}\ndescription: test agent {name}\n---\n\nYou are {name}.\n")
}

fn skill_with_agent(agent: &str) -> String {
    format!(
        "---\nname: forked\ndescription: forks into a subagent\ncontext: fork\nagent: {agent}\n---\n\nBody.\n"
    )
}

async fn open_and_diagnose(client: &LspClient, uri: &str, text: &str) -> Vec<Value> {
    client.did_open(uri, text).await;
    client.diagnostics(uri).await
}

// ---------------------------------------------------------------------------
// Lifecycle & capabilities
// ---------------------------------------------------------------------------

#[tokio::test]
async fn initialize_advertises_capabilities() {
    let (client, resp) = LspClient::start(None).await;
    let caps = &resp["result"]["capabilities"];

    assert_eq!(
        resp["result"]["serverInfo"]["name"],
        "claude-frontmatter-lsp"
    );
    // 2 = Incremental. Clients (nvim included) then send ranged edits.
    let sync = &caps["textDocumentSync"];
    let kind = sync.as_i64().or_else(|| sync["change"].as_i64());
    assert_eq!(kind, Some(2), "expected incremental sync, got {sync}");
    assert_eq!(caps["hoverProvider"], json!(true));
    let triggers = caps["completionProvider"]["triggerCharacters"]
        .as_array()
        .expect("completion trigger characters");
    assert!(triggers.contains(&json!(":")) && triggers.contains(&json!("$")));
    // No positionEncoding advertised ⇒ UTF-16, which is what every test below uses.
    assert!(
        caps["positionEncoding"].is_null() || caps["positionEncoding"] == "utf-16",
        "unexpected positionEncoding {}",
        caps["positionEncoding"]
    );

    client.shutdown().await;
}

/// Editors send `shutdown`, `exit`, then close the pipe.
#[tokio::test]
async fn shutdown_exit_and_eof_terminates_cleanly() {
    let (client, _) = LspClient::start(None).await;
    client.shutdown().await;
    client.close_stdin().await;
    let status = client
        .wait_exit(Duration::from_secs(5))
        .await
        .expect("server did not exit after shutdown + exit + EOF");
    assert!(status.success(), "non-zero exit: {status:?}");
}

/// KNOWN BUG (no fix PR yet): per spec the server exits on the `exit`
/// notification. tower-lsp's `Server::serve` only returns on stdin EOF, so a
/// client that keeps the pipe open leaves an orphaned process.
#[tokio::test]
#[should_panic(expected = "KNOWN BUG")]
async fn exit_notification_alone_terminates() {
    let (client, _) = LspClient::start(None).await;
    client.shutdown().await;
    let status = client.wait_exit(Duration::from_secs(2)).await;
    assert!(
        status.is_some_and(|s| s.success()),
        "KNOWN BUG: server still running after `exit` with stdin open"
    );
}

#[tokio::test]
async fn non_claude_markdown_is_ignored() {
    let ws = Workspace::new();
    let uri = ws.write("README.md", "---\nbogus: 1\n---\n# Hi $ARGUMENTS\n");
    let (client, _) = LspClient::start(Some(&ws.root())).await;

    let diags = open_and_diagnose(&client, &uri, "---\nbogus: 1\n---\n# Hi $ARGUMENTS\n").await;
    assert!(
        diags.is_empty(),
        "README.md must not be validated: {diags:?}"
    );
    assert!(client.hover(&uri, 1, 1).await["result"].is_null());
    assert!(client.completion_labels(&uri, 3, 6).await.is_empty());

    client.shutdown().await;
}

// ---------------------------------------------------------------------------
// Robustness: bad input from the client must never kill the server
// ---------------------------------------------------------------------------

#[tokio::test]
async fn out_of_range_and_unknown_documents_do_not_crash() {
    let (client, _) = LspClient::start(None).await;
    let uri = "file:///tmp/e2e-robust/skills/x/SKILL.md";
    open_and_diagnose(&client, uri, "---\nname: x\ndescription: y\n---\n").await;

    // Positions past EOF / past end of line.
    for (l, c) in [(999, 0), (0, 999), (4, 0), (u32::MAX, u32::MAX)] {
        let h = client.hover(uri, l, c).await;
        assert!(h.get("error").is_none(), "hover({l},{c}) errored: {h}");
        let c = client.completion(uri, l, c).await;
        assert!(c.get("error").is_none(), "completion errored: {c}");
    }
    // Requests and edits on a document that was never opened.
    let ghost = "file:///tmp/e2e-robust/skills/ghost/SKILL.md";
    assert!(client.hover(ghost, 0, 0).await["result"].is_null());
    client.did_change_range(ghost, 2, (0, 0), (0, 0), "x").await;
    // Edit with a range past EOF on an open doc.
    client
        .did_change_range(uri, 2, (50, 0), (60, 0), "boom")
        .await;
    // Garbage that isn't valid YAML.
    client
        .did_change_full(uri, 3, "---\n: : :\n\t- [\n---\n")
        .await;
    let diags = client.diagnostics_for_version(uri, 3).await;
    assert!(
        find_diag(&diags, "YAML").is_some(),
        "expected YAML error: {diags:?}"
    );

    assert!(client.is_alive().await, "server died on malformed input");
    client.shutdown().await;
}

// ---------------------------------------------------------------------------
// UTF-16 positions
// ---------------------------------------------------------------------------

/// `🚀` is 1 char / 2 UTF-16 units / 4 bytes; `é` is 1 / 1 / 2. A server that
/// reports chars or bytes instead of UTF-16 units gets these ranges wrong.
#[tokio::test]
async fn utf16_diagnostic_range_after_astral_chars() {
    let (client, _) = LspClient::start(None).await;
    let uri = "file:///tmp/e2e-utf16/skills/u/SKILL.md";
    let text = "---\nname: u\ndescription: x\neffort: \"é🚀\"\n---\n";
    let diags = open_and_diagnose(&client, uri, text).await;

    let d = find_diag(&diags, "effort").expect("effort diagnostic");
    // `effort: ` = 8 units; `"é🚀"` = 1 + 1 + 2 + 1 = 5 units ⇒ 8..13.
    // (chars would give 8..12, bytes 8..16.)
    assert_eq!(range_of(d), [[3, 8], [3, 13]], "diag: {d}");

    client.shutdown().await;
}

#[tokio::test]
async fn utf16_body_variable_hover_and_completion() {
    let (client, _) = LspClient::start(None).await;
    let uri = "file:///tmp/e2e-utf16/skills/v/SKILL.md";
    // Line 4: `🚀é $ARGUMENTS` — `$` sits at UTF-16 column 4 (char 3, byte 7).
    let text = "---\nname: v\ndescription: x\n---\n🚀é $ARGUMENTS and $\n";
    open_and_diagnose(&client, uri, text).await;

    // Cursor at the end of `$ARGUMENTS` (UTF-16 col 14).
    let h = client.hover(uri, 4, 14).await;
    let md = h["result"]["contents"]["value"]
        .as_str()
        .unwrap_or_default();
    assert!(md.contains("ARGUMENTS"), "hover: {h}");
    assert_eq!(range_of(&h["result"]), [[4, 4], [4, 14]], "hover: {h}");

    // Trailing `$` at UTF-16 col 19; cursor right after it at col 20.
    let labels = client.completion_labels(uri, 4, 20).await;
    assert!(labels.iter().any(|l| l == "$ARGUMENTS"), "{labels:?}");

    client.shutdown().await;
}

/// KNOWN BUG (no fix PR yet): body-variable hover only resolves when the
/// cursor sits at the *end* of the token. `position::body_variable_or_outside`
/// takes the span `$..cursor`, so mid-token the needle is a prefix (`AR`) and
/// `hover::matches_body_var` (`needle.starts_with(matcher)`) rejects it.
#[tokio::test]
#[should_panic(expected = "KNOWN BUG")]
async fn body_variable_hover_mid_token() {
    let (client, _) = LspClient::start(None).await;
    let uri = "file:///tmp/e2e-utf16/skills/mid/SKILL.md";
    let text = "---\nname: mid\ndescription: x\n---\nRun $ARGUMENTS now\n";
    open_and_diagnose(&client, uri, text).await;

    let h = client.hover(uri, 4, 7).await; // on the `G`
    client.shutdown().await;
    assert!(
        !h["result"].is_null(),
        "KNOWN BUG: no hover mid-token on $ARGUMENTS — {h}"
    );
    assert_eq!(range_of(&h["result"]), [[4, 4], [4, 14]], "hover: {h}");
}

/// Incremental edit whose range is expressed in UTF-16 on a line with a
/// surrogate pair. A wrong conversion splices at the wrong offset and the
/// follow-up diagnostic lands elsewhere (or never appears).
#[tokio::test]
async fn utf16_incremental_edit_on_line_with_emoji() {
    let (client, _) = LspClient::start(None).await;
    let uri = "file:///tmp/e2e-utf16/skills/w/SKILL.md";
    // Line 2: `description: 🚀 x` → `x` at UTF-16 16..17.
    let text = "---\nname: w\ndescription: 🚀 x\n---\n";
    let diags = open_and_diagnose(&client, uri, text).await;
    assert!(errors(&diags).is_empty(), "{diags:?}");

    client
        .did_change_range(uri, 2, (2, 16), (2, 17), "y\neffort: extreme")
        .await;
    let diags = client.diagnostics_for_version(uri, 2).await;
    let d = find_diag(&diags, "effort").expect("effort diagnostic after edit");
    assert_eq!(range_of(d), [[3, 8], [3, 15]], "diag: {d}");

    // Description must be exactly `🚀 y` — hover its key to prove line 2 intact.
    let h = client.hover(uri, 2, 3).await;
    assert_eq!(range_of(&h["result"]), [[2, 0], [2, 11]], "hover: {h}");

    client.shutdown().await;
}

/// Per spec, a column past the end of the line clamps to the line end (it must
/// not spill onto the next line).
///
/// KNOWN BUG on v0.1.0: `document::lsp_pos_to_char_idx` walks over the `\n`
/// onto the next line. Fixed by PR #3 — drop `should_panic` when it lands.
#[tokio::test]
async fn column_past_line_end_clamps() {
    let (client, _) = LspClient::start(None).await;
    let uri = "file:///tmp/e2e-utf16/skills/c/SKILL.md";
    let text = "---\nname: c\ndescription: x\neffort: \n---\n";
    open_and_diagnose(&client, uri, text).await;

    let labels = client.completion_labels(uri, 3, 200).await;
    assert!(
        labels.iter().any(|l| l == "low"),
        "KNOWN BUG: column past EOL spilled to next line — {labels:?}"
    );

    // Incremental insert at a clamped column appends to line 3, not line 4.
    client
        .did_change_range(uri, 2, (3, 200), (3, 200), "bogus")
        .await;
    let diags = client.diagnostics_for_version(uri, 2).await;
    let d = find_diag(&diags, "effort").expect("bad effort value");
    assert_eq!(range_of(d), [[3, 8], [3, 13]], "{d}");

    client.shutdown().await;
}

// ---------------------------------------------------------------------------
// Line breaks
// ---------------------------------------------------------------------------

#[tokio::test]
async fn crlf_line_endings() {
    let (client, _) = LspClient::start(None).await;
    let uri = "file:///tmp/e2e-eol/skills/crlf/SKILL.md";
    let text =
        "---\r\nname: crlf\r\ndescription: x\r\neffort: extreme\r\n---\r\n\r\nBody $ARGUMENTS\r\n";
    let diags = open_and_diagnose(&client, uri, text).await;

    let d = find_diag(&diags, "effort").expect("effort diagnostic");
    // Range must stop before `\r`.
    assert_eq!(range_of(d), [[3, 8], [3, 15]], "{d}");
    let h = client.hover(uri, 6, 15).await;
    assert_eq!(range_of(&h["result"]), [[6, 5], [6, 15]], "{h}");

    // Ranged edit on a CRLF line: replace the bad value in place.
    client
        .did_change_range(uri, 2, (3, 8), (3, 15), "low")
        .await;
    let diags = client.diagnostics_for_version(uri, 2).await;
    assert!(errors(&diags).is_empty(), "{diags:?}");

    client.shutdown().await;
}

/// LSP recognises only `\n`, `\r\n`, `\r` as line breaks. U+2028 (LINE
/// SEPARATOR) and U+0085 (NEL) are ordinary characters and must not shift
/// line numbers.
///
/// KNOWN BUG on v0.1.0: ropey's default `unicode_lines` feature splits on
/// them. Fixed by PR #3 (ropey `cr_lines` only) — drop `should_panic` then.
#[tokio::test]
async fn unicode_line_separators_do_not_shift_lines() {
    let (client, _) = LspClient::start(None).await;
    let uri = "file:///tmp/e2e-eol/skills/ls/SKILL.md";
    let text = "---\nname: ls\ndescription: a\u{2028}b\u{0085}c\neffort: extreme\n---\n";
    let diags = open_and_diagnose(&client, uri, text).await;

    client.shutdown().await;
    let d = find_diag(&diags, "effort").expect("effort diagnostic");
    assert_eq!(
        range_of(d),
        [[3, 8], [3, 15]],
        "KNOWN BUG: U+2028/U+0085 counted as line breaks — {d}"
    );
}

#[tokio::test]
async fn lone_cr_line_endings() {
    let (client, _) = LspClient::start(None).await;
    let uri = "file:///tmp/e2e-eol/skills/cr/SKILL.md";
    let text = "---\rname: cr\rdescription: x\reffort: extreme\r---\r";
    client.did_open(uri, text).await;
    let diags = client.diagnostics(uri).await;
    // Whether or not the frontmatter locator accepts bare-CR files, any
    // diagnostic it reports must use LSP line numbering.
    for d in &diags {
        let [[l, _], _] = range_of(d);
        assert!(l <= 4, "line {l} out of range for 5-line doc: {d}");
    }
    assert!(client.is_alive().await);
    client.shutdown().await;
}

// ---------------------------------------------------------------------------
// Debounce & versioning
// ---------------------------------------------------------------------------

/// A burst of edits inside the 300 ms window yields exactly one publish, for
/// the final version, and not before the window elapses.
#[tokio::test]
async fn debounce_coalesces_burst_into_one_publish() {
    let (client, _) = LspClient::start(None).await;
    let uri = "file:///tmp/e2e-debounce/skills/d/SKILL.md";
    open_and_diagnose(&client, uri, "---\nname: d\ndescription: x\n---\n").await;

    let mut last_edit = Instant::now();
    for v in 2..=8 {
        let effort = if v == 8 { "extreme" } else { "low" };
        client
            .did_change_full(
                uri,
                v,
                &format!("---\nname: d\ndescription: x\neffort: {effort}\n---\n"),
            )
            .await;
        last_edit = Instant::now();
        tokio::time::sleep(Duration::from_millis(10)).await;
    }

    let first = client
        .next_diagnostics(uri, DIAG_TIMEOUT)
        .await
        .expect("no diagnostics after burst");
    let waited = first.at.duration_since(last_edit);
    assert!(
        waited >= Duration::from_millis(250),
        "published {waited:?} after last edit; debounce is 300 ms"
    );
    let v = &first.msg["params"]["version"];
    assert!(
        v.is_null() || v == 8,
        "published for stale version: {}",
        first.msg
    );
    let diags = first.msg["params"]["diagnostics"].as_array().unwrap();
    let d =
        find_diag(diags, "effort").unwrap_or_else(|| panic!("final edit not validated: {diags:?}"));
    assert_eq!(range_of(d), [[3, 8], [3, 15]], "{d}");

    // Nothing else trickles in for the intermediate versions.
    tokio::time::sleep(Duration::from_millis(800)).await;
    let extra = client.drain_diagnostics(uri).await;
    assert!(
        extra.is_empty(),
        "extra publishes: {:?}",
        extra.iter().map(|i| &i.msg).collect::<Vec<_>>()
    );

    client.shutdown().await;
}

/// Debounce is per document: a burst on A must not swallow B's publish.
#[tokio::test]
async fn debounce_is_per_document() {
    let (client, _) = LspClient::start(None).await;
    let a = "file:///tmp/e2e-debounce/skills/a/SKILL.md";
    let b = "file:///tmp/e2e-debounce/skills/b/SKILL.md";
    client
        .did_open(a, "---\nname: a\ndescription: x\neffort: bad-a\n---\n")
        .await;
    client
        .did_open(b, "---\nname: b\ndescription: x\neffort: bad-b\n---\n")
        .await;

    let da = client.diagnostics(a).await;
    let db = client.diagnostics(b).await;
    let ea = find_diag(&da, "effort").unwrap_or_else(|| panic!("{da:?}"));
    let eb = find_diag(&db, "effort").unwrap_or_else(|| panic!("{db:?}"));
    assert_eq!(range_of(ea), [[3, 8], [3, 13]]);
    assert_eq!(range_of(eb), [[3, 8], [3, 13]]);

    client.shutdown().await;
}

#[tokio::test]
async fn did_close_clears_diagnostics_and_cancels_pending() {
    let (client, _) = LspClient::start(None).await;
    let uri = "file:///tmp/e2e-debounce/skills/close/SKILL.md";
    let diags = open_and_diagnose(
        &client,
        uri,
        "---\nname: c\ndescription: x\neffort: nope\n---\n",
    )
    .await;
    assert!(!diags.is_empty());

    // Edit then close inside the debounce window: the pending publish must be
    // cancelled, and the close must publish an empty set.
    client
        .did_change_full(uri, 2, "---\nname: c\neffort: nope2\n---\n")
        .await;
    client.did_close(uri).await;
    let cleared = client.diagnostics(uri).await;
    assert!(cleared.is_empty(), "close should clear: {cleared:?}");

    tokio::time::sleep(Duration::from_millis(600)).await;
    let late = client.drain_diagnostics(uri).await;
    assert!(
        late.is_empty(),
        "stale publish after close: {:?}",
        late.iter().map(|i| &i.msg).collect::<Vec<_>>()
    );

    client.shutdown().await;
}

// ---------------------------------------------------------------------------
// Cross-file index (.claude/agents, .claude/skills)
// ---------------------------------------------------------------------------

#[tokio::test]
async fn crossref_agent_resolves_against_workspace_agents() {
    let ws = Workspace::new();
    ws.write(".claude/agents/reviewer.md", &agent_md("reviewer"));
    let ok = ws.write(".claude/skills/ok/SKILL.md", &skill_with_agent("reviewer"));
    let bad = ws.write(".claude/skills/bad/SKILL.md", &skill_with_agent("nobody"));
    let builtin = ws.write(".claude/skills/bi/SKILL.md", &skill_with_agent("Explore"));
    let (client, _) = LspClient::start(Some(&ws.root())).await;

    let d = open_and_diagnose(&client, &ok, &skill_with_agent("reviewer")).await;
    assert!(find_diag(&d, "Unknown subagent").is_none(), "{d:?}");
    let d = open_and_diagnose(&client, &builtin, &skill_with_agent("Explore")).await;
    assert!(find_diag(&d, "Unknown subagent").is_none(), "{d:?}");
    let d = open_and_diagnose(&client, &bad, &skill_with_agent("nobody")).await;
    let w = find_diag(&d, "Unknown subagent `nobody`").expect("warn on unknown agent");
    assert_eq!(w["severity"], 2);
    assert_eq!(range_of(w), [[4, 7], [4, 13]], "{w}");

    client.shutdown().await;
}

#[tokio::test]
async fn crossref_completion_lists_workspace_agents_and_skills() {
    let ws = Workspace::new();
    ws.write(".claude/agents/reviewer.md", &agent_md("reviewer"));
    ws.write(
        ".claude/skills/deploy/SKILL.md",
        "---\nname: deploy\ndescription: d\n---\n",
    );
    let skill_text = "---\nname: s\ndescription: x\ncontext: fork\nagent: \n---\n";
    let skill = ws.write(".claude/skills/s/SKILL.md", skill_text);
    let agent_text = "---\nname: a\ndescription: x\nskills:\n  - \n---\n";
    let agent = ws.write(".claude/agents/a.md", agent_text);
    let (client, _) = LspClient::start(Some(&ws.root())).await;

    open_and_diagnose(&client, &skill, skill_text).await;
    let labels = client.completion_labels(&skill, 4, 7).await;
    assert!(labels.iter().any(|l| l == "reviewer"), "{labels:?}");
    assert!(
        labels.iter().any(|l| l == "general-purpose"),
        "builtins: {labels:?}"
    );

    open_and_diagnose(&client, &agent, agent_text).await;
    let labels = client.completion_labels(&agent, 4, 4).await;
    assert!(labels.iter().any(|l| l == "deploy"), "{labels:?}");

    client.shutdown().await;
}

/// Nested workspace: the root is the nearest ancestor holding `.claude/`.
#[tokio::test]
async fn crossref_uses_nearest_claude_root() {
    let ws = Workspace::new();
    ws.write(".claude/agents/outer.md", &agent_md("outer"));
    ws.write("pkg/.claude/agents/inner.md", &agent_md("inner"));
    let uri = ws.write("pkg/.claude/skills/s/SKILL.md", &skill_with_agent("inner"));
    let (client, _) = LspClient::start(Some(&ws.root())).await;

    let d = open_and_diagnose(&client, &uri, &skill_with_agent("inner")).await;
    assert!(find_diag(&d, "Unknown subagent").is_none(), "{d:?}");
    client
        .did_change_full(&uri, 2, &skill_with_agent("outer"))
        .await;
    let d = client.diagnostics_for_version(&uri, 2).await;
    assert!(find_diag(&d, "Unknown subagent `outer`").is_some(), "{d:?}");

    client.shutdown().await;
}

/// Claude Code resolves subagents by their frontmatter `name:`, not the
/// filename: an agent in `reviewer.md` named `code-reviewer` must resolve.
#[tokio::test]
async fn crossref_agent_matched_by_frontmatter_name() {
    let ws = Workspace::new();
    ws.write(".claude/agents/reviewer.md", &agent_md("code-reviewer"));
    let uri = ws.write(
        ".claude/skills/s/SKILL.md",
        &skill_with_agent("code-reviewer"),
    );
    let (client, _) = LspClient::start(Some(&ws.root())).await;

    let d = open_and_diagnose(&client, &uri, &skill_with_agent("code-reviewer")).await;
    client.shutdown().await;
    assert!(
        find_diag(&d, "Unknown subagent").is_none(),
        "agent resolved by filename, not `name:` — {d:?}"
    );
}

/// An agent created after the first request resolves once the client reports
/// it via `workspace/didChangeWatchedFiles`.
#[tokio::test]
async fn crossref_index_refreshes_on_watched_file_change() {
    let ws = Workspace::new();
    let uri = ws.write(".claude/skills/s/SKILL.md", &skill_with_agent("late"));
    let (client, _) = LspClient::start(Some(&ws.root())).await;

    let d = open_and_diagnose(&client, &uri, &skill_with_agent("late")).await;
    assert!(
        find_diag(&d, "Unknown subagent `late`").is_some(),
        "precondition: {d:?}"
    );

    let agent_uri = ws.write(".claude/agents/late.md", &agent_md("late"));
    client
        .notify(
            "workspace/didChangeWatchedFiles",
            json!({ "changes": [{ "uri": agent_uri, "type": 1 }] }),
        )
        .await;
    // Touch the skill so diagnostics recompute against the (hopefully) fresh index.
    client
        .did_change_full(&uri, 2, &skill_with_agent("late"))
        .await;
    let d = client.diagnostics_for_version(&uri, 2).await;
    let alive = client.is_alive().await;
    let registrations = client.seen("client/registerCapability").await;
    client.shutdown().await;

    assert!(alive, "server died on didChangeWatchedFiles");
    assert!(
        registrations.iter().any(|r| r["params"]["registrations"][0]["method"]
            == "workspace/didChangeWatchedFiles"),
        "server never asked the client to watch files: {registrations:?}"
    );
    assert!(
        find_diag(&d, "Unknown subagent").is_none(),
        "index not refreshed after didChangeWatchedFiles — {d:?}"
    );
}

// ---------------------------------------------------------------------------
// Every file kind round-trips through a real session
// ---------------------------------------------------------------------------

#[tokio::test]
async fn every_file_kind_validates_and_hovers() {
    let ws = Workspace::new();
    let cases: &[(&str, &str, (u32, u32))] = &[
        (
            ".claude/skills/k/SKILL.md",
            "---\nname: k\ndescription: d\n---\n",
            (1, 1),
        ),
        (
            ".claude/agents/k.md",
            "---\nname: k\ndescription: d\n---\n",
            (1, 1),
        ),
        (
            ".claude/commands/k.md",
            "---\ndescription: d\n---\n",
            (1, 1),
        ),
        (
            ".claude/output-styles/k.md",
            "---\nname: k\ndescription: d\n---\n",
            (1, 1),
        ),
    ];
    let (client, _) = LspClient::start(Some(&ws.root())).await;
    for (rel, text, (l, c)) in cases {
        let uri = ws.write(rel, text);
        let d = open_and_diagnose(&client, &uri, text).await;
        assert!(errors(&d).is_empty(), "{rel}: {d:?}");
        let h = client.hover(&uri, *l, *c).await;
        assert!(!h["result"].is_null(), "{rel}: no hover at ({l},{c}): {h}");
    }
    client.shutdown().await;
}

// ---------------------------------------------------------------------------
// Workspace graph rules (CFL1xx / CFL2xx)
// ---------------------------------------------------------------------------

fn code_of(d: &Value) -> &str {
    d["code"].as_str().unwrap_or("")
}

fn with_code<'a>(diags: &'a [Value], code: &str) -> Vec<&'a Value> {
    diags.iter().filter(|d| code_of(d) == code).collect()
}

/// Wait until a publish for `uri` satisfies `pred`; returns that publish.
async fn diagnostics_until(
    client: &LspClient,
    uri: &str,
    pred: impl Fn(&[Value]) -> bool,
) -> Vec<Value> {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        let n = client
            .next_diagnostics(uri, left)
            .await
            .unwrap_or_else(|| panic!("no matching diagnostics for {uri}"));
        let d = n.msg["params"]["diagnostics"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        if pred(&d) {
            return d;
        }
    }
}

/// Problems in files nobody opened are published once the server starts, so
/// `:copen` shows a repo's broken references without visiting each file.
#[tokio::test]
async fn graph_reports_unopened_files_on_startup() {
    let ws = Workspace::new();
    let agent = ws.write(
        ".claude/agents/a.md",
        "---\nname: a\ndescription: d\nskills: [deplyo]\n---\n",
    );
    ws.write(
        ".claude/skills/deploy/SKILL.md",
        "---\ndescription: d\n---\n",
    );
    let (client, _) = LspClient::start(Some(&ws.root())).await;

    let d = client.diagnostics(&agent).await;
    client.shutdown().await;
    let hit = with_code(&d, "CFL101");
    assert_eq!(hit.len(), 1, "{d:?}");
    assert_eq!(hit[0]["severity"], 2);
    assert_eq!(range_of(hit[0]), [[3, 9], [3, 15]]);
    assert!(hit[0]["message"]
        .as_str()
        .unwrap()
        .contains("Did you mean `deploy`"));
}

/// Editing a skill's `allowed-tools` (unsaved buffer) republishes the agent that
/// preloads it, which isn't open.
#[tokio::test]
async fn graph_edit_republishes_dependent_file() {
    let ws = Workspace::new();
    let agent = ws.write(
        ".claude/agents/a.md",
        "---\nname: a\ndescription: d\ntools: Read\nskills: s\n---\n",
    );
    let v1 = "---\ndescription: d\nallowed-tools: Read\n---\n";
    let skill = ws.write(".claude/skills/s/SKILL.md", v1);
    let (client, _) = LspClient::start(Some(&ws.root())).await;

    let d = open_and_diagnose(&client, &skill, v1).await;
    assert!(d.is_empty(), "{d:?}");
    client
        .did_change_full(
            &skill,
            2,
            "---\ndescription: d\nallowed-tools: Read Bash(make *)\n---\n",
        )
        .await;
    let d = diagnostics_until(&client, &agent, |d| !d.is_empty()).await;
    let gap = with_code(&d, "CFL201");
    assert_eq!(gap.len(), 1, "{d:?}");
    assert!(gap[0]["message"].as_str().unwrap().contains("`Bash`"));

    // Reverting the buffer clears it again.
    client.did_change_full(&skill, 3, v1).await;
    let d = diagnostics_until(&client, &agent, |d| d.is_empty()).await;
    assert!(d.is_empty());
    client.shutdown().await;
}

/// Quick fixes ride in `Diagnostic.data` and come back as code actions: a
/// did-you-mean rename and a cross-file "add missing tools" edit.
#[tokio::test]
async fn graph_code_actions_fix_references_and_tool_gaps() {
    let ws = Workspace::new();
    let agent_text = "---\nname: a\ndescription: d\ntools: Read\n---\n";
    let agent = ws.write(".claude/agents/a.md", agent_text);
    let skill_text = "---\ndescription: d\ncontext: fork\nagent: aa\nbackground: false\nallowed-tools: Edit\n---\n";
    let skill = ws.write(".claude/skills/s/SKILL.md", skill_text);
    let (client, _) = LspClient::start(Some(&ws.root())).await;

    let d = open_and_diagnose(&client, &skill, skill_text).await;
    let unresolved = with_code(&d, "CFL102");
    assert_eq!(unresolved.len(), 1, "{d:?}");
    let resp = client
        .request(
            "textDocument/codeAction",
            json!({
                "textDocument": { "uri": skill },
                "range": unresolved[0]["range"],
                "context": { "diagnostics": [unresolved[0]] }
            }),
        )
        .await;
    let action = &resp["result"][0];
    assert_eq!(action["kind"], "quickfix");
    assert_eq!(action["title"], "Change to `a`");
    let edits = &action["edit"]["changes"][&skill];
    assert_eq!(edits[0]["newText"], "a");
    assert_eq!(range_of(&edits[0]), [[3, 7], [3, 9]]);

    // Apply the rename; now the fork target lacks `Edit`.
    let fixed = skill_text.replace("agent: aa", "agent: a");
    client.did_change_full(&skill, 2, &fixed).await;
    let d = client.diagnostics_for_version(&skill, 2).await;
    let gap = with_code(&d, "CFL201");
    assert_eq!(gap.len(), 1, "{d:?}");
    let resp = client
        .request(
            "textDocument/codeAction",
            json!({
                "textDocument": { "uri": skill },
                "range": gap[0]["range"],
                "context": { "diagnostics": [gap[0]] }
            }),
        )
        .await;
    let action = &resp["result"][0];
    let edits = &action["edit"]["changes"][&agent];
    assert_eq!(edits[0]["newText"], ", Edit", "{resp}");
    assert_eq!(range_of(&edits[0]), [[3, 11], [3, 11]]);
    client.shutdown().await;
}

/// Severity comes from `initializationOptions.rules`; `didChangeConfiguration`
/// can turn a rule off, which republishes without it.
#[tokio::test]
async fn graph_rule_severity_is_configurable() {
    let ws = Workspace::new();
    let text = "---\ndescription: d\ncontext: fork\nagent: ghost\n---\n";
    let skill = ws.write(".claude/skills/s/SKILL.md", text);
    let (client, _) = LspClient::start_with(
        Some(&ws.root()),
        json!({ "rules": { "unresolved-agent": "error" } }),
    )
    .await;

    let d = diagnostics_until(&client, &skill, |d| !d.is_empty()).await;
    assert_eq!(with_code(&d, "CFL102")[0]["severity"], 1, "{d:?}");

    client
        .notify(
            "workspace/didChangeConfiguration",
            json!({ "settings": { "claude-frontmatter-lsp": { "rules": { "CFL102": "off" } } } }),
        )
        .await;
    let d = diagnostics_until(&client, &skill, |d| d.is_empty()).await;
    assert!(d.is_empty());
    client.shutdown().await;
}

/// Declaring the server in `.mcp.json` resolves `mcp__…` references once the
/// client reports the new file; the closed agent file is republished clean.
#[tokio::test]
async fn graph_mcp_json_change_resolves_servers() {
    let ws = Workspace::new();
    let agent = ws.write(
        ".claude/agents/a.md",
        "---\nname: a\ndescription: d\ntools: mcp__github__create_issue\n---\n",
    );
    let (client, _) = LspClient::start(Some(&ws.root())).await;

    let d = client.diagnostics(&agent).await;
    assert_eq!(with_code(&d, "CFL105").len(), 1, "{d:?}");
    assert_eq!(range_of(with_code(&d, "CFL105")[0]), [[3, 12], [3, 18]]);

    let mcp = ws.write(".mcp.json", r#"{"mcpServers":{"github":{"command":"gh"}}}"#);
    client
        .notify(
            "workspace/didChangeWatchedFiles",
            json!({ "changes": [{ "uri": mcp, "type": 1 }] }),
        )
        .await;
    let d = diagnostics_until(&client, &agent, |d| d.is_empty()).await;
    assert!(d.is_empty());
    let registrations = client.seen("client/registerCapability").await;
    client.shutdown().await;
    let globs =
        registrations[0]["params"]["registrations"][0]["registerOptions"]["watchers"].to_string();
    assert!(
        globs.contains(".mcp.json") && globs.contains("commands"),
        "{globs}"
    );
}

/// Closing a file drops its schema diagnostics but keeps graph findings for the
/// saved copy on disk.
#[tokio::test]
async fn graph_findings_survive_did_close() {
    let ws = Workspace::new();
    let text = "---\ndescription: d\nagent: Explore\neffort: nope\n---\n";
    let skill = ws.write(".claude/skills/s/SKILL.md", text);
    let (client, _) = LspClient::start(Some(&ws.root())).await;
    client.diagnostics(&skill).await; // startup publish (graph only)

    let d = open_and_diagnose(&client, &skill, text).await;
    assert!(find_diag(&d, "`effort` must be one of").is_some(), "{d:?}");
    assert_eq!(with_code(&d, "CFL103").len(), 1, "{d:?}");

    client.did_close(&skill).await;
    let d = client.diagnostics(&skill).await;
    client.shutdown().await;
    assert!(find_diag(&d, "`effort`").is_none(), "{d:?}");
    assert_eq!(with_code(&d, "CFL103").len(), 1, "{d:?}");
}

/// Pull mode (opt-in): `workspace/diagnostic` reports every file, opened or
/// not; nothing is pushed; an edit that changes another file's findings sends
/// `workspace/diagnostic/refresh`.
#[tokio::test]
async fn graph_pull_mode_serves_workspace_diagnostics() {
    let ws = Workspace::new();
    let agent = ws.write(
        ".claude/agents/a.md",
        "---\nname: a\ndescription: d\ntools: Read\nskills: [s, ghost]\n---\n",
    );
    let v1 = "---\ndescription: d\neffort: nope\nallowed-tools: Read\n---\n";
    let skill = ws.write(".claude/skills/s/SKILL.md", v1);
    let (client, resp) =
        LspClient::start_pull(Some(&ws.root()), json!({ "diagnostics_mode": "pull" })).await;
    let caps = &resp["result"]["capabilities"]["diagnosticProvider"];
    assert_eq!(caps["workspaceDiagnostics"], true, "{resp}");
    assert_eq!(caps["interFileDependencies"], true);

    let report = client
        .request("workspace/diagnostic", json!({ "previousResultIds": [] }))
        .await;
    let items = report["result"]["items"].as_array().unwrap().clone();
    let for_uri = |items: &[Value], uri: &str| -> Vec<Value> {
        items
            .iter()
            .find(|i| i["uri"] == uri)
            .map(|i| i["items"].as_array().unwrap().clone())
            .unwrap_or_else(|| panic!("no report for {uri}: {items:?}"))
    };
    assert_eq!(with_code(&for_uri(&items, &agent), "CFL101").len(), 1);
    // Unopened: graph findings only, no schema diagnostics yet.
    assert!(for_uri(&items, &skill).is_empty());

    client.did_open(&skill, v1).await;
    let doc = client
        .request(
            "textDocument/diagnostic",
            json!({ "textDocument": { "uri": skill } }),
        )
        .await;
    assert_eq!(doc["result"]["kind"], "full");
    let d = doc["result"]["items"].as_array().unwrap().clone();
    assert!(find_diag(&d, "`effort` must be one of").is_some(), "{doc}");

    client
        .did_change_full(
            &skill,
            2,
            "---\ndescription: d\nallowed-tools: Read Bash\n---\n",
        )
        .await;
    let deadline = Instant::now() + Duration::from_secs(3);
    while client.seen("workspace/diagnostic/refresh").await.is_empty() {
        assert!(Instant::now() < deadline, "no workspace/diagnostic/refresh");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    let report = client
        .request("workspace/diagnostic", json!({ "previousResultIds": [] }))
        .await;
    let items = report["result"]["items"].as_array().unwrap().clone();
    assert_eq!(with_code(&for_uri(&items, &agent), "CFL201").len(), 1);
    let pushed = client.seen("textDocument/publishDiagnostics").await;
    client.shutdown().await;
    assert!(pushed.is_empty(), "pull mode must not push: {pushed:?}");
}

/// A pull-capable client still gets push (workspace-wide) unless it opts in.
#[tokio::test]
async fn graph_push_is_default_even_for_pull_capable_clients() {
    let ws = Workspace::new();
    let agent = ws.write(
        ".claude/agents/a.md",
        "---\nname: a\ndescription: d\nskills: ghost\n---\n",
    );
    let (client, resp) = LspClient::start_pull(Some(&ws.root()), Value::Null).await;
    assert!(resp["result"]["capabilities"]["diagnosticProvider"].is_null());
    let d = client.diagnostics(&agent).await;
    client.shutdown().await;
    assert_eq!(with_code(&d, "CFL101").len(), 1);
}
