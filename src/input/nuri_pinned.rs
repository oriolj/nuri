//! nuri(pinned): the `toggle-window-pinned` action. See `src/layout/pinned.rs`.

use niri_config::Action;

use crate::niri::State;
use crate::window::mapped::MappedId;

impl State {
    /// The pinned-window actions, from `State::do_action()`.
    pub(super) fn nuri_pinned_action(&mut self, action: Action) {
        let window = match action {
            // The focused window: pinned if it is not, unpinned if it is the focused pinned one.
            Action::ToggleWindowPinned => None,
            Action::ToggleWindowPinnedById(id) => {
                let Some(window) = self.niri.find_window_by_id(MappedId::specific(id)) else {
                    return;
                };
                Some(window)
            }
            _ => return,
        };

        let old_focus = self.niri.layout.focus().map(|win| win.window.clone());
        if self.niri.layout.toggle_window_pinned(window.as_ref()) {
            // As MoveWindowToScratchpadById: only if the focus changed or the focused window is
            // the one that moved (without an id it always is). Another window toggled by id
            // leaves the focus, and so the pointer, alone.
            let new_focus = self.niri.layout.focus().map(|win| win.window.clone());
            if new_focus != old_focus || window.is_none() || new_focus == window {
                self.maybe_warp_cursor_to_focus();
            }
        }
        // FIXME: granular
        self.niri.queue_redraw_all();
    }
}
