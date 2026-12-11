# nuri roadmap

The features nuri carries or plans to carry on top of niri. Each row: what it does, why, its
status, and what upstream has, so a sync can tell when upstream covers it and the patch can go.
The background for the first two is in hq
[niri.md § If we ever fork niri](../../../Syncthing/Syncthing-mobile-docs/hq/homelab/docs/niri.md#if-we-ever-fork-niri),
which records the scripts that stand in for them today.

| Feature | Status | Upstream |
|---|---|---|
| Tiling layout per workspace | wanted (Oriol, 2026-12-05) | none (searched 2026-12-05) |
| Fullscreen/maximize returns a window to its column | wanted (Oriol, 2026-12-05) | issue [#426](https://github.com/niri-wm/niri/issues/426), open |
| Hidden scratchpad workspace | wanted (Oriol, 2026-12-11) | PR [#2807](https://github.com/niri-wm/niri/pull/2807) closed unmerged 2025-11-16; discussions [#329](https://github.com/niri-wm/niri/discussions/329), [#2574](https://github.com/niri-wm/niri/discussions/2574) |

## Tiling layout per workspace

Replaces `tile.py` (`Mod+Ctrl+E` tiles once, `Mod+Ctrl+Shift+E` toggles a tiling mode with a
watcher). A native version should:
- tile in one step, with no flicker and no IPC round trips;
- be a real layout mode, so new windows land in the grid directly;
- be visible to niri, its IPC and the workspace switcher;
- survive restarts, as config on a named workspace (`layout "grid"`);
- offer master-stack and dwindle besides the grid, keeping weights when a tile is resized by hand;
- fall back to scrolling past a minimum tile size (about 9 windows).

Expected cost: high. It lives in `src/layout/` (`scrolling.rs`, `workspace.rs`, `mod.rs`), the
code upstream changes most.

## Fullscreen/maximize returns a window to its column

Replaces `tile.py fullscreen` / `tile.py maximize` on `Mod+F` / `Mod+Shift+F`. When a window in a
stacked column goes fullscreen or maximized-to-edges, niri 26.04 moves it to a column of its own and
leaves it there on the way back. Native: remember its column, row and height, and put it back.

Expected cost: low to medium. A contained change in `src/layout/scrolling.rs`.

## Hidden scratchpad workspace (like Hyprland's special workspace)

A workspace that is not in the normal workspace list. A key shows it on top of the current
workspace on the focused monitor and hides it again, and windows can be sent to it. Typical uses
are a terminal, a notes app and a music player summoned from anywhere.

Prior art: PR [#2807](https://github.com/niri-wm/niri/pull/2807) (597 lines added across 14 files)
was closed unmerged on 2025-11-16. Reviewers objected to how it fit the codebase, not to the idea.
Today's workaround scripts park windows on a named workspace, which breaks index-based workspace
switching.

Design constraints:
- **noctalia must not show it as a normal workspace.** Its windows have to stay valid in the IPC
  `Windows` list without the scratchpad appearing in `Workspaces`, or be marked in a way noctalia
  already understands. Existing IPC fields must not change meaning (see CLAUDE.md § Compatibility
  contract).
- Decide how it renders (on top of the workspace, dimmed backdrop or not, size), and where focus
  and input go while it is shown.

Expected cost: medium to high (new layout state, rendering, input focus, IPC).
