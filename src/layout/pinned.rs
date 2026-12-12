//! nuri(pinned): pinned floating windows, visible on every workspace of their monitor (niri issue
//! #932: picture-in-picture, a notes window).
//!
//! Each monitor has one pinned layer: a floating-only [`Workspace`] that is not in any workspace
//! list and is drawn above the monitor's workspaces at zoom 1, whatever they do (switching,
//! scrolling, the overview). It is created at the first pin on that monitor, or at once when the
//! config has an `open-pinned true` rule, and kept from then on, empty or not, so that the close
//! animation of its last window still has a place to run.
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
//! Keyboard focus: each layer remembers whether it has the keyboard, as the id of the workspace
//! it took it over (`Pinned::focus`). The layer has the focus while that workspace is still its
//! monitor's active one, no scratchpad is shown and the layer has a window
//! (`Monitor::nuri_pinned_focused()`), so a workspace switch by any path takes the focus back
//! to the workspaces without a hook. While it has it, `Monitor::active_workspace()` and
//! `active_window()` answer with the layer, as they do for a shown scratchpad, so every
//! focused-window action acts on the focused pinned window, and the workspace under it is
//! refreshed and drawn as inactive: one active ring, one activated window on screen. The
//! callers that mean the workspace and not the focused window are listed in NIRI_NOTES.md
//! § Stage 2.
//!
//! In: pinning the focused window, activating a pinned window (a click, focus-follows-mouse,
//! Alt-Tab, `focus-window`), `focus-floating` and `switch-focus-between-floating-and-tiling`
//! on a workspace without floating windows. Out: a workspace switch that is carried out,
//! activating a window of a workspace, a new window that takes the focus, a scratchpad shown,
//! the overview opening, the last pinned window leaving, `focus-tiling` and the switch action.
//!
//! The hooks that reach this module are listed in NIRI_NOTES.md § Pinned hook map.

use niri_config::PresetSize;
use smithay::output::Output;
use smithay::utils::{Logical, Point};

use super::monitor::Monitor;
use super::scratchpad::monitors_mut;
use super::scratchpad::Scratchpads;
use super::workspace::{Workspace, WorkspaceAddWindowTarget, WorkspaceId};
use super::{
    ActivateWindow, AddWindowTarget, InteractiveMoveData, InteractiveMoveState, Layout,
    LayoutElement, MonitorSet, RemovedTile,
};
use crate::utils::transaction::Transaction;
use crate::window::ResolvedWindowRules;

impl ResolvedWindowRules {
    /// The `open-pinned` window rule: whether the window opens pinned, if it opens neither
    /// fullscreen nor maximized. `open-in-scratchpad` wins over it.
    pub fn nuri_open_pinned(&self) -> bool {
        self.open_pinned == Some(true) && self.open_in_scratchpad.is_none()
    }

    /// Hook at the end of the rule resolution (`src/window/mod.rs`): a pinned window is a
    /// floating one, whatever `open-floating` says, so that the first configure and the map
    /// both get `true` from `compute_open_floating()`.
    pub(crate) fn nuri_pinned_implies_floating(&mut self) {
        if self.nuri_open_pinned() {
            self.open_floating = Some(true);
        }
    }
}

/// Whether a window rule of the config opens windows pinned.
pub(super) fn config_opens_pinned(config: &niri_config::Config) -> bool {
    (config.window_rules.iter()).any(|rule| rule.open_pinned == Some(true))
}

/// The pinned layer of one monitor, or the pinned windows of the layout while there are no
/// outputs.
#[derive(Debug)]
pub struct Pinned<W: LayoutElement> {
    /// The floating-only workspace that holds the pinned windows: `None` until the
    /// first pin, or until the config has an `open-pinned true` rule.
    ws: Option<Workspace<W>>,
    /// In the layout's own holder only: the window that an interactive move took out of a
    /// pinned layer, so that the drop pins it again (set in
    /// `Layout::nuri_pinned_remove_window()`, reset when a move begins, read in
    /// `nuri_pinned_move_end()`). Upstream's `InteractiveMoveData` stays as it is.
    dragged: Option<W::Id>,
    /// In the layout's own holder only: a window rule of the config opens windows pinned
    /// (`config_opens_pinned()`), so every monitor has its layer from the start: the first
    /// configure of the first such window is sized for it (`Layout::nuri_pinned_rule_workspace()`).
    pub(super) by_rule: bool,
    /// On a monitor only: the workspace over which the layer took the keyboard focus. The layer
    /// has the focus while that is still the monitor's active workspace
    /// (`Scratchpads::pinned_focused()`); a stale id is dropped at the next refresh.
    focus: Option<WorkspaceId>,
}

impl<W: LayoutElement> Default for Pinned<W> {
    fn default() -> Self {
        Self {
            ws: None,
            dragged: None,
            by_rule: false,
            focus: None,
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
        let removed = ws.remove_tile(window, Transaction::new());
        self.window_left();
        Some(removed)
    }

    /// After a window left the layer: without a window it cannot have the focus.
    pub(super) fn window_left(&mut self) {
        if !self.ws.as_ref().is_some_and(|ws| ws.has_windows()) {
            self.focus = None;
        }
    }

    /// Like `Monitor::update_render_elements()` for a workspace. `is_active`: the layer has the
    /// keyboard focus on the active monitor, so its focused window draws the active ring.
    pub(super) fn update_render_elements(&mut self, is_active: bool) {
        if let Some(ws) = &mut self.ws {
            ws.update_render_elements(is_active, super::RenderLayer::MovingBetweenWorkspaces);
            ws.update_render_elements(is_active, super::RenderLayer::Normal);
        }
    }

    /// Like `Layout::refresh()` for a workspace. `is_active`: the layer has the keyboard focus
    /// on the active monitor, so its focused window is the activated one.
    pub(super) fn refresh(&mut self, is_active: bool, ongoing_scrolling_dnd: Option<bool>) {
        let Some(ws) = &mut self.ws else {
            return;
        };
        ws.refresh(is_active, is_active);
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

/// Who draws as active on a monitor's off-list side (`Monitor::nuri_split_active()`).
#[derive(Debug, Clone, Copy)]
pub(super) struct OffListActive {
    /// The monitor is the active one: its shown scratchpad draws as active.
    pub scratchpad: bool,
    /// The pinned layer has the keyboard focus on the active monitor.
    pub pinned: bool,
}

impl<W: LayoutElement> Scratchpads<W> {
    /// Whether the pinned layer has the keyboard focus, `active` being the id of the monitor's
    /// active workspace: a shown scratchpad comes first, and the focus the layer took over
    /// another workspace is gone.
    pub(super) fn pinned_focused(&self, active: WorkspaceId) -> bool {
        let has_windows = (self.pinned.ws.as_ref()).is_some_and(|ws| ws.has_windows());
        !self.is_shown() && self.pinned.focus == Some(active) && has_windows
    }

    /// Hook of `Monitor::active_workspace()`, with the id of the monitor's active workspace:
    /// the workspace that the focused window is in when it is not that one, a shown scratchpad
    /// or the pinned layer with the keyboard focus.
    pub(super) fn focus_mut(&mut self, active: WorkspaceId) -> Option<&mut Workspace<W>> {
        if self.pinned_focused(active) {
            return self.pinned.ws.as_mut();
        }
        self.shown_mut()
    }

    /// Hook of `Monitor::activate_workspace_with_anim_config()`: a workspace switch that is
    /// carried out hides the shown scratchpad and takes the focus from the pinned layer, also
    /// when it is to the workspace that is already active (activating a window of it, a new
    /// window that takes the focus, `focus-workspace` with its own index). A swipe that only
    /// begins hides the scratchpad and leaves the pinned layer its focus (`hide()`), since it
    /// may settle back.
    pub(super) fn hide_for_switch(&mut self) {
        self.hide();
        self.pinned.focus = None;
    }

    /// Hook of `Layout::refresh()` for workspace `ws` of a monitor: under a shown scratchpad
    /// the workspace is not focused; under a pinned layer that has the keyboard focus it is not
    /// active either, so its window is not the activated one.
    pub(super) fn refresh_flags(
        &self,
        is_active: bool,
        is_focused: bool,
        ws: WorkspaceId,
    ) -> (bool, bool) {
        if self.pinned_focused(ws) {
            return (false, false);
        }
        (is_active, is_focused && !self.is_shown())
    }

    /// Hook of `Monitor::workspace_switch_gesture_end()`, with the id of the workspace that is
    /// now the active one, and at every refresh: the focus the layer took over a workspace
    /// that is no longer the active one is gone for good, so that coming back to that
    /// workspace does not bring it back.
    pub(super) fn pinned_drop_stale_focus(&mut self, active: WorkspaceId) {
        if !self.pinned_focused(active) {
            self.pinned.focus = None;
        }
    }

    /// The pinned layer loses the keyboard focus.
    pub(super) fn pinned_unfocus(&mut self) {
        self.pinned.focus = None;
    }
}

impl<W: LayoutElement> Monitor<W> {
    /// This monitor's pinned layer, once a window has been pinned here.
    pub fn nuri_pinned(&self) -> Option<&Workspace<W>> {
        self.nuri_scratchpads.pinned.workspace()
    }

    /// Whether this monitor's pinned layer has the keyboard focus (of this monitor: the window
    /// that is focused when the monitor is the active one).
    pub fn nuri_pinned_focused(&self) -> bool {
        let active = self.workspaces[self.active_workspace_idx].id();
        self.nuri_scratchpads.pinned_focused(active)
    }

    /// The focused pinned window, if the layer has the keyboard focus.
    pub(super) fn nuri_pinned_focused_window(&self) -> Option<&W> {
        if !self.nuri_pinned_focused() {
            return None;
        }
        self.nuri_pinned()?.active_window()
    }

    /// The workspace the focused window is in: a shown scratchpad, the pinned layer with the
    /// keyboard focus, or the active workspace. What `Monitor::active_workspace()` answers,
    /// by shared reference, for `Monitor::active_window()` and
    /// `active_window_visual_rectangle()`. Where a new window opens is
    /// `nuri_active_workspace_ref()`, which never answers the pinned layer.
    pub fn nuri_focus_workspace_ref(&self) -> &Workspace<W> {
        match self.nuri_pinned().filter(|_| self.nuri_pinned_focused()) {
            Some(ws) => ws,
            None => self.nuri_active_workspace_ref(),
        }
    }

    /// Hook at the start of `Monitor::update_render_elements()`, given whether the monitor is
    /// the active one: whether its workspaces draw as active (focus ring and border colors, the
    /// shadow's color), and who does off the workspace lists. Only one of the three: the one
    /// whose window has the keyboard focus. Otherwise the focused window of the workspace under
    /// a shown scratchpad or a focused pinned window would keep its active ring, a second one
    /// on screen.
    ///
    /// Drawing only: which window is activated for its client is `Workspace::refresh()`'s
    /// business (`Scratchpads::refresh()` and the hook in `Layout::refresh()`).
    pub(super) fn nuri_split_active(&self, is_active: bool) -> (bool, OffListActive) {
        let pinned = is_active && self.nuri_pinned_focused();
        let workspaces = is_active && !pinned && !self.nuri_scratchpads.is_shown();
        let off_list = OffListActive {
            scratchpad: is_active,
            pinned,
        };
        (workspaces, off_list)
    }

    /// At every refresh: see `Scratchpads::pinned_drop_stale_focus()`.
    pub(super) fn nuri_pinned_drop_stale_focus(&mut self) {
        let active = self.workspaces[self.active_workspace_idx].id();
        self.nuri_scratchpads.pinned_drop_stale_focus(active);
    }

    /// Gives the keyboard focus (of this monitor) to the pinned layer, on its focused window.
    /// A shown scratchpad hides. Not in the overview, which belongs to the workspaces, and not
    /// without a pinned window. Returns whether the layer has the focus.
    pub(super) fn nuri_pinned_take_focus(&mut self) -> bool {
        if self.overview_open || !self.nuri_pinned().is_some_and(|ws| ws.has_windows()) {
            return false;
        }
        self.nuri_scratchpads.hide();
        let active = self.workspaces[self.active_workspace_idx].id();
        self.nuri_scratchpads.pinned.focus = Some(active);
        true
    }

    /// Hook of `Layout::add_window()` after the window `id` was added to this monitor: a new
    /// window that takes the focus on the active workspace takes it from the pinned layer.
    /// (One that also switches the workspace did so in `activate_workspace()`; a "smart"
    /// activation does not go through there.) A window that opens without the focus leaves it
    /// where it is.
    pub(super) fn nuri_pinned_window_added(&mut self, id: &W::Id, activate: ActivateWindow) {
        if matches!(activate, ActivateWindow::No) {
            return;
        }
        let ws = &self.workspaces[self.active_workspace_idx];
        if ws.active_window().is_some_and(|win| win.id() == id) {
            self.nuri_scratchpads.pinned_unfocus();
        }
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

    /// Called from the hook of `Layout::remove_window()`: takes a pinned window out of its
    /// layer (it closed, or an interactive move takes it).
    pub(super) fn nuri_pinned_remove_window(
        &mut self,
        window: &W::Id,
        transaction: Transaction,
    ) -> Option<RemovedTile<W>> {
        let on_monitors = monitors_mut(&mut self.monitor_set)
            .iter_mut()
            .map(|mon| &mut mon.nuri_scratchpads.pinned);
        let mut all = on_monitors.chain(std::iter::once(&mut self.nuri_scratchpads.pinned));
        let pinned = all.find(|pinned| pinned.has_window(window))?;
        let removed = pinned.ws.as_mut()?.remove_tile(window, transaction);
        pinned.window_left();
        // If a drag takes it (`Layout::interactive_move_update()`), its drop pins it again.
        // Recorded here and not when the move begins: until the first pointer motion the
        // window is still in its layer, and an action can unpin it. Not while a window is
        // being dragged: that one is in no layer, so this is another pinned window that
        // closes. One that closes before the drag takes its window is overwritten then, and
        // any other record is reset when the next move begins.
        if !matches!(self.interactive_move, Some(InteractiveMoveState::Moving(_))) {
            self.nuri_scratchpads.pinned.dragged = Some(window.clone());
        }
        Some(removed)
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
        mon.nuri_scratchpads.pinned.focus = None;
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

    /// With an `open-pinned` rule in the config, every monitor has its pinned layer. Called
    /// when the config changes and when the outputs do.
    pub(super) fn nuri_pinned_ensure_for_rule(&mut self) {
        if self.nuri_scratchpads.pinned.by_rule {
            for mon in monitors_mut(&mut self.monitor_set) {
                mon.nuri_pinned_ensure();
            }
        }
    }

    /// The `open-pinned` window rule at a new window's configure
    /// (`nuri_scratch_configure_ws()`): the pinned layer it will open in, to size it for.
    /// `normal`: the window will be neither fullscreen nor maximized. `output`: where it was
    /// configured to open (a rule's `open-on-output`, or the active monitor at the time).
    pub(super) fn nuri_pinned_rule_workspace(
        &self,
        rules: &ResolvedWindowRules,
        normal: bool,
        output: Option<&Output>,
    ) -> Option<&Workspace<W>> {
        if !rules.nuri_open_pinned() || !normal {
            return None;
        }
        self.monitor_for_output(output?)?.nuri_pinned()
    }

    /// The `open-pinned` window rule when the window is mapped (`nuri_rule_target()`): the id
    /// of the pinned layer it opens in, for `AddWindowTarget::Workspace`; the layer of
    /// `output`, else of the active monitor, else the one that waits without outputs.
    /// `Layout::add_window()` then puts the window there (`nuri_pinned_add_window()`).
    pub fn nuri_pinned_rule_target(
        &mut self,
        rules: &ResolvedWindowRules,
        normal: bool,
        output: Option<&Output>,
    ) -> Option<WorkspaceId> {
        if !rules.nuri_open_pinned() || !normal {
            return None;
        }
        if matches!(self.monitor_set, MonitorSet::NoOutputs { .. }) {
            return Some(self.nuri_pinned_ensure_no_outputs().id());
        }
        let MonitorSet::Normal {
            monitors,
            active_monitor_idx,
            ..
        } = &mut self.monitor_set
        else {
            return None;
        };
        let mon_idx = output
            .and_then(|output| monitors.iter().position(|mon| mon.output == *output))
            .unwrap_or(*active_monitor_idx);
        Some(monitors[mon_idx].nuri_pinned_ensure().id())
    }

    /// A new window that the `open-pinned` rule sent to the pinned layer with this workspace
    /// id (`nuri_pinned_rule_target()`).
    ///
    /// Who gets the keyboard focus, as upstream decides for a window that opens on a
    /// workspace: with `Yes` (`open-focused true`, an activation token) the new window, and
    /// its monitor becomes the active one; with `Smart` the new window, unless a scratchpad is
    /// shown over it or the workspace's focused window is fullscreen (a video that pops up
    /// over a fullscreen window does not take the keyboard from it); with `No`
    /// (`open-focused false`) nothing changes. In the overview the layer never takes the
    /// focus.
    fn nuri_pinned_add_by_rule(
        &mut self,
        window: W,
        layer: WorkspaceId,
        width: Option<PresetSize>,
        activate: ActivateWindow,
    ) -> Option<&Output> {
        if matches!(self.monitor_set, MonitorSet::NoOutputs { .. }) {
            // Without outputs it waits with the other pinned windows.
            let ws = self.nuri_pinned_ensure_no_outputs();
            let scrolling_width = ws.resolve_scrolling_width(&window, width);
            let tile = ws.make_tile(window);
            let target = WorkspaceAddWindowTarget::Auto;
            ws.add_tile(tile, target, activate, scrolling_width, false, true, None);
            return None;
        }
        let MonitorSet::Normal {
            monitors,
            active_monitor_idx,
            ..
        } = &mut self.monitor_set
        else {
            return None;
        };
        let mon_idx = monitors
            .iter()
            .position(|mon| mon.nuri_pinned().is_some_and(|ws| ws.id() == layer))
            .unwrap_or(*active_monitor_idx);
        let mon = &mut monitors[mon_idx];

        let takes_focus = activate.map_smart(|| {
            let ws = mon.active_workspace_ref();
            !mon.nuri_scratchpads.is_shown() && !ws.is_active_pending_fullscreen()
        });
        let activate_in_layer = if takes_focus {
            ActivateWindow::Yes
        } else {
            ActivateWindow::No
        };

        // nuri(pinned): mirrors Layout::add_window()
        let ws = mon.nuri_pinned_ensure();
        let scrolling_width = ws.resolve_scrolling_width(&window, width);
        let tile = ws.make_tile(window);
        let target = WorkspaceAddWindowTarget::Auto;
        ws.add_tile(tile, target, activate_in_layer, scrolling_width, false, true, None);

        let focused = takes_focus && mon.nuri_pinned_take_focus();
        if focused && matches!(activate, ActivateWindow::Yes) {
            *active_monitor_idx = mon_idx;
        }
        Some(&monitors[mon_idx].output)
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

            assert!(
                !ws.has_windows() || ws.floating_is_active(),
                "the pinned layer's focused window is a floating one"
            );

            match mon {
                Some(mon) => {
                    if mon.nuri_scratchpads.pinned.focus.is_some() {
                        assert!(ws.has_windows(), "an empty pinned layer has no focus");
                        assert!(
                            !mon.nuri_scratchpads.is_shown(),
                            "under a shown scratchpad the pinned layer has no focus"
                        );
                        assert!(!mon.overview_open, "in the overview it has none either");
                        // Not asserted: that it was taken over the workspace that is still
                        // the active one. Upstream changes the active workspace in places
                        // without a hook (a named workspace going to its own output when
                        // that connects, for one); the stale focus counts for nothing
                        // (`Scratchpads::pinned_focused()`) and the next refresh drops it.
                    }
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
        assert!(
            self.nuri_scratchpads.pinned.focus.is_none(),
            "the pinned windows waiting without outputs have no focus"
        );
        for mon in self.nuri_monitors() {
            if mon.nuri_pinned().is_none() {
                assert!(mon.nuri_scratchpads.pinned.focus.is_none());
            }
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
    /// Called from the hook of `Monitor::move_to_workspace()`: a pinned window (by id, or the
    /// focused one of the layer that has the keyboard focus) is unpinned and moved to workspace
    /// `idx` of this monitor. Returns whether the window was pinned here.
    pub(super) fn nuri_pinned_move_to_workspace(
        &mut self,
        window: &W::Id,
        idx: usize,
        activate: ActivateWindow,
    ) -> bool {
        let was_focused = (self.nuri_pinned_focused_window()).is_some_and(|win| win.id() == window);
        let Some(mut removed) = self.nuri_scratchpads.pinned.take_window(window) else {
            return false;
        };
        // Placed as a new window, like one moved out of a scratchpad.
        removed.tile.stop_move_animations();

        let new_idx = idx.min(self.workspaces.len() - 1);
        let new_id = self.workspaces[new_idx].id();
        // The focus follows the focused window, as upstream's does.
        self.nuri_scratch_put_tile(removed, new_id, activate.map_smart(|| was_focused));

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
    /// The focused window stays focused when it is pinned: its layer takes the keyboard focus.
    /// Another window, pinned by id, leaves the focus where it is.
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

        // Float it where toggle-window-floating would. (Nothing to forget for
        // nuri(fullscreen-restore): its record is on the column of a fullscreen or maximized
        // window, which is refused above.)
        ws.set_window_floating(Some(id), true);
        if !ws.is_floating(id) {
            return false;
        }

        let mon_idx = (self.nuri_monitors().iter())
            .position(|mon| mon.workspaces.iter().any(|ws| ws.has_window(id)));
        // Of its own monitor, the active one or not: a monitor's focus is its own.
        let was_focused = mon_idx.is_some_and(|idx| {
            let focused = self.nuri_monitors()[idx].active_window();
            focused.is_some_and(|win| win.id() == id)
        });
        let Some(removed) = self.remove_window(id, Transaction::new()) else {
            return false;
        };
        let Some(idx) = mon_idx else {
            add_floating(self.nuri_pinned_ensure_no_outputs(), removed);
            return true;
        };
        let mon = &mut monitors_mut(&mut self.monitor_set)[idx];
        add_floating(mon.nuri_pinned_ensure(), removed);
        if was_focused {
            mon.nuri_pinned_ensure().activate_window(id);
            mon.nuri_pinned_take_focus();
        }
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

    /// Hook of the `Layout` functions that can tile a window (`toggle_window_floating()`,
    /// `set_window_floating()`, `set_fullscreen()`, `toggle_fullscreen()`, `set_maximized()`,
    /// `toggle_maximized()`), called first: a pinned window that the request would tile (the
    /// given one, or without an id the focused pinned window) leaves its layer for the active
    /// workspace, where upstream then carries the request out. The focused pinned window stays
    /// focused there, so a request without an id finds it. The pinned layer never gets a
    /// scrolling column.
    pub(super) fn nuri_pinned_before_tiling(&mut self, window: Option<&W::Id>, tiles: bool) {
        if !tiles {
            return;
        }
        match window {
            Some(window) => {
                let was_focused = (self.nuri_monitors().iter())
                    .filter_map(|mon| mon.nuri_pinned_focused_window())
                    .any(|win| win.id() == window);
                self.nuri_pinned_unpin(window, was_focused);
            }
            None => {
                let focused = (self.active_monitor_ref())
                    .and_then(|mon| mon.nuri_pinned_focused_window())
                    .map(|win| win.id().clone());
                if let Some(window) = focused {
                    self.nuri_pinned_unpin(&window, true);
                }
            }
        }
    }

    /// Called from the hook of `Layout::activate_window()` and
    /// `activate_window_without_raising()` (a click or a tap, focus-follows-mouse, Alt-Tab,
    /// `focus-window`, an activation token): a pinned window becomes the focused window of its
    /// layer, the layer takes the keyboard focus and its monitor becomes the active one. The
    /// workspace under it stays the active workspace, and a scratchpad shown there hides. In
    /// the overview the window only comes to the top. Returns whether the window is pinned.
    pub(super) fn nuri_pinned_activate_window(&mut self, window: &W::Id, raise: bool) -> bool {
        if !self.nuri_pinned_has_window(window) {
            return false;
        }
        let MonitorSet::Normal {
            monitors,
            active_monitor_idx,
            ..
        } = &mut self.monitor_set
        else {
            return true;
        };
        let Some(mon_idx) = (monitors.iter()).position(|mon| mon.nuri_pinned_has_window(window))
        else {
            return true;
        };
        let mon = &mut monitors[mon_idx];
        let Some(ws) = mon.nuri_scratchpads.pinned.workspace_mut() else {
            return true;
        };
        if raise {
            ws.activate_window(window);
        } else if !mon.overview_open {
            ws.activate_window_without_raising(window);
        }
        if mon.nuri_pinned_take_focus() {
            *active_monitor_idx = mon_idx;
        }
        true
    }

    /// Called from the hook of `Layout::activate_window()` and
    /// `activate_window_without_raising()` for a window of a workspace: it takes the focus from
    /// the pinned layer of its monitor. Upstream switches to the window's workspace, which
    /// does that too, except in the middle of a swipe between that workspace and its neighbor.
    pub(super) fn nuri_pinned_unfocus_for(&mut self, window: &W::Id) {
        for mon in monitors_mut(&mut self.monitor_set) {
            if mon.workspaces.iter().any(|ws| ws.has_window(window)) {
                mon.nuri_scratchpads.pinned_unfocus();
            }
        }
    }

    /// Hook of `Layout::focus_floating()`, called first: on a workspace without a floating
    /// window to go to, the focus goes to the pinned layer instead (its focused window, the
    /// last one that had it). Upstream then finds the layer as the active workspace and has
    /// nothing left to do.
    pub(super) fn nuri_pinned_focus_floating(&mut self) {
        let Some(mon) = self.active_monitor() else {
            return;
        };
        if !mon.nuri_scratchpads.is_shown() && mon.nuri_focus_workspace_ref().floating().is_empty()
        {
            mon.nuri_pinned_take_focus();
        }
    }

    /// Hook of `Layout::focus_tiling()`, called first: the way out of the pinned layer. The
    /// focus goes back to the active workspace, where upstream then moves it to the tiled
    /// windows.
    pub(super) fn nuri_pinned_focus_tiling(&mut self) {
        if let Some(mon) = self.active_monitor() {
            mon.nuri_scratchpads.pinned_unfocus();
        }
    }

    /// Hook of `Layout::switch_focus_floating_tiling()`, called first: out of the pinned layer
    /// to the tiled windows of the active workspace, or into it from a workspace without a
    /// floating window. Upstream's own switch that follows then has nothing to do: the layer
    /// has no tiled window, and on the way out the workspace is first told to focus its
    /// floating windows, so that the switch lands on the tiled ones.
    pub(super) fn nuri_pinned_switch_focus(&mut self) {
        let Some(mon) = self.active_monitor() else {
            return;
        };
        if mon.nuri_scratchpads.is_shown() {
            return;
        }
        if mon.nuri_pinned_focused() {
            mon.nuri_scratchpads.pinned_unfocus();
            mon.active_workspace().focus_floating();
        } else if mon.nuri_focus_workspace_ref().floating().is_empty() {
            mon.nuri_pinned_take_focus();
        }
    }

    /// Called from the hook of `Layout::move_to_output()`: a pinned window (by id, or the
    /// focused pinned window) stays pinned on the monitor it moves to (`move-window-to-monitor`),
    /// or is unpinned onto workspace `target_ws_idx` there (`move-window-to-workspace` across
    /// monitors). The focus follows the focused window, as upstream's does. Returns whether
    /// the window is pinned.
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
        let MonitorSet::Normal {
            monitors,
            active_monitor_idx,
            ..
        } = &mut self.monitor_set
        else {
            return true;
        };
        let Some(mon_idx) = (monitors.iter()).position(|mon| mon.nuri_pinned_has_window(window))
        else {
            return true;
        };
        let Some(new_idx) = monitors.iter().position(|mon| &mon.output == output) else {
            return true;
        };
        let was_focused = mon_idx == *active_monitor_idx
            && (monitors[mon_idx].nuri_pinned_focused_window())
                .is_some_and(|win| win.id() == window);
        let activate = activate.map_smart(|| was_focused);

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
            let mon = &mut monitors[new_idx];
            add_floating(mon.nuri_pinned_ensure(), removed);
            if activate {
                mon.nuri_pinned_ensure().activate_window(window);
                if mon.nuri_pinned_take_focus() {
                    *active_monitor_idx = new_idx;
                }
            }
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
        monitors[new_idx].nuri_scratch_put_tile(removed, ws_id, activate);
        if activate {
            *active_monitor_idx = new_idx;
        }
        true
    }

    /// Called from the hook of `Layout::add_window()` for a new window whose parent is pinned
    /// (`AddWindowTarget::NextTo`), so that a dialog never opens behind its pinned parent: a
    /// window that opens floating goes into the parent's layer, right above it; one that opens
    /// tiled (an `open-floating false` rule, or fullscreen or maximized from the start) opens
    /// on its parent's monitor as a window without a parent would, and the parent stays pinned.
    /// `nuri_scratch_configure_ws()` sizes the window for the same place.
    ///
    /// And for a new window that the `open-pinned` rule sent to a pinned layer
    /// (`AddWindowTarget::Workspace` with the layer's id): `nuri_pinned_add_by_rule()`.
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
        let opens_pinned = is_floating && window.pending_sizing_mode().is_normal();
        let (parent, layer) = match target {
            AddWindowTarget::NextTo(parent) => (Some(parent), None),
            AddWindowTarget::Workspace(id) if opens_pinned => {
                return self.nuri_pinned_add_by_rule(window, id, width, activate);
            }
            // Not reached from the compositor, which sends only a window that opens floating
            // and neither fullscreen nor maximized here: it opens on the layer's monitor.
            AddWindowTarget::Workspace(id) => (None, Some(id)),
            _ => (None, None),
        };
        let output = self
            .nuri_pinned_iter()
            .find(|(_, ws)| {
                parent.is_some_and(|parent| ws.has_window(parent)) || Some(ws.id()) == layer
            })
            .and_then(|(mon, _)| mon.map(|mon| mon.output.clone()));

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
        Some(mon.nuri_pinned_tile_pos(window_id))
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
