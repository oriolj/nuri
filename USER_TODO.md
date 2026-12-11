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
- [ ] **Create the Arch test VM** in virt-manager on the X1, then tell the agent: plain Arch via
  `archinstall`, UEFI, Video Virtio with 3D acceleration, Spice with OpenGL. See
  [CLAUDE.md](CLAUDE.md) § Testing order. *Why you:* it is your machine and your call when.
  *Blocked until done:* testing the nuri package and its session entry before it reaches a real
  laptop. Nested runs on this machine work without it.
