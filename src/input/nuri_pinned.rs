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

        if self.niri.layout.toggle_window_pinned(window.as_ref()) {
            // The focus stays on the window; by id, it may have moved to the unpinned one.
            self.maybe_warp_cursor_to_focus();
        }
        // FIXME: granular
        self.niri.queue_redraw_all();
    }
}
