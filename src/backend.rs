use crate::diagnostics::validate_document;
use crate::document::DocumentStore;
use crate::hover::handle_hover;
use crate::workspace::{find_workspace_root, WorkspaceIndex};
use dashmap::DashMap;
use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use tokio::task::JoinHandle;
use tower_lsp::jsonrpc::Result;
use tower_lsp::lsp_types::*;
use tower_lsp::{Client, LanguageServer};
use tracing::{debug, info};

const DEBOUNCE_MS: u64 = 300;

pub struct Backend {
    client: Client,
    documents: Arc<DocumentStore>,
    workspace: Arc<WorkspaceIndex>,
    /// Per-URI debounce task, tagged with a generation so a finishing task only
    /// removes its own entry, never a newer one scheduled while it was publishing.
    pending_diagnostics: Arc<DashMap<Url, (u64, JoinHandle<()>)>>,
    generation: AtomicU64,
    /// Client supports dynamic registration of `workspace/didChangeWatchedFiles`.
    watch_dynamic: AtomicBool,
}

impl Backend {
    pub fn new(client: Client) -> Self {
        Self {
            client,
            documents: Arc::new(DocumentStore::new()),
            workspace: Arc::new(WorkspaceIndex::new()),
            pending_diagnostics: Arc::new(DashMap::new()),
            generation: AtomicU64::new(0),
            watch_dynamic: AtomicBool::new(false),
        }
    }

    fn ensure_workspace_indexed(&self, uri: &Url) {
        if let Some(root) = find_workspace_root(uri) {
            let ws = self.workspace.clone();
            tokio::task::spawn_blocking(move || {
                let _ = ws.ensure_indexed(&root);
            });
        }
    }

    fn schedule_diagnostics(&self, uri: Url) {
        if let Some((_, (_, handle))) = self.pending_diagnostics.remove(&uri) {
            handle.abort();
        }
        let gen = self.generation.fetch_add(1, Ordering::Relaxed);
        let client = self.client.clone();
        let documents = self.documents.clone();
        let workspace = self.workspace.clone();
        let pending = self.pending_diagnostics.clone();
        let task_uri = uri.clone();

        let handle = tokio::spawn(async move {
            tokio::time::sleep(tokio::time::Duration::from_millis(DEBOUNCE_MS)).await;
            let version = documents.get_version(&task_uri);
            let diags = validate_document(&task_uri, &documents, &workspace).await;
            client
                .publish_diagnostics(task_uri.clone(), diags, version)
                .await;
            pending.remove_if(&task_uri, |_, (g, _)| *g == gen);
        });

        self.pending_diagnostics.insert(uri, (gen, handle));
    }
}

#[tower_lsp::async_trait]
impl LanguageServer for Backend {
    async fn initialize(&self, params: InitializeParams) -> Result<InitializeResult> {
        info!("claude-frontmatter-lsp initializing");
        let dynamic = params
            .capabilities
            .workspace
            .and_then(|w| w.did_change_watched_files)
            .and_then(|d| d.dynamic_registration)
            .unwrap_or(false);
        self.watch_dynamic.store(dynamic, Ordering::Relaxed);
        Ok(InitializeResult {
            server_info: Some(ServerInfo {
                name: "claude-frontmatter-lsp".into(),
                version: Some(env!("CARGO_PKG_VERSION").into()),
            }),
            capabilities: ServerCapabilities {
                text_document_sync: Some(TextDocumentSyncCapability::Kind(
                    TextDocumentSyncKind::INCREMENTAL,
                )),
                hover_provider: Some(HoverProviderCapability::Simple(true)),
                completion_provider: Some(CompletionOptions {
                    trigger_characters: Some(vec![":".into(), "$".into()]),
                    ..Default::default()
                }),
                ..Default::default()
            },
        })
    }

    async fn initialized(&self, _: InitializedParams) {
        info!("claude-frontmatter-lsp server ready");
        if self.watch_dynamic.load(Ordering::Relaxed) {
            // Ask the client to watch the files the cross-ref index is built from.
            // Spawned: the response must not hold up message processing.
            let client = self.client.clone();
            tokio::spawn(async move {
                let watchers = ["**/.claude/agents/*.md", "**/.claude/skills/*/SKILL.md"]
                    .into_iter()
                    .map(|glob| FileSystemWatcher {
                        glob_pattern: GlobPattern::String(glob.into()),
                        kind: None, // create | change | delete
                    })
                    .collect();
                let registration = Registration {
                    id: "claude-frontmatter-lsp/watched-files".into(),
                    method: "workspace/didChangeWatchedFiles".into(),
                    register_options: serde_json::to_value(
                        DidChangeWatchedFilesRegistrationOptions { watchers },
                    )
                    .ok(),
                };
                if let Err(e) = client.register_capability(vec![registration]).await {
                    debug!("file watcher registration failed: {e}");
                }
            });
        }
    }

    async fn did_change_watched_files(&self, params: DidChangeWatchedFilesParams) {
        let roots: HashSet<_> = params
            .changes
            .iter()
            .filter_map(|c| find_workspace_root(&c.uri))
            .collect();
        if roots.is_empty() {
            return;
        }
        debug!(
            "did_change_watched_files: refreshing {} root(s)",
            roots.len()
        );
        let ws = self.workspace.clone();
        let refresh_roots = roots.clone();
        // Await the rescan so requests that follow see the fresh index.
        let _ = tokio::task::spawn_blocking(move || {
            for root in &refresh_roots {
                let _ = ws.refresh(root);
            }
        })
        .await;
        // Cross-ref diagnostics of open documents may have changed.
        for uri in self.documents.uris() {
            if find_workspace_root(&uri).is_some_and(|r| roots.contains(&r)) {
                self.schedule_diagnostics(uri);
            }
        }
    }

    async fn shutdown(&self) -> Result<()> {
        Ok(())
    }

    async fn did_open(&self, params: DidOpenTextDocumentParams) {
        let uri = params.text_document.uri.clone();
        debug!("did_open: {uri}");
        self.documents.open(
            uri.clone(),
            params.text_document.version,
            params.text_document.text,
        );
        self.ensure_workspace_indexed(&uri);
        self.schedule_diagnostics(uri);
    }

    async fn did_change(&self, params: DidChangeTextDocumentParams) {
        let uri = params.text_document.uri.clone();
        let version = params.text_document.version;
        debug!("did_change: {uri} v{version}");
        if let Err(e) = self.documents.update(&uri, version, params.content_changes) {
            self.client
                .log_message(
                    MessageType::ERROR,
                    format!("Failed to update document: {e}"),
                )
                .await;
        }
        self.schedule_diagnostics(uri);
    }

    async fn did_close(&self, params: DidCloseTextDocumentParams) {
        let uri = &params.text_document.uri;
        debug!("did_close: {uri}");
        if let Some((_, (_, handle))) = self.pending_diagnostics.remove(uri) {
            handle.abort();
        }
        self.documents.close(uri);
        self.client
            .publish_diagnostics(uri.clone(), vec![], None)
            .await;
    }

    async fn hover(&self, params: HoverParams) -> Result<Option<Hover>> {
        Ok(handle_hover(&self.documents, params).await)
    }

    async fn completion(&self, params: CompletionParams) -> Result<Option<CompletionResponse>> {
        Ok(crate::completion::handle_completion(&self.documents, &self.workspace, params).await)
    }
}
