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

## Git layout

- Remote `upstream` = `https://github.com/niri-wm/niri.git`. Upstream's default branch is `main`.
- Our one branch is **`master`**, which tracks `upstream/main`: upstream history plus nuri's
  commits on top. `upstream/main` is the pristine pointer; there is no local `main`.
- There is **no `origin` remote yet**. Creating a GitHub repo (`oriolj/nuri`) and choosing public
  or private is Oriol's decision. A public fork must stay GPL-3.0 with sources available.
- Never create other branches without Oriol's go-ahead (global rule).

### Keeping the patch stack small

Upstream is very active: about 330 commits between June and December 2026, about two thirds of
them by the maintainer. The ongoing cost of this fork is rebase conflicts, so:

- **One self-contained commit per nuri feature**, with the prefix `nuri:` in the subject (for
  example `nuri: add focus-column-or-spawn action`), so `git log --oneline upstream/main..master`
  lists the patch stack at a glance.
- **Put fork-only code in new files or modules** where possible, and keep the edits to upstream
  files to small hooks (a match arm, a call, a config field).
- **Gate behaviour changes behind a config option**, off by default, so the defaults match upstream
  and Oriol can turn a change off without rebuilding.
- **Do not reformat, rename or reorder upstream code**, and do not fix unrelated warnings or style.
- Sync: `git fetch upstream && git rebase upstream/main` (or onto a release tag, see "Open
  decisions"). Build and test after every rebase. Before resolving conflicts, read what upstream
  changed in that area (`git log -p upstream/main -- <file>`): upstream may now cover the feature,
  and then our patch should be dropped.
- **Commit only CLAUDE.md, AGENTS.md and nuri patches.** Upstream has neither file, so they do not
  conflict on rebase.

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
- New config options must not break parsing of the existing `~/.config/niri/config.kdl`. Check with
  `./target/release/niri validate -c ~/.config/niri/config.kdl`.

## Build, test, run

`target/` is a **symlink to `~/not-important/oriolj/nuri/target`**, because a Rust build is several
GB and `/home` is snapshotted every 15 minutes (global rule "bulky files"). Keep it that way; if the
symlink is missing, recreate it before building
(`mkdir -p ~/not-important/oriolj/nuri/target && ln -s ~/not-important/oriolj/nuri/target target`).
Upstream's `.gitignore` already ignores `/target`.

The toolchain is Arch's system `rust` (no rustup). Upstream's build dependencies
([Getting Started](docs/wiki/Getting-Started.md) § building) are already installed with the `niri`
package (Arch packages ship their headers), **except `clang`**: bindgen needs libclang to generate the
PipeWire bindings (`libspa-sys`). The first build, on 2026-12-11, failed on exactly that. Install it
with `sudo pacman -S clang`. **Until a build succeeds, the commands below come from upstream's docs
and have not been verified here.**

```sh
cargo build --release                 # → target/release/niri
cargo test --all                      # unit + config + client-server tests
env RUN_SLOW_TESTS=1 cargo test --all # + randomized layout tests (slow)
# Before a big change lands, upstream runs the randomized tests longer:
env RUN_SLOW_TESTS=1 PROPTEST_CASES=200000 PROPTEST_MAX_GLOBAL_REJECTS=200000 cargo test --release --all
cargo run --release -- -c ~/.config/niri/config.kdl   # nested niri in a window inside the current session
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
- Test in this order: nested window (`cargo run`), then a different TTY, then as the main session
  (below). Verify by hand with keyboard, mouse and touchpad, and look for animation jank. Upstream
  expects that level of polish, and so do we.

### Running nuri as the real session (not set up yet)

The installed session is Arch's `niri` package: `/usr/bin/niri`, started by
`/usr/lib/systemd/user/niri.service` with `ExecStart=niri --session`, resolved through `PATH`. The
proposed way to switch, which needs Oriol's go-ahead before anyone does it:

1. `install -Dm755 target/release/niri ~/.local/bin/niri`. `~/.local/bin` comes first in `PATH`, so
   `niri msg` and scripts use the fork too.
2. A user-unit drop-in `~/.config/systemd/user/niri.service.d/nuri.conf` with an empty `ExecStart=`
   line, then `ExecStart=%h/.local/bin/niri --session`, so the session no longer depends on the
   systemd manager's `PATH`.
3. Log out and log back in. **Rollback**: delete `~/.local/bin/niri` and the drop-in, run
   `systemctl --user daemon-reload`, then log out and back in. That returns to `/usr/bin/niri` from
   pacman, which a nuri install never touches. Never overwrite `/usr/bin/niri` (upstream's wiki
   suggests it, but pacman would fight it and the rollback gets harder).

Keep a TTY login as the escape hatch when testing a session build.

## Open decisions

- **Which base**: rebase onto `upstream/main` (newest code, more churn) or onto release tags such
  as `v26.04` (matches the installed package, fewer and planned rebases). Until Oriol decides,
  `master` follows `upstream/main`.
- **GitHub remote**: whether to create `oriolj/nuri`, and whether it is public or private.
- **Nightly toolchain** for `rustfmt`: switch to `rustup` (it conflicts with Arch's `rust` package)
  or keep formatting by hand.
- **The feature list** lives in [ROADMAP.md](ROADMAP.md): each wanted change, with its purpose,
  status and what upstream has. Update it whenever a feature starts, lands, breaks or is dropped.
