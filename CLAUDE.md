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
- There is **no `origin` remote yet**. Creating a GitHub repo (`oriolj/nuri`) and choosing public
  or private is Oriol's decision. A public fork must stay GPL-3.0 with sources available.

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
a second noctalia, polkit agent, vorta, solaar and `oj-als-theme`. The raw commands:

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
- **New config options** go into the config parsing test and get documented in
  [docs/wiki/](docs/wiki/) like upstream's own options, marked as nuri-only.
- **Logging levels** follow upstream: `error!` only for bugs (never `unwrap()` in the compositor, a
  crash takes the whole session down), `warn!` for user or hardware problems.
- **Formatting**: upstream formats with `cargo +nightly fmt --all`, and
  [rustfmt.toml](rustfmt.toml) uses nightly-only options (import grouping, comment wrapping). This
  machine has no nightly toolchain. Do not run stable `cargo fmt --all`: it ignores those options and
  reformats upstream files, which adds rebase noise. Match the surrounding style by hand, or install a
  nightly toolchain first (an open item).
- Test in the order of "Testing order" below. Verify by hand with keyboard, mouse and touchpad, and look for animation jank. Upstream
  expects that level of polish, and so do we.

### Installing: alongside niri, as its own session (planned, not built yet)

Decided 2026-12-11: nuri installs **next to** the Arch `niri` package instead of replacing it, so
the login screen is the rollback. greetd runs tuigreet with
`--sessions /usr/share/wayland-sessions --remember-session`, so a second session entry appears in
its session menu by itself. This needs packaging only, no code changes: niri reads `NIRI_CONFIG`,
sets `XDG_CURRENT_DESKTOP=niri` itself (portals and noctalia keep working) and re-executes itself
through `current_exe`.

A pacman package `nuri`, built from `master` by a PKGBUILD in this repo (to write), installs:

| File | Made from | Change |
|---|---|---|
| `/usr/bin/nuri` | `target/release/niri` | renamed on install only |
| `/usr/bin/nuri-session` | [resources/niri-session](resources/niri-session) | `niri.service` → `nuri.service`, `niri --session` → `nuri --session` |
| `/usr/lib/systemd/user/nuri.service` | [resources/niri.service](resources/niri.service) | `ExecStart=/usr/bin/nuri --session` (with `NIRI_CONFIG` exported only if `~/.config/nuri/config.kdl` exists, see Config), `Conflicts=niri.service` |
| `/usr/share/wayland-sessions/nuri.desktop` | [resources/niri.desktop](resources/niri.desktop) | `Name=nuri`, `Exec=nuri-session`, `DesktopNames=niri` |

It never touches `/usr/bin/niri` or anything else the `niri` package owns. `niri msg` keeps
working against a nuri session, because the IPC is unchanged.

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
2. **An Arch VM in virt-manager** on Oriol's X1 (planned, 2026-12-11): the package, the tuigreet
   session entry, noctalia and portals against nuri, falling back to niri. Video Virtio with 3D
   acceleration, Spice with OpenGL, UEFI. Snapshot before each install. It is too slow to judge
   animation smoothness.
3. **A real laptop**: touchpad gestures, monitor hotplug, HiDPI and fractional scaling, suspend and
   the lid, smoothness. Only then the daily laptops, with the same tested package (to promote it,
   tag the tested commit `stable`).

## Open decisions

- **Which base**: `upstream/main` synced every 2–4 weeks (recommended by Claude and Antigravity on
  2026-12-11: v26.04 is already 360 commits behind) or release tags. Until Oriol decides, `master`
  follows `upstream/main`.
- **GitHub remote**: whether to create `oriolj/nuri`, and whether it is public or private. Needed
  before nuri reaches more than one machine, and as an off-machine copy of the patch stack.
- **The test VM**: whether it joins the hq ansible inventory, so `site.yml` sets it up like a real
  niri laptop.
- **Nightly toolchain** for `rustfmt`: switch to `rustup` (it conflicts with Arch's `rust` package)
  or keep formatting by hand.
- **The feature list** lives in [ROADMAP.md](ROADMAP.md): each wanted change, with its purpose,
  status and what upstream has. Update it whenever a feature starts, lands, breaks or is dropped.
