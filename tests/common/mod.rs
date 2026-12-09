//! Shared LSP client for integration tests: spawns the real server binary and
//! speaks Content-Length–framed JSON-RPC over its stdio, exactly like an editor.
#![allow(dead_code)]

use serde_json::{json, Value};
use std::collections::HashMap;
use std::process::ExitStatus;
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::Arc;
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, ChildStdin, Command};
use tokio::sync::{oneshot, Mutex};
use tokio::time::{timeout, Instant};

/// Path cargo gives us for the binary under test; works with any `CARGO_TARGET_DIR`.
pub const BINARY: &str = env!("CARGO_BIN_EXE_claude-frontmatter-lsp");
pub const FIXTURES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures");

/// Server-side debounce plus generous slack for loaded CI runners.
pub const DIAG_TIMEOUT: Duration = Duration::from_secs(5);
pub const REQUEST_TIMEOUT: Duration = Duration::from_secs(10);

/// A message the server pushed to us, stamped with when we read it.
#[derive(Debug, Clone)]
pub struct Inbound {
    pub at: Instant,
    pub msg: Value,
}

type Pending = Arc<Mutex<HashMap<i64, oneshot::Sender<Value>>>>;

pub struct LspClient {
    stdin: Mutex<Option<ChildStdin>>,
    next_id: AtomicI64,
    pending: Pending,
    inbox: Arc<Mutex<Vec<Inbound>>>,
    child: Mutex<Child>,
}

impl LspClient {
    pub async fn spawn() -> Self {
        let mut child = Command::new(BINARY)
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::null())
            .kill_on_drop(true)
            .spawn()
            .unwrap_or_else(|e| panic!("failed to spawn {BINARY}: {e}"));

        let stdin = child.stdin.take().unwrap();
        let stdout = child.stdout.take().unwrap();
        let pending: Pending = Arc::new(Mutex::new(HashMap::new()));
        let inbox: Arc<Mutex<Vec<Inbound>>> = Arc::new(Mutex::new(Vec::new()));

        let pending_bg = pending.clone();
        let inbox_bg = inbox.clone();
        tokio::spawn(async move {
            let mut reader = BufReader::new(stdout);
            loop {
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
                    if let Some(v) = line.strip_prefix("Content-Length:") {
                        content_length = v.trim().parse().ok();
                    }
                }
                let Some(len) = content_length else { continue };
                let mut buf = vec![0u8; len];
                if reader.read_exact(&mut buf).await.is_err() {
                    return;
                }
                let Ok(msg) = serde_json::from_slice::<Value>(&buf) else {
                    continue;
                };
                let is_response = msg.get("method").is_none();
                if is_response {
                    if let Some(id) = msg.get("id").and_then(Value::as_i64) {
                        if let Some(tx) = pending_bg.lock().await.remove(&id) {
                            let _ = tx.send(msg);
                        }
                    }
                    continue;
                }
                inbox_bg.lock().await.push(Inbound {
                    at: Instant::now(),
                    msg,
                });
            }
        });

        Self {
            stdin: Mutex::new(Some(stdin)),
            next_id: AtomicI64::new(1),
            pending,
            inbox,
            child: Mutex::new(child),
        }
    }

    /// Spawn + `initialize` + `initialized`, with an editor-like capability set.
    pub async fn start(root: Option<&std::path::Path>) -> (Self, Value) {
        Self::start_with(root, Value::Null).await
    }

    /// Like [`start`], passing `initializationOptions`.
    pub async fn start_with(root: Option<&std::path::Path>, options: Value) -> (Self, Value) {
        Self::start_inner(root, options, false).await
    }

    /// Like [`start_with`], for a client that supports pull diagnostics
    /// (`textDocument/diagnostic`, `workspace/diagnostic`, refresh).
    pub async fn start_pull(root: Option<&std::path::Path>, options: Value) -> (Self, Value) {
        Self::start_inner(root, options, true).await
    }

    async fn start_inner(
        root: Option<&std::path::Path>,
        options: Value,
        pull: bool,
    ) -> (Self, Value) {
        let client = Self::spawn().await;
        let root_uri = root.map(|p| format!("file://{}", p.display()));
        let folders =
            root.map(|p| json!([{ "uri": format!("file://{}", p.display()), "name": "ws" }]));
        let mut init = json!({
            "processId": std::process::id(),
            "rootUri": root_uri,
            "workspaceFolders": folders,
            "initializationOptions": options,
            "capabilities": {
                "general": { "positionEncodings": ["utf-16"] },
                "textDocument": {
                    "synchronization": { "didSave": true, "dynamicRegistration": false },
                    "publishDiagnostics": { "versionSupport": true },
                    "hover": { "contentFormat": ["markdown", "plaintext"] },
                    "completion": { "completionItem": { "snippetSupport": true } },
                    "codeAction": { "codeActionLiteralSupport": { "codeActionKind": { "valueSet": ["quickfix"] } } }
                },
                "workspace": {
                    "workspaceFolders": true,
                    "configuration": false,
                    "didChangeConfiguration": { "dynamicRegistration": false },
                    "didChangeWatchedFiles": { "dynamicRegistration": true }
                }
            }
        });
        if pull {
            init["capabilities"]["textDocument"]["diagnostic"] =
                json!({ "dynamicRegistration": false, "relatedDocumentSupport": false });
            init["capabilities"]["workspace"]["diagnostic"] = json!({ "refreshSupport": true });
        }
        let resp = client.request("initialize", init).await;
        client.notify("initialized", json!({})).await;
        (client, resp)
    }

    pub async fn request(&self, method: &str, params: Value) -> Value {
        let id = self.next_id.fetch_add(1, Ordering::SeqCst);
        let mut msg = json!({ "jsonrpc": "2.0", "id": id, "method": method });
        if !params.is_null() {
            msg["params"] = params;
        }
        let (tx, rx) = oneshot::channel();
        self.pending.lock().await.insert(id, tx);
        self.write(&msg).await;
        timeout(REQUEST_TIMEOUT, rx)
            .await
            .unwrap_or_else(|_| panic!("request `{method}` timed out"))
            .expect("response channel dropped (server died?)")
    }

    pub async fn notify(&self, method: &str, params: Value) {
        let mut msg = json!({ "jsonrpc": "2.0", "method": method });
        if !params.is_null() {
            msg["params"] = params;
        }
        self.write(&msg).await;
    }

    async fn write(&self, msg: &Value) {
        let body = serde_json::to_string(msg).unwrap();
        let frame = format!("Content-Length: {}\r\n\r\n{}", body.len(), body);
        let mut guard = self.stdin.lock().await;
        let stdin = guard.as_mut().expect("stdin already closed");
        stdin.write_all(frame.as_bytes()).await.unwrap();
        stdin.flush().await.unwrap();
    }

    // ---------------------------------------------------------------------
    // Document sync
    // ---------------------------------------------------------------------

    pub async fn did_open(&self, uri: &str, text: &str) {
        self.notify(
            "textDocument/didOpen",
            json!({ "textDocument": {
                "uri": uri, "languageId": "markdown", "version": 1, "text": text
            }}),
        )
        .await;
    }

    /// Incremental change: replace UTF-16 range `(l0,c0)-(l1,c1)` with `text`.
    pub async fn did_change_range(
        &self,
        uri: &str,
        version: i32,
        (l0, c0): (u32, u32),
        (l1, c1): (u32, u32),
        text: &str,
    ) {
        self.notify(
            "textDocument/didChange",
            json!({
                "textDocument": { "uri": uri, "version": version },
                "contentChanges": [{
                    "range": {
                        "start": { "line": l0, "character": c0 },
                        "end":   { "line": l1, "character": c1 }
                    },
                    "text": text
                }]
            }),
        )
        .await;
    }

    pub async fn did_change_full(&self, uri: &str, version: i32, text: &str) {
        self.notify(
            "textDocument/didChange",
            json!({
                "textDocument": { "uri": uri, "version": version },
                "contentChanges": [{ "text": text }]
            }),
        )
        .await;
    }

    pub async fn did_close(&self, uri: &str) {
        self.notify(
            "textDocument/didClose",
            json!({ "textDocument": { "uri": uri } }),
        )
        .await;
    }

    // ---------------------------------------------------------------------
    // Requests
    // ---------------------------------------------------------------------

    pub async fn hover(&self, uri: &str, line: u32, character: u32) -> Value {
        self.request(
            "textDocument/hover",
            json!({ "textDocument": { "uri": uri },
                    "position": { "line": line, "character": character } }),
        )
        .await
    }

    pub async fn completion(&self, uri: &str, line: u32, character: u32) -> Value {
        self.request(
            "textDocument/completion",
            json!({ "textDocument": { "uri": uri },
                    "position": { "line": line, "character": character } }),
        )
        .await
    }

    /// Completion labels; accepts both `CompletionItem[]` and `CompletionList`.
    pub async fn completion_labels(&self, uri: &str, line: u32, character: u32) -> Vec<String> {
        let resp = self.completion(uri, line, character).await;
        let result = &resp["result"];
        let items = result
            .as_array()
            .or_else(|| result["items"].as_array())
            .cloned()
            .unwrap_or_default();
        items
            .iter()
            .filter_map(|i| i["label"].as_str().map(str::to_owned))
            .collect()
    }

    // ---------------------------------------------------------------------
    // Notifications from the server
    // ---------------------------------------------------------------------

    /// Wait for the next `publishDiagnostics` for `uri` and consume it.
    pub async fn next_diagnostics(&self, uri: &str, within: Duration) -> Option<Inbound> {
        let deadline = Instant::now() + within;
        loop {
            {
                let mut inbox = self.inbox.lock().await;
                if let Some(i) = inbox.iter().position(|n| is_diag_for(&n.msg, uri)) {
                    return Some(inbox.remove(i));
                }
            }
            if Instant::now() >= deadline {
                return None;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    }

    /// Like [`next_diagnostics`] but panics on timeout and returns the array.
    pub async fn diagnostics(&self, uri: &str) -> Vec<Value> {
        let n = self
            .next_diagnostics(uri, DIAG_TIMEOUT)
            .await
            .unwrap_or_else(|| panic!("timed out waiting for diagnostics on {uri}"));
        n.msg["params"]["diagnostics"]
            .as_array()
            .cloned()
            .unwrap_or_default()
    }

    /// Wait for diagnostics published for `version`, skipping ones tagged with
    /// another version. Untagged publishes (the server may omit `version`,
    /// v0.1.0 does) are accepted: debounce guarantees they reflect the latest edit.
    pub async fn diagnostics_for_version(&self, uri: &str, version: i64) -> Vec<Value> {
        let deadline = Instant::now() + DIAG_TIMEOUT;
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            let n = self
                .next_diagnostics(uri, left)
                .await
                .unwrap_or_else(|| panic!("no diagnostics for {uri} v{version}"));
            let v = &n.msg["params"]["version"];
            if v.is_null() || v.as_i64() == Some(version) {
                return n.msg["params"]["diagnostics"]
                    .as_array()
                    .cloned()
                    .unwrap_or_default();
            }
        }
    }

    /// Drain every `publishDiagnostics` for `uri` received so far.
    pub async fn drain_diagnostics(&self, uri: &str) -> Vec<Inbound> {
        let mut inbox = self.inbox.lock().await;
        let (hit, keep): (Vec<_>, Vec<_>) = inbox.drain(..).partition(|n| is_diag_for(&n.msg, uri));
        *inbox = keep;
        hit
    }

    /// All server→client messages with `method`, received so far (not consumed).
    pub async fn seen(&self, method: &str) -> Vec<Value> {
        self.inbox
            .lock()
            .await
            .iter()
            .filter(|n| n.msg["method"].as_str() == Some(method))
            .map(|n| n.msg.clone())
            .collect()
    }

    // ---------------------------------------------------------------------
    // Lifecycle
    // ---------------------------------------------------------------------

    pub async fn shutdown(&self) {
        let resp = self.request("shutdown", Value::Null).await;
        assert!(resp.get("error").is_none(), "shutdown errored: {resp}");
        self.notify("exit", Value::Null).await;
    }

    /// Close the server's stdin (EOF), as an editor does when it tears down the pipe.
    pub async fn close_stdin(&self) {
        self.stdin.lock().await.take();
    }

    /// Wait for the process to exit (after `exit`).
    pub async fn wait_exit(&self, within: Duration) -> Option<ExitStatus> {
        let mut child = self.child.lock().await;
        timeout(within, child.wait())
            .await
            .ok()
            .and_then(Result::ok)
    }

    pub async fn is_alive(&self) -> bool {
        matches!(self.child.lock().await.try_wait(), Ok(None))
    }
}

fn is_diag_for(msg: &Value, uri: &str) -> bool {
    msg["method"].as_str() == Some("textDocument/publishDiagnostics")
        && msg["params"]["uri"].as_str() == Some(uri)
}

// -------------------------------------------------------------------------
// Assertion helpers
// -------------------------------------------------------------------------

pub fn fixture_uri(rel: &str) -> String {
    format!("file://{FIXTURES}/{rel}")
}

pub fn file_uri(path: &std::path::Path) -> String {
    format!("file://{}", path.display())
}

/// `[[start_line, start_char], [end_line, end_char]]` of a diagnostic or hover.
pub fn range_of(v: &Value) -> [[u64; 2]; 2] {
    let r = &v["range"];
    let p = |p: &Value| {
        [
            p["line"].as_u64().unwrap(),
            p["character"].as_u64().unwrap(),
        ]
    };
    [p(&r["start"]), p(&r["end"])]
}

pub fn find_diag<'a>(diags: &'a [Value], needle: &str) -> Option<&'a Value> {
    diags
        .iter()
        .find(|d| d["message"].as_str().is_some_and(|m| m.contains(needle)))
}

pub fn errors(diags: &[Value]) -> Vec<&Value> {
    diags
        .iter()
        .filter(|d| d["severity"].as_i64() == Some(1))
        .collect()
}
