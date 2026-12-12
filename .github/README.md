# nuri

**nuri is a personal fork of [niri](https://github.com/niri-wm/niri)**, the scrollable-tiling Wayland
compositor, **extended with changes written by LLM coding agents** (Claude Code, Codex and others),
reviewed and tested by its maintainer, [@oriolj](https://github.com/oriolj). It follows niri's
`main` branch closely: nuri is niri plus a small stack of `nuri:` commits on top.

nuri is not affiliated with or endorsed by the niri project. All credit for niri goes to its
author, [Ivan Molodetskikh](https://github.com/YaLTeR), and its contributors; please support them.

## LLM contributions are welcome here (and only here)

niri does not accept LLM-written contributions (see its [CONTRIBUTING.md](../CONTRIBUTING.md)).
**nuri does**: pull requests written with an LLM are fine, as long as they build, pass
`cargo test --all`, and come with how you tested them.

Please respect upstream:

- **Never send nuri code, or code derived from it, to niri** (no pull requests, issues or comments
  built from it). If you want an idea from nuri upstream, write it yourself, following niri's rules.
- **Report bugs to niri only if they also happen with upstream niri.** Bugs in nuri go here.

## What nuri adds

| Feature | Status |
|---|---|
| Fullscreen and maximize return a window to the column it came from (niri issue [#426](https://github.com/niri-wm/niri/issues/426)) | on `master` |
| Scratchpads: Hyprland-style special workspaces shown over the current one, and a Quake-style drop-down console (niri issue [#845](https://github.com/niri-wm/niri/issues/845)) | done |
| A tiling layout per workspace | planned |

Each feature has a page that says what it does and how to configure it: [docs/nuri/](../docs/nuri/README.md).

The full list, with the design of each feature and how it relates to upstream work, is in
[ROADMAP.md](../ROADMAP.md). How the fork is maintained (one patch stack rebased onto niri every
few weeks, rules for keeping it small) is in [CLAUDE.md](../CLAUDE.md), and what we learned about
niri's internals is in [NIRI_NOTES.md](../NIRI_NOTES.md).

## Installing

nuri installs **next to** niri, as its own session, so niri stays available at the login screen.
The binary is `nuri`; everything else (config at `~/.config/niri/config.kdl`, the IPC socket,
`niri msg`-compatible IPC) is niri's, so shells such as noctalia work unchanged. nuri-only options go
in `~/.config/nuri/config.kdl`, which can `include` the niri config.

On Arch Linux, `make package` builds a pacman package (`packaging/arch/PKGBUILD`) that depends on
the `niri` package. Building needs Rust and niri's build dependencies (see niri's
[Getting Started](../docs/wiki/Getting-Started.md)) plus `clang`.

## License

GPL-3.0-or-later, like niri. See [LICENSE](../LICENSE).
