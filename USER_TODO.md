# USER_TODO — waiting on Oriol

Things only Oriol can do: they need his sudo password or are his decisions. Remove an item once it
is done; `git log` keeps the history.

- [ ] **Install `clang`**: `sudo pacman -S clang` (about 115 MiB). bindgen needs libclang to build
  `libspa-sys` (the PipeWire bindings used for screencasting), and the first `cargo build --release`
  failed on it on 2026-12-11. *Why you:* the agent has no sudo. *Blocked until done:* every build
  and test of nuri, and checking that the fork reads your current `~/.config/niri/config.kdl`.
- [ ] **Decide the base**: should nuri follow `upstream/main` or release tags such as `v26.04` (the
  installed package)? See [CLAUDE.md](CLAUDE.md) § Open decisions. *Why you:* it decides how often
  and how painfully we rebase. *Blocked until done:* nothing yet. `master` follows `upstream/main`
  meanwhile.
- [ ] **GitHub remote**: create `oriolj/nuri` (public or private) or keep the fork local only.
  *Why you:* publishing is your call. *Blocked until done:* a backup of the patch stack off this
  machine (the `/home` snapshots cover it locally).
- [ ] **List the changes you want in nuri.** *Why you:* only you know what bothers you in niri.
  *Blocked until done:* all the actual work, and the `ROADMAP.md` that will track it.
