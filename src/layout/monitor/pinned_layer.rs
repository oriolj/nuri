//! nuri(pinned): a monitor's pinned layer on screen, drawing and hit-testing. See
//! `src/layout/pinned.rs`.
//!
//! The pinned windows are drawn at the output's origin at zoom 1, whatever the workspaces do:
//! they stand still through a workspace switch, a touchpad swipe, horizontal scrolling and the
//! overview. In `Monitor::render_workspaces()` they come right after the scratchpads and their
//! dim backdrop (the first element pushed is the topmost), so they are above every workspace
//! window, a fullscreen one included, and under a shown scratchpad.
//!
//! Hit-testing follows the same order: a shown scratchpad owns the whole output, then a pinned
//! window that is really under the position, then the workspaces.

use smithay::backend::renderer::element::utils::{
    Relocate, RelocateRenderElement, RescaleRenderElement,
};
use smithay::utils::{Logical, Point};

use super::super::{InteractiveMoveData, LayoutElement};
use super::scratchpad_overlay::{nuri_drop_floating, nuri_no_crop};
use super::{Monitor, MonitorRenderElement};
use crate::layout::{ActivateWindow, HitType};
use crate::render_helpers::renderer::NiriRenderer;
use crate::render_helpers::RenderCtx;
use crate::utils::ResizeEdge;

/// Which of a monitor's focus rings are drawn, see `Monitor::nuri_focus_rings()`.
pub(in crate::layout) struct FocusRings {
    /// The focused pinned window's.
    pub pinned: bool,
    /// The one of the workspaces' focused window (and of a shown scratchpad's).
    pub workspaces: bool,
}

impl<W: LayoutElement> Monitor<W> {
    /// Who draws the focus ring, given the `focus_ring` that `Monitor::render_workspaces()` is
    /// called with: at most one window per monitor, as upstream. The pinned layer's active
    /// window only while the layer has the keyboard focus (a floating-only workspace always
    /// calls its floating space active, so it would draw a ring in the inactive colour for
    /// good), and then the window of the workspace under it does not. Under a shown scratchpad
    /// the layer never has the focus, so the workspace there is drawn as without the layer.
    pub(in crate::layout) fn nuri_focus_rings(&self, focus_ring: bool) -> FocusRings {
        let pinned = focus_ring && self.nuri_pinned_focused();
        FocusRings {
            pinned,
            workspaces: focus_ring && !pinned,
        }
    }

    /// Called from the hook of `Monitor::render_workspaces()` after the scratchpads: the pinned
    /// windows, topmost first. Also while the layer has no window left, for the close animation
    /// of the last one.
    pub(super) fn nuri_render_pinned<R: NiriRenderer>(
        &self,
        mut ctx: RenderCtx<R>,
        focus_ring: bool,
        push: &mut dyn FnMut(MonitorRenderElement<R>),
    ) {
        let Some(ws) = self.nuri_pinned() else {
            return;
        };

        // Drawn as a scratchpad's windows are, at the output's origin and uncropped. (The layer
        // has no scrolling column, and the insert hint never names it.)
        let loc = Point::from((0., 0.));
        let crop = nuri_no_crop();
        self.nuri_render_scratchpad_contents(ctx.r(), ws, loc, focus_ring, crop, &mut |elem| {
            let elem = RescaleRenderElement::from_element(elem, Point::from((0, 0)), 1.);
            push(RelocateRenderElement::from_element(
                elem,
                Point::from((0, 0)),
                Relocate::Relative,
            ));
        });
    }

    /// Called from the hook of `Monitor::window_under()` when no scratchpad is shown: the pinned
    /// window under the position. Only a real hit counts; anywhere else the workspaces are next.
    /// In the overview a hit activates the window and sends it no input, as for the windows of
    /// the workspaces there.
    pub(super) fn nuri_pinned_window_under(
        &self,
        pos_within_output: Point<f64, Logical>,
    ) -> Option<(&W, HitType)> {
        let (win, hit) = self.nuri_pinned()?.window_under(pos_within_output)?;
        if self.overview_progress.is_some() {
            Some((win, hit.to_activate()))
        } else {
            Some((win, hit))
        }
    }

    /// Called from the hook of `Monitor::resize_edges_under()` when no scratchpad is shown
    /// (upstream returns before it in the overview): with a pinned window under the position,
    /// its resize edges, and none of the window behind it.
    pub(super) fn nuri_pinned_resize_edges_under(
        &self,
        pos_within_output: Point<f64, Logical>,
    ) -> Option<Option<ResizeEdge>> {
        let edges = self.nuri_pinned()?.resize_edges_under(pos_within_output)?;
        Some(Some(edges))
    }

    /// Where a pinned window's tile is drawn on this output.
    pub(in crate::layout) fn nuri_pinned_tile_pos(
        &self,
        window: &W::Id,
    ) -> Option<Point<f64, Logical>> {
        let (_, tile_pos, _) = self
            .nuri_pinned()?
            .tiles_with_render_positions()
            .find(|(tile, _, _)| tile.window().id() == window)?;
        Some(tile_pos)
    }

    /// The drop of a window that was dragged out of a pinned layer and still floats: into this
    /// monitor's pinned layer, where it was dropped (the floating space keeps it on screen).
    /// Returns whether the layer took the keyboard focus.
    pub(in crate::layout) fn nuri_pinned_drop(&mut self, move_: InteractiveMoveData<W>) -> bool {
        let win_id = move_.tile.window().id().clone();
        // At zoom 1, as the layer is drawn: where the pointer holds the window at full size,
        // also when the overview opened during the drag and the window is dragged zoomed out.
        let tile_render_loc = move_.tile_render_location(1.);

        let ws = self.nuri_pinned_ensure();
        nuri_drop_floating(ws, move_, tile_render_loc, ActivateWindow::No);

        // The dropped window is the focused one, as upstream's is (not in the overview).
        ws.activate_window(&win_id);
        self.nuri_pinned_take_focus()
    }
}
