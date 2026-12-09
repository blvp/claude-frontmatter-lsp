use crate::config::ServerConfig;
use crate::diagnostics::validate_document;
use crate::document::DocumentStore;
use crate::graph::{publish, Graph};
use crate::hover::handle_hover;
use crate::workspace::{find_workspace_root, WorkspaceIndex};
use dashmap::DashMap;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, RwLock};
use tokio::task::JoinHandle;
use tower_lsp::jsonrpc::Result;
use tower_lsp::lsp_types::*;
use tower_lsp::{Client, LanguageServer};
use tracing::{debug, info};

const DEBOUNCE_MS: u64 = 300;

/// Publishes diagnostics: per-document schema checks merged with the
/// workspace-graph rules of the document's `.claude/` root. Cheap to clone.
#[derive(Clone)]
struct Engine {
    client: Client,
    documents: Arc<DocumentStore>,
    config: Arc<RwLock<ServerConfig>>,
    /// Last published graph diagnostics, per root, per file.
    graph_diags: Arc<DashMap<PathBuf, HashMap<Url, Vec<Diagnostic>>>>,
    /// Serializes analyses of one root so publishes never go out of order.
    root_locks: Arc<DashMap<PathBuf, Arc<tokio::sync::Mutex<()>>>>,
}

impl Engine {
    /// Rebuild `root`'s graph, rerun the rules, and publish every file whose
    /// graph diagnostics changed, plus every file in `force`.
    async fn analyze_root(&self, root: PathBuf, force: &[Url]) {
        let lock = self.root_locks.entry(root.clone()).or_default().clone();
        let _guard = lock.lock().await;

        let open: HashMap<PathBuf, String> = self
            .documents
            .uris()
            .into_iter()
            .filter_map(|u| {
                let p = u.to_file_path().ok()?;
                p.starts_with(&root).then_some(())?;
                Some((p, self.documents.get_text(&u)?))
            })
            .collect();
        let cfg = self.config.read().unwrap().clone();
        let build_root = root.clone();
        let fresh = tokio::task::spawn_blocking(move || {
            let extra: Vec<PathBuf> = open.keys().cloned().collect();
            let g = Graph::build(&build_root, &|p| open.get(p).cloned(), &extra);
            publish::analyze(&g, &cfg)
        })
        .await
        .unwrap_or_default();

        let prev = self
            .graph_diags
            .insert(root, fresh.clone())
            .unwrap_or_default();
        let mut targets: Vec<Url> = fresh.keys().chain(prev.keys()).cloned().collect();
        targets.extend(force.iter().cloned());
        targets.sort();
        targets.dedup();
        for uri in targets {
            let now = fresh.get(&uri).cloned().unwrap_or_default();
            let before = prev.get(&uri).map(Vec::as_slice).unwrap_or(&[]);
            if force.contains(&uri) || before != now.as_slice() {
                self.publish_merged(uri, now).await;
            }
        }
    }

    /// Publish `graph` diagnostics for `uri`, plus schema diagnostics if it's open.
    async fn publish_merged(&self, uri: Url, graph: Vec<Diagnostic>) {
        let version = self.documents.get_version(&uri);
        let mut diags = if version.is_some() {
            validate_document(&uri, &self.documents)
        } else {
            vec![]
        };
        diags.extend(graph);
        self.client.publish_diagnostics(uri, diags, version).await;
    }

    /// Analyze `uri` (and its root's graph) and publish.
    async fn refresh_document(&self, uri: Url) {
        match find_workspace_root(&uri) {
            Some(root) => self.analyze_root(root, std::slice::from_ref(&uri)).await,
            None => self.publish_merged(uri, vec![]).await,
        }
    }

    fn known_roots(&self) -> Vec<PathBuf> {
        self.graph_diags.iter().map(|e| e.key().clone()).collect()
    }
}

pub struct Backend {
    client: Client,
    engine: Engine,
    documents: Arc<DocumentStore>,
    workspace: Arc<WorkspaceIndex>,
    /// Workspace folders from `initialize`, analyzed once the client is ready.
    initial_roots: std::sync::Mutex<Vec<PathBuf>>,
    /// Per-URI debounce task, tagged with a generation so a finishing task only
    /// removes its own entry, never a newer one scheduled while it was publishing.
    pending_diagnostics: Arc<DashMap<Url, (u64, JoinHandle<()>)>>,
    generation: AtomicU64,
    /// Client supports dynamic registration of `workspace/didChangeWatchedFiles`.
    watch_dynamic: AtomicBool,
}

impl Backend {
    pub fn new(client: Client) -> Self {
        let documents = Arc::new(DocumentStore::new());
        Self {
            engine: Engine {
                client: client.clone(),
                documents: documents.clone(),
                config: Arc::new(RwLock::new(ServerConfig::default())),
                graph_diags: Arc::new(DashMap::new()),
                root_locks: Arc::new(DashMap::new()),
            },
            client,
            documents,
            workspace: Arc::new(WorkspaceIndex::new()),
            initial_roots: std::sync::Mutex::new(vec![]),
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
        let engine = self.engine.clone();
        let pending = self.pending_diagnostics.clone();
        let task_uri = uri.clone();

        let handle = tokio::spawn(async move {
            tokio::time::sleep(tokio::time::Duration::from_millis(DEBOUNCE_MS)).await;
            engine.refresh_document(task_uri.clone()).await;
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
        if let Some(opts) = params.initialization_options {
            *self.engine.config.write().unwrap() = ServerConfig::from_value(opts);
        }
        #[allow(deprecated)]
        let folders: Vec<Url> = match (params.workspace_folders, params.root_uri) {
            (Some(f), _) if !f.is_empty() => f.into_iter().map(|f| f.uri).collect(),
            (_, Some(u)) => vec![u],
            _ => vec![],
        };
        *self.initial_roots.lock().unwrap() = folders
            .iter()
            .filter_map(|u| u.to_file_path().ok())
            .filter(|p| p.join(".claude").is_dir())
            .collect();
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
                code_action_provider: Some(CodeActionProviderCapability::Options(
                    CodeActionOptions {
                        code_action_kinds: Some(vec![CodeActionKind::QUICKFIX]),
                        ..Default::default()
                    },
                )),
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
        // Report workspace-wide problems without waiting for a file to be opened.
        let roots = std::mem::take(&mut *self.initial_roots.lock().unwrap());
        for root in roots {
            let engine = self.engine.clone();
            tokio::spawn(async move { engine.analyze_root(root, &[]).await });
        }
        if self.watch_dynamic.load(Ordering::Relaxed) {
            // Ask the client to watch the files the cross-ref index is built from.
            // Spawned: the response must not hold up message processing.
            let client = self.client.clone();
            tokio::spawn(async move {
                let watchers = [
                    "**/.claude/agents/**/*.md",
                    "**/.claude/skills/*/SKILL.md",
                    "**/.claude/commands/**/*.md",
                    "**/.claude/settings.json",
                    "**/.mcp.json",
                ]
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
        // Rerun the graph rules; files whose findings changed get republished.
        for root in roots {
            self.engine.analyze_root(root, &[]).await;
        }
    }

    async fn did_change_configuration(&self, params: DidChangeConfigurationParams) {
        if params.settings.is_null() {
            return;
        }
        *self.engine.config.write().unwrap() = ServerConfig::from_value(params.settings);
        for root in self.engine.known_roots() {
            self.engine.analyze_root(root, &[]).await;
        }
    }

    async fn code_action(&self, params: CodeActionParams) -> Result<Option<CodeActionResponse>> {
        let actions = publish::code_actions(&params.context.diagnostics);
        Ok((!actions.is_empty()).then_some(actions))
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
        // Drops schema diagnostics; graph findings for the saved file stay.
        self.engine.refresh_document(uri.clone()).await;
    }

    async fn hover(&self, params: HoverParams) -> Result<Option<Hover>> {
        Ok(handle_hover(&self.documents, params).await)
    }

    async fn completion(&self, params: CompletionParams) -> Result<Option<CompletionResponse>> {
        Ok(crate::completion::handle_completion(&self.documents, &self.workspace, params).await)
    }
}
