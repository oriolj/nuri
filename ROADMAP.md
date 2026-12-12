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
| Hidden scratchpad workspace | **on `master` since 2026-12-12**, tried by Oriol in the VM ("it works"): named scratchpads with a fade or a slide, the drop-down console (`width`, `height`, `position`, `slide-from-top` passing over the bar), `backdrop-color`, `hide-on-backdrop-click`, `spawn-when-empty`, the `scratchpad-open-close` animation and the `open-in-scratchpad` window rule. Reviewed twice (2026-12-11, 2026-12-12 morning); the review of the last round (slide, bar, second set of options) was still running at the merge; its fixes (the third review round, below) are in the working tree since 2026-12-12, to be committed. User docs: `docs/nuri/scratchpads.md` | the maintainer's own issue [#845](https://github.com/niri-wm/niri/issues/845) "Scratch workspaces" (open, area:layout); PR [#2997](https://github.com/niri-wm/niri/pull/2997) "Hidden workspaces" open, +1418 lines in 20 files, no maintainer review (2026-12-11); PR [#2807](https://github.com/niri-wm/niri/pull/2807) closed unmerged 2025-11-16 (AI-written); discussions [#329](https://github.com/niri-wm/niri/discussions/329), [#2574](https://github.com/niri-wm/niri/discussions/2574) |
| Pinned floating windows (on every workspace of their monitor) | **on `feature/pinned`** since 2026-12-12: `toggle-window-pinned`, a per-monitor pinned layer above the workspaces and under a shown scratchpad, with keyboard focus (a pinned window can be the focused window), and the `open-pinned` window rule. Not tried by eye yet. User docs: `docs/nuri/pinned-windows.md` | the maintainer's own issue [#932](https://github.com/niri-wm/niri/issues/932) "Pinned/sticky/show on all workspaces floating windows" (open); PR [#3205](https://github.com/niri-wm/niri/pull/3205) "Add pinned window support" open since 2026-01-05 (read 2026-12-12) |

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

**Decided 2026-12-11 (Oriol): Hyprland's model, as native as possible.** Building on
`feature/scratchpad`.

Behaviour wanted:
- named scratchpads, each a real niri workspace (columns and floating windows inside), created on
  first use;
- `toggle-scratchpad "name"` shows it over the current workspace of the focused monitor, with the
  workspace behind dimmed, fading in while it settles from a slight zoom (1.04 to 1) with the
  `workspace-switch` timing (not a slide: Oriol, 2026-12-11, after trying the slide in the VM, a
  vertical slide reads as a workspace switch); again hides it; shown on another monitor, it moves
  here. `move-window-to-scratchpad "name"` sends the focused window, and is a toggle like
  Hyprland's `movetoworkspace special` (Oriol, 2026-12-11): a window already in that scratchpad
  goes back to the workspace under it, and a scratchpad left empty hides;
- while it is shown, focus and every window action work inside it, and **an app launched then opens
  in it** (Oriol);
- never in the workspace list: not in the IPC `Workspaces` list (so not in noctalia's bar), not in
  ext-workspace, the overview or workspace switching. Its windows are in the IPC `Windows` list with
  no workspace id (already allowed by the IPC). Activating one of its windows (Alt-Tab,
  `focus-window`, an app asking for focus) shows the scratchpad;
- a window rule opens an app straight into a scratchpad, and a config section per scratchpad
  makes a Quake-style console (both built 2026-12-11, below).

Design: scratchpads are real `Workspace` values kept outside the normal workspace list, per monitor
(`Monitor.nuri_scratchpads`, so hidden ones keep an output for frame callbacks like any inactive
workspace; a list on `Layout` only when there are no outputs), in `src/layout/scratchpad.rs`. A hidden one behaves like an
inactive workspace, a shown one like that monitor's active workspace. The rejected alternative, a
hidden flag on a workspace in the normal list (PR #2997's approach), needs index skipping all over
the monitor code (+1418 lines) and is still not an overlay. Built in two stages: storage, window
lookups, actions and tests first, then the overlay rendering, hit-testing and animation. The first
stage's size check (2026-12-11) found that any storage outside the list needs about 48 hooks (about
40 in `src/layout/mod.rs`, 8 in `monitor.rs`): about 21 upstream functions loop over each monitor's
workspaces themselves, and missing one is a compositor crash (popups, dialogs, focus-follows-mouse)
or a silent no-op. Accepted: each hook is a one- or two-line prologue calling the module, and
`src/layout/mod.rs` sees few upstream commits (18 between 26.04 and 2026-12-11). NIRI_NOTES.md keeps
the hook map, checked at every sync, because a new upstream loop over workspaces would not conflict,
it would silently miss scratchpad windows.

Other efforts (searched 2026-12-11): the maintainer's issue
[#845](https://github.com/niri-wm/niri/issues/845) describes this feature; PR
[#2997](https://github.com/niri-wm/niri/pull/2997) only hides named workspaces from the list (no
overlay), and the fork [biri](https://github.com/barrulus/biri) carries it; PR
[#2807](https://github.com/niri-wm/niri/pull/2807) was a Sway-style floating scratchpad, closed for
being AI-written; the rest are scripts that park windows on a visible named workspace
(niri-scratchpad-rs, niri-scratchpad-sh, Dank Material Shell's scratchpad), which still show in the
overview and Alt-Tab. In 2024 the maintainer suggested building it on the floating layer
(discussion [#329](https://github.com/niri-wm/niri/discussions/329)).

Constraint: noctalia must keep working (CLAUDE.md § Compatibility contract). Checked in its source
(noctalia 5, `src/compositors/niri/niri_workspace_backend.cpp`, 2026-12-11): a
`WindowOpenedOrChanged` with a null `workspace_id` keeps the window's last known workspace ("null is
common while a window is interactively moved"), so a window sent to a scratchpad would leave a stale
icon on its old workspace; a full `WindowsChanged` list is rebuilt from scratch, and a window with no
workspace is then on none. So when a window goes into a scratchpad, nuri sends the full
`WindowsChanged` list instead (the IPC documents it as a complete replacement, valid at any time).

Expected cost: high (layout storage, every window lookup, rendering, input, IPC).

**Stage 2 built 2026-12-11** (commit `c479ff64` on `feature/scratchpad`; tried by Oriol in the
test VM the same day, which led to the fade below and the move-out toggle; the cleanup, the fade
and the toggle are commit `d9786e1a`, not yet tried by eye): the
overlay in `src/layout/monitor/scratchpad_overlay.rs` (drawn first in
`Monitor::render_workspaces()`, so above the workspaces and below the bar, with a black backdrop
at 0.4 alpha), shown with a fade and a slight zoom about the output's centre while the backdrop
fades in (replacing the first version's slide down from above the output, the same day), driven by
the `workspace-switch` animation and reversing from its current value; during the animation the
scratchpad is drawn through an offscreen buffer, like a window's open animation, and directly once
still; hit-testing, resize edges,
focus-follows-mouse and the insert hint on the shown scratchpad first; a click on the backdrop
hides it and is consumed (`src/input/nuri_scratchpad.rs`; which buttons, touch and pen: see the
review fixes below); drag inside a scratchpad (drops on a
monitor showing one go into it); horizontal touchpad gestures scroll it; new windows get their
first configure from it; a window entering a scratchpad sends a full IPC `WindowsChanged`
(`src/ipc/server/nuri_scratchpad.rs`); user docs in `docs/nuri/scratchpads.md`. After the
cleanup review of 2026-12-11 (shared helpers, hooks that resolve a window once, the action and IPC
hooks reduced to one call each), the marked `nuri(scratchpad)` lines against `upstream/main` were 48
in `src/layout/mod.rs`, 22 in `monitor.rs`, 5 in `src/handlers/xdg_shell.rs`, 3 in
`src/input/mod.rs` and 2 in `src/ipc/server.rs` (the counts after the config section and the rule
are below). NIRI_NOTES.md § Scratchpad hook map lists them and what is deliberately not hooked
(`workspace_under`; titlebar-drag view scrolling was not hooked either until the code review of
2026-12-11, below).

**Review fixes, config section and window rule built 2026-12-11** (on `feature/scratchpad`, not
yet seen in the VM, not on `master`). Two outside reviews of stage 2 (Codex, Antigravity) led to the fixes; the console and the
rule are the next features Oriol asked for. User docs: `docs/nuri/scratchpads.md`.

Fixes:
- the fade's offscreen pass is cropped to the output (a scratchpad with several wide columns
  asked for a texture wider than the GL limit, and the fade snapped), and the buffer now lives
  inside the animation state, so a still scratchpad cannot hold one;
- `focus-window-previous` with the workspace scope, `set-dynamic-cast-window` and the Alt-Tab
  workspace scope see the shown scratchpad as the current workspace
  (`Layout::nuri_focus_workspace()`, `nuri_current_workspace()`); IPC and accessibility keep reporting the workspace
  underneath. NIRI_NOTES.md lists every caller and which one it gets;
- the backdrop is sized from the monitor; only the left and right buttons dismiss on a backdrop
  click (other buttons do nothing and are not consumed: they cannot reach a window below);
  touch taps and tablet pen taps dismiss too (the touch is consumed). Hover and scroll over the
  backdrop never reach the workspace's windows (nor, since the second review round below, bottom
  and background layer surfaces).

`scratchpad "name" { height 0.5; backdrop-opacity 0.4; layout { … } }` (nuri-only top-level
section, `niri-config/src/scratchpad.rs`; as built on 2026-12-11. On 2026-12-12 `slide-from-top`
was added, then `backdrop-opacity` became `backdrop-color`, `height` stopped being anchored at
the top (`position`, default centre) and more options came, below):
- **`height` shrinks only the workspace's working area** (Oriol's decision): the scratchpad's
  view stays the output and is drawn at its origin; its windows are laid out in the top share of
  the usable height. One hook where the workspace computes its working area
  (`Workspace::update_output_size()`), so the band survives output size and scale changes,
  exclusive-zone changes, config reloads and moves between monitors, and a new window's first
  configure uses it. Fullscreen inside fills the screen, maximize fills the band, and a click
  below the band hits the backdrop and dismisses. The zoom of the show animation is centred on
  the working area;
- `layout` takes what a named workspace's `layout` takes (the same `Workspace::layout_config`);
- `backdrop-opacity` is per scratchpad (while one replaces another, the stronger of the two
  fading values is drawn);
- scratchpads named in the config (a section, or an `open-in-scratchpad` rule) are created hidden
  at startup and on reload; others are still created on first use with the defaults. Settings
  apply live on reload; a scratchpad whose section is removed stays, with its windows and the
  defaults. A later section with the same name replaces the earlier one (for includes);
- no `max-aspect-ratio` (dropped: columns have their own widths, the layout override covers it).

`open-in-scratchpad "name"` (nuri-only window rule): the window opens inside the scratchpad,
which stays as it is, hidden or shown (like Hyprland's "silent"), even when the window asks for
focus (activation token, `open-focused true`). It is placed explicitly at map
(`AddWindowTarget::Workspace` with the scratchpad's workspace id), never through the toggle
action, and all five configure paths of an unmapped window size it for the scratchpad. It wins
over `open-on-workspace` and `open-on-output`; a dialog still opens next to its parent.

Marked `nuri(scratchpad)` lines against `upstream/main` after this: 50 in `src/layout/mod.rs`, 22
in `monitor.rs`, 4 in `workspace.rs`, 10 in `src/handlers/xdg_shell.rs` (5 places), 1 in
`src/handlers/compositor.rs`, 7 in `src/input/mod.rs`, 2 each in `src/ui/mru.rs`,
`src/ipc/server.rs` and `src/window/mod.rs`, 4 in `niri-config/src/lib.rs`, 1 in
`niri-config/src/window_rule.rs`.

**Code review fixes, 2026-12-11** (on `feature/scratchpad`, not yet seen in the VM, not on
`master`; the layout ones have tests, the titlebar drag is not yet tried by hand):
- **a crash**: a drag-and-drop (a file, a browser tab, selected text) held still for 750 ms over
  a window of a shown scratchpad took the compositor down. Upstream activates the window under a
  held drag by looking it up in the monitor's workspace list and unwrapping
  (`Layout::advance_animations()`), and the overlay's hit-test hands it scratchpad windows. A
  scratchpad window is now no hold target (test `crash_dnd_hold_over_a_scratch_window`);
- a drag (of a window, or drag-and-drop) at the left or right edge scrolled the workspace under
  the scratchpad instead of the scratchpad (test
  `a_drag_at_the_edge_scrolls_the_shown_scratchpad`);
- a floating window in a scratchpad could not be dragged sideways by its titlebar (nor by touch),
  and a tiled one dragged sideways did not scroll the scratchpad: `src/input/move_grab.rs` looked
  the window up in the normal workspace list only. This was listed as an accepted limit before;
- `toggle-scratchpad` left the keyboard on a layer-shell surface that had taken it on demand (a
  panel that was clicked), so typing did not reach the scratchpad. It now gives the keyboard
  back to the layout, as the focus actions and a workspace switch do (test
  `toggle_takes_the_keyboard_from_an_on_demand_layer_surface`);
- noctalia kept showing a window on its old workspace after it was dragged from there and
  dropped into a scratchpad (from another monitor, or with the scratchpad toggled during the
  drag): the window has no workspace in IPC during the drag and none after, so no event told.
  The refresh after such a drop now sends the whole window list too
  (`Layout::nuri_scratch_take_ipc_resync()`, tests
  `a_drop_into_a_scratchpad_asks_the_ipc_for_the_whole_window_list` and
  `a_window_dropped_into_a_scratchpad_sends_the_whole_list`).

Marked lines after these: 52 in `src/layout/mod.rs`, 2 in `src/input/move_grab.rs`, the others
unchanged (the last two fixes are in fork files only).

**Second review round, 2026-12-12** (Codex and Antigravity on the whole branch; on
`feature/scratchpad`, not yet seen in the VM, not on `master`). Each fix has a test that failed
before it unless noted; NIRI_NOTES.md § Scratchpad hook map has the mechanics.
- a window never shows a hidden scratchpad by opening in it (Oriol's rule): a dialog that matched
  `open-in-scratchpad`, had its parent in that hidden scratchpad and asked for focus showed it
  and took the keyboard. Only the user's actions show a scratchpad;
- the first configure of a dialog follows its parent, as the map does: sized for the parent's
  scratchpad (hidden or shown), and not for the rule's scratchpad or the one shown over the
  parent's workspace when the parent is on a workspace (all five configure paths, one helper);
- `move-window-to-scratchpad` takes the keyboard from an on-demand layer-shell surface when it
  shows the scratchpad, and no longer warps the pointer on a quiet move of another window by id;
- a mouse click on the backdrop focuses the clicked output (the backdrop on another monitor) and
  clears the on-demand layer-shell focus, as the touch and pen taps did;
- bottom and background layer-shell surfaces get no input under the backdrop (hover, scroll,
  focus-follows-mouse, taps, pen tips); this was an accepted leak before;
- with `workspace-auto-back-and-forth`, `focus-workspace <the current one>` under a shown
  scratchpad hides it and stays (it jumped to the previous workspace);
- a window dragged inside a scratchpad with a `layout { }` override keeps the override;
- a scratchpad whose last window left while it was hidden no longer hides right after it is
  shown;
- a tile leaving a scratchpad (`move-window-to-scratchpad` back out, `move-window-to-workspace`)
  no longer carries a running move animation into the workspace;
- a drag's vertical workspace scroll, begun in the overview, stops when a scratchpad is shown
  (the only way it could run under one; a new invariant keeps the randomized test on it);
- the fade skips the offscreen pass of a scratchpad with nothing to draw (it logged a warning
  per frame) and the backdrop element at alpha 0 (no test: the harness has no renderer).

Checked and left: the fade clones the element-state map once per window and frame (upstream's
`OffscreenData` owns its states and one offscreen serves one window there; sharing needs a
change of that upstream type); `toggle-scratchpad` binds cannot show "FIXME: Unknown" in the
hotkey overlay (it lists a fixed set of actions plus binds with a `hotkey-overlay-title`, whose
title it prints).

Marked lines after this round: 53 in `src/layout/mod.rs`, 23 in `monitor.rs`, 1 in `src/niri.rs`
(new), 10 in `src/handlers/xdg_shell.rs` and 7 in `src/input/mod.rs` (both unchanged in number,
the hooks changed), the others unchanged.

**`slide-from-top`, 2026-12-12** (on `feature/scratchpad`, not yet seen in the VM, not on
`master`). Oriol, after the fade replaced the first slide: "the console quakelike should slide
from the top, this one yes, like it does on quake". A flag in the scratchpad's section, off by
default, so every other scratchpad keeps the fade and zoom:
- showing slides the contents down from above the screen into place, at full opacity and zoom 1,
  and hiding slides them back up, with the same `workspace-switch` animation; the backdrop fades
  as before. The distance is the bottom edge of the band (the working area) with a reduced
  `height`, the output's height at full height; when a window reaches below the band
  (fullscreen, a tall floating window or dialog) it is that window's bottom, at most the
  output's height, so nothing is left on screen at the first frame. It is fixed for the length
  of the animation;
- drawn directly with an offset and cropped to the output, with no offscreen pass;
- decided: **the slide uses the clamped spring**: it stops when it first arrives, without a
  bounce (a bounce would show a strip of backdrop above the windows, and an underdamped spring
  would bring a hidden console back into view), and the backdrop stops with it; **hit-testing
  follows the slide while it comes in** (windows, resize edges and the backdrop, in the overlay's
  own functions), and clicks go to the workspace below from the start of the hide, as with the
  fade. The insert hint, drops and the start of a drag still use the final place (they run
  through upstream's grab code);
- live on reload like the other fields (in the middle of an animation the style switches at the
  same progress), and a removed section resets it to off;
- all in fork files (`niri-config/src/scratchpad.rs`, `src/layout/scratchpad.rs`,
  `src/layout/monitor/scratchpad_overlay.rs`): no new hook, the marked-line counts are unchanged.
  Mechanics: NIRI_NOTES.md § The show animation: fade or slide.

**The slide passes in front of the bar, `width`, `hide-on-backdrop-click`, 2026-12-12** (on
`feature/scratchpad`, uncommitted when written, not reviewed, not yet seen in the VM). Oriol,
after trying the console: "it works, it slides from below noctalia bar, I would like to slide
passing in front if possible", "the width should be configurable".
- **In front of the bar while it slides.** The windows of a `slide-from-top` scratchpad are drawn
  between the top layer's pop-ups and its surfaces for as long as the slide animation runs, in
  and out (`Monitor::nuri_scratch_is_above_top_layer()`, drawn by `nuri_render_sliding()`): one
  hook in `Niri::render_inner()`, the second marked line pair in `src/niri.rs`. Decided:
  **only while it slides, not whenever it is visible** (the brief suggested the latter). At rest
  the console does not overlap the bar (its band starts under the exclusive zone), so nothing
  pops there when the animation ends; and input is still routed in upstream's order, so a
  console kept above the top layer at rest would hide a top-layer surface that overlaps the band
  (a notification, a panel without exclusive zone) while that surface still took the clicks.
  The **backdrop stays under the bar** (it is still pushed by `render_workspaces()`); the
  **bar's pop-ups stay above the console** (the hook sits after them); **during the slide a click
  on the bar goes to the bar** although the console is drawn over it (changing it needs hooks
  in `contents_under()` and `window_under()` for a quarter of a second). Below the overlay
  layer, the hotkey overlay, Alt-Tab, the exit dialog and the pointer, which are pushed earlier;
  the lock screen and the screenshot UI return before the hook. Fade scratchpads are untouched;
- **`width`** (a share in (0, 1], default 1): the twin of `height`, through the same hook
  (`Workspace::nuri_working_area()`; the field became `Workspace::nuri_band`, a small struct, so
  `workspace.rs` has the same four marked lines). The band is narrowed and centred **in the
  working area** (equal to the output's centre unless a bar has an exclusive zone on one side),
  width and left edge rounded to physical pixels. Maximize fills the band, fullscreen the
  output, the first configure uses it, the fade's zoom centre is the band's centre. **The band
  is not a paint boundary sideways either**: a column that is not focused is drawn and hit
  beside it, as beside struts (cropping would cut shadows and focus rings; documented);
- **`position "center" | "top" | "bottom"`** (default `"center"`, named like
  `tab-indicator { position }`): where a reduced `height` sits in the usable height. **This
  changed `height`, which was anchored at the top**: a console now says `position "top"`. The
  slide's distance needed no change: it was already "the band's bottom edge";
- **`backdrop-color`** (a `Color`, default black at alpha 0.4) **replaces `backdrop-opacity`**,
  which is gone (the feature was never released), to match upstream's `backdrop-color` and
  `fullscreen-backdrop-color`. The alpha of the color is the dimming and is what the show
  progress multiplies; while one scratchpad replaces another the stronger of the two wins,
  color and alpha together;
- **`hide-on-backdrop-click true|false`** (default true), **an explicit bool, not a flag**: every
  upstream flag is off by default, and upstream writes its default-true options with a value
  (`open-focused false`), so a bare `hide-on-backdrop-click` is a parse error. With `false` a
  click or tap on the backdrop is still taken and consumed (it never reaches what is
  underneath; a click still focuses that output and takes the keyboard from an on-demand layer
  surface) but does not hide. Gated in `Layout::nuri_scratch_press_on_backdrop()`, the one
  function behind the mouse, touch and pen paths, which now returns "was on the backdrop". The
  drag-and-drop hold is unchanged;
- **`spawn-when-empty "cmd" "arg"…`** (shaped like `spawn-at-startup`): when `toggle-scratchpad`
  takes the scratchpad from hidden to shown and it has no windows, the action spawns the
  command, without an activation token. The decision is `Layout::nuri_scratch_toggle()`
  (what the toggle did, and `spawn_is_pending()`); the duplicate guard is a per-scratchpad timestamp of the last
  spawn (the unadjusted clock), cleared at the refresh that sees a window in the scratchpad,
  and worth 2 s otherwise. No timer. Only the action spawns (`Layout::nuri_scratch_toggle()`,
  called from `src/input/nuri_scratchpad.rs`); `Layout::toggle_scratchpad()` itself never does.
  The window lands in the scratchpad because it is shown; hidden again before it maps, it opens
  on the workspace unless an `open-in-scratchpad` rule matches (the docs recommend the rule);
- **`animations { scratchpad-open-close { … } }`**: its own entry for the fade and the slide,
  in place of `workspace-switch`, with the same default values, so nothing changes unless it is
  set. The type and its decoder are in `niri-config/src/scratchpad.rs` and delegate to
  `WorkspaceSwitchAnim`'s decoder (`Animation::decode_node` is private to upstream's file);
  `niri-config/src/animations.rs` carries four marked hooks (the field, its default, the part's
  field, the merge list) and the `parse` snapshot gained the entry. The slide keeps the clamped
  progress.
- The randomized test covers `width` and `position` without a new op field: `apply_config`
  (fork file) derives them from the op's height (0.3 → width 0.7, centre; 0.5 → full width,
  bottom; 1 → width 0.6).

Marked lines after this: `src/niri.rs` 2 (was 1), `niri-config/src/animations.rs` 4 (new), the
others unchanged.

**Third review round, 2026-12-12** (two outside reviewers on `master` at `47eee3ef`: the slide,
the bar and the second set of options; uncommitted when written, not yet seen in the VM). Each
fix has a test that failed before it unless noted; mechanics in NIRI_NOTES.md § Scratchpad hook
map and § The show animation.
- an **empty shown scratchpad no longer lets the keyboard through** to a bottom or background
  layer surface (a desktop widget with exclusive or on-demand keyboard interactivity got the
  keys typed for a console whose `spawn-when-empty` terminal had not mapped yet): one hook in
  `State::update_keyboard_focus()`; the lock screen, pop-up grabs, overlay and top layers keep
  their precedence;
- **drag-and-drop over a narrow scratchpad**: the backdrop beside a `width < 1` band counted as
  the scroll edge, so the view scrolled at full speed and the 750 ms hold never hid the
  scratchpad. The edge strips are now the output's;
- **a window taller than the output in a sliding console** was partly on screen and clickable
  at the first frame and vanished at the end of the hide: the slide is cropped to what is on
  the output in place too, and the hit-test has the same bound;
- a window added to and removed from an empty shown scratchpad between two refreshes left it
  shown and empty, with the spawn still pending: arrival is recorded at insertion;
- **z-order of the pass above the bar**: a console sliding out is lifted only together with the
  shown scratchpad (it covered a fading one that replaced it), and nothing is lifted while a
  window is dragged over the monitor (the insert hint landed above the dragged window and the
  bar);
- the slide's distance counts the focus ring and the shadow under a window, and ignores windows
  scrolled out of view sideways;
- a second toggle in the same tick leaves no animation (an easing one ran its whole duration
  from a value to itself);
- the band's offset is rounded down to physical pixels, so it never reaches past the working
  area at a fractional scale; `show_scale()` is clamped at both ends;
- **one active focus ring**: under a shown scratchpad the workspace draws as inactive, and a
  scratchpad on its way out too (one hook in `Monitor::update_render_elements()`; no test of the
  ring itself, its state is private to upstream's `focus_ring.rs`);
- docs: a later same-name section replaces the earlier one whole; a mapped window in a hidden
  scratchpad that asks for activation with a valid token does show it; a "Known limits" section.

Checked and left: a reload that changes the band and the layout options together computes the
sizes of the scratchpad's windows up to three times (the scratchpad hook runs before
`update_options()`), but sends one configure (sizes are pending state until the refresh); a fix
needs the hook moved in the upstream function. Decided against: sliding out from under the bar
(Oriol asked for over), and keeping a tile's own offscreen presentation data when a window
opens during the fade (needs a change to upstream's `OffscreenData`).

Marked lines after this round: 3 in `src/niri.rs` (was 2), 24 in `monitor.rs` (was 23), the
others unchanged.

Not done, known limits:
- while one scratchpad replaces another, clicks go to the incoming one at once, even where the
  outgoing one is still drawn;
- the console changes from above the bar to below it on the frame the slide ends: a top-layer
  surface overlapping the band (a notification) swaps order with it at that moment;
- `spawn-when-empty` is tested as a decision (the pure function and `nuri_scratch_toggle()`
  with the test clock), not by spawning: try it by hand, with and without the window rule, and
  a double press of the key;
- with `position "center"` or `"bottom"` and `slide-from-top`, the scratchpad travels from above
  the screen to its place (540 or 720 px on a 720 px output): correct, but not what the option
  was designed for; a slide from the bottom does not exist;
- what the slide in front of the bar looks like has no automated test (no renderer): only which
  scratchpads the predicate lifts. By eye in the VM: the console over the bar, the bar's menu
  over the console, the hand-over at the end of the slide, a screencast with `block-out-from`;
- while a window is dragged over a monitor, a console sliding there is drawn under the bar, with
  the dragged window above it (since the third review; before, the console covered the dragged
  window for the length of the slide);
- with `slide-from-top`, a drag started while the console is still sliding in picks the window
  under the pointer but starts from the window's final place; and what reaches the screen (the
  crop at the top edge, sliding out from behind a bar, xray backgrounds during the slide, a
  fullscreen window in the console) has no automated test: check it by eye in the VM;
- the offscreen crop, the zoom centre, the per-scratchpad backdrop opacity and the touch and pen
  taps have no automated test of what reaches the screen or the client (no renderer or input
  backend in the tests): check them by eye in the VM;
- an `open-in-scratchpad` window that is a dialog of a window on a workspace opens on that
  workspace (parents win, as upstream);
- while a scratchpad fades in, it is drawn up to 4 % larger than where clicks land (accepted);
- a floating window, or a dialog with a fixed size larger than the band, can extend below the
  band of a reduced-height scratchpad; it is drawn and clickable there (decided, documented);
- a drag-and-drop held 750 ms over the backdrop hides the scratchpad (intentional);
- pop-ups (menus) of a window in a reduced-height scratchpad are kept vertically inside the band,
  because niri constrains pop-ups to the workspace's working area
  (`ScrollingSpace::popup_target_rect`);
- a window that asks for activation *after* it mapped (an xdg-activation request) shows its
  scratchpad, like any activation of a scratchpad window; a scratchpad is only kept hidden at
  open;
- the show zoom no longer follows a spring's overshoot past the end (it stays at 1, since the
  faded image is cropped to the output).

## Pinned floating windows

**Stages 1 and 2 and the window rule built 2026-12-12 on `feature/pinned`.** User documentation:
[docs/nuri/pinned-windows.md](docs/nuri/pinned-windows.md); hook map and what it taught:
[NIRI_NOTES.md § Pinned layer hook map](NIRI_NOTES.md#pinned-layer-hook-map).

What it is for: a floating window that stays visible on every workspace of its monitor
(picture-in-picture, a call, a notes window, a webcam placeholder), above a fullscreen window.

Prior art and what upstream intends:
- niri issue [#932](https://github.com/niri-wm/niri/issues/932) (the maintainer's own, open): the
  intended shape is an extra per-monitor floating space drawn above all workspaces, above
  fullscreen windows, that keeps its position in the overview. In 2026-06/07 the maintainer
  collected use cases there and raised the open question of pointer-transparent pinned windows
  over a fullscreen game (a toggle bind was his suggestion); nothing is decided.
- PR [#3205](https://github.com/niri-wm/niri/pull/3205) "Add pinned window support", open since
  2026-01-05, not merged.
- **At a sync**: if upstream merges pinned windows (#3205 or another), drop the
  `nuri(pinned)` commits. Our action is called `toggle-window-pinned` and the IPC action
  `ToggleWindowPinned { id }`; if upstream picks other names, Oriol's bind in the nuri config
  changes with the drop. Our design matches the maintainer's intent, so the behaviour should
  carry over; compare the focus rules and the overview behaviour.

Design (three independent designs converged on it, 2026-12-12):
- **One dedicated floating-only `Workspace` per monitor**, created at the first pin (or at
  once when the config has an `open-pinned true` rule) and kept (empty) until its monitor goes, plus one on `Layout` for the time without outputs. It is drawn
  at the output's origin at zoom 1 right above the workspaces and under the scratchpads' dim.
- It is stored next to the scratchpads (`Scratchpads::pinned`) but **is not a scratchpad**: not
  in `Scratchpads.list`, no `shown` state, no name, no layout config. Holding it there is what
  lets the scratchpad's existing hooks (lookups by window, per-frame work, output changes, IPC
  list) reach it by broadening the fork-side callees, with no new line in upstream files for any
  of that plumbing.
- **Why not move the window on every workspace switch** (what scripts do today, and Hyprland's
  pin in effect): the window would slide with the workspaces during the switch animation and the
  touchpad gesture, it would have to jump between workspaces mid-gesture, it would fill the empty
  last workspace (so the workspace strip would grow at every switch down), it would send an IPC
  event per switch, and it cannot be above a fullscreen window, which lives in the same
  workspace.
- **Why not an entry in the scratchpad list**: a scratchpad is modal (it owns the whole output,
  dims what is behind, takes the keyboard, hides on a workspace switch, a click outside or the
  overview) and is a full workspace with columns. A pinned layer is the opposite on each count:
  always shown, never modal, only an actual hit on a window counts, floating windows only. Sharing
  the `shown` state machine would have meant an exception in each of its transitions.
- Invariants (`Layout::nuri_pinned_verify_invariants()`, run by every layout test): no scrolling
  column, no name, no layout config, default dim band, in no workspace list, every window in
  normal sizing mode, output/view size/working area/scale/options equal to the monitor's; with
  outputs the `Layout` holder is empty.

Staging:
1. **Plumbing** (commit `nuri(pinned): plumbing, …`): the layer exists per monitor and every
   lookup and per-frame hook reaches it; nothing can enter it.
2. **Stage 1** (commit `nuri(pinned): stage 1, …`): the action, stacking, hit-testing, drags,
   moves between monitors, output removal, dialogs, IPC. **A pinned window takes pointer, touch
   and tablet input but never the keyboard focus**: the layer is always refreshed and drawn as an
   inactive workspace, so there is never a second active ring or a second Activated client, and
   every action without a window id keeps acting on the real active workspace. Because the
   focused window is therefore never a pinned one, `toggle-window-pinned` without an id unpins
   the pinned window under the pointer, if there is one (and focuses its monitor), and otherwise
   pins the focused window. The hazard: a pointer resting on a pinned window turns "pin the
   focused window" into an unpin. Stage 2 removed it.
3. **Stage 2, keyboard focus** (commit `nuri(pinned): stage 2, …`; analysis and what was built in
   [NIRI_NOTES.md](NIRI_NOTES.md#stage-2-analysis-keyboard-focus-for-pinned-windows)): each
   monitor's layer remembers the workspace over which it took the keyboard focus, and has the
   focus while that is still the active workspace, no scratchpad is shown and it has a window.
   While it has it, `Monitor::active_workspace()` and `active_window()` answer with the layer
   (approach X of the analysis, as for a shown scratchpad), so focused-window actions act on
   the focused pinned window. In: pinning the focused window, a click, focus-follows-mouse,
   Alt-Tab, `focus-window` by id, `focus-floating` and
   `switch-focus-between-floating-and-tiling` from a workspace without floating windows, a
   dialog of the focused pinned window, a drop. Out: a workspace switch that is carried out
   (also a swipe that ends on another workspace; one that settles back keeps it), activating a
   window of a workspace, a new window that takes the focus, a scratchpad shown, the overview
   opening, the last pinned window leaving, `focus-tiling` and the switch action.
   `toggle-window-pinned` without an id acts on the focused window only.
4. **The `open-pinned` window rule** (commit `nuri(pinned): open-pinned window rule`):
   `open-pinned true|false`, looked at when the window is mapped only. No `is-pinned` matcher
   and no IPC field.
5. Later, if wanted: pointer-transparent pinned windows (the open question in #932), dragging
   from the overview, an `is-pinned` matcher.

Decisions taken while building the rule:
- **Implies floating, at the rule resolution** (`ResolvedWindowRules::nuri_pinned_implies_floating()`):
  `open_floating` becomes `Some(true)`, so upstream's `compute_open_floating()` answers the
  same at the configure and at the map, and the window is a floating one after an unpin.
  `open-floating false` loses against `open-pinned true`.
- **Precedence at the map**, the same at the configure: a parent first (upstream's own order:
  the window opens next to its parent, pinned only above a pinned parent), then
  `open-in-scratchpad`, then `open-pinned` for a window that is neither fullscreen nor
  maximized, then upstream's choice (`open-on-workspace`, `open-on-output`, the active
  monitor). So `open-on-workspace` is ignored for a window that opens pinned and honoured for
  one that opens fullscreen or maximized instead.
- **The configure knows whether the window will be fullscreen or maximized.** The five
  nuri lines in `src/handlers/xdg_shell.rs` now call `nuri_ws_configure(.., normal)`, each
  saying what its site is about to do to the pending state (two through a wrapper that works
  it out, `nuri_ws_initial` and `nuri_ws_unmaximize`); no line was added. This also removed stage 1's known limit for a dialog of a pinned
  window that asks for fullscreen or maximize before it maps.
- **The layers exist before the first window**: with an `open-pinned true` rule in the config
  every monitor gets its (empty) layer at startup, at a reload and when an output is added,
  as the scratchpads a rule names do. Otherwise the first configure of the first such window
  would be sized for the workspace, or for a shown scratchpad.
- **Who gets the focus** follows upstream's rules for a new window: `open-focused false` never;
  the default (`Smart`) unless the workspace's focused window is fullscreen, a scratchpad is
  shown or the overview is open, and without changing the focused monitor; `open-focused true`
  or an activation token always (it hides a shown scratchpad and focuses the monitor), except
  in the overview.
- Without outputs the window waits with the other pinned windows and joins the first output.

Decisions taken while building stage 2:
- **`focus-floating` and the switch action reach the layer only from a workspace without floating
  windows of its own**, as asked; with floating windows on the workspace they keep their upstream
  meaning and the layer is reached by Alt-Tab, `focus-window`, the mouse or
  `focus-window-previous`. A cycle (tiling, the workspace's floating windows, the pinned ones)
  was considered and not built: it changes what an upstream action does on a workspace that has
  nothing pinned-specific about it. Leaving the layer with the switch action lands on the
  tiled windows, or on the workspace's floating window when it has no tiled one; over a
  workspace with nowhere to go, the switch action and `focus-tiling` leave the focus on the
  pinned window (review of 2026-12-12).
- **The overview belongs to the workspaces**: opening it takes the focus from the layer, and a
  click on a pinned window there only raises it (stage 1's behaviour, kept).
- **Activating a pinned window by id or Alt-Tab while a scratchpad is shown hides the
  scratchpad**, as activating a window of a workspace does.
- **One activated window on screen**: while the layer has the focus the workspaces of that
  monitor are refreshed and drawn as inactive, so neither the window under the pinned one nor
  the focused windows of the monitor's off-screen workspaces are activated. Upstream keeps the
  latter activated when a workspace window has the focus; that baseline is unchanged. The shown
  scratchpad's own behaviour (the window under it stays activated for its client, only the ring
  goes) was left alone.
- **The focus is stored as a workspace id, not a bit**: upstream changes the active workspace in
  places without a hook (a swipe's end, a named workspace going to its own output), and a bit
  would keep the focus on the layer over a workspace the user never focused it on. A stale id
  counts for nothing and the next refresh drops it; the swipe's end has a hook so that a second
  swipe back within the same event batch cannot revive it.
- A column-only action with a pinned window focused does nothing (the layer has no columns):
  it never reaches the columns under it. (`focus-column-first/last` and
  `focus-window-top/bottom` are not column-only: upstream gives them a meaning among floating
  windows, so they focus the leftmost, rightmost, topmost or bottommost pinned window.) `set-column-width`, `move-column-left/right`,
  `center-column` and the like act on the pinned window, since upstream gives them a meaning for
  a floating window.
- `move-workspace-up/down` with a pinned window focused hands the focus to the workspace:
  upstream re-activates the workspace it moves, which is a switch as far as the hook can tell.
- The `nuri_forget_return_to` call on pin was redundant and is gone: the fullscreen-restore
  record lives on the column of a fullscreen or maximized window, which is never pinned.

Decisions taken while building stage 1:
- Rule for dialogs: a child of a pinned window that opens floating opens pinned, right above its
  parent; one that opens tiled, fullscreen or maximized opens on the active workspace of the
  parent's monitor and the parent stays pinned. The first configure and the map agree for
  floating and `open-floating false` children (`Layout::nuri_ws_configure()` and
  `Layout::nuri_pinned_add_window()`; client tests
  `a_dialog_of_a_pinned_window_is_configured_for_where_it_opens` and
  `a_dialog_of_a_pinned_window_under_a_shown_scratchpad`). A child that asks for fullscreen or
  maximize before it maps was a known limit of stage 1 (sized for the layer, then resized
  once); the rule's commit fixed it by telling the configure hook about the request.
- Requests that would tile a pinned window (floating toggle, fullscreen, maximize; by id or from
  the client) unpin it onto the active workspace first; upstream then carries the request out
  there. Six two-line hooks in `src/layout/mod.rs`.
- A drag keeps the window pinned; the "was pinned" mark lives in fork state (`Pinned::dragged`),
  not in upstream's `InteractiveMoveData`. It is recorded when the drag takes the window out
  of its layer, not at the press (fixed 2026-12-12: `move-window-to-workspace` between the
  press and the first motion unpinned the window, and the drop pinned it again). A drag does not start in the overview or under a
  shown scratchpad.
- `move-window-to-monitor` keeps it pinned; `move-window-to-workspace` and
  `move-window-to-scratchpad` unpin.
- Output removal merges the monitor's pinned windows into the primary monitor's layer (bottom to
  top, so the stacking order survives; positions are a share of the working area).

**Review round of 2026-12-12** (Codex and Antigravity on `3b855e21..cf6d266a`; each fix has a
test that failed before it; mechanics in NIRI_NOTES.md § Pinned layer hook map and § The
open-pinned rule):
- **at most one focus ring per monitor**: a pinned window without the focus drew a ring in the
  inactive colour for good, and the window under a focused pinned window kept its inactive
  ring. `Monitor::nuri_focus_rings()` decides both; the existing hook line in
  `render_workspaces()` now shadows `focus_ring` with what `nuri_render_scratchpads()` returns;
- a **dialog that asks for the focus** (`open-focused true` or an activation token) comes above
  the other pinned windows, not only above its parent, which may be covered;
- a **drop on another monitor** whose first pointer motion was already there makes that monitor
  the focused one (upstream only focuses an output when the drag crosses to it);
- **`open-pinned` with `open-on-workspace`**: the named workspace no longer picks the monitor
  of a window that opens pinned; a window that asks for fullscreen or maximize between its
  first configure and its map opens on the named workspace; one that leaves fullscreen in that
  time opens pinned on the right monitor. All fork-side, no new line in `src/handlers/`;
- **`focus-tiling` and the switch action over a workspace with nowhere to go** leave the focus
  on the pinned window instead of on no window;
- **`toggle-window-pinned --id`**: unpinning a window that did not have the focus leaves the
  focus where it was (it took it, also from another pinned window), and the pointer is warped
  only when the focus changed or the toggled window is the focused one;
- **`workspace-auto-back-and-forth`**: `focus-workspace <current>` without a previous
  workspace gives the focus back to the workspace, as without the option;
- a window dropped after the **overview opened during its drag** lands where the pointer
  holds it at full size;
- docs: `focus-column-first/last` and `focus-window-top/bottom`, and three new known limits
  (the insert hint in the overview during a drag, `empty-workspace-above-first`, the monitor
  of an `open-pinned` + `open-on-workspace` window picked at the map).

Known limits: see the user page. Not checked by eye yet: the stacking above a fullscreen window
and under the scratchpad's dim, the close animation of the last pinned window, the overview, the
feel of a drag, and noctalia's window list after pinning.
