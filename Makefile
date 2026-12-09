.PHONY: build build-debug install test test-unit test-e2e lint fmt-check ci clean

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

# Unit tests only (no server process).
test-unit:
	cargo test --lib --test unit

# End-to-end: spawn the server binary and drive it over stdio JSON-RPC.
test-e2e:
	cargo test --test e2e --test lsp_harness

lint:
	cargo clippy --all-targets -- -D warnings

fmt-check:
	cargo fmt --check

ci: fmt-check lint test build

clean:
	cargo clean
