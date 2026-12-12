# A window returns to its column after fullscreen or maximize

*nuri-only. On `master` since 2026-12-11. No configuration: always on.*

## What it does

In niri, fullscreening or maximizing a window that shares a column with other windows moves it
into a column of its own. That part is intended: a fullscreen column is a regular column you can
scroll away from. But niri never moves the window back, so a stacked column is broken up every
time one of its windows goes fullscreen
([niri issue #426](https://github.com/niri-wm/niri/issues/426)).

In nuri, when the window becomes normal again (neither fullscreen nor maximized), it goes back:

- to the column it came from, between the neighbours it had there;
- with the heights the windows of that column had before, unless you changed a height in that
  column while the window was away.

It applies to fullscreen (`fullscreen-window`, or the app asking for it) and to
`maximize-window-to-edges`. Focus moves with the window only if it had the focus.

## When the window stays where it is

niri's behaviour is unchanged when there is nothing sensible to return to:

- the original column no longer exists (its other windows were closed or moved away);
- the original column is itself fullscreen or maximized at that moment;
- the window was moved, by an action or by dragging, while it was fullscreen or maximized;
- the fullscreen column took another window meanwhile (a tabbed column).

A window that was alone in its column never moves, as in niri.

## Several windows from one column

Windows expelled one after another from the same column each return to their own place, whatever
the order they come back in.

## Configuration, binds, IPC

None. There is no option to turn it off, because the maintainer of niri describes the missing
return as a bug in the issue above; nuri's defaults otherwise match upstream. The IPC is unchanged.

## Code

[src/layout/scrolling/fullscreen_restore.rs](../../src/layout/scrolling/fullscreen_restore.rs),
with hooks marked `// nuri(fullscreen-restore)` in `src/layout/scrolling.rs` and
`src/layout/mod.rs`; tests in `src/layout/tests/nuri_fullscreen_restore.rs`.
