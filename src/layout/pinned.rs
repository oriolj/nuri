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
//! Stage 1 (this file today): a pinned window takes pointer input (clicks, hover, scrolling,
//! resizing and dragging) but never the keyboard focus. Its layer is refreshed and drawn as an
//! inactive workspace, so there is one active ring and one activated client at any time, and
//! every focused-window and workspace action goes on acting on the real active workspace.
//!
//! The hooks that reach this module are listed in NIRI_NOTES.md § Pinned hook map.

use niri_config::PresetSize;
use smithay::output::Output;
use smithay::utils::{Logical, Point};

use super::monitor::Monitor;
use super::scratchpad::monitors_mut;
use super::workspace::{Workspace, WorkspaceAddWindowTarget};
use super::{
    ActivateWindow, AddWindowTarget, InteractiveMoveData, InteractiveMoveState, Layout,
    LayoutElement, MonitorSet, RemovedTile,
};
use crate::utils::transaction::Transaction;

/// The pinned layer of one monitor, or the pinned windows of the layout while there are no
/// outputs.
#[derive(Debug)]
pub struct Pinned<W: LayoutElement> {
    /// The floating-only workspace that holds the pinned windows: `None` until the first pin.
    ws: Option<Workspace<W>>,
    /// In the layout's own holder only: the window of the interactive move that began on a
    /// pinned window, so that the drop pins it again (`Layout::nuri_pinned_move_began()`).
    /// Upstream's `InteractiveMoveData` stays as it is.
    dragged: Option<W::Id>,
}

impl<W: LayoutElement> Default for Pinned<W> {
    fn default() -> Self {
        Self {
            ws: None,
            dragged: None,
        }
    }
}

impl<W: LayoutElement> Pinned<W> {
    pub(super) fn workspace(&self) -> Option<&Workspace<W>> {
        self.ws.as_ref()
    }

    pub(super) fn workspace_mut(&mut self) -> Option<&mut Workspace<W>> {
        self.ws.as_mut()
    }

    pub(super) fn has_window(&self, window: &W::Id) -> bool {
        self.ws.as_ref().is_some_and(|ws| ws.has_window(window))
    }

    /// Takes a window out of the layer.
    fn take_window(&mut self, window: &W::Id) -> Option<RemovedTile<W>> {
        let ws = self.ws.as_mut().filter(|ws| ws.has_window(window))?;
        Some(ws.remove_tile(window, Transaction::new()))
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
}

/// Adds a floating tile to a pinned layer, on top, where its stored position says.
fn add_floating<W: LayoutElement>(ws: &mut Workspace<W>, removed: RemovedTile<W>) {
    ws.add_tile(
        removed.tile,
        WorkspaceAddWindowTarget::Auto,
        ActivateWindow::No,
        removed.width,
        removed.is_full_width,
        true,
        None,
    );
}

impl<W: LayoutElement> Monitor<W> {
    /// Called from the hook of `Monitor::move_to_workspace()`: a pinned window, by id, is
    /// unpinned and moved to workspace `idx` of this monitor. Returns whether the window was
    /// pinned here.
    pub(super) fn nuri_pinned_move_to_workspace(
        &mut self,
        window: &W::Id,
        idx: usize,
        activate: ActivateWindow,
    ) -> bool {
        let Some(mut removed) = self.nuri_scratchpads.pinned.take_window(window) else {
            return false;
        };
        // Placed as a new window, like one moved out of a scratchpad.
        removed.tile.stop_move_animations();

        let new_idx = idx.min(self.workspaces.len() - 1);
        let new_id = self.workspaces[new_idx].id();
        self.nuri_scratch_put_tile(removed, new_id, activate.map_smart(|| false));

        if self.workspace_switch.is_none() {
            self.clean_up_workspaces();
        }
        true
    }

    /// Called from the hook of `Layout::advance_animations()`: whether the window is pinned
    /// here, and so no target of a drag-and-drop hold (upstream looks the target up in
    /// `workspaces` and unwraps).
    pub(super) fn nuri_pinned_has_window(&self, window: &W::Id) -> bool {
        self.nuri_scratchpads.pinned.has_window(window)
    }
}

impl<W: LayoutElement> Layout<W> {
    /// `toggle-window-pinned`: pins the window (the focused one with `None`) to its monitor, or
    /// unpins a pinned one. Returns whether it did anything.
    ///
    /// Pinning: a floating window moves into the pinned layer where it is; a tiled one is
    /// floated first, as `toggle-window-floating` does. Refused: a fullscreen or maximized
    /// window, a window in a scratchpad, and a window being dragged.
    ///
    /// Unpinning: the window lands on the active workspace of its monitor, floating, where it
    /// is, and takes the focus there (not under a shown scratchpad).
    pub fn toggle_window_pinned(&mut self, window: Option<&W::Id>) -> bool {
        let id = match window {
            Some(window) => window.clone(),
            None => {
                let Some(win) = self.focus() else {
                    return false;
                };
                win.id().clone()
            }
        };

        match &self.interactive_move {
            Some(InteractiveMoveState::Moving(move_)) if *move_.tile.window().id() == id => {
                return false;
            }
            Some(InteractiveMoveState::Starting { window_id, .. }) if *window_id == id => {
                return false;
            }
            _ => (),
        }

        if self.nuri_pinned_has_window(&id) {
            return self.nuri_pinned_unpin(&id, true);
        }
        self.nuri_pinned_pin(&id)
    }

    fn nuri_pinned_pin(&mut self, id: &W::Id) -> bool {
        // A window in a scratchpad stays there.
        if self.nuri_scratch_loc_of_window(id).is_some() {
            return false;
        }
        let Some(ws) = (self.workspaces_mut()).find(|ws| ws.has_window(id)) else {
            return false;
        };
        let is_normal = (ws.windows())
            .find(|win| win.id() == id)
            .is_some_and(|win| win.pending_sizing_mode().is_normal());
        if !is_normal {
            return false;
        }

        // Float it where toggle-window-floating would. It leaves the workspace, so nothing is
        // left to return to after a fullscreen (nuri(fullscreen-restore)).
        ws.scrolling_mut().nuri_forget_return_to(id);
        ws.set_window_floating(Some(id), true);
        if !ws.is_floating(id) {
            return false;
        }

        let mon_idx = (self.nuri_monitors().iter())
            .position(|mon| mon.workspaces.iter().any(|ws| ws.has_window(id)));
        let Some(removed) = self.remove_window(id, Transaction::new()) else {
            return false;
        };
        let ws = match mon_idx {
            Some(idx) => monitors_mut(&mut self.monitor_set)[idx].nuri_pinned_ensure(),
            None => self.nuri_pinned_ensure_no_outputs(),
        };
        add_floating(ws, removed);
        true
    }

    /// The pinned windows' workspace of the layout itself, for the time without outputs.
    fn nuri_pinned_ensure_no_outputs(&mut self) -> &mut Workspace<W> {
        let (clock, options) = (&self.clock, &self.options);
        (self.nuri_scratchpads.pinned.ws)
            .get_or_insert_with(|| Workspace::new_no_outputs(clock.clone(), options.clone()))
    }

    /// Moves a pinned window onto the active workspace of its monitor, floating, where it is.
    /// With `activate` it becomes that workspace's focused window, unless a scratchpad is shown
    /// over it. Returns whether the window was pinned.
    fn nuri_pinned_unpin(&mut self, id: &W::Id, activate: bool) -> bool {
        let dragged = &mut self.nuri_scratchpads.pinned.dragged;
        if dragged.as_ref() == Some(id) {
            *dragged = None;
        }

        match &mut self.monitor_set {
            MonitorSet::Normal { monitors, .. } => {
                let Some(mon) = (monitors.iter_mut()).find(|mon| mon.nuri_pinned_has_window(id))
                else {
                    return false;
                };
                let Some(removed) = mon.nuri_scratchpads.pinned.take_window(id) else {
                    return false;
                };
                let activate = activate && !mon.nuri_scratchpads.is_shown();
                let ws_id = mon.workspaces[mon.active_workspace_idx].id();
                mon.nuri_scratch_put_tile(removed, ws_id, activate);
            }
            MonitorSet::NoOutputs { workspaces } => {
                let Some(removed) = self.nuri_scratchpads.pinned.take_window(id) else {
                    return false;
                };
                if workspaces.is_empty() {
                    workspaces.push(Workspace::new_no_outputs(
                        self.clock.clone(),
                        self.options.clone(),
                    ));
                }
                add_floating(&mut workspaces[0], removed);
            }
        }
        true
    }

    /// Hook of the `Layout` functions that can tile a window by id (`toggle_window_floating()`,
    /// `set_window_floating()`, `set_fullscreen()`, `toggle_fullscreen()`, `set_maximized()`,
    /// `toggle_maximized()`), called first: a pinned window that the request would tile leaves
    /// its layer for the active workspace, where upstream then carries the request out. The
    /// pinned layer never gets a scrolling column.
    pub(super) fn nuri_pinned_before_tiling(&mut self, window: Option<&W::Id>, tiles: bool) {
        // Without an id the request is for the focused window, which is never a pinned one.
        if let Some(window) = window.filter(|_| tiles) {
            self.nuri_pinned_unpin(window, false);
        }
    }

    /// Called from the hook of `Layout::activate_window()` and
    /// `activate_window_without_raising()`: a pinned window comes to the top of its layer and
    /// that is all, the focus stays where it is. Returns whether the window is pinned.
    pub(super) fn nuri_pinned_activate_window(&mut self, window: &W::Id, raise: bool) -> bool {
        let Some(ws) = self.nuri_pinned_ws_mut(window) else {
            return false;
        };
        if raise {
            ws.activate_window(window);
        }
        true
    }

    /// Called from the hook of `Layout::move_to_output()`: a pinned window, by id, stays pinned
    /// on the monitor it moves to (`move-window-to-monitor`), or is unpinned onto workspace
    /// `target_ws_idx` there (`move-window-to-workspace` across monitors). Returns whether the
    /// window is pinned.
    pub(super) fn nuri_pinned_move_to_output(
        &mut self,
        window: &W::Id,
        output: &Output,
        target_ws_idx: Option<usize>,
        activate: ActivateWindow,
    ) -> bool {
        if !self.nuri_pinned_has_window(window) {
            return false;
        }
        let MonitorSet::Normal { monitors, .. } = &mut self.monitor_set else {
            return true;
        };
        let Some(mon_idx) = (monitors.iter()).position(|mon| mon.nuri_pinned_has_window(window))
        else {
            return true;
        };
        let Some(new_idx) = monitors.iter().position(|mon| &mon.output == output) else {
            return true;
        };

        let Some(ws_idx) = target_ws_idx else {
            if new_idx == mon_idx {
                return true;
            }
            let Some(mut removed) = monitors[mon_idx].nuri_scratchpads.pinned.take_window(window)
            else {
                return true;
            };
            // The layout does not know where the monitors are: no animation between them.
            removed.tile.stop_move_animations();
            add_floating(monitors[new_idx].nuri_pinned_ensure(), removed);
            return true;
        };

        let Some(ws) = monitors[new_idx].workspaces.get(ws_idx) else {
            return true;
        };
        let ws_id = ws.id();
        let Some(mut removed) = monitors[mon_idx].nuri_scratchpads.pinned.take_window(window)
        else {
            return true;
        };
        removed.tile.stop_move_animations();
        monitors[new_idx].nuri_scratch_put_tile(removed, ws_id, activate.map_smart(|| false));
        true
    }

    /// Called from the hook of `Layout::add_window()` for a new window whose parent is pinned
    /// (`AddWindowTarget::NextTo`), so that a dialog never opens behind its pinned parent: a
    /// window that opens floating goes into the parent's layer, right above it; one that opens
    /// tiled (an `open-floating false` rule, or fullscreen or maximized from the start) opens
    /// on its parent's monitor as a window without a parent would, and the parent stays pinned.
    /// `nuri_scratch_configure_ws()` sizes the window for the same place.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn nuri_pinned_add_window(
        &mut self,
        window: W,
        target: AddWindowTarget<W>,
        width: Option<PresetSize>,
        height: Option<PresetSize>,
        is_full_width: bool,
        is_floating: bool,
        activate: ActivateWindow,
    ) -> Option<&Output> {
        let parent = match target {
            AddWindowTarget::NextTo(parent) => Some(parent),
            _ => None,
        };
        let output = self
            .nuri_pinned_iter()
            .find(|(_, ws)| parent.is_some_and(|parent| ws.has_window(parent)))
            .and_then(|(mon, _)| mon.map(|mon| mon.output.clone()));

        let opens_pinned = is_floating && window.pending_sizing_mode().is_normal();
        let ws = parent
            .filter(|_| opens_pinned)
            .and_then(|parent| Some((parent, self.nuri_pinned_ws_mut(parent)?)));
        let Some((parent, ws)) = ws else {
            let target = match &output {
                Some(output) => AddWindowTarget::Output(output),
                None => AddWindowTarget::Auto,
            };
            return self.add_window(
                window,
                target,
                width,
                height,
                is_full_width,
                is_floating,
                activate,
            );
        };

        // nuri(pinned): mirrors Layout::add_window()
        let scrolling_width = ws.resolve_scrolling_width(&window, width);
        let tile = ws.make_tile(window);
        ws.add_tile(
            tile,
            WorkspaceAddWindowTarget::NextTo(parent),
            activate,
            scrolling_width,
            is_full_width,
            true,
            None,
        );

        let output = output?;
        self.outputs().find(|o| **o == output)
    }

    /// Called from the hook of `Layout::interactive_move_begin()` for every move that begins:
    /// forgets the pinned window of the last one, and for a pinned window begins the move as
    /// upstream does for a window of a workspace, at zoom 1 (`None`: not pinned, upstream goes
    /// on). Refused in the overview and under a shown scratchpad.
    pub(super) fn nuri_pinned_move_begin(
        &mut self,
        window_id: &W::Id,
        output: &Output,
    ) -> Option<Option<Point<f64, Logical>>> {
        self.nuri_scratchpads.pinned.dragged = None;

        let mon = (self.nuri_monitors().iter()).find(|mon| mon.nuri_pinned_has_window(window_id));
        let Some(mon) = mon else {
            // Pinned without outputs: nothing to drag.
            return self.nuri_pinned_has_window(window_id).then_some(None);
        };
        if mon.output() != output
            || self.overview_progress.is_some()
            || mon.nuri_scratchpads.is_shown()
        {
            return Some(None);
        }
        let tile_pos = mon.nuri_pinned_tile_pos(window_id);
        if tile_pos.is_some() {
            self.nuri_scratchpads.pinned.dragged = Some(window_id.clone());
        }
        Some(tile_pos)
    }

    /// Called from the hook of `Layout::interactive_move_update()`: where the tile of a pinned
    /// window that starts to move is drawn, to animate it to the pointer.
    pub(super) fn nuri_pinned_tile_render_pos(
        &self,
        window: &W::Id,
        output: &Output,
    ) -> Option<(Point<f64, Logical>, f64)> {
        let mon = (self.nuri_monitors().iter()).find(|mon| mon.output() == output)?;
        Some((mon.nuri_pinned_tile_pos(window)?, 1.))
    }

    /// Called from the hook of `Layout::interactive_move_end()`, after a shown scratchpad had
    /// its turn (a window dropped into one joins it, unpinned): the drop of a window that was
    /// dragged out of a pinned layer puts it into the pinned layer of the monitor it is dropped
    /// on. If it was un-floated on the way it drops as any tiled window does, unpinned. Gives
    /// the move back if it is not its business.
    pub(super) fn nuri_pinned_move_end(
        &mut self,
        move_: InteractiveMoveData<W>,
    ) -> Option<InteractiveMoveData<W>> {
        let dragged = self.nuri_scratchpads.pinned.dragged.take();
        let win = move_.tile.window();
        let was_pinned = dragged.as_ref() == Some(win.id());
        if !was_pinned || !move_.is_floating || !win.pending_sizing_mode().is_normal() {
            return Some(move_);
        }

        match &mut self.monitor_set {
            MonitorSet::Normal {
                monitors,
                active_monitor_idx,
                ..
            } => {
                let mon_idx = (monitors.iter())
                    .position(|mon| mon.output == move_.output)
                    .unwrap_or(*active_monitor_idx);
                monitors[mon_idx].nuri_pinned_drop(move_);
            }
            MonitorSet::NoOutputs { .. } => {
                let removed = RemovedTile {
                    tile: move_.tile,
                    width: move_.width,
                    is_full_width: move_.is_full_width,
                    is_floating: true,
                };
                add_floating(self.nuri_pinned_ensure_no_outputs(), removed);
            }
        }
        None
    }

    /// For `Layout::nuri_workspaces()` (`src/input/move_grab.rs`): the pinned layers, each with
    /// the index of its monitor's active workspace.
    pub(super) fn nuri_pinned_workspaces(
        &self,
    ) -> impl Iterator<Item = (Option<&Monitor<W>>, usize, &Workspace<W>)> + '_ {
        self.nuri_monitors()
            .iter()
            .filter_map(|mon| Some((Some(mon), mon.active_workspace_idx(), mon.nuri_pinned()?)))
    }
}
