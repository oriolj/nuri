# Pinned windows

*nuri-only. On `feature/pinned` (stage 1) since 2026-12-12.*

> [!NOTE]
> **nuri only.** Pinned windows are a feature of nuri, a personal fork of niri; upstream niri does not have them (see niri issue [#932](https://github.com/niri-wm/niri/issues/932)).
> A config that binds `toggle-window-pinned` is rejected by upstream niri, so keep the bind in the nuri config (`~/.config/nuri/config.kdl`), not in the shared niri one.

### Overview

A pinned window is a floating window that stays on screen on every workspace of its monitor: a picture-in-picture video, a notes window, a call.
It stands still while you switch workspaces, scroll the columns or open the overview, and it is drawn above every window of the workspace, a fullscreen one included.

```kdl
binds {
    Mod+P { toggle-window-pinned; }
}
```

Nothing is pinned until you use the action: there is no config section and no window rule.

### Pinning and unpinning

`toggle-window-pinned` pins the focused window:

- a floating window is pinned where it is;
- a tiled window is floated first, as `toggle-window-floating` does (its floating size and position), and then pinned;
- a fullscreen or maximized window, a window in a [scratchpad](scratchpads.md) and a window that is being dragged are not pinned (the action does nothing).

A pinned window does not have the keyboard focus (see [Keyboard focus](#keyboard-focus)), so the same bind unpins this way: **with the pointer over a pinned window, `toggle-window-pinned` unpins that window**; otherwise it pins the focused one.
The unpinned window lands on the current workspace of its monitor, floating, in the same place, and takes the focus (its monitor becomes the focused one).
Mind the pointer: while it rests on a pinned window, the bind unpins that window instead of pinning the focused one.

Over IPC the action takes a window id, and toggles that window whatever the pointer is on (unpinned this way it becomes the focused window of its workspace, and the focused monitor does not change):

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

A click on a pinned window brings it above the other pinned windows.

`Mod` + drag (or a drag by its titlebar, or by touch) moves it, and **it stays pinned**: it lands in the pinned layer of the monitor you drop it on, kept on screen.
Two ways a drag ends unpinned:

- if you toggle it to tiled while dragging (`toggle-window-floating`), it drops into the columns like any tiled window;
- dropped on a shown scratchpad (which cannot happen by mouse alone, since a shown scratchpad covers the pinned windows), it joins the scratchpad.

In the overview a click or tap on a pinned window raises it and the overview stays open (a pinned window is on no workspace to switch to); it gets no input and has no resize edges there, and a drag of a pinned window does not start in the overview (a touch swipe that begins on one moves the workspaces behind it).

While a scratchpad is shown, pinned windows are under its dim backdrop and get no input, like the workspace.

### Keyboard focus

**In this stage a pinned window never has the keyboard focus.**
Pinning the focused window hands the focus to the next window of the workspace; clicking a pinned window raises it and the focus stays where it was; focus-follows-mouse does not trigger on it; it is not in Alt-Tab; `focus-window --id` on it only raises it.
Its client is never told that it is active, and it never draws the active focus ring, so there is always at most one active window on screen.

That fits a video, a clock or a monitor window.
To type into a pinned window (a notes window), unpin it, type, and pin it again; giving pinned windows the keyboard is stage 2 ([ROADMAP.md](../../ROADMAP.md#pinned-floating-windows)).

Actions without a window id (`close-window`, `fullscreen-window`, `set-workspace-name`, …) therefore never act on a pinned window: they act on the focused window and its workspace, as always.

### Actions that take a pinned window out of the layer

These reach a pinned window only by id (over IPC), or from the window itself:

| Request | Result |
|---|---|
| `toggle-window-floating`, `move-window-to-tiling` | unpinned onto the current workspace, then tiled there |
| `fullscreen-window`, `maximize-window-to-edges`, or the app asking to be fullscreen or maximized | unpinned onto the current workspace, then fullscreen or maximized there |
| `move-window-to-workspace` | unpinned and moved to that workspace |
| `move-window-to-scratchpad` | unpinned and moved into the scratchpad |
| `move-window-to-monitor` | **stays pinned**, on the other monitor, in the same relative place |

The pinned layer holds floating windows only; it never has columns.

### New windows and dialogs

A new window never opens pinned: it opens on the current workspace (or the shown scratchpad) as always.

A dialog or other child window of a pinned window would be hidden behind its parent on the workspace, so:

- a child that opens floating (what niri does for a window with a parent, unless a rule says otherwise) **opens pinned**, right above its parent;
- a child that opens tiled (`open-floating false`), fullscreen or maximized opens on the current workspace of the parent's monitor, and the parent stays pinned.

A pinned child does not get the keyboard either (see above): a dialog that needs typing is a limit of this stage.

### Monitors

When a monitor is disconnected, its pinned windows join the pinned windows of the primary monitor, keeping their relative place; when it comes back they do not return by themselves (as niri's workspaces would).
With no monitor at all, they wait and reappear on the first one connected.

### IPC

- Action: `ToggleWindowPinned { id: Option<u64> }` (`nuri msg action toggle-window-pinned [--id N]`).
- In `Windows` and the event stream a pinned window has `workspace_id: null` and `is_floating: true`, with its real position and size in `layout` (a scratchpad's window has `workspace_id: null` too, without a position).
  There is no `is_pinned` field.
- Pinning a window sends a full `WindowsChanged` (as for a window that enters a scratchpad: noctalia keeps a window's last workspace when it sees a null `workspace_id`, and rebuilds its list on `WindowsChanged`); unpinning sends the ordinary `WindowOpenedOrChanged`. Nothing is sent for a pinned window when you switch workspaces.

The Arch `niri msg` does not know the action; use `nuri msg`.

### Known limits

- No keyboard focus for pinned windows or their pinned dialogs (stage 2).
- No window rule to open a window pinned, and no config (stage 1 is the action only).
- A pinned window cannot be dragged from the overview.
- After a monitor is disconnected, its pinned windows stay on the primary monitor.
- A child of a pinned window that asks to be fullscreen or maximized before it maps is first sized for the pinned layer's monitor as a whole, and then opens on the current workspace or the shown scratchpad; where that has another size (a scratchpad with a reduced `height` or `width`), the window is resized once right after it opens.
- A tiled child of a pinned window opens on the current workspace of the parent's monitor, with the default column width even on a workspace that has its own layout config.
- A window pinned on the last workspace leaves that workspace empty: if it was the only window, that workspace is the empty last one from then on.
- Not checked by an automated test, since the tests have no renderer: what reaches the screen (above a fullscreen window, under the scratchpad's dim, the close animation of the last pinned window, standing still in the overview). Check by eye.

### Code

- [src/layout/pinned.rs](../../src/layout/pinned.rs): the layer (one floating-only workspace per monitor), pin and unpin, the invariants.
- [src/layout/monitor/pinned_layer.rs](../../src/layout/monitor/pinned_layer.rs): drawing, hit-testing and the drop of a dragged pinned window.
- [src/input/nuri_pinned.rs](../../src/input/nuri_pinned.rs): the action.
- Tests: [src/layout/tests/nuri_pinned.rs](../../src/layout/tests/nuri_pinned.rs) (layout), [src/tests/nuri_pinned.rs](../../src/tests/nuri_pinned.rs) (with a client).
- The hooks in upstream files are marked `// nuri(pinned)`; most of the plumbing rides on the scratchpad hooks. See [NIRI_NOTES.md](../../NIRI_NOTES.md#pinned-layer-hook-map).
