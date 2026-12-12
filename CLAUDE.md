# nuri

**nuri** is Oriol's personal fork of [niri](https://github.com/niri-wm/niri), the scrollable-tiling
Wayland compositor (Rust, built on [Smithay](https://github.com/Smithay/smithay), GPL-3.0). It
exists to carry changes and improvements Oriol wants on his own desktop, which runs niri with the
[noctalia](https://github.com/noctalia-dev/noctalia-shell) shell.

"nuri" is the name of the repository and the project. **The binary, the crates, the config path,
the IPC socket and the systemd unit all stay `niri`**, so noctalia, `niri msg`, the portal config
(`niri-portals.conf`), `~/.config/niri/config.kdl` and every script that calls `niri` keep working
without changes, and the diff against upstream stays small. Do not rename anything to nuri inside
the code.

**What we have learned about niri's internals is in [NIRI_NOTES.md](NIRI_NOTES.md)**: read it before
changing the layout code, and add to it whenever a feature teaches something (Oriol, 2026-12-11).

Upstream docs, read before working in an area: the
[wiki](https://niri-wm.github.io/niri/) (source in [docs/wiki/](docs/wiki/)), especially
[Developing niri](docs/wiki/Development:-Developing-niri.md),
[Design Principles](docs/wiki/Development:-Design-Principles.md),
[Redraw Loop](docs/wiki/Development:-Redraw-Loop.md),
[Animation Timing](docs/wiki/Development:-Animation-Timing.md) and
[CONTRIBUTING.md](CONTRIBUTING.md).

## Upstream forbids LLM-written contributions

niri's [CONTRIBUTING.md](CONTRIBUTING.md) § LLM policy: all pull request code (tests included),
issue descriptions, comments and reviews must be human-written. Therefore:

- **Nothing an agent writes goes upstream**: no pull requests, issues, discussions or comments on
  niri-wm/niri or its Matrix room, not even "cleaned up" versions of agent code.
- An agent may help Oriol *understand* the code, reproduce bugs and prototype here. If Oriol wants
  to upstream an idea, he writes that code himself; an agent may point him at the relevant code and
  design notes.
- The consequence is that every nuri change is a **patch carried forever** and rebased onto
  upstream. Write changes with that cost in mind (next section).
- **nuri itself is public and accepts LLM-written contributions** (Oriol, 2026-12-11): it is
  [github.com/oriolj/nuri](https://github.com/oriolj/nuri), presented as an LLM-extended niri in
  [.github/README.md](.github/README.md) (GitHub shows it instead of upstream's root README, which
  stays untouched). It is a standalone repository, **not a GitHub fork**, so `gh pr create` can
  never default to niri-wm/niri as its base. The fork's own `.github` files: the README, the pull
  request template and `ISSUE_TEMPLATE/config.yml` replace upstream's (which forbid LLM code and
  point to niri's discussions), and `dependabot.yml` is deleted (its pull requests would fight the
  rebases). Everything in the repo is public: no credentials, and machine details stay generic.
  **GitHub Actions are disabled in the repository's settings** (Oriol, 2026-12-12), not by deleting
  upstream's `.github/workflows/`, which would conflict at every sync: upstream's CI was failing on
  every push here. Tests run locally (`make test`).

## Git layout and workflow

Decided by Oriol on 2026-12-11: **one straight line of commits** (a patch stack), not a permanent
branch per feature merged into an integration branch. Every nuri feature would touch the same few
places (`Action` in `niri-config/src/binds.rs` and `niri-ipc`, `dispatch_action`, `Config`, the
layout `Op` enum), so separate branches would collide with each other on every sync, and none of
them can ever become an upstream pull request anyway.

- Remote `upstream` = `https://github.com/niri-wm/niri.git`. Upstream's default branch is `main`.
- **`master`** = `upstream/main` + nuri's commits. It is what we build, package and install.
  `upstream/main` is the pristine pointer; there is no local `main`.
- Order of the stack, bottom to top: fork-only files (`nuri: …` commits touching only CLAUDE.md,
  AGENTS.md, ROADMAP.md, USER_TODO.md, the Makefile and packaging), then shared plumbing several
  features need, then one commit per feature. A feature that depends on another sits above it.
- Commit subjects start with `nuri:` (fork files) or `nuri(<feature>):` (a feature, for example
  `nuri(scratchpad): …`), so `git log --oneline upstream/main..master` is the whole fork at a glance.
- Remote `origin` = `git@github.com:oriolj/nuri.git`, public since 2026-12-11 (GPL-3.0, sources
  available). Push `master` after each verified change and after each sync (a rebase, so
  `git push --force-with-lease origin master`); `feature/` branches may be pushed for backup.

### Branches (the only ones allowed, by the 2026-12-11 decision)

- **`feature/<name>`**, short-lived, while a feature is being built: branch from `master`, commit
  freely (WIP commits and `fixup!` commits are fine), and when it works, squash it to one commit
  (two or three for a big feature, all `nuri(<name>):`) and fast-forward `master` onto it. Then
  delete the branch.
- **`parked/<name>`**: a feature commit that broke during a sync and was dropped from `master` so
  the sync could finish (below). Fix it on top of the new `master`, put it back, delete the branch.
- **`prev-master`**: the safety ref moved to the old `master` before every sync.

Any other branch needs Oriol's go-ahead (global rule).

### Syncing with upstream

Every 2–4 weeks, or when an upstream fix is wanted, not continuously:

1. `git fetch upstream`, then read what upstream did since the last sync
   (`git log --oneline master@{upstream}..upstream/main`, or `prev-master`'s base) against
   [ROADMAP.md](ROADMAP.md). **If upstream now covers a feature, drop that feature's commit** in the
   rebase and mark the row "dropped, upstream <PR/commit>". Do not rely on conflicts to tell you:
   upstream can implement the same thing in another file, and our patch would then apply cleanly and
   fight it.
2. `git branch -f prev-master master`.
3. `git rebase upstream/main` (interactive when dropping or reordering). `rerere` and `autosquash`
   are on in this repo's git config.
4. A feature that does not survive the rebase: take its old commit to `parked/<name>`
   (`git branch parked/<name> <old-sha>`), drop it from the rebase so the rest lands, and record it
   as "parked" in ROADMAP.md.
5. Build, `cargo test --all`, `niri validate` against the configs, a nested run. Only then is the
   sync done; `prev-master` is the way back until the next one.

### Keeping the patch stack small

The ongoing cost of this fork is rebase conflicts: upstream made about 360 commits between v26.04
(2026-04-25) and 2026-12-11, and `src/niri.rs` (81 of them) and `src/input/mod.rs` (76) are the
hottest files. So:

- **Put fork-only code in new files or modules** where possible, and keep the edits to upstream
  files to small hooks (a match arm, a call, a config field).
- **Gate behaviour changes behind a config option**, off by default, so the defaults match upstream.
  Exception: a fix for behaviour the maintainer has called a bug or "the real fix" in an issue goes
  in ungated, since a config field adds conflict surface for no choice anyone wants. Name the issue
  in the feature's ROADMAP section.
- **Fork code layout**: a feature lives in its own child module, for example
  `src/layout/scrolling/<feature>.rs` (child modules can reach private fields), with
  `// nuri(<feature>): …` hooks in the upstream file and tests in `src/layout/tests/nuri_<feature>.rs`.
  See [NIRI_NOTES.md](NIRI_NOTES.md) § Where to put fork code.
- **No new crate dependencies** unless unavoidable: every one conflicts in `Cargo.lock` on most syncs.
- **Do not reformat, rename or reorder upstream code**, and do not fix unrelated warnings or style.

## Where things live

| Area | Files |
|---|---|
| Compositor state, main loop | [src/niri.rs](src/niri.rs) |
| Layout (scrolling columns, workspaces, monitors, tiles, floating) | [src/layout/](src/layout/): `mod.rs`, `scrolling.rs`, `workspace.rs`, `monitor.rs`, `tile.rs`, `floating.rs` |
| Input handling, actions bound to keys or gestures | [src/input/mod.rs](src/input/mod.rs) |
| Wayland protocol handlers | [src/handlers/](src/handlers/), [src/protocols/](src/protocols/) |
| Rendering, shaders, effects | [src/render_helpers/](src/render_helpers/) |
| Built-in UI (screenshot, overview, hotkey overlay, Alt-Tab MRU) | [src/ui/](src/ui/) |
| DRM/KMS and winit (nested) backends | [src/backend/](src/backend/) |
| Config parsing (KDL) | [niri-config/](niri-config/) |
| IPC types (JSON over `$NIRI_SOCKET`) | [niri-ipc/](niri-ipc/) |
| Visual test app (GTK, mock windows) | [niri-visual-tests/](niri-visual-tests/) |
| Wayland client-server tests | [src/tests/](src/tests/) |

Smithay is pinned to a git revision in the root [Cargo.toml](Cargo.toml)
(`[workspace.dependencies.smithay]`). Changes that need Smithay changes are the most expensive kind:
avoid them, or vendor a Smithay fork with a commented `path =` override and treat it as a second
patch stack.

## Compatibility contract: noctalia and the IPC

noctalia connects to `$NIRI_SOCKET`, subscribes to the `EventStream` and also shells out to
`niri msg action …`. Oriol's niri config starts noctalia through `~/.local/bin/oj-noctalia` and
has layer rules for its namespaces. So:

- **Never change or remove existing `niri-ipc` requests, events or fields.** Adding new ones is
  fine. noctalia is built against upstream's IPC, and an incompatible change breaks the bar,
  workspaces and the launcher.
- nuri must keep parsing the shared `~/.config/niri/config.kdl`, and the nuri config that includes
  it. Check both with `./target/release/niri validate -c <file>`. nuri-only options go only in
  `~/.config/nuri/config.kdl` (see "Installing").

## Build, test, run

`target/` is a **symlink to `~/not-important/oriolj/nuri/target`**, because a Rust build is several
GB and `/home` is snapshotted every 15 minutes (global rule "bulky files"). Keep it that way; if the
symlink is missing, recreate it before building
(`mkdir -p ~/not-important/oriolj/nuri/target && ln -s ~/not-important/oriolj/nuri/target target`).
Upstream's `.gitignore` already ignores `/target`.

The toolchain is Arch's system `rust` (no rustup). Upstream's build dependencies
([Getting Started](docs/wiki/Getting-Started.md) § building) come with the `niri` package (Arch
packages ship their headers), plus **`clang`**, which bindgen needs for the PipeWire bindings
(`libspa-sys`); installed on minisforum 2026-12-11.

**Verified 2026-12-11 on minisforum** (Ryzen, `master` at upstream `c872f635` + nuri files): a cold
`cargo build --release` takes about 2 minutes with no warnings (the binary is about 170 MB, because
the release profile keeps line tables). `cargo test --all` takes about 1.5 minutes, 333 tests,
all passing. `niri validate` accepts Oriol's `~/.config/niri/config.kdl`.

Use the [Makefile](Makefile): `make build`, `make test`, `make test-slow`, `make validate`,
`make nested` (= `make start`). **`make nested` runs a copy of the config without its
`spawn-at-startup` lines**, because a nested nuri runs them too: with the real config it would start
a second noctalia, polkit agent, vorta, solaar and `oj-als-theme`. Included files are copied and
stripped too ([scripts/nested-config.sh](scripts/nested-config.sh), one level of `include`, deeper
is refused), so the nuri config that includes the niri one works. The raw commands:

```sh
cargo build --release                 # → target/release/niri
cargo test --all                      # unit + config + client-server tests
env RUN_SLOW_TESTS=1 cargo test --all # + randomized layout tests (slow)
# Before a big change lands, upstream runs the randomized tests longer:
env RUN_SLOW_TESTS=1 PROPTEST_CASES=200000 PROPTEST_MAX_GLOBAL_REJECTS=200000 cargo test --release --all
./target/release/niri -c <config>     # nested in a window: use make nested (see above)
```

- **New layout actions** go into the `Op` enum at the bottom of
  [src/layout/mod.rs](src/layout/mod.rs) (that enrols them in the randomized tests) and, where they
  apply, into the `every_op` arrays.
- **Every nuri feature has its own page in [docs/nuri/](docs/nuri/README.md)** (Oriol, 2026-12-12):
  what it does, how to configure it, binds, IPC, known limits. Write or update the page in the same
  commit as the feature, and its row in the index. New config options also go into the config
  parsing test. Upstream's wiki pages ([docs/wiki/](docs/wiki/)) get at most a one-line nuri-only
  pointer to the feature's page, to keep the conflict surface small.
- **Logging levels** follow upstream: `error!` only for bugs (never `unwrap()` in the compositor, a
  crash takes the whole session down), `warn!` for user or hardware problems.
- **Formatting**: upstream formats with `cargo +nightly fmt --all`, and
  [rustfmt.toml](rustfmt.toml) uses nightly-only options (import grouping, comment wrapping). This
  machine has no nightly toolchain. Do not run stable `cargo fmt --all`: it ignores those options and
  reformats upstream files, which adds rebase noise. Match the surrounding style by hand, or install a
  nightly toolchain first (an open item).
- Test in the order of "Testing order" below. Verify by hand with keyboard, mouse and touchpad, and look for animation jank. Upstream
  expects that level of polish, and so do we.

### Installing: alongside niri, as its own session (package built 2026-12-11, running in the test VM)

Decided 2026-12-11: nuri installs **next to** the Arch `niri` package instead of replacing it, so
the login screen is the rollback. greetd runs tuigreet with
`--sessions /usr/share/wayland-sessions --remember-session`, so a second session entry appears in
its session menu by itself. This needs packaging only, no code changes: niri reads `NIRI_CONFIG`,
sets `XDG_CURRENT_DESKTOP=niri` itself (portals and noctalia keep working) and re-executes itself
through `current_exe`.

A pacman package `nuri`, built from this checkout by [packaging/arch/PKGBUILD](packaging/arch/PKGBUILD)
with **`make package`** (output in `~/not-important/oriolj/nuri/pkg/`, version from `git describe`,
for example `26.04.r370.g9d99e94b`). It `depends=(niri)`, which brings every runtime library, the
portals config and the plain niri session as the fallback. Install it with `sudo pacman -U <file>`.
It installs:

| File | Made from | Change |
|---|---|---|
| `/usr/bin/nuri` | `target/release/niri` | renamed on install only |
| `/usr/bin/nuri-session` | [resources/niri-session](resources/niri-session) | `niri.service` → `nuri.service`, `niri --session` → `nuri --session` |
| `/usr/lib/systemd/user/nuri.service` | [resources/niri.service](resources/niri.service) | `ExecStart=/usr/bin/nuri --session` (with `NIRI_CONFIG` exported only if `~/.config/nuri/config.kdl` exists, see Config), `Conflicts=niri.service` |
| `/usr/share/wayland-sessions/nuri.desktop` | [resources/niri.desktop](resources/niri.desktop) | `Name=nuri`, `Exec=nuri-session`, `DesktopNames=niri` |

The unit and desktop file are static copies in `packaging/arch/`: diff them against
`resources/niri.service` and `niri.desktop` at every upstream sync. `nuri-session` uses the niri
package's own `niri-shutdown.target` (generic, nothing niri-specific in it).
`nuri-session` is generated from `resources/niri-session` by `sed` at package time.

Packaging traps (2026-12-11):
- **makepkg's `lto` option breaks the link** (`ld.lld: undefined symbol: spa_*_libspa_rs`): it
  compiles the `libspa` C shim to LTO bitcode. The PKGBUILD sets `options=(!debug !lto)`, as Arch's
  own niri package does.
- makepkg's CFLAGS/RUSTFLAGS differ from a plain `cargo build`, so the PKGBUILD builds into its own
  `CARGO_TARGET_DIR` under makepkg's BUILDDIR; sharing `target/` would recompile everything on each
  switch.
- makepkg rewrites `pkgver=` inside the PKGBUILD it runs, so `make package` runs it on a copy in
  `~/not-important/oriolj/nuri/pkgbuild/` with the checkout passed as `NURI_REPO`; a plain
  `makepkg` in `packaging/arch/` refuses to start.

It never touches `/usr/bin/niri` or anything else the `niri` package owns. Use `nuri msg` against
a nuri session: the IPC is upstream's, but nuri follows `upstream/main`, which has added events and
actions since 26.04, so the Arch `niri msg` can fail to parse some answers (an `event-stream`
carrying a newer event). noctalia parses the JSON loosely and is not affected.

**One compositor per user at a time.** `nuri.service` has `Conflicts=niri.service`, and systemd
applies it both ways. `nuri-session` refuses to start while `nuri.service` or `niri.service` is
active, but niri's own `niri-session` checks only `niri.service`: starting plain niri from a second
tty while nuri runs stops nuri, and nuri's launcher then starts `niri-shutdown.target`, which can
take the new session down too. This cannot be fixed without editing files the `niri` package owns,
so log out of one before starting the other. `nuri-session` supports only the systemd path
(greetd, `--session`): its non-systemd fallback branches (direct `exec` without the config choice in
`nuri.service`, and dinit, which still starts plain niri) are untested and unsupported.

**Config** (decided 2026-12-11):

- `~/.config/nuri/config.kdl` starts with `include "~/.config/niri/config.kdl"` and then adds the
  nuri-only options. Includes merge sections and are positional, so a `layout { … }` after the include
  adds to or overrides the shared one. Included files are watched, so editing the niri config
  live-reloads nuri too.
- **If `~/.config/nuri/config.kdl` does not exist, nuri reads `~/.config/niri/config.kdl`**:
  `nuri-session` (or the unit) exports `NIRI_CONFIG` only when the nuri file exists. Do not set
  `NIRI_CONFIG` unconditionally: niri never creates an explicit config path, and a missing one means
  defaults.
- **Why the split matters**: niri rejects unknown config nodes, and an invalid config **at login**
  makes niri start with its built-in default config (`src/main.rs`, `Config::load_default()` plus an
  error notification): no binds, no window rules, no noctalia. An invalid config on live reload only
  keeps the previous one, so the damage shows at the next login.
- **What goes where**: the shared `~/.config/niri/config.kdl` holds only options the installed niri
  package (26.04) understands. nuri-only options, and upstream options newer than the installed niri
  (nuri follows `upstream/main`), go in the nuri file. `make validate` checks both against the nuri
  binary; it should also check the shared file against `/usr/bin/niri` (to add).
- **Dotfiles**: the niri config is deployed from hq `homelab/dotfiles/dotfiles/niri/`. The nuri config
  goes in `homelab/dotfiles/dotfiles/nuri/` when it is created, so it reaches every laptop.

### Testing order

1. **Nested** (`make nested`): daily development. Mod is Alt.
2. **The test VM** (since 2026-12-11): libvirt domain `archlinux-nuri` on Oriol's X1
   (`x1gen9`, tailnet name `x1gen9-1`), an Omarchy guest (`oriol-vm`) at `192.168.122.10` on the
   X1's NAT network. Reach it with `ssh -J x1gen9-1 oriol@192.168.122.10` (or `root@`): this
   machine's key is authorized for both, `oriol` has passwordless sudo
   (`/etc/sudoers.d/90-oriol-nopasswd`), and its `ufw` allows ssh. greetd autologins into
   `nuri-session`; tuigreet offers nuri, niri and Hyprland after a logout (Omarchy's greetd config is
   kept as `/etc/greetd/config.toml.omarchy`; `omarchy-system-login oriol --autologin` restores it).
   Its niri config is niri's default with `noctalia`, `foot` and noctalia's launcher and lock in place
   of waybar, alacritty, fuzzel and swaylock; noctalia runs on its defaults (Oriol: no tailoring in
   the VM). To update it: `make package`, then
   `scp -J x1gen9-1 <pkg> root@192.168.122.10:/tmp/ && ssh -J x1gen9-1 root@192.168.122.10 pacman -U --noconfirm /tmp/<pkg>`,
   and log out and in (or reboot). Drive it over IPC from ssh:
   `XDG_RUNTIME_DIR=/run/user/1000 NIRI_SOCKET=$(ls -t /run/user/1000/niri.wayland-1.*.sock | head -1) nuri msg …`.
   **It needs virgl 3D**: niri skips software EGL renderers, so without 3D the session starts with
   no output and a black screen (NIRI_NOTES.md § Rendering). It is too slow to judge animation
   smoothness.
3. **A real laptop**: touchpad gestures, monitor hotplug, HiDPI and fractional scaling, suspend and
   the lid, smoothness. Only then the daily laptops, with the same tested package (to promote it,
   tag the tested commit `stable`).

## Open decisions

- **Which base**: `upstream/main` synced every 2–4 weeks (recommended by Claude and Antigravity on
  2026-12-11: v26.04 is already 360 commits behind) or release tags. Until Oriol decides, `master`
  follows `upstream/main`.
- **The test VM**: whether it joins the hq ansible inventory, so `site.yml` sets it up like a real
  niri laptop.
- **Nightly toolchain** for `rustfmt`: switch to `rustup` (it conflicts with Arch's `rust` package)
  or keep formatting by hand.
- **The feature list** lives in [ROADMAP.md](ROADMAP.md): each wanted change, with its purpose,
  status and what upstream has. Update it whenever a feature starts, lands, breaks or is dropped.
