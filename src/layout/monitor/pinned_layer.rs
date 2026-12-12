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
    CropRenderElement, Relocate, RelocateRenderElement, RescaleRenderElement,
};
use smithay::utils::{Logical, Point, Rectangle, Size};

use super::super::{InteractiveMoveData, LayoutElement};
use super::{Monitor, MonitorInnerRenderElement, MonitorRenderElement};
use crate::layout::workspace::WorkspaceAddWindowTarget;
use crate::layout::{ActivateWindow, HitType, RenderLayer};
use crate::render_helpers::renderer::NiriRenderer;
use crate::render_helpers::xray::XrayPos;
use crate::render_helpers::RenderCtx;
use crate::utils::ResizeEdge;

impl<W: LayoutElement> Monitor<W> {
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

        // nuri(pinned): mirrors the floating passes of Monitor::render_workspaces(), at zoom 1
        let scale = self.scale.fractional_scale();
        // Like the workspaces when they are not switching: no crop.
        let crop = Rectangle::new(
            Point::from((-i32::MAX / 2, -i32::MAX / 2)),
            Size::from((i32::MAX, i32::MAX)),
        );
        let xray_pos = XrayPos::default();

        macro_rules! push {
            () => {{
                &mut |elem| {
                    let elem = CropRenderElement::from_element(elem, scale, crop);
                    if let Some(elem) = elem {
                        let elem = MonitorInnerRenderElement::from(elem);
                        let elem =
                            RescaleRenderElement::from_element(elem, Point::from((0, 0)), 1.);
                        push(RelocateRenderElement::from_element(
                            elem,
                            Point::from((0, 0)),
                            Relocate::Relative,
                        ));
                    }
                }
            }};
        }

        let moving = RenderLayer::MovingBetweenWorkspaces;
        ws.render_floating(ctx.r(), xray_pos, focus_ring, moving, push!());
        ws.render_floating(ctx.r(), xray_pos, focus_ring, RenderLayer::Normal, push!());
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
        let ws = self.nuri_pinned()?;
        ws.window_under(pos_within_output)?;
        Some(ws.resize_edges_under(pos_within_output))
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
    pub(in crate::layout) fn nuri_pinned_drop(&mut self, move_: InteractiveMoveData<W>) {
        // nuri(pinned): mirrors the floating branch of Layout::interactive_move_end()
        let zoom = self.overview_zoom();
        let win_id = move_.tile.window().id().clone();
        let tile_render_loc = move_.tile_render_location(zoom);

        let ws = self.nuri_pinned_ensure();
        let mut tile = move_.tile;
        tile.floating_pos = Some(ws.floating_logical_to_size_frac(tile_render_loc));

        // Take into account any window resizing that took place during the move.
        if let Some(size) = tile.window().expected_size() {
            tile.floating_window_size = Some(size);
        }

        ws.add_tile(
            tile,
            WorkspaceAddWindowTarget::Auto,
            ActivateWindow::No,
            move_.width,
            move_.is_full_width,
            true,
            None,
        );

        // Animate from where it was dropped, if the floating space had to move it.
        if let Some((tile, tile_offset)) = ws
            .tiles_with_render_positions_mut(false)
            .find(|(tile, _)| tile.window().id() == &win_id)
        {
            tile.animate_move_from(tile_render_loc - tile_offset);
        }

        // The dropped window is the focused one, as upstream's is (not in the overview).
        ws.activate_window(&win_id);
        self.nuri_pinned_take_focus();
    }
}
