//! nuri(pinned): the `toggle-window-pinned` action. See `src/layout/pinned.rs`.

use niri_config::Action;

use crate::niri::State;
use crate::window::mapped::MappedId;

impl State {
    /// The pinned-window actions, from `State::do_action()`.
    pub(super) fn nuri_pinned_action(&mut self, action: Action) {
        let window = match action {
            // A pinned window never has the keyboard focus (stage 1), so "the focused window"
            // could pin a window but never unpin one. The bind therefore unpins the pinned
            // window under the pointer when there is one, and pins the focused window otherwise.
            Action::ToggleWindowPinned => {
                let pointer = self.niri.seat.get_pointer();
                let window = pointer
                    .and_then(|pointer| self.niri.window_under(pointer.current_location()))
                    .map(|mapped| mapped.window.clone())
                    .filter(|window| self.niri.layout.nuri_pinned_has_window(window));
                // It takes the focus where it lands, so its output does too.
                if window.is_some() {
                    if let Some(output) = self.niri.output_under_cursor() {
                        self.niri.layout.focus_output(&output);
                    }
                }
                window
            }
            Action::ToggleWindowPinnedById(id) => {
                let Some(window) = self.niri.find_window_by_id(MappedId::specific(id)) else {
                    return;
                };
                Some(window)
            }
            _ => return,
        };

        if self.niri.layout.toggle_window_pinned(window.as_ref()) {
            // The focus moved to another window of the workspace, or to the unpinned one.
            self.maybe_warp_cursor_to_focus();
        }
        // FIXME: granular
        self.niri.queue_redraw_all();
    }
}
