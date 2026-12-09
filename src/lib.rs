//! claude-frontmatter-lsp library crate.
//!
//! Exposes the internal modules for use by the binary (`src/main.rs`) and the
//! integration test suite under `tests/`.

pub mod backend;
pub mod completion;
pub mod config;
pub mod diagnostics;
pub mod document;
pub mod file_kind;
pub mod frontmatter;
pub mod graph;
pub mod hover;
pub mod position;
pub mod schema;
pub mod workspace;
