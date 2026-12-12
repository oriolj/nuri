# Scratchpads and the drop-down console

*nuri-only. On `master` since 2026-12-12.*

> [!NOTE]
> **nuri only.** Scratchpads are a feature of nuri, a personal fork of niri; upstream niri does not have them (see niri issue [#845](https://github.com/niri-wm/niri/issues/845)).
> A config that uses these actions, the `scratchpad` section or the `open-in-scratchpad` window rule is rejected by upstream niri, so keep them in the nuri config (`~/.config/nuri/config.kdl`), not in the shared niri one.

### Overview

A scratchpad is a named, hidden workspace that you show on top of whatever you are doing and hide again with one key, like Hyprland's special workspaces.
Use it for a terminal, a music player or a notes app that you want at hand without giving it a workspace of its own.

Inside, a scratchpad is a normal niri workspace: windows open in scrollable columns or float, and every window action works on them.

```kdl
binds {
    Mod+S { toggle-scratchpad "term"; }
    Mod+Shift+S { move-window-to-scratchpad "term"; }
}
```

You can have as many scratchpads as you like; each name is its own scratchpad.
A scratchpad needs no configuration: it is created the first time a bind uses its name.
One that has a [`scratchpad` section](#configuration) or is named by an [`open-in-scratchpad` window rule](#opening-windows-in-a-scratchpad) exists, hidden, from startup.

### Showing and hiding

`toggle-scratchpad "name"` shows the scratchpad on the focused monitor, over the current workspace.
It fades in while settling from slightly larger, as if it came from in front of the screen, and the workspace behind it is dimmed.
A scratchpad with [`slide-from-top`](#configuration) slides down from above the screen instead, like a drop-down console, passing in front of the bar.
If the scratchpad is shown on another monitor, it moves to the focused one.

While a scratchpad is shown:

- it has the keyboard focus, and focus and window actions (`focus-column-left`, `close-window`, `fullscreen-window`, …) act on its windows. While it is empty (a console whose terminal is still starting), nothing has the keyboard: not the windows under it, and not a desktop widget on the bottom or background layer either. The bar, the overlay layer and the lock screen keep it when they have it;
- **a window you open goes into the scratchpad**;
- you can drag its windows around inside it (`Mod` + drag), and a horizontal touchpad swipe scrolls its columns;
- the bar and other layer-shell surfaces above windows stay on top of it, as with any workspace. A fullscreen window inside the scratchpad covers the bar. (One with `slide-from-top` is drawn in front of the bar for the moment it slides in or out.)

The scratchpad hides (fading or sliding out the same way in reverse) when you:

- press the same `toggle-scratchpad` bind again;
- click the dimmed backdrop around its windows with the left or right mouse button, or tap it on a touchscreen or with a tablet pen (the click or touch goes nowhere else), unless its [`hide-on-backdrop-click`](#configuration) is off;
- switch workspaces, by bind, gesture or otherwise;
- open the overview;
- focus a window that is not in it (for example with Alt-Tab);
- close or move away its last window.

The fade and the slide use the timing of the [`scratchpad-open-close` animation](#animation), which starts out the same as `workspace-switch`.

The windows of the workspace underneath get no input while the scratchpad is shown: clicks, hover and scrolling over the backdrop do not reach them.
Other mouse buttons (middle, side buttons) do nothing on the backdrop.
Layer-shell surfaces on the bottom or background layer (a wallpaper or desktop widget) are behind the backdrop too and get no input either.

A drag-and-drop (a file, a browser tab, selected text) held still over the backdrop for three quarters of a second hides the scratchpad, on purpose, so that you can drop on a window underneath.
A drag held at the left or right edge of the screen scrolls the scratchpad's columns instead, as on a workspace; the edges are the screen's, also for a scratchpad with a reduced `width`.

From the moment the scratchpad starts to hide, input goes to the workspace underneath, even while the scratchpad is still fading or sliding out: a click then lands on the workspace's window, never on a scratchpad window.
While it is still coming in, clicks land on its windows: where they will end up for one that fades in, where they are drawn at that moment for one that slides in.

### Moving windows in and out

`move-window-to-scratchpad "name"` sends the focused window to the scratchpad, or back to the workspace below if it is already there.

Moving the focused window in shows the scratchpad with that window focused.
With `focus=false` the window goes in quietly and the scratchpad stays hidden (or as it was).

The focus follows the window only if the window had it.
So moving another window by id (`--window-id` over IPC), in or out, never shows or hides a scratchpad on its own account and never moves the focus, whatever `focus` says; the one exception is the last window leaving a scratchpad, which hides it like any emptied scratchpad.
For example, taking the last window out of a *hidden* scratchpad by id, with the default `focus=true`, puts the window on the workspace under that scratchpad's monitor without focusing it.

Moving a window back out puts it on the workspace under the scratchpad (the current workspace of the scratchpad's monitor), where a new window would go.
If the scratchpad still has windows, it stays shown and the focus moves to its next window.
If it was the last one, the scratchpad hides and the window keeps the focus on the workspace (with `focus=false`, the focus goes to the workspace's own focused window).

```kdl
binds {
    // Stash the focused window without showing the scratchpad.
    Mod+Ctrl+S { move-window-to-scratchpad "term" focus=false; }
}
```

The usual actions also take windows out while the scratchpad is shown, such as `move-window-to-workspace` or `move-column-to-workspace-down`.

Both actions are also available over IPC: `nuri msg action toggle-scratchpad term` and `nuri msg action move-window-to-scratchpad --window-id <id> term`.

### Configuration

A `scratchpad "name" { }` section at the top level of the config sets up one scratchpad.
All of it is optional, and changes apply when the config is reloaded.

| Option | What it sets | Default |
|---|---|---|
| `width` | share of the usable width its windows get, centred | `1` |
| `height` | share of the usable height its windows get | `1` |
| `position` | where a reduced `height` sits: `"center"`, `"top"` or `"bottom"` | `"center"` |
| `backdrop-color` | color of the backdrop over the workspace underneath; its alpha is the dimming | `"#00000066"` (black at 40 %) |
| `slide-from-top` | slide down from above the screen instead of fading in | off |
| `hide-on-backdrop-click` | whether a click or tap on the backdrop hides it | `true` |
| `spawn-when-empty` | command to run when it is shown while it has no windows | none |
| `layout { }` | layout overrides, as for a named workspace | none |

The timing of the fade and of the slide is the [`scratchpad-open-close` animation](#animation), one setting for all scratchpads.

```kdl
scratchpad "term" {
    // Share of the usable width (the screen minus any side bar) that the
    // scratchpad's windows get, centred. Greater than 0, at most 1. The default is 1.
    width 0.7

    // Share of the usable height (the screen minus the bar) that the scratchpad's
    // windows get. Greater than 0, at most 1. The default is 1.
    height 0.5

    // Where that height sits: "center" (the default), "top" or "bottom".
    position "top"

    // Color of the backdrop that dims the workspace underneath. Its alpha is
    // how strong the dimming is. The default is black at 40 %.
    backdrop-color "#00000066"

    // Slide down from above the screen when shown, and back up when hidden,
    // instead of fading. Off by default.
    slide-from-top

    // Keep the scratchpad shown when the backdrop is clicked or tapped.
    // The default is true: a click on the backdrop hides it.
    hide-on-backdrop-click false

    // Run this when the scratchpad is shown and has no windows.
    spawn-when-empty "foot" "--app-id" "term"

    // Layout overrides for this scratchpad: everything a named workspace's
    // layout section accepts.
    layout {
        gaps 8
        default-column-width { proportion 0.5; }
    }
}
```

- `height` and `width` make a scratchpad that covers only a part of the screen, its band. Its columns are laid out in the band and scroll sideways as usual; the rest of the screen is backdrop, so a click there hides the scratchpad. `maximize-window-to-edges` fills the band, and `fullscreen-window` still fills the whole screen. Floating windows are placed within the band, and the menus and other pop-ups of its windows stay in it vertically. A floating window larger than the band, or a dialog with a fixed size that does not fit, extends beyond it: it is drawn and clickable there like any window, and only the empty backdrop around it hides the scratchpad.
- `position` says where a band with a reduced `height` sits in the usable height: in the middle (the default, for a modal), at the top (for a drop-down console) or at the bottom. At `height 1` it makes no difference. The band is always centred sideways.
- `width` sizes the band, the area all the scratchpad's columns share; a column width (`default-column-width`, `set-column-width`) sizes one column as a share of that band. So `width 0.7` with `default-column-width { proportion 0.7; }` gives a window about 49 % of the screen wide, and `proportion 1.0` one that fills the band. The band is where columns are laid out, not a clipping edge: with more columns than fit, the focused one is kept inside the band and its neighbours are drawn, and can be clicked, beside it, as they are beside the [struts](../wiki/Configuration:-Layout.md#struts) of a workspace.
- `backdrop-color` takes a color like every other color in the config (`"#rrggbbaa"`, a CSS color name, …). Its alpha is how much it covers the workspace underneath: `"#00000026"` barely dims, `"#000000"` hides it, `"transparent"` draws nothing. A transparent backdrop still takes the clicks. While one scratchpad replaces another, the stronger of the two backdrops is drawn.
- `slide-from-top` shows the scratchpad by sliding it down from above the screen, fully opaque, and hides it by sliding it back up; the backdrop still fades. It is meant for a band at the top, which travels its own height; at another `position` it travels from above the screen to its place, and at full height the whole screen. If a window reaches below the band (a fullscreen window, a tall floating window or dialog), the scratchpad travels far enough to take that window off the screen too. The slide stops when it arrives, without the bounce of a spring animation: a bounce would open a gap above the windows, or bring a hidden console back into view for a moment. While it slides, its windows are drawn in front of the bar (the top layer-shell layer), so the console passes over the bar instead of coming out from under it; the bar's own menus and tooltips, the overlay layer and the lock screen stay in front, and the backdrop stays behind the bar. Once in place it is under the bar again like any window, which only shows where a top-layer surface overlaps the band (a notification, say). During the slide a click on the bar still goes to the bar. What is under the bottom edge of the screen when the scratchpad is in place (the lower part of a window taller than the screen) is not drawn while it slides. Written as `slide-from-top false` it is off, the same as leaving it out.
- `hide-on-backdrop-click false` keeps the scratchpad shown when you click or tap the backdrop. The click is still swallowed: it never reaches the windows or desktop widgets underneath. Hide it with its bind (or any of the other ways above). A drag-and-drop held over the backdrop still hides it. The option takes `true` or `false`; written without a value it is an error.
- `spawn-when-empty` runs a command, given like [`spawn-at-startup`](../wiki/Configuration:-Miscellaneous.md#spawn-at-startup) (the program, then its arguments), when `toggle-scratchpad` shows the scratchpad and it has no windows, so that the first press of the key opens the terminal instead of an empty band. The window opens inside the scratchpad because the scratchpad is shown. If you hide the scratchpad again before the window appears, the window opens on the workspace instead, so an [`open-in-scratchpad` rule](#opening-windows-in-a-scratchpad) for it is still recommended: with the rule it always lands in its scratchpad. The command is not run a second time while the first is still starting: not until a window has arrived in the scratchpad, or two seconds have passed. It is not run while a window is being dragged either: a window dragged out of the scratchpad is not in it until it is dropped, and the drop puts it back. Only `toggle-scratchpad` runs it, never a scratchpad that hides or is shown for another reason.
- `layout` works like the [`layout` section of a named workspace](../wiki/Configuration:-Named-Workspaces.md#layout-config-overrides), with the same exclusions (`empty-workspace-above-first` and `insert-hint` are not allowed).
- A later section with the same name replaces the earlier one whole, so a config can override a scratchpad of a file it [includes](../wiki/Configuration:-Include.md). Nothing of the earlier section is kept: an option the later one leaves out is back at its default, so to turn `slide-from-top` off, leave it out.
- If you remove a scratchpad's section and reload, the scratchpad stays, with its windows and the default settings.

#### A centred modal

A scratchpad that floats over the middle of the screen, 85 % of its width and height, with the desktop dimmed around it: for a notes app, a music player or a file manager you call up for a moment.

```kdl
scratchpad "notes" {
    width 0.85
    height 0.85
    layout {
        // The window takes the whole band.
        default-column-width { proportion 1.0; }
    }
}

window-rule {
    match app-id="^org\\.gnome\\.TextEditor$"
    open-in-scratchpad "notes"
}

binds {
    Mod+N { toggle-scratchpad "notes"; }
}
```

`position` is `"center"` by default, and the scratchpad fades in.

#### A drop-down console

A terminal that drops down from the top of the screen with one key, like the console of Quake: 80 % of the width, half of the height, sliding from the top over the bar, with the desktop below barely dimmed. The first press starts the terminal.

```kdl
scratchpad "console" {
    width 0.8
    height 0.5
    position "top"
    slide-from-top
    backdrop-color "#00000026"
    spawn-when-empty "foot" "--app-id" "console"
    layout {
        // The terminal takes the whole width of the band.
        default-column-width { proportion 1.0; }
    }
}

// The terminal always opens in the console, also when it is started
// some other way or the console was hidden before it appeared.
window-rule {
    match app-id="^console$"
    open-in-scratchpad "console"
}

binds {
    F12 { toggle-scratchpad "console"; }
}
```

For a console across the whole screen, leave `width` out.

A second window opened in the console becomes a second column as wide as the band next to the first: the console scrolls sideways like any niri workspace, it does not split the width between them, and the column that is not focused shows beside the band.
To have two side by side inside the band, give them a narrower width (`default-column-width { proportion 0.5; }`), or put one into the other's column with `consume-or-expel-window-left`.

If you close the terminal, the console is empty and hides; the next `F12` starts a new one, through `spawn-when-empty`.
To have it running from login instead, hidden in its scratchpad, add `spawn-at-startup "foot" "--app-id" "console"`: the window rule sends it to the console.

### Opening windows in a scratchpad

The `open-in-scratchpad "name"` [window rule](../wiki/Configuration:-Window-Rules.md) makes a matching window open inside that scratchpad.

```kdl
window-rule {
    match app-id="^org\\.keepassxc\\.KeePassXC$"
    open-in-scratchpad "secrets"
}
```

The scratchpad stays as it is: a hidden one stays hidden (the window opens out of sight, and does not take the keyboard focus even if it asks for it), a shown one stays shown.
The window gets the scratchpad's size from the start, so it does not open at one size and jump to another.
The other opening properties, such as `default-column-width`, `open-floating` or `open-maximized`, apply inside the scratchpad.

If the same window also matches `open-on-workspace` or `open-on-output`, the scratchpad wins.
A dialog or other child window opens next to its parent, wherever the parent is, as everywhere in niri: the dialogs of a scratchpad window open in the scratchpad without any rule, and a dialog that matches the rule while its parent is on a workspace opens on that workspace.
The dialog of a window in a hidden scratchpad opens there out of sight and does not show it, even if it asks for the focus: a window never shows a scratchpad by opening.
A window that is already open in a hidden scratchpad is another matter: when it asks for the focus with a valid activation token (a terminal that finished a job, a chat app you clicked a notification of), it gets it, as it would on another workspace, and that shows its scratchpad.

### What scratchpads are not

Scratchpads are not workspaces in the workspace list: they do not appear in `niri msg workspaces`, in bars, in the overview, or in workspace switching by index.
Their windows are listed by `niri msg windows`, with no workspace.
Activating one of those windows, for example from Alt-Tab, shows its scratchpad.

### Known limits

- While one scratchpad replaces another, input goes to the incoming one at once: a click lands on its windows (or its backdrop) even where the outgoing one is still drawn on its way out.
- A scratchpad with `slide-from-top` is drawn in front of the bar while it slides and under it once it is in place, and the change happens on the frame the slide ends. Where a top-layer surface overlaps the band (a notification, say), the two swap order at that moment.
- A `slide-from-top` scratchpad that is replaced by one that fades in slides out under the bar, not in front of it, so that it does not cover the one coming in. On its way out it is in front of the bar only when the one that replaces it slides too, or when nothing replaces it.
- While a window is dragged over a monitor, a scratchpad sliding there is drawn under the bar, with the dragged window and the insert hint.
- During the fade-in a scratchpad is drawn up to 4 % larger than its final size, while clicks already use the final positions.

### Animation

Showing and hiding a scratchpad (the fade and zoom, or the slide of one with `slide-from-top`, and
the fade of its backdrop) has its own entry in niri's
[`animations` section](../wiki/Configuration:-Animations.md), `scratchpad-open-close`. It takes
what every niri animation takes (`off`, `spring`, or `duration-ms` with a `curve`) and follows the
global `off` and `slowdown`. It defaults to the values of `workspace-switch` and is independent of
it. The fade and the slide both stop when they first arrive, so an underdamped spring does not
bounce there.

```kdl
animations {
    scratchpad-open-close {
        duration-ms 150
        curve "ease-out-cubic"
    }
}
```

### Code

`src/layout/scratchpad.rs`, `src/layout/monitor/scratchpad_overlay.rs`,
`src/input/nuri_scratchpad.rs`, `src/ipc/server/nuri_scratchpad.rs` and
`niri-config/src/scratchpad.rs`, with hooks marked `// nuri(scratchpad)` in upstream files (the
hook map is in [NIRI_NOTES.md](../../NIRI_NOTES.md)); tests in
`src/layout/tests/nuri_scratchpad.rs` and `src/tests/nuri_scratchpad.rs`.
