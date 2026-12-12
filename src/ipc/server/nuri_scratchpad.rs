//! nuri(scratchpad): window events for windows that enter a scratchpad. See
//! `src/layout/scratchpad.rs`.
//!
//! A window in a scratchpad has no workspace in IPC (`workspace_id: None`), like a window being
//! dragged. noctalia 5 keeps a window's last known workspace when a `WindowOpenedOrChanged`
//! carries a null `workspace_id` (it assumes a drag), so a window sent to a scratchpad would leave
//! a stale icon on its old workspace. It rebuilds its list from scratch on `WindowsChanged`, which
//! the IPC documents as a complete replacement valid at any time. So a refresh in which a window
//! enters a scratchpad sends the whole list as one `WindowsChanged` instead of its events.
//!
//! A window dragged from a workspace and dropped into a scratchpad has no such event: it lost its
//! workspace when the drag began (which noctalia rightly ignores) and has none after the drop. The
//! layout tells about that drop (`Layout::nuri_scratch_take_ipc_resync()`), and the refresh after
//! it sends the whole list too.
//!
//! nuri(pinned): a pinned window has no workspace either (`src/layout/pinned.rs`), and
//! `Layout::nuri_scratch_windows()` lists it, so pinning a window sends the whole list the same
//! way. A drop into a pinned layer needs nothing: only a window dragged out of one lands there.

use niri_ipc::state::{EventStreamStatePart as _, WindowsState};
use niri_ipc::Event;

use crate::layout::Layout;
use crate::window::Mapped;

/// The window events to send for one refresh, before they are applied to `state`: unchanged, or,
/// when one of them moves a window into a scratchpad, one `WindowsChanged` with the state they
/// lead to. The caller applies the returned events to `state` as usual; applying that
/// `WindowsChanged` again changes nothing.
pub(super) fn windows_events(
    state: &mut WindowsState,
    events: Vec<Event>,
    layout: &Layout<Mapped>,
) -> Vec<Event> {
    let is_in_scratchpad = |id: u64| {
        layout
            .nuri_scratch_windows()
            .any(|(_, mapped)| mapped.id().get() == id)
    };
    let resync = layout.nuri_scratch_take_ipc_resync();
    windows_events_with(state, events, is_in_scratchpad, resync)
}

fn windows_events_with(
    state: &mut WindowsState,
    events: Vec<Event>,
    is_in_scratchpad: impl Fn(u64) -> bool,
    resync: bool,
) -> Vec<Event> {
    let full = resync
        || events
            .iter()
            .any(|event| enters_scratchpad(state, event, &is_in_scratchpad));
    if !full {
        return events;
    }
    for event in events {
        state.apply(event);
    }
    state.replicate()
}

/// Whether the event changes a window from having a workspace in `state` to being in a
/// scratchpad.
fn enters_scratchpad(
    state: &WindowsState,
    event: &Event,
    is_in_scratchpad: impl Fn(u64) -> bool,
) -> bool {
    let Event::WindowOpenedOrChanged { window } = event else {
        return false;
    };
    let had_workspace = state
        .windows
        .get(&window.id)
        .is_some_and(|old| old.workspace_id.is_some());
    had_workspace && window.workspace_id.is_none() && is_in_scratchpad(window.id)
}

#[cfg(test)]
mod tests {
    use niri_ipc::{Window, WindowLayout};

    use super::*;

    fn window(id: u64, workspace_id: Option<u64>, is_focused: bool) -> Window {
        Window {
            id,
            title: None,
            app_id: None,
            pid: None,
            workspace_id,
            is_focused,
            is_floating: false,
            is_urgent: false,
            layout: WindowLayout {
                pos_in_scrolling_layout: None,
                tile_size: (0., 0.),
                window_size: (0, 0),
                tile_pos_in_workspace_view: None,
                window_offset_in_tile: (0., 0.),
            },
            focus_timestamp: None,
        }
    }

    fn state_with(windows: Vec<Window>) -> WindowsState {
        let mut state = WindowsState::default();
        state.apply(Event::WindowsChanged { windows });
        state
    }

    fn sorted(events: Vec<Event>) -> Vec<(u64, Option<u64>, bool)> {
        let [Event::WindowsChanged { windows }] = &events[..] else {
            panic!("expected one WindowsChanged, got {events:?}");
        };
        let mut rv: Vec<_> = windows
            .iter()
            .map(|win| (win.id, win.workspace_id, win.is_focused))
            .collect();
        rv.sort_by_key(|(id, _, _)| *id);
        rv
    }

    #[test]
    fn entering_a_scratchpad_is_detected() {
        // Window 1 on a workspace, window 2 in a scratchpad.
        let state = state_with(vec![window(1, Some(1), true), window(2, None, false)]);
        let changed = |id, workspace_id| Event::WindowOpenedOrChanged {
            window: window(id, workspace_id, false),
        };
        let enters =
            |event: &Event, in_scratchpad| enters_scratchpad(&state, event, |_| in_scratchpad);

        assert!(enters(&changed(1, None), true));
        // A drag also has no workspace: noctalia's keep-last-workspace is right for it.
        assert!(!enters(&changed(1, None), false));
        // Leaving a scratchpad, or moving between scratchpads or workspaces, is a plain change.
        assert!(!enters(&changed(2, Some(1)), true));
        assert!(!enters(&changed(2, None), true));
        assert!(!enters(&changed(1, Some(2)), true));
        // A new window opening in a scratchpad.
        assert!(!enters(&changed(3, None), true));
        assert!(!enters(&Event::WindowClosed { id: 1 }, true));
    }

    #[test]
    fn without_a_window_entering_events_are_unchanged() {
        let mut state = state_with(vec![window(1, Some(1), true)]);
        let events = vec![
            Event::WindowClosed { id: 1 },
            Event::WindowOpenedOrChanged {
                window: window(2, None, false),
            },
        ];
        let rv = windows_events_with(&mut state, events, |_| true, false);
        assert!(matches!(
            rv[..],
            [
                Event::WindowClosed { id: 1 },
                Event::WindowOpenedOrChanged { .. }
            ]
        ));
        // Not applied here: the caller does.
        assert!(state.windows.contains_key(&1));
    }

    #[test]
    fn a_window_entering_sends_the_whole_list() {
        let mut state = state_with(vec![
            window(1, Some(1), true),
            window(2, Some(1), false),
            window(3, Some(2), false),
        ]);
        let events = vec![
            Event::WindowOpenedOrChanged {
                window: window(1, None, false),
            },
            Event::WindowFocusChanged { id: Some(2) },
            Event::WindowClosed { id: 3 },
            Event::WindowOpenedOrChanged {
                window: window(4, Some(2), false),
            },
        ];
        let rv = windows_events_with(&mut state, events, |id| id == 1, false);
        assert_eq!(
            sorted(rv.clone()),
            [(1, None, false), (2, Some(1), true), (4, Some(2), false)]
        );

        // Applying it as the caller does leaves the state as it is.
        let before = sorted(state.replicate());
        for event in rv {
            state.apply(event);
        }
        assert_eq!(sorted(state.replicate()), before);
    }

    #[test]
    fn a_window_dropped_into_a_scratchpad_sends_the_whole_list() {
        // Window 1 is being dragged: it lost its workspace when the drag began. Dropped into a
        // scratchpad, it still has none, so the refresh after the drop has no event for it.
        let mut state = state_with(vec![window(1, None, true), window(2, Some(1), false)]);
        let rv = windows_events_with(&mut state, vec![], |id| id == 1, false);
        assert!(rv.is_empty());

        let rv = windows_events_with(&mut state, vec![], |id| id == 1, true);
        assert_eq!(sorted(rv), [(1, None, true), (2, Some(1), false)]);
    }
}
