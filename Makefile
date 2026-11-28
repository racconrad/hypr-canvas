# hypr-canvas: build and install the Rust daemon and the optional zoom plugin.
# Prerequisites: cargo; for the plugin, g++ and the Hyprland headers (pkg-config hyprland).

## PREFIX: install root for the daemon binary; default ~/.local
PREFIX ?= $(HOME)/.local
## PLUGIN_DIR: where the plugin .so is installed; default ~/.local/lib/hypr-canvas
PLUGIN_DIR ?= $(PREFIX)/lib/hypr-canvas

.DEFAULT_GOAL := help
.PHONY: help check test-plugin build plugin install install-plugin clean

help: ## List the targets and their arguments
	@grep -E '^[a-z-]+:.*## ' $(MAKEFILE_LIST) | awk -F':.*## ' '{printf "  %-16s %s\n", $$1, $$2}'
	@echo; echo 'Arguments (make <target> NAME=value):'
	@grep -E '^## [A-Z_]+: ' $(MAKEFILE_LIST) | sed -E 's/^## ([A-Z_]+): /\1|/' | awk -F'|' '{printf "  %-26s %s\n", $$1, $$2}'

check: ## Run the unit and IPC tests
	cargo test

test-plugin: plugin ## Render zoomed windows in a nested Hyprland and check pixels (opens a window for a few seconds)
	tests/plugin/run.sh

build: ## Build the daemon (target/release/hypr-canvas)
	cargo build --release

plugin: ## Build the zoom plugin against the installed Hyprland headers
	$(MAKE) -C plugin all

install: build ## Install the daemon into PREFIX/bin
	install -Dm755 target/release/hypr-canvas "$(PREFIX)/bin/hypr-canvas"

install-plugin: plugin ## Install the plugin into PLUGIN_DIR (hyprpm is the recommended way)
	install -Dm755 plugin/hypr-canvas.so "$(PLUGIN_DIR)/hypr-canvas.so"

clean: ## Delete build outputs
	cargo clean
	$(MAKE) -C plugin clean
