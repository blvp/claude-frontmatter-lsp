use tower_lsp::{LspService, Server};
use tracing_subscriber::{fmt, EnvFilter};

mod backend;
#[allow(dead_code)] // wired into Backend in Task 16; remove this attribute then
mod config;
#[allow(dead_code)] // wired into Backend in Task 14; remove this attribute then
mod document;
#[allow(dead_code)] // wired into Backend in Task 14; remove this attribute then
mod file_kind;
#[allow(dead_code)] // wired into diagnostics/completion in later tasks; remove this attribute then
mod frontmatter;
#[allow(dead_code)] // wired into hover/completion in Task 14+; remove this attribute then
mod position;
#[allow(dead_code)] // wired into hover/completion/diagnostics in later tasks
mod schema;

use backend::Backend;

#[tokio::main]
async fn main() {
    if std::env::args().any(|a| a == "--version" || a == "-V") {
        println!("{}", env!("CARGO_PKG_VERSION"));
        std::process::exit(0);
    }

    fmt()
        .with_env_filter(EnvFilter::from_default_env())
        .with_writer(std::io::stderr)
        .init();

    let stdin = tokio::io::stdin();
    let stdout = tokio::io::stdout();

    let (service, socket) = LspService::new(Backend::new);
    Server::new(stdin, stdout, socket).serve(service).await;
}
