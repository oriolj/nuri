# nuri roadmap

The features nuri carries or plans to carry on top of niri. Each row: what it does, why, its
status, and what upstream has, so a sync can tell when upstream covers it and the patch can go.
The background for the first two is in hq
[niri.md § If we ever fork niri](../../../Syncthing/Syncthing-mobile-docs/hq/homelab/docs/niri.md#if-we-ever-fork-niri),
which records the scripts that stand in for them today.

| Feature | Status | Upstream |
|---|---|---|
| Tiling layout per workspace | wanted (Oriol, 2026-12-05) | none, re-searched 2026-12-11: discussion [#4595](https://github.com/niri-wm/niri/discussions/4595) asks for other layouts, the answer is no plans; IPC tools such as miri do master-stack from outside |
| Fullscreen/maximize returns a window to its column | **on `master`** since 2026-12-11 (commit `nuri(fullscreen-restore)`); reviewed (`/oj-review`), 18 unit tests and 200k randomized layout cases pass; works in the test VM (Oriol, after the review fixes too); real hardware not tried yet | issue [#426](https://github.com/niri-wm/niri/issues/426) open; PR [#4384](https://github.com/niri-wm/niri/pull/4384) open, unreviewed (2026-12-11) |
| Hidden scratchpad workspace | wanted (Oriol, 2026-12-11) | the maintainer's own issue [#845](https://github.com/niri-wm/niri/issues/845) "Scratch workspaces" (open, area:layout); PR [#2997](https://github.com/niri-wm/niri/pull/2997) "Hidden workspaces" open, +1418 lines in 20 files, no maintainer review (2026-12-11); PR [#2807](https://github.com/niri-wm/niri/pull/2807) closed unmerged 2025-11-16 (AI-written); discussions [#329](https://github.com/niri-wm/niri/discussions/329), [#2574](https://github.com/niri-wm/niri/discussions/2574) |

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

**Built 2026-12-11** (`src/layout/scrolling/fullscreen_restore.rs`, hooks in `set_fullscreen` /
`set_maximized`, one in `interactive_move_update` in `src/layout/mod.rs`; tests in
`src/layout/tests/nuri_fullscreen_restore.rs`). Ungated: the maintainer calls restoring the window
"the real issue" in #426. Behaviour:
- the expelled window's column remembers the original column, the window, the order of that
  column's windows (including others of it that are away at the time) and their heights;
- when that window is back to normal (neither fullscreen nor maximized), it returns next to its
  nearest original neighbour still in the column (so closed or still-away windows do not shift it),
  and the saved heights come back only if nobody changed the column's heights while it was away.
  Focus moves with it only if it was focused;
- no return if the original column is gone or is itself fullscreen or maximized, if another window
  ended up in the expelled column, or when the window is dragged away with the mouse; the record
  dies when its fullscreen/maximized episode ends any other way.
- Review of 2026-12-11 (`/oj-review`: simplify, code review, Codex, Antigravity): 10 defects fixed
  (wrong window or wrong heights restored, wrong row, height edits lost, drag, animation frame,
  resize left running), the rest recorded below.

Tried and rejected (2026-12-11): fullscreen **in place**, the window staying in its column, which
shows as tabbed (tab indicator hidden) while the window is fullscreen or maximized. Oriol had seen
the window left behind grow to fill the column and shrink back here, and asked for it, simple over
perfect. After trying it in the VM he preferred this version, and in-place was not simpler: its
module was about 90 lines against 168, but its hooks were spread over seven places in
`scrolling.rs` (update_tile_sizes, extra_size, width, tiles_origin, the tab indicator) against two
here, and it fullscreened the column's hidden windows too. Commits `4564b597` and `3449ad36`
(reflog only). Lessons in NIRI_NOTES.md § Fullscreen and maximize in a shared column.

Upstream state (checked 2026-12-11), to re-read at every sync:
- Issue [#426](https://github.com/niri-wm/niri/issues/426), open since 2024-06. The maintainer
  (YaLTeR, on PR [#1102](https://github.com/niri-wm/niri/pull/1102), 2025-02) wants to keep the
  expel and fix it the way we did: remember the previous column and spot, like the view-offset
  restore, falling back to keeping the window in its column only if resetting that record on layout
  changes proves too cumbersome. #1102 (move the tile to the top before fullscreen) was closed by its
  author after that comment.
- PR [#4384](https://github.com/niri-wm/niri/pull/4384) (cornservant, opened 2026-08-02, +360/−71,
  out of draft, no maintainer review yet): the other approach, a `layout` option
  `maximized-window-placement "keep-in-column"` that never expels the window. If it merges, our patch
  can be dropped only if we are happy with the window staying in its column while fullscreen;
  otherwise the two must not fight (both hook `set_fullscreen` / `set_maximized`).
- Closed duplicates: [#3019](https://github.com/niri-wm/niri/issues/3019),
  [#3382](https://github.com/niri-wm/niri/issues/3382), [#2448](https://github.com/niri-wm/niri/issues/2448).

Tried by Oriol in the test VM on 2026-12-11: it works. Known imperfections, accepted (simple over
perfect):
- while the window is out, the window left behind grows to fill the column and shrinks back
  afterwards (visible during the view's slide);
- the window does not come back when the episode ends without unfullscreen or unmaximize: a width
  action, or `maximize-column` used to leave maximize, keeps it in its own column;
- a config reload that replaces `preset-window-heights` with a list of the same length can give a
  returning column an old preset index with its new meaning (upstream converts presets to auto
  heights on such a reload; the saved record is not touched).

To check by eye (review of 2026-12-11, plausible, not seen yet): until the returning window has
committed its normal size, the target column is laid out as fullscreen (`Column::sizing_mode()`
reports fullscreen if any tile is), so it may jump over the bar for a frame, longer with slow
clients; and the view may not return to where it was before fullscreen, or bounce off the column
to the right (`remove_column_by_idx` without `activate_prev_column_on_removal`). Watch both in
`make nested` and on a laptop before promoting.

The hq dotfiles bind `Mod+F` /
`Mod+Shift+F` to `tile.py fullscreen` / `maximize`; under nuri they should be the plain
`fullscreen-window` / `maximize-window-to-edges` again, set in the nuri config. (minisforum's
deployed `~/.config/niri/config.kdl` was older than the dotfiles on 2026-12-11 and still had the
plain actions, so a nested nuri there tests the native code directly.)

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
