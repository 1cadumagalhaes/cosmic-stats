APP_ID     := io.github.cadu.CosmicStats
BIN        := cosmic-stats-applet
PREFIX     ?= $(HOME)/.local
ICON_SCALABLE_DIR := $(PREFIX)/share/icons/hicolor/scalable/apps
ICON_SYMBOLIC_DIR := $(PREFIX)/share/icons/hicolor/symbolic/apps

# Values the panel exports to an applet under development, so `run-panel-sim`
# sees the same geometry a real top panel would give it.
PANEL_ENV := \
	COSMIC_PANEL_ANCHOR='Top' \
	COSMIC_PANEL_SIZE='S' \
	COSMIC_PANEL_NAME='"Panel"' \
	COSMIC_PANEL_SPACING='4' \
	COSMIC_PANEL_PADDING_OVERLAP='0.5'

.PHONY: check test fmt clippy build run-panel-sim install-local uninstall-local

check:
	cargo check --all-targets

test:
	cargo test

fmt:
	cargo fmt --all

clippy:
	cargo clippy --all-targets -- -D warnings

build:
	cargo build --release

## Run the applet in a terminal with panel-like geometry.
run-panel-sim:
	$(PANEL_ENV) cargo run --bin $(BIN)

## Install for the current user: binary, desktop entry and both icons.
install-local: build
	install -Dm755 target/release/$(BIN) $(PREFIX)/bin/$(BIN)
	install -Dm644 resources/$(APP_ID).desktop $(PREFIX)/share/applications/$(APP_ID).desktop
	install -Dm644 resources/$(APP_ID).svg $(ICON_SCALABLE_DIR)/$(APP_ID).svg
	install -Dm644 resources/$(APP_ID)-symbolic.svg $(ICON_SYMBOLIC_DIR)/$(APP_ID)-symbolic.svg
	install -Dm644 resources/$(APP_ID)-symbolic.svg $(ICON_SCALABLE_DIR)/$(APP_ID)-symbolic.svg
	@command -v update-desktop-database >/dev/null 2>&1 \
		&& update-desktop-database $(PREFIX)/share/applications \
		|| true
	@gtk-update-icon-cache -f -t $(PREFIX)/share/icons/hicolor 2>/dev/null \
		|| gtk4-update-icon-cache -f -t $(PREFIX)/share/icons/hicolor 2>/dev/null \
		|| true
	@echo "installed $(BIN) to $(PREFIX)/bin"

## Remove everything `install-local` placed on disk.
uninstall-local:
	rm -f $(PREFIX)/bin/$(BIN)
	rm -f $(PREFIX)/share/applications/$(APP_ID).desktop
	rm -f $(ICON_SCALABLE_DIR)/$(APP_ID).svg
	rm -f $(ICON_SYMBOLIC_DIR)/$(APP_ID)-symbolic.svg
	rm -f $(ICON_SCALABLE_DIR)/$(APP_ID)-symbolic.svg
	@gtk-update-icon-cache -f -t $(PREFIX)/share/icons/hicolor 2>/dev/null \
		|| gtk4-update-icon-cache -f -t $(PREFIX)/share/icons/hicolor 2>/dev/null \
		|| true
	@echo "removed $(BIN) from $(PREFIX)"
