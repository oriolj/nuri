//! nuri(scratchpad): input routing that does not fit in the layout. See
//! `src/layout/scratchpad.rs`.

use niri_config::Action;
use smithay::backend::input::MouseButton;
use smithay::output::Output;
use smithay::utils::{Logical, Point};

use crate::layout::monitor::Monitor;
use crate::niri::{KeyboardFocus, Niri, PointContents, State};
use crate::window::mapped::MappedId;
use crate::window::Mapped;

impl State {
    /// The scratchpad actions, from `State::do_action()`.
    pub(super) fn nuri_scratchpad_action(&mut self, action: Action) {
        match action {
            Action::ToggleScratchpad(name) => {
                // Shown empty: its spawn-when-empty command, whose window opens in it. Without
                // an activation token, so that it cannot take the focus somewhere else if the
                // scratchpad is hidden again before it maps.
                if let Some(command) = self.niri.layout.nuri_scratch_toggle(&name) {
                    self.spawner.spawn(command, None);
                }
                // Like the focus actions and a workspace switch: the keyboard goes to the layout,
                // away from a layer-shell surface that took it on demand (a clicked panel).
                self.niri.layer_shell_on_demand_focus = None;
                self.maybe_warp_cursor_to_focus();
            }
            Action::MoveWindowToScratchpad(name, focus) => {
                let layout = &mut self.niri.layout;
                if layout.move_window_to_scratchpad(None, &name, focus) {
                    // It showed the scratchpad, as toggle-scratchpad does. A quiet move leaves
                    // the keyboard where it is, like upstream's move-window-to-workspace.
                    self.niri.layer_shell_on_demand_focus = None;
                }
                // The focused window moved, or the focus went to another one.
                self.maybe_warp_cursor_to_focus();
            }
            Action::MoveWindowToScratchpadById {
                window_id,
                name,
                focus,
            } => {
                let id = MappedId::specific(window_id);
                let Some(window) = self.niri.find_window_by_id(id) else {
                    return;
                };
                let old_focus = self.niri.layout.focus().map(|win| win.window.clone());
                let layout = &mut self.niri.layout;
                if layout.move_window_to_scratchpad(Some(&window), &name, focus) {
                    self.niri.layer_shell_on_demand_focus = None;
                }

                // Only if the action changed the focus or moved the focused window (upstream's
                // MoveWindowToWorkspaceById warps when the window it moved has the focus): the
                // quiet move of another window leaves the pointer alone.
                let new_focus = self.niri.layout.focus().map(|win| win.window.clone());
                if new_focus != old_focus || new_focus.as_ref() == Some(&window) {
                    self.maybe_warp_cursor_to_focus();
                }
            }
            _ => return,
        }
        // FIXME: granular
        self.niri.queue_redraw_all();
    }
}

impl Niri {
    /// Hook of `State::update_keyboard_focus()`, where the layout's turn comes, after the lock
    /// screen, the built-in UIs, the pop-up grabs and the overlay and top layers: while the
    /// focused monitor shows a scratchpad, the keyboard goes to the layout and no further, that
    /// is, to the scratchpad's focused window, or to nothing while it is empty (a console whose
    /// `spawn-when-empty` terminal has not mapped yet). `None` without a shown scratchpad.
    ///
    /// Upstream's fallbacks after the layout are the bottom and background layers (a surface
    /// with exclusive keyboard interactivity when no window has the focus, and before the layout
    /// one that took the keyboard on demand): they are behind the backdrop, and a desktop
    /// widget there would get what is typed for the terminal that is about to open.
    pub fn nuri_scratch_keyboard_focus(
        mon: &Monitor<Mapped>,
        layout_focus: impl FnOnce() -> Option<KeyboardFocus>,
    ) -> Option<KeyboardFocus> {
        if !mon.nuri_scratch_is_shown() {
            return None;
        }
        Some(layout_focus().unwrap_or(KeyboardFocus::Layout { surface: None }))
    }

    /// A left or right click on the dim backdrop of a shown scratchpad hides it (unless its
    /// `hide-on-backdrop-click` is off). Returns whether the click was on the backdrop, in which
    /// case the caller consumes it, hidden or not. Hook of `State::on_pointer_button()`,
    /// reached only when no layout window is under the pointer and no bind took the click.
    ///
    /// The hook returns before what upstream does for a click that hits no window, so this does
    /// it too, as the touch and pen paths do after their hook: the clicked output gets the focus
    /// (the backdrop of another monitor), and the keyboard leaves a layer-shell surface that had
    /// taken it on demand.
    ///
    /// Other buttons (middle, side) do nothing here and are not consumed: the pointer focus is
    /// refreshed before every button event (`update_pointer_contents()` in
    /// `on_pointer_button()`), and over the backdrop nothing is under the pointer: neither a
    /// window of the workspace underneath nor a bottom or background layer surface
    /// (`Monitor::nuri_scratch_layer_under_backdrop()`).
    pub fn nuri_scratch_backdrop_click(&mut self, button: Option<MouseButton>) -> bool {
        if !backdrop_button_dismisses(button) {
            return false;
        }
        let Some(pointer) = self.seat.get_pointer() else {
            return false;
        };
        let Some(output) = self.nuri_scratch_backdrop_press(pointer.current_location()) else {
            return false;
        };
        // nuri(scratchpad): mirrors State::on_pointer_button(), a press that hits no window
        self.layout.focus_output(&output);
        self.focus_layer_surface_if_on_demand(None);
        true
    }

    /// A touch or tablet tool tap on the dim backdrop of a shown scratchpad hides it. Hook of
    /// `State::on_touch_down()` and `on_tablet_tool_tip()`, on the contents under the tap, which
    /// were looked up while the scratchpad was still shown: `Niri::contents_under()` finds no
    /// surface under the backdrop, so the touch point gets no focus, and upstream's code after
    /// the hook focuses the output and clears the on-demand layer-shell focus. A tablet tool's
    /// focus is set by its motion, through the same `contents_under()`: a pen over the backdrop
    /// has no focus, and its tip goes nowhere.
    pub fn nuri_scratch_backdrop_tap(
        &mut self,
        under: &PointContents,
        pos: Point<f64, Logical>,
        is_grabbed: bool,
    ) {
        if !is_grabbed && under.window.is_none() {
            self.nuri_scratch_backdrop_press(pos);
        }
    }

    /// Hides the scratchpad whose dim backdrop is at `pos` (global coordinates), if nothing above
    /// the layout takes the press. Returns the output it is shown on, if the press was on its
    /// backdrop: with `hide-on-backdrop-click false` it stays shown, and the press still goes
    /// nowhere else. The one path of the three devices (mouse, touch, pen).
    ///
    /// Anything drawn above the layout keeps its presses: the top and overlay layer-shell layers
    /// (the bar) and the hot corner (`is_sticky_obscured_under`), bottom and background layer
    /// pop-ups (`is_layout_obscured_under`), the lock screen and the built-in UIs. The bottom and
    /// background layers themselves are under the backdrop, so a press there hides it.
    fn nuri_scratch_backdrop_press(&mut self, pos: Point<f64, Logical>) -> Option<Output> {
        // nuri(scratchpad): mirrors the guards of Niri::window_under()
        if self.exit_confirm_dialog.is_open()
            || self.is_locked()
            || self.screenshot_ui.is_open()
            || self.window_mru_ui.is_open()
        {
            return None;
        }

        let Some((output, pos_within_output)) = self.output_under(pos) else {
            return None;
        };
        // The common case first: most presses that miss a window have no scratchpad to hide.
        if !self.layout.nuri_scratch_is_shown_on(output) {
            return None;
        }
        if self.is_sticky_obscured_under(output, pos_within_output)
            || self.is_layout_obscured_under(output, pos_within_output)
        {
            return None;
        }

        let output = output.clone();
        let layout = &mut self.layout;
        let on_backdrop = layout.nuri_scratch_press_on_backdrop(&output, pos_within_output);
        on_backdrop.then_some(output)
    }
}

/// Whether a press of this mouse button on the backdrop hides the scratchpad: left and right only.
fn backdrop_button_dismisses(button: Option<MouseButton>) -> bool {
    matches!(button, Some(MouseButton::Left | MouseButton::Right))
}
