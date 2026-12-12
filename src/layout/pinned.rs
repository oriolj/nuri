//! nuri(pinned): pinned floating windows, visible on every workspace of their monitor (niri issue
//! #932: picture-in-picture, a notes window).
//!
//! Each monitor has one pinned layer: a floating-only [`Workspace`] that is not in any workspace
//! list and is drawn above the monitor's workspaces at zoom 1, whatever they do (switching,
//! scrolling, the overview). It is created at the first pin on that monitor and kept from then
//! on, empty or not, so that the close animation of its last window still has a place to run.
//!
//! Storage: the layer is a field of the monitor's off-list holder (`Monitor::nuri_scratchpads`,
//! `Scratchpads::pinned`), read through `Monitor::nuri_pinned()`. It is not a scratchpad: it is
//! never in `Scratchpads::list`, has no name and no shown or hidden state. It lives in that
//! struct because upstream's hooks call the holder's methods directly
//! (`mon.nuri_scratchpads.windows()`, `.advance_animations()`, `.update_config()` and so on), so
//! broadening those methods reaches the layer without a second hook line beside each. The same
//! field of `Layout::nuri_scratchpads` holds the pinned windows while there are no outputs.
//!
//! What must hold (`nuri_pinned_verify_invariants()`): the layer has no scrolling column and no
//! name; its output, view size, working area, scale and options are its monitor's; with outputs,
//! nothing waits in the layout's own holder; and a window is in exactly one of a listed
//! workspace, a scratchpad, a pinned layer or the dragged tile.
//!
//! The hooks that reach this module are listed in NIRI_NOTES.md § Pinned hook map.

use smithay::output::Output;

use super::monitor::Monitor;
use super::scratchpad::monitors_mut;
use super::workspace::{Workspace, WorkspaceAddWindowTarget};
use super::{ActivateWindow, Layout, LayoutElement, MonitorSet};
use crate::utils::transaction::Transaction;

/// The pinned layer of one monitor, or the pinned windows of the layout while there are no
/// outputs.
#[derive(Debug)]
pub struct Pinned<W: LayoutElement> {
    /// The floating-only workspace that holds the pinned windows: `None` until the first pin.
    ws: Option<Workspace<W>>,
}

impl<W: LayoutElement> Default for Pinned<W> {
    fn default() -> Self {
        Self { ws: None }
    }
}

impl<W: LayoutElement> Pinned<W> {
    pub(super) fn workspace(&self) -> Option<&Workspace<W>> {
        self.ws.as_ref()
    }

    pub(super) fn workspace_mut(&mut self) -> Option<&mut Workspace<W>> {
        self.ws.as_mut()
    }

    /// Like `Monitor::update_render_elements()` for a workspace. Never as the active one: a
    /// pinned window does not hold the keyboard focus, so it draws no active ring.
    pub(super) fn update_render_elements(&mut self) {
        if let Some(ws) = &mut self.ws {
            ws.update_render_elements(false, super::RenderLayer::MovingBetweenWorkspaces);
            ws.update_render_elements(false, super::RenderLayer::Normal);
        }
    }

    /// Like `Layout::refresh()` for a workspace that is neither active nor focused: no pinned
    /// window is ever activated for its client.
    pub(super) fn refresh(&mut self, ongoing_scrolling_dnd: Option<bool>) {
        let Some(ws) = &mut self.ws else {
            return;
        };
        ws.refresh(false, false);
        // nuri(pinned): mirrors the per-workspace loop of Layout::refresh()
        match ongoing_scrolling_dnd {
            Some(true) => ws.dnd_scroll_gesture_begin(),
            Some(false) => ws.dnd_scroll_gesture_end(),
            None => {
                ws.view_offset_gesture_end(None);
            }
        }
    }
}

/// Moves every window of `from` into `to`, keeping their stacking order and their place (a
/// floating window's position is a share of the working area, clamped by the floating space to
/// the area it lands in). An interactive resize does not survive the move.
fn move_all<W: LayoutElement>(from: &mut Workspace<W>, to: &mut Workspace<W>) {
    // Topmost first; adding puts a window on top, so the bottom one goes first.
    let ids: Vec<_> = from.tiles().map(|tile| tile.window().id().clone()).collect();
    for id in ids.iter().rev() {
        let removed = from.remove_tile(id, Transaction::new());
        let mut tile = removed.tile;
        tile.stop_move_animations();
        to.add_tile(
            tile,
            WorkspaceAddWindowTarget::Auto,
            ActivateWindow::No,
            removed.width,
            removed.is_full_width,
            true,
            None,
        );
    }
}

impl<W: LayoutElement> Monitor<W> {
    /// This monitor's pinned layer, once a window has been pinned here.
    pub fn nuri_pinned(&self) -> Option<&Workspace<W>> {
        self.nuri_scratchpads.pinned.workspace()
    }

    /// This monitor's pinned layer, created if it does not exist yet.
    pub(super) fn nuri_pinned_ensure(&mut self) -> &mut Workspace<W> {
        let (output, clock, options) = (&self.output, &self.clock, &self.options);
        self.nuri_scratchpads
            .pinned
            .ws
            .get_or_insert_with(|| Workspace::new(output.clone(), clock.clone(), options.clone()))
    }
}

impl<W: LayoutElement> Layout<W> {
    /// Every pinned layer with its monitor, then the one of the layout itself (no outputs).
    pub(super) fn nuri_pinned_iter(
        &self,
    ) -> impl Iterator<Item = (Option<&Monitor<W>>, &Workspace<W>)> + '_ {
        let on_monitors = self
            .nuri_monitors()
            .iter()
            .filter_map(|mon| Some((Some(mon), mon.nuri_pinned()?)));
        let no_outputs = self.nuri_scratchpads.pinned.workspace();
        on_monitors.chain(no_outputs.map(|ws| (None, ws)))
    }

    /// The pinned layer a window is in.
    pub(super) fn nuri_pinned_ws(&self, window: &W::Id) -> Option<&Workspace<W>> {
        self.nuri_pinned_iter()
            .map(|(_, ws)| ws)
            .find(|ws| ws.has_window(window))
    }

    /// The pinned layer a window is in.
    pub(super) fn nuri_pinned_ws_mut(&mut self, window: &W::Id) -> Option<&mut Workspace<W>> {
        let on_monitors = monitors_mut(&mut self.monitor_set)
            .iter_mut()
            .filter_map(|mon| mon.nuri_scratchpads.pinned.workspace_mut());
        let no_outputs = self.nuri_scratchpads.pinned.workspace_mut();
        on_monitors.chain(no_outputs).find(|ws| ws.has_window(window))
    }

    /// Whether the window is pinned.
    pub fn nuri_pinned_has_window(&self, window: &W::Id) -> bool {
        self.nuri_pinned_ws(window).is_some()
    }

    /// Called at the start of `Layout::remove_output()` (from the scratchpads' hook there): the
    /// output's pinned windows wait in the layout's own holder until
    /// `nuri_pinned_attach_waiting()` at the end. An empty layer goes away with its monitor.
    pub(super) fn nuri_pinned_remove_output(&mut self, output: &Output) {
        let Some(mon) = self.monitor_for_output_mut(output) else {
            return;
        };
        let Some(mut ws) = mon.nuri_scratchpads.pinned.ws.take() else {
            return;
        };
        if !ws.has_windows() {
            return;
        }
        ws.set_output(None);
        ws.update_config(self.options.clone());
        // With outputs nothing waits there (an invariant), so nothing is overwritten.
        self.nuri_scratchpads.pinned.ws = Some(ws);
    }

    /// Called at the end of `Layout::add_output()` and `remove_output()` (from the scratchpads'
    /// hook there): the pinned windows that wait in the layout's holder join the pinned layer of
    /// the primary monitor, on top of the windows already pinned there, or go on waiting while
    /// there is no output.
    pub(super) fn nuri_pinned_attach_waiting(&mut self) {
        let MonitorSet::Normal {
            monitors,
            primary_idx,
            ..
        } = &mut self.monitor_set
        else {
            return;
        };
        let Some(mut waiting) = self.nuri_scratchpads.pinned.ws.take() else {
            return;
        };
        if !waiting.has_windows() {
            return;
        }
        move_all(&mut waiting, monitors[*primary_idx].nuri_pinned_ensure());
    }

    /// Called from `nuri_scratch_verify_invariants()`.
    #[cfg(test)]
    pub(super) fn nuri_pinned_verify_invariants(&self) {
        let move_win_id = match &self.interactive_move {
            Some(super::InteractiveMoveState::Starting { window_id, .. }) => Some(window_id),
            _ => None,
        };

        for (mon, ws) in self.nuri_pinned_iter() {
            assert!(
                ws.scrolling().columns().next().is_none(),
                "the pinned layer has no scrolling column"
            );
            assert!(ws.name().is_none(), "the pinned layer has no name");
            assert!(ws.layout_config().is_none());
            assert_eq!(ws.nuri_band, Default::default());
            assert_eq!(self.clock, ws.clock);
            assert!(
                self.workspaces().all(|(_, _, other)| other.id() != ws.id()),
                "the pinned layer is in no workspace list"
            );
            for win in ws.windows() {
                assert!(
                    win.pending_sizing_mode().is_normal(),
                    "a pinned window is neither fullscreen nor maximized"
                );
            }

            match mon {
                Some(mon) => {
                    assert_eq!(ws.current_output(), Some(&mon.output));
                    assert_eq!(ws.view_size(), mon.view_size());
                    assert_eq!(ws.view_size(), super::output_size(&mon.output));
                    assert_eq!(
                        ws.working_area(),
                        super::workspace::compute_working_area(&mon.output),
                        "the pinned layer's working area is its output's"
                    );
                    assert_eq!(
                        ws.scale().fractional_scale(),
                        mon.scale().fractional_scale()
                    );
                    assert_eq!(ws.scale().integer_scale(), mon.scale().integer_scale());
                    assert_eq!(
                        ws.base_options, mon.options,
                        "the pinned layer's base options are its monitor's options"
                    );
                }
                None => {
                    assert!(ws.current_output().is_none());
                    assert_eq!(ws.base_options, self.options);
                }
            }

            ws.verify_invariants(move_win_id);
        }

        if matches!(self.monitor_set, MonitorSet::Normal { .. }) {
            assert!(
                self.nuri_scratchpads.pinned.workspace().is_none(),
                "with outputs, every pinned window is on a monitor"
            );
        }
    }

    /// For tests of the plumbing: puts a window of the layout into the pinned layer of its
    /// monitor (or of the layout, without outputs), floating, where it is. `false` if it is not
    /// in the layout.
    #[cfg(test)]
    pub(super) fn nuri_pinned_seed(&mut self, window: &W::Id) -> bool {
        let mon_idx = self
            .nuri_monitors()
            .iter()
            .position(|mon| mon.has_window(window));
        // A window in no monitor's workspaces (dragged) while there are outputs: not seeded.
        if mon_idx.is_none() && !self.nuri_monitors().is_empty() {
            return false;
        }
        let Some(removed) = self.remove_window(window, Transaction::new()) else {
            return false;
        };
        let ws = match mon_idx {
            Some(idx) => monitors_mut(&mut self.monitor_set)[idx].nuri_pinned_ensure(),
            None => {
                let (clock, options) = (&self.clock, &self.options);
                self.nuri_scratchpads.pinned.ws.get_or_insert_with(|| {
                    Workspace::new_no_outputs(clock.clone(), options.clone())
                })
            }
        };
        ws.add_tile(
            removed.tile,
            WorkspaceAddWindowTarget::Auto,
            ActivateWindow::No,
            removed.width,
            removed.is_full_width,
            true,
            None,
        );
        true
    }
}
