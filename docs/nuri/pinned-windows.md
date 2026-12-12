# Pinned windows

*nuri-only. On `feature/pinned` since 2026-12-12 (the action, keyboard focus, the `open-pinned` window rule).*

> [!NOTE]
> **nuri only.** Pinned windows are a feature of nuri, a personal fork of niri; upstream niri does not have them (see niri issue [#932](https://github.com/niri-wm/niri/issues/932)).
> A config that binds `toggle-window-pinned` or has an `open-pinned` window rule is rejected by upstream niri, so keep both in the nuri config (`~/.config/nuri/config.kdl`), not in the shared niri one.

### Overview

A pinned window is a floating window that stays on screen on every workspace of its monitor: a picture-in-picture video, a notes window, a call.
It stands still while you switch workspaces, scroll the columns or open the overview, and it is drawn above every window of the workspace, a fullscreen one included.

```kdl
// ~/.config/nuri/config.kdl
include "~/.config/niri/config.kdl"

binds {
    Mod+P { toggle-window-pinned; }
}

// Firefox's picture-in-picture video: pinned, in the bottom right corner of the screen,
// without taking the keyboard from what you are doing.
window-rule {
    match app-id="firefox$" title="^Picture-in-Picture$"
    open-pinned true
    open-focused false
    default-floating-position x=16 y=16 relative-to="bottom-right"
    default-column-width { fixed 480; }
    default-window-height { fixed 270; }
}
```

Nothing is pinned until you use the action or a window opens by such a rule: there is no config section, and without either the feature does nothing.

### Pinning and unpinning

`toggle-window-pinned` pins the focused window:

- a floating window is pinned where it is;
- a tiled window is floated first, as `toggle-window-floating` does (its floating size and position), and then pinned;
- a fullscreen or maximized window, a window in a [scratchpad](scratchpads.md) and a window that is being dragged are not pinned (the action does nothing).

Its open floating dialogs are pinned with it, above it (on the workspace they would be hidden behind it); unpinning it leaves them pinned.

The window keeps the keyboard focus when it is pinned.
The same bind unpins: **on the focused pinned window, `toggle-window-pinned` unpins it.**
The unpinned window lands on the current workspace of its monitor, floating, in the same place, still focused.
The bind always acts on the focused window; where the pointer is does not matter.

Over IPC the action takes a window id and toggles that window.
A window that is not the focused one is pinned or unpinned without the focus: the focus stays where it was (also on another pinned window), and the pointer is not warped. The focused window of its monitor keeps the focus, in its new place:

```sh
nuri msg action toggle-window-pinned --id 12
```

### Where pinned windows are drawn

From top to bottom:

1. the overlay and top layers (the bar) and a window you are dragging, as in niri;
2. a shown scratchpad and its dim backdrop;
3. **pinned windows**;
4. the workspace: floating windows, columns, and a fullscreen window.

A pinned window stays above a fullscreen window, which is the point for a video or a call next to a fullscreen game or document.
It never changes whether the bar is hidden: that still depends on the workspace's own fullscreen window alone.

Pinned windows do not move during a workspace switch, a touchpad workspace swipe (also one that snaps back) or horizontal scrolling.
In the overview they stay in place at full size, over the zoomed-out workspaces.

They belong to their monitor, not to a workspace: a workspace whose only window you pinned is empty again, so niri removes it as it removes any empty workspace, and the workspace list does not grow as you switch down.

### Mouse, touch and tablet

A pinned window takes clicks, hover, scrolling, touch and pen input like any window; so do its pop-ups (menus).
Only where the window really is: everywhere else the input goes to the workspace behind it.
Its resize edges work (`Mod` + right drag), and where a pinned window covers another window, the covered window's edges are not offered.

A click on a pinned window focuses it and brings it above the other pinned windows.
With `focus-follows-mouse`, hovering it focuses it without raising it, as for any window.

`Mod` + drag (or a drag by its titlebar, or by touch) moves it, and **it stays pinned**: it lands in the pinned layer of the monitor you drop it on, kept on screen.
Two ways a drag ends unpinned:

- if you toggle it to tiled while dragging (`toggle-window-floating`), it drops into the columns like any tiled window;
- dropped on a shown scratchpad (which cannot happen by mouse alone, since a shown scratchpad covers the pinned windows), it joins the scratchpad.

In the overview a click or tap on a pinned window raises it and the overview stays open (a pinned window is on no workspace to switch to); it gets no input, no keyboard focus and no resize edges there, and a drag of a pinned window does not start in the overview (a touch swipe that begins on one moves the workspaces behind it).

While a scratchpad is shown, pinned windows are under its dim backdrop and get no input and no focus, like the workspace. `focus-window --id` or Alt-Tab on a pinned window hides the scratchpad, as it does for a window of a workspace.

### Keyboard focus

A pinned window can have the keyboard focus like any window: you can type into a pinned notes window or a chat.
While it has it, it is the only window of its monitor that draws a focus ring and the only one whose application is told it is active; a pinned window without the focus draws no ring at all (a picture-in-picture window stays clean); the window of the workspace under it keeps its place as that workspace's selection and gets the focus back when the pinned window gives it up.

The focus goes **to** a pinned window when:

- you pin the focused window (it stays focused);
- you click or tap it, or hover it with `focus-follows-mouse`;
- you pick it in Alt-Tab (it is listed once, on its monitor, and counts as a window of the current workspace there) or with `focus-window --id`; its monitor becomes the focused one and the workspace does not change;
- you press `focus-floating` or `switch-focus-between-floating-and-tiling` on a workspace that has no floating window of its own: the focus goes to the pinned window that had it last;
- a dialog of the focused pinned window opens (it opens pinned, see below);
- you drop a pinned window after dragging it; dropped on another monitor, that monitor becomes the focused one (not in the overview).

The focus goes **back to the workspace** when:

- you switch workspaces, by an action or by a swipe that ends on another workspace (a swipe that settles back keeps it); the window of the new workspace is focused;
- a window of a workspace is activated (a click, `focus-window`, Alt-Tab, focus-follows-mouse);
- a new window opens and takes the focus (new windows open on the workspace, never pinned); a dialog of a window of the workspace does not take it, since its parent does not have it, unless it has `open-focused true` or an activation token;
- a scratchpad is shown, or the overview opens;
- the last pinned window is closed, unpinned or moved away (with other pinned windows left, the focus goes to the next one);
- you press `focus-tiling` or `switch-focus-between-floating-and-tiling`: the way out by keyboard. `focus-tiling` leaves only if the workspace has a tiled window; the switch action leaves if the workspace has any window (a tiled one first, else its floating one). Over a workspace with nowhere to go the focus stays on the pinned window, so that there is always a focused window;
- you press `focus-workspace` with the index of the current workspace (with `workspace-auto-back-and-forth` and a previous workspace, that goes to the previous workspace instead, as always).

With a pinned window focused, the actions for the focused window act on it:

| Action | On the focused pinned window |
|---|---|
| `close-window`, `toggle-window-rule-opacity`, `set-dynamic-cast-window`, screenshots of the window | that window |
| `set-window-width`, `set-window-height`, `set-column-width`, `switch-preset-*`, `move-floating-window`, `center-window`, `move-column-left/right`, `move-window-up/down` | resize or move it, as for a floating window of a workspace |
| `focus-window-up/down`, `focus-column-left/right` | move the focus among the pinned windows by position, as among floating windows |
| `focus-column-first/last`, `focus-window-top/bottom` | focus the leftmost, rightmost, topmost or bottommost pinned window, as among floating windows; the `-or-` variants (`focus-column-right-or-first`, `focus-window-down-or-top`, …) wrap around among the pinned windows the same way |
| the column actions that mean nothing for a floating window (`consume-or-expel-window-*`, `toggle-column-tabbed-display`, `maximize-column`, `focus-column <index>`, …) | nothing; they never reach the columns under it |
| `toggle-window-floating`, `move-window-to-tiling`, `fullscreen-window`, `maximize-window-to-edges` | unpinned first, then carried out on the current workspace, still focused |
| `move-window-to-workspace*`, `move-column-to-workspace*` | unpinned and moved there, and the focus follows it |
| `move-window-to-monitor*`, `move-column-to-monitor*` | stays pinned, on the other monitor, still focused |
| `toggle-window-pinned` | unpinned |

Actions on the workspace stay with the real workspace under it: `set-workspace-name` and `unset-workspace-name`, where new windows open, and the "workspace" scope of `focus-window-previous`, which counts the monitor's pinned windows as on the current workspace.
In the IPC the focused window is the pinned one, while the focused workspace's `active_window_id` stays that workspace's own window.

Each monitor keeps its own focus: with a pinned window focused on two monitors, `focus-monitor-*` goes from one to the other.

### Actions that take a pinned window out of the layer

By id (over IPC), from the window itself, or on the focused pinned window:

| Request | Result |
|---|---|
| `toggle-window-floating`, `move-window-to-tiling` | unpinned onto the current workspace, then tiled there |
| `fullscreen-window`, `maximize-window-to-edges`, or the app asking to be fullscreen or maximized | unpinned onto the current workspace, then fullscreen or maximized there |
| `move-window-to-workspace` | unpinned and moved to that workspace |
| `move-window-to-scratchpad` | unpinned and moved into the scratchpad |
| `move-window-to-monitor` | **stays pinned**, on the other monitor, in the same relative place |

The pinned layer holds floating windows only; it never has columns.

### The `open-pinned` window rule

`open-pinned true` in a [window rule](../wiki/Configuration:-Window-Rules.md) opens the matching windows pinned.

- It implies floating: the window opens floating whatever `open-floating` says, and stays a floating window when you unpin it.
- It is looked at once, when the window opens. A window that starts to match later (its title changes) is not pinned, and one that stops matching stays pinned.
- `open-on-output` picks the monitor; without it, the focused monitor. `default-floating-position`, `default-column-width` and `default-window-height` place and size it as they do a floating window, relative to the whole working area of the monitor.
- `open-on-workspace` is ignored: a pinned window is on no workspace. It does not pick the monitor either: with the named workspace on another monitor, the window still opens pinned on the focused monitor or the one `open-on-output` names.
- `open-in-scratchpad` wins: with both, the window opens in the scratchpad, not pinned.
- A window that opens fullscreen or maximized (by `open-fullscreen`, `open-maximized-to-edges` or its own request before it shows) opens on the workspace, not pinned; `open-on-workspace` then counts as usual, also when the window asks for fullscreen between its first configure and its first frame (and one that leaves fullscreen again in that time opens pinned). It is a floating window once it leaves fullscreen, and `toggle-window-pinned` pins it then.
- A window with a parent (a dialog) follows its parent as always: next to it on the parent's workspace, or pinned above a pinned parent. The rule does not pin the dialog of a window that is not pinned.
- `open-pinned false` in a later rule turns it off for the windows that rule matches, as with any rule property.

Who gets the keyboard is decided as for any new window:

| | The new pinned window gets the keyboard focus |
|---|---|
| `open-focused false` | never |
| nothing said | yes, unless the workspace's focused window is fullscreen (a video that pops up over a fullscreen window does not take the keyboard from it), a scratchpad is shown, or the overview is open; on a monitor other than the focused one it becomes that monitor's focused window and the focused monitor stays |
| `open-focused true`, or the window was started with an activation token | yes, and its monitor becomes the focused one; a shown scratchpad hides. Not in the overview |

For a picture-in-picture video `open-focused false` is usually what you want.

The first configure the window gets is already sized for the pinned layer (or, for a window that will be fullscreen or maximized, for the workspace it opens on), so it is not resized right after it shows.

### New windows and dialogs

Without the rule a new window never opens pinned: it opens on the current workspace (or the shown scratchpad) as always.

A dialog or other child window of a pinned window would be hidden behind its parent on the workspace, so:

- a child that opens floating (what niri does for a window with a parent, unless a rule says otherwise) **opens pinned**, right above its parent;
- a child that opens tiled (`open-floating false`), fullscreen or maximized opens on the current workspace of the parent's monitor (or the scratchpad shown there), and the parent stays pinned. Its first configure is sized for that place.

A pinned dialog takes the focus when its parent has it, as a dialog of a focused window does anywhere.
With `open-focused true` or an activation token it always takes it (not in the overview), its monitor becomes the focused one, and it comes above the other pinned windows, so that it is not hidden under one that covers its parent. A dialog that does not take the focus stays right above its parent.

### Monitors

When a monitor is disconnected, its pinned windows join the pinned windows of the primary monitor, keeping their relative place; when it comes back they do not return by themselves (as niri's workspaces would).
With no monitor at all, they wait and reappear on the first one connected.

### IPC

- Action: `ToggleWindowPinned { id: Option<u64> }` (`nuri msg action toggle-window-pinned [--id N]`).
- A window that opens pinned by the rule is announced like any new window (`WindowOpenedOrChanged`), with `workspace_id: null`.
- In `Windows` and the event stream a pinned window has `workspace_id: null` and `is_floating: true`, with its real position and size in `layout` (a scratchpad's window has `workspace_id: null` too, without a position).
  There is no `is_pinned` field.
- Pinning a window sends a full `WindowsChanged` (as for a window that enters a scratchpad: noctalia keeps a window's last workspace when it sees a null `workspace_id`, and rebuilds its list on `WindowsChanged`); unpinning sends the ordinary `WindowOpenedOrChanged`. Nothing is sent for a pinned window when you switch workspaces.

The Arch `niri msg` does not know the action; use `nuri msg`.

### Known limits

- The rule is looked at when the window opens only: no `is-pinned` matcher, and no pinning or unpinning when a window's title changes later.
- With an `open-pinned true` rule in the config, every monitor has its (empty) pinned layer from the start, so that the first such window can be sized for it. That costs nothing visible.
- `focus-floating` and `switch-focus-between-floating-and-tiling` reach the pinned windows only from a workspace without floating windows of its own; otherwise they keep their upstream meaning. Alt-Tab, `focus-window`, the mouse and `focus-window-previous` always reach them.
- In the overview a pinned window does not take the keyboard focus, and opening the overview hands the focus to the workspace.
- `move-workspace-up/down` with a pinned window focused hands the focus to the workspace (upstream re-activates the workspace it moves).
- A drag-and-drop held over a pinned window does not focus it (it does for a window of a workspace).
- A pinned window cannot be dragged from the overview. If the overview opens in the middle of a drag of a pinned window, the workspace insert hint is shown as for any dragged window, although the drop pins it again (where the pointer holds it, at full size).
- With `empty-workspace-above-first`, closing the last window of the workspaces while a pinned window has the focus can remove the empty workspaces around the current one; the focus then goes back to the workspace, which is empty.
- A rule with both `open-pinned` and `open-on-workspace` picks the monitor when the window shows, not at its first configure: if the focused monitor changes in between, the window was sized for the other monitor's pinned layer.
- After a monitor is disconnected, its pinned windows stay on the primary monitor.
- A tiled child of a pinned window opens on the current workspace of the parent's monitor, with the default column width even on a workspace that has its own layout config.
- A window pinned on the last workspace leaves that workspace empty: if it was the only window, that workspace is the empty last one from then on.
- Not checked by an automated test, since the tests have no renderer: what reaches the screen (above a fullscreen window, under the scratchpad's dim, the close animation of the last pinned window, standing still in the overview). Which window draws a focus ring is tested through the decision the renderer is given and the ring's color state, not through pixels. Check by eye.

### Code

- [src/layout/pinned.rs](../../src/layout/pinned.rs): the layer (one floating-only workspace per monitor), pin and unpin, the invariants.
- [src/layout/monitor/pinned_layer.rs](../../src/layout/monitor/pinned_layer.rs): drawing, hit-testing and the drop of a dragged pinned window.
- [src/input/nuri_pinned.rs](../../src/input/nuri_pinned.rs): the action.
- Tests: [src/layout/tests/nuri_pinned.rs](../../src/layout/tests/nuri_pinned.rs) (layout), [src/tests/nuri_pinned.rs](../../src/tests/nuri_pinned.rs) (with a client).
- The hooks in upstream files are marked `// nuri(pinned)`; most of the plumbing rides on the scratchpad hooks. See [NIRI_NOTES.md](../../NIRI_NOTES.md#pinned-layer-hook-map).
