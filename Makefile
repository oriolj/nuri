# nuri — Oriol's personal fork of niri. See CLAUDE.md.
#
# Build output lives in ~/not-important/oriolj/nuri/target (the `target` symlink), outside the
# snapshotted /home.

SESSION      := nuri
SCRATCH      := $(HOME)/not-important/oriolj/nuri
BIN          := target/release/niri
NIRI_CONFIG_FILE := $(HOME)/.config/niri/config.kdl
NURI_CONFIG_FILE := $(HOME)/.config/nuri/config.kdl
NESTED_DIR       := $(SCRATCH)/nested-config
PKGDEST          := $(SCRATCH)/pkg

.PHONY: help start build test test-slow validate nested package target-link tmux tmux-d tmux-n tmux-new-session

help:
	@echo -e "\033[1mnuri targets\033[0m"
	@echo -e "  \033[36mbuild\033[0m       cargo build --release  -> $(BIN)"
	@echo -e "  \033[36mtest\033[0m        cargo test --all"
	@echo -e "  \033[36mtest-slow\033[0m   + randomized layout tests (RUN_SLOW_TESTS=1, release)"
	@echo -e "  \033[36mvalidate\033[0m    the built binary parses the niri config (and the nuri config if it exists)"
	@echo -e "  \033[36mnested\033[0m      run nuri in a window, with your config minus its spawn-at-startup lines"
	@echo -e "  \033[36mpackage\033[0m     pacman package nuri (alongside niri) -> $(PKGDEST)"
	@echo -e "  \033[36mstart\033[0m       = nested"
	@echo -e "  \033[36mtmux\033[0m / \033[36mtmux-d\033[0m / \033[36mtmux-n\033[0m   the project's tmux session (attach / detach others / grouped)"

start: nested

# The target dir must stay out of the snapshotted /home (CLAUDE.md § Build, test, run).
target-link:
	@if [ ! -e target ]; then \
		mkdir -p $(SCRATCH)/target && ln -s $(SCRATCH)/target target && \
		echo -e "\033[33mcreated target -> $(SCRATCH)/target\033[0m"; \
	elif [ ! -L target ]; then \
		echo -e "\033[31mtarget/ is a real directory inside /home; move it to $(SCRATCH)/target and symlink it\033[0m"; exit 1; \
	fi

build: target-link
	cargo build --release

test: target-link
	cargo test --all

test-slow: target-link
	env RUN_SLOW_TESTS=1 PROPTEST_CASES=200000 PROPTEST_MAX_GLOBAL_REJECTS=200000 RUST_BACKTRACE=1 \
		cargo test --release --all

validate: build
	$(BIN) validate -c $(NIRI_CONFIG_FILE)
	@if [ -f $(NURI_CONFIG_FILE) ]; then $(BIN) validate -c $(NURI_CONFIG_FILE); \
	else echo -e "\033[2mno $(NURI_CONFIG_FILE) yet, skipped\033[0m"; fi

# A nested nuri started with the real config would also run its spawn-at-startup lines: a second
# noctalia, polkit agent, vorta, solaar... So run a copy without them. Mod is Alt in a window.
nested: build
	@src=$$( [ -f "$(NURI_CONFIG_FILE)" ] && echo "$(NURI_CONFIG_FILE)" || echo "$(NIRI_CONFIG_FILE)" ); \
	cfg=$$(scripts/nested-config.sh "$$src" "$(NESTED_DIR)") || exit 1; \
	echo -e "\033[36mnested nuri with $$src minus startup spawns (includes too) -> $$cfg\033[0m"; \
	$(BIN) -c "$$cfg"

# Arch package that installs nuri NEXT TO niri as its own session (CLAUDE.md § Installing).
# Build files and the package stay outside the snapshotted /home.
package:
	@mkdir -p "$(PKGDEST)" "$(SCRATCH)/makepkg" "$(SCRATCH)/pkgbuild"
	@# makepkg rewrites pkgver= in the PKGBUILD: run it on a copy so the checkout stays clean.
	cp packaging/arch/PKGBUILD "$(SCRATCH)/pkgbuild/PKGBUILD"
	cd "$(SCRATCH)/pkgbuild" && NURI_REPO="$(CURDIR)" PKGDEST="$(PKGDEST)" BUILDDIR="$(SCRATCH)/makepkg" makepkg -f
	@ls -t "$(PKGDEST)"/nuri-*.pkg.tar* | head -1

tmux:
	tmux new-session -A -s $(SESSION)

tmux-d:
	tmux new-session -A -D -s $(SESSION)

tmux-n:
	tmux has-session -t $(SESSION) 2>/dev/null && tmux new-session -t $(SESSION) \; set-option destroy-unattached on || tmux new-session -A -s $(SESSION)

tmux-new-session: tmux-n
