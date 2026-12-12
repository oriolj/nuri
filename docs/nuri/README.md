# nuri features

What nuri adds on top of [niri](https://github.com/niri-wm/niri), one page per feature: what it
does, how to configure it, its key binds and IPC, and its known limits. Everything else behaves as
upstream niri does; niri's own documentation is the [wiki](../wiki/).

| Feature | Page | Config | Status |
|---|---|---|---|
| A window returns to its column after fullscreen or maximize | [fullscreen-restore.md](fullscreen-restore.md) | none, always on | on `master` |
| Scratchpads and the drop-down console | [scratchpads.md](scratchpads.md) | `scratchpad "name" { }`, an animation entry, two actions, a window rule | on `master` |
| Pinned windows: a floating window on every workspace of its monitor | [pinned-windows.md](pinned-windows.md) | the `open-pinned` window rule; one action, `toggle-window-pinned` | on `feature/pinned` (with keyboard focus and the window rule) |

nuri-only options go in `~/.config/nuri/config.kdl`, which starts with
`include "~/.config/niri/config.kdl"`: plain niri rejects options it does not know, so they must
stay out of the shared niri config.

The design of each feature, its history and how it relates to upstream work are in
[ROADMAP.md](../../ROADMAP.md); what the features taught about niri's internals is in
[NIRI_NOTES.md](../../NIRI_NOTES.md).
