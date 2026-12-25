.DEFAULT_GOAL := help

.PHONY: help run build release dist install uninstall check lint lint-fix format format-check test docs site screenshots clean

help:
	@echo "Usage: make [target]"
	@echo ""
	@echo "  run           Build and run the app (debug)"
	@echo "  build         Build in debug mode"
	@echo "  release       Build an optimized release binary"
	@echo "  dist          Linux: build the release tarball into target/dist"
	@echo "  install       Linux: build and install for this user under ~/.local (PREFIX=...)"
	@echo "  uninstall     Linux: remove what make install put under PREFIX"
	@echo "  check         Fast type-check without producing a binary"
	@echo "  lint          Run Clippy (warnings are errors)"
	@echo "  lint-fix      Run Clippy and apply automatic fixes"
	@echo "  format        Format all Rust code with rustfmt"
	@echo "  format-check  Check formatting without modifying files"
	@echo "  test          Run all tests"
	@echo "  docs          Build the user docs of the website into site/docs"
	@echo "  site          Build the docs and serve the website on http://127.0.0.1:8000"
	@echo "  screenshots   Take the screenshots of the website again"
	@echo "  clean         Remove build artifacts"

run:
	cargo run -p latexo-app

build:
	cargo build

release:
	cargo build --release

# The workspace version from Cargo.toml, for the package names.
VERSION := $(shell sed -n '/^\[workspace.package\]/,/^\[/s/^version = "\(.*\)"/\1/p' Cargo.toml)

DIST := target/dist

# On Windows, compile packaging/windows/latexo.iss with Inno Setup (see its README). Latexo has no
# macOS build.
dist: release
	@[ "$$(uname -s)" = Linux ] || { echo "make dist is for Linux, see packaging/windows/README.md"; exit 1; }
	packaging/linux/package.sh $(VERSION) target/release/latexo $(DIST)

# The same tarball and the same script as a release, so a local install is a real one.
PREFIX ?= $(HOME)/.local

install: dist
	site/install.sh --prefix $(PREFIX) --tarball $(DIST)/latexo-$(VERSION)-linux-x86_64.tar.gz

uninstall:
	site/install.sh --prefix $(PREFIX) --uninstall

docs:
	python3 site/docs-src/build.py

site: docs
	python3 -m http.server -d site 8000 --bind 127.0.0.1

screenshots: release
	site/screenshots/capture.sh
	site/screenshots/og-image.sh

check:
	cargo check --all-targets

lint:
	cargo clippy --all-targets -- -D warnings

lint-fix:
	cargo clippy --all-targets --fix --allow-dirty --allow-staged

format:
	cargo fmt --all

format-check:
	cargo fmt --all -- --check

test:
	cargo test --all-targets

clean:
	cargo clean
