.PHONY: build build-debug install test lint fmt-check ci clean

BIN_NAME = claude-frontmatter-lsp
INSTALL_PREFIX ?= $(HOME)/.local

build:
	cargo build --release

build-debug:
	cargo build

install: build
	install -d $(INSTALL_PREFIX)/bin
	install -m 0755 target/release/$(BIN_NAME) $(INSTALL_PREFIX)/bin/$(BIN_NAME)

test:
	cargo test

lint:
	cargo clippy --all-targets -- -D warnings

fmt-check:
	cargo fmt --check

ci: fmt-check lint test build

clean:
	cargo clean
