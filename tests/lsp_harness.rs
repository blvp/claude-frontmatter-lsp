//! Integration tests: spawn claude-frontmatter-lsp as a child process and
//! drive it via raw LSP JSON-RPC over stdin/stdout.
#![allow(dead_code)]

use serde_json::{json, Value};
use std::collections::VecDeque;
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::Arc;
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, Command};
use tokio::sync::Mutex;
use tokio::time::timeout;

// Cargo builds the bin for integration tests and exposes its path; a
// hardcoded `target/debug` breaks under `CARGO_TARGET_DIR` or `--release`.
const BINARY: &str = env!("CARGO_BIN_EXE_claude-frontmatter-lsp");
const FIXTURES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures");
const DIAG_TIMEOUT_SECS: u64 = 3; // 300 ms debounce + slack

// ---------------------------------------------------------------------------
// LspClient transport scaffolding
// ---------------------------------------------------------------------------

struct LspClient {
    stdin: Mutex<tokio::process::ChildStdin>,
    next_id: Arc<AtomicI64>,
    pending_tx: Arc<Mutex<std::collections::HashMap<i64, tokio::sync::oneshot::Sender<Value>>>>,
    notifications: Arc<Mutex<VecDeque<Value>>>,
    _child: Child,
}

impl LspClient {
    async fn spawn() -> Self {
        let mut child = Command::new(BINARY)
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::null())
            .spawn()
            .expect("Failed to spawn claude-frontmatter-lsp. Run `cargo build` first.");

        let stdin = child.stdin.take().unwrap();
        let stdout = child.stdout.take().unwrap();

        let pending_tx: Arc<
            Mutex<std::collections::HashMap<i64, tokio::sync::oneshot::Sender<Value>>>,
        > = Arc::new(Mutex::new(std::collections::HashMap::new()));
        let notifications: Arc<Mutex<VecDeque<Value>>> = Arc::new(Mutex::new(VecDeque::new()));

        // Background reader task: Content-Length framing → route to pending or notifications.
        let pending_tx_bg = pending_tx.clone();
        let notifications_bg = notifications.clone();
        tokio::spawn(async move {
            let mut reader = BufReader::new(stdout);
            loop {
                // Read headers
                let mut content_length: Option<usize> = None;
                loop {
                    let mut line = String::new();
                    if reader.read_line(&mut line).await.unwrap_or(0) == 0 {
                        return; // EOF
                    }
                    let line = line.trim();
                    if line.is_empty() {
                        break;
                    }
                    if let Some(val) = line.strip_prefix("Content-Length: ") {
                        content_length = val.trim().parse().ok();
                    }
                }
                let len = match content_length {
                    Some(l) => l,
                    None => continue,
                };
                // Read body
                let mut buf = vec![0u8; len];
                if reader.read_exact(&mut buf).await.is_err() {
                    return;
                }
                let msg: Value = match serde_json::from_slice(&buf) {
                    Ok(v) => v,
                    Err(_) => continue,
                };
                // Route: response (has id, no method) vs notification (has method, no id)
                let id = msg.get("id").and_then(|v| v.as_i64());
                let has_method = msg.get("method").is_some();

                if let Some(id) = id {
                    if !has_method {
                        // Response to a request
                        let sender = pending_tx_bg.lock().await.remove(&id);
                        if let Some(tx) = sender {
                            let _ = tx.send(msg);
                        }
                        continue;
                    }
                }
                // Notification or server-initiated request
                notifications_bg.lock().await.push_back(msg);
            }
        });

        Self {
            stdin: Mutex::new(stdin),
            next_id: Arc::new(AtomicI64::new(1)),
            pending_tx,
            notifications,
            _child: child,
        }
    }

    async fn send_request(&self, method: &str, params: Option<Value>) -> Value {
        let id = self.next_id.fetch_add(1, Ordering::SeqCst);
        let mut msg = json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": method,
        });
        if let Some(p) = params {
            msg["params"] = p;
        }
        let (tx, rx) = tokio::sync::oneshot::channel();
        self.pending_tx.lock().await.insert(id, tx);
        self.write_message(&msg).await;
        timeout(Duration::from_secs(10), rx)
            .await
            .expect("Request timed out")
            .expect("Response channel dropped")
    }

    async fn send_notification(&self, method: &str, params: Option<Value>) {
        let mut msg = json!({
            "jsonrpc": "2.0",
            "method": method,
        });
        if let Some(p) = params {
            msg["params"] = p;
        }
        self.write_message(&msg).await;
    }

    async fn write_message(&self, msg: &Value) {
        let body = serde_json::to_string(msg).unwrap();
        let frame = format!("Content-Length: {}\r\n\r\n{}", body.len(), body);
        let mut stdin = self.stdin.lock().await;
        stdin.write_all(frame.as_bytes()).await.unwrap();
    }

    async fn wait_for_notification(&self, method: &str) -> Value {
        let deadline = tokio::time::Instant::now() + Duration::from_secs(DIAG_TIMEOUT_SECS);
        loop {
            assert!(
                tokio::time::Instant::now() < deadline,
                "Timeout waiting for notification: {method}"
            );
            let found = {
                let mut queue = self.notifications.lock().await;
                let pos = queue
                    .iter()
                    .position(|n| n["method"].as_str() == Some(method));
                pos.map(|i| {
                    let mut v: Vec<Value> = queue.drain(..).collect();
                    let found = v.remove(i);
                    *queue = v.into();
                    found
                })
            };
            if let Some(notif) = found {
                return notif;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    }

    // -------------------------------------------------------------------
    // Helper methods
    // -------------------------------------------------------------------

    async fn initialize(&self) {
        self.send_request(
            "initialize",
            Some(json!({
                "processId": null,
                "rootUri": null,
                "capabilities": {},
            })),
        )
        .await;
        self.send_notification("initialized", Some(json!({}))).await;
    }

    async fn did_open(&self, uri: &str, text: &str) {
        self.send_notification(
            "textDocument/didOpen",
            Some(json!({
                "textDocument": {
                    "uri": uri,
                    "languageId": "markdown",
                    "version": 1,
                    "text": text,
                }
            })),
        )
        .await;
    }

    /// Poll the notification queue for `textDocument/publishDiagnostics` matching `uri`.
    /// Returns `Some(diags_array)` on success, `None` on timeout.
    async fn wait_for_diagnostics(&self, uri: &str, timeout_dur: Duration) -> Option<Vec<Value>> {
        let deadline = tokio::time::Instant::now() + timeout_dur;
        loop {
            if tokio::time::Instant::now() >= deadline {
                return None;
            }
            let found = {
                let mut queue = self.notifications.lock().await;
                let pos = queue.iter().position(|n| {
                    n["method"].as_str() == Some("textDocument/publishDiagnostics")
                        && n["params"]["uri"].as_str() == Some(uri)
                });
                pos.map(|i| {
                    let mut v: Vec<Value> = queue.drain(..).collect();
                    let found = v.remove(i);
                    *queue = v.into();
                    found
                })
            };
            if let Some(notif) = found {
                let diags = notif["params"]["diagnostics"]
                    .as_array()
                    .cloned()
                    .unwrap_or_default();
                return Some(diags);
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    }

    async fn hover(&self, uri: &str, line: u32, character: u32) -> Value {
        self.send_request(
            "textDocument/hover",
            Some(json!({
                "textDocument": { "uri": uri },
                "position": { "line": line, "character": character }
            })),
        )
        .await
    }

    async fn completion(&self, uri: &str, line: u32, character: u32) -> Value {
        self.send_request(
            "textDocument/completion",
            Some(json!({
                "textDocument": { "uri": uri },
                "position": { "line": line, "character": character }
            })),
        )
        .await
    }

    async fn shutdown(&self) {
        self.send_request("shutdown", None).await;
        self.send_notification("exit", None).await;
    }
}

// ---------------------------------------------------------------------------
// Helper: build a file:// URI from a fixture-relative path.
// ---------------------------------------------------------------------------

fn fixture_uri(rel: &str) -> String {
    format!("file://{FIXTURES}/{rel}")
}

fn diag_timeout() -> Duration {
    Duration::from_secs(DIAG_TIMEOUT_SECS)
}

// ---------------------------------------------------------------------------
// Integration tests
// ---------------------------------------------------------------------------

/// A well-formed skill SKILL.md should produce zero diagnostics.
#[tokio::test]
async fn diagnostics_good_skill_is_empty() {
    let text = std::fs::read_to_string(format!("{FIXTURES}/skills/good/SKILL.md"))
        .expect("fixture missing");
    let uri = fixture_uri("skills/good/SKILL.md");

    let client = LspClient::spawn().await;
    client.initialize().await;
    client.did_open(&uri, &text).await;

    let diags = client
        .wait_for_diagnostics(&uri, diag_timeout())
        .await
        .expect("timed out waiting for diagnostics");

    // Filter out warnings (description recommendation, etc.) — only care about errors.
    let errors: Vec<&Value> = diags
        .iter()
        .filter(|d| d["severity"].as_i64() == Some(1))
        .collect();
    assert!(
        errors.is_empty(),
        "Expected no error diagnostics for good skill, got: {errors:?}"
    );

    client.shutdown().await;
}

/// A skill with `effort: extreme` must produce a diagnostic mentioning "effort".
#[tokio::test]
async fn diagnostics_bad_enum_reports_effort() {
    let text = std::fs::read_to_string(format!("{FIXTURES}/skills/bad-enum/SKILL.md"))
        .expect("fixture missing");
    let uri = fixture_uri("skills/bad-enum/SKILL.md");

    let client = LspClient::spawn().await;
    client.initialize().await;
    client.did_open(&uri, &text).await;

    let diags = client
        .wait_for_diagnostics(&uri, diag_timeout())
        .await
        .expect("timed out waiting for diagnostics");

    let effort_diag = diags.iter().find(|d| {
        d["message"]
            .as_str()
            .map(|m| m.contains("effort"))
            .unwrap_or(false)
    });

    assert!(
        effort_diag.is_some(),
        "Expected a diagnostic about 'effort', got: {diags:?}"
    );
    // Must be an error (severity 1)
    assert_eq!(
        effort_diag.unwrap()["severity"].as_i64(),
        Some(1),
        "Expected error severity for bad enum value"
    );

    client.shutdown().await;
}

/// An agent file missing the required `name` field must produce an error diagnostic.
#[tokio::test]
async fn diagnostics_agent_missing_name_is_error() {
    let text = std::fs::read_to_string(format!("{FIXTURES}/agents/missing-name.md"))
        .expect("fixture missing");
    let uri = fixture_uri("agents/missing-name.md");

    let client = LspClient::spawn().await;
    client.initialize().await;
    client.did_open(&uri, &text).await;

    let diags = client
        .wait_for_diagnostics(&uri, diag_timeout())
        .await
        .expect("timed out waiting for diagnostics");

    let name_error = diags.iter().find(|d| {
        d["severity"].as_i64() == Some(1)
            && d["message"]
                .as_str()
                .map(|m| m.contains("name"))
                .unwrap_or(false)
    });

    assert!(
        name_error.is_some(),
        "Expected an error diagnostic mentioning 'name', got: {diags:?}"
    );

    client.shutdown().await;
}

/// Hovering on the `name` key of a skill should return docs containing
/// "Display name for the skill".
#[tokio::test]
async fn hover_skill_name_field_shows_description() {
    let text = std::fs::read_to_string(format!("{FIXTURES}/skills/good/SKILL.md"))
        .expect("fixture missing");
    let uri = fixture_uri("skills/good/SKILL.md");

    let client = LspClient::spawn().await;
    client.initialize().await;
    client.did_open(&uri, &text).await;

    // Wait for diagnostics to confirm the server has processed the document.
    client
        .wait_for_diagnostics(&uri, diag_timeout())
        .await
        .expect("timed out waiting for diagnostics");

    // Line 1 in the fixture is `name: good-skill`.
    // Character 2 is inside "name" (n=0, a=1, m=2).
    let resp = client.hover(&uri, 1, 2).await;

    let result = &resp["result"];
    assert!(
        !result.is_null(),
        "Expected a hover result at (1,2), got null. resp: {resp}"
    );

    let contents = result["contents"]["value"].as_str().unwrap_or("");
    assert!(
        contents.contains("Display name for the skill"),
        "Expected hover to contain 'Display name for the skill', got: {contents:?}"
    );

    client.shutdown().await;
}

/// Completion on `effort: <cursor>` must return enum members including `low` and `max`.
#[tokio::test]
async fn completion_effort_value_returns_enum_members() {
    // Build an inline skill document with `effort: ` (trailing space, no value).
    // The cursor will be right after the space.
    // Line 0: ---
    // Line 1: name: test-skill
    // Line 2: description: x
    // Line 3: effort:
    // Line 4: ---
    let text = "---\nname: test-skill\ndescription: x\neffort: \n---\n";
    // Use a URI shaped like a skill path so file_kind::detect recognizes it.
    let uri = "file:///tmp/skills/effort-test/SKILL.md";

    let client = LspClient::spawn().await;
    client.initialize().await;
    client.did_open(uri, text).await;

    // Wait for diagnostics to confirm the document is processed.
    client
        .wait_for_diagnostics(uri, diag_timeout())
        .await
        .expect("timed out waiting for diagnostics");

    // Line 3 is `effort: ` — character 8 is right after the space (end of line before \n).
    let resp = client.completion(uri, 3, 8).await;

    let items = resp["result"]
        .as_array()
        .expect("completion result should be an array");

    let labels: Vec<&str> = items.iter().filter_map(|i| i["label"].as_str()).collect();

    assert!(
        labels.contains(&"low"),
        "Expected 'low' in effort completions, got: {labels:?}"
    );
    assert!(
        labels.contains(&"max"),
        "Expected 'max' in effort completions, got: {labels:?}"
    );

    client.shutdown().await;
}

/// Completion after `$` in the body should return builtin vars and user-declared args.
#[tokio::test]
async fn completion_body_dollar_returns_builtins_and_user_args() {
    let text = std::fs::read_to_string(format!("{FIXTURES}/skills/body-vars/SKILL.md"))
        .expect("fixture missing");
    let uri = fixture_uri("skills/body-vars/SKILL.md");

    let client = LspClient::spawn().await;
    client.initialize().await;
    client.did_open(&uri, &text).await;

    // Wait for the document to be processed.
    client
        .wait_for_diagnostics(&uri, diag_timeout())
        .await
        .expect("timed out waiting for diagnostics");

    // The fixture body (line 6) is:
    //   Fix $issue on $branch using ${CLAUDE_SKILL_DIR}/scripts/run.sh
    //   0123456789...
    // The '$' of '$issue' is at character 4. Character 5 is right after '$'.
    // At character 5, after_dollar = "" (empty, no whitespace) → BodyVariable { partial: "" }
    let resp = client.completion(&uri, 6, 5).await;

    let items = resp["result"]
        .as_array()
        .expect("completion result should be an array");

    let labels: Vec<String> = items
        .iter()
        .filter_map(|i| i["label"].as_str().map(|s| s.to_string()))
        .collect();

    assert!(
        labels.contains(&"$ARGUMENTS".to_string()),
        "Expected '$ARGUMENTS' in completions, got: {labels:?}"
    );
    assert!(
        labels.iter().any(|l| l.contains("CLAUDE_SKILL_DIR")),
        "Expected '${{CLAUDE_SKILL_DIR}}' in completions, got: {labels:?}"
    );
    assert!(
        labels.contains(&"$issue".to_string()),
        "Expected '$issue' in completions, got: {labels:?}"
    );
    assert!(
        labels.contains(&"$branch".to_string()),
        "Expected '$branch' in completions, got: {labels:?}"
    );

    client.shutdown().await;
}

/// A minimal output-style file with valid frontmatter should produce no error diagnostics.
#[tokio::test]
async fn output_style_minimal_is_clean() {
    let text = std::fs::read_to_string(format!("{FIXTURES}/output-styles/good.md"))
        .expect("fixture missing");
    let uri = fixture_uri("output-styles/good.md");

    let client = LspClient::spawn().await;
    client.initialize().await;
    client.did_open(&uri, &text).await;

    let diags = client
        .wait_for_diagnostics(&uri, diag_timeout())
        .await
        .expect("timed out waiting for diagnostics");

    let errors: Vec<&Value> = diags
        .iter()
        .filter(|d| d["severity"].as_i64() == Some(1))
        .collect();

    assert!(
        errors.is_empty(),
        "Expected no error diagnostics for clean output-style, got: {errors:?}"
    );

    client.shutdown().await;
}
