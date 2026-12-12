//! nuri(scratchpad): the shown scratchpad as an overlay on its monitor: geometry, rendering with
//! the dim backdrop, hit-testing, the insert hint and dropping a dragged window into it.
//!
//! A child module of `monitor` so it can read the monitor's private fields (scale, view size,
//! insert hint element). The scratchpads themselves are in `src/layout/scratchpad.rs`; the hooks
//! in `monitor.rs` that call this module are listed in NIRI_NOTES.md § Scratchpad hook map.
//!
//! The overlay is drawn at zoom 1 over the whole output, above the monitor's workspaces and below
//! the top layer-shell layer (the bar; but see the slide below), like the workspaces themselves:
//! `render_workspaces()` pushes it first, and the first element pushed is the topmost. Its
//! geometry never moves: while
//! it fades in or out it is drawn through an offscreen buffer with the show alpha and a slight
//! zoom about the centre of its working area; shown and still, directly, with no offscreen pass.
//! The offscreen pass is cropped to the output: `ScrollingSpace::render()` does not cull columns
//! scrolled out of view, and a texture several columns wide can exceed the GL texture size limit.
//!
//! A scratchpad with `slide-from-top` (a drop-down console) slides down from above the screen
//! instead: drawn directly at full opacity and zoom 1, moved up by the show offset
//! (`Monitor::nuri_scratch_show_transform()`) and cropped to the output. Hit-testing follows
//! that offset while it slides in (`nuri_scratch_hit()`: windows, resize edges and the
//! backdrop); the insert hint, drops and the start of an interactive move use the place where it
//! ends up (`nuri_scratch_geo()`), like the fade.
//!
//! While it slides, in or out, its windows are drawn in front of the top layer-shell layer, so
//! that the console passes over the bar instead of coming out from under it
//! (`nuri_scratch_is_above_top_layer()`, drawn by `nuri_render_sliding()`, a hook in
//! `Niri::render_inner()`). The dim backdrop stays where it is, under the bar. Once it is in
//! place it is drawn with the workspaces again, as upstream orders them and as input is routed.

use anyhow::Context as _;
use smithay::backend::renderer::element::utils::{
    CropRenderElement, Relocate, RelocateRenderElement, RescaleRenderElement,
};
use smithay::backend::renderer::element::{Kind, RenderElementStates};
use smithay::utils::{Logical, Physical, Point, Rectangle, Scale, Size};

use super::super::scratchpad::{
    show_alpha, show_scale, show_slide_offset, ShowStyle, ShowTransform, VisibleScratchpad,
};
use super::super::{InteractiveMoveData, LayoutElement};
use super::{
    InsertHint, InsertHintRenderLoc, InsertPosition, InsertWorkspace, Monitor,
    MonitorInnerRenderElement, MonitorRenderElement,
};
#[cfg(test)]
use super::WorkspaceSwitch;
use crate::layout::scrolling::ScrollingSpaceRenderElement;
use crate::layout::tile::TileRenderElement;
use crate::layout::workspace::{Workspace, WorkspaceAddWindowTarget, WorkspaceRenderElement};
use crate::layout::{ActivateWindow, HitType, RenderLayer};
use crate::render_helpers::offscreen::{OffscreenBuffer, OffscreenData};
use crate::render_helpers::renderer::NiriRenderer;
use crate::render_helpers::solid_color::SolidColorRenderElement;
use crate::render_helpers::xray::XrayPos;
use crate::render_helpers::RenderCtx;
use crate::utils::ResizeEdge;

/// Crop bounds that crop nothing, as for the workspaces when they are not switching.
pub(super) fn nuri_no_crop() -> Rectangle<i32, Physical> {
    Rectangle::new(
        Point::from((-i32::MAX / 2, -i32::MAX / 2)),
        Size::from((i32::MAX, i32::MAX)),
    )
}

impl<W: LayoutElement> Monitor<W> {
    /// How to draw a scratchpad on screen: the fade and zoom through the offscreen buffer, the
    /// slide from the top drawn directly, or as it is once it is shown and still.
    pub(in crate::layout) fn nuri_scratch_show_transform(
        &self,
        sp: &VisibleScratchpad<W>,
    ) -> ShowTransform {
        let mut rv = ShowTransform {
            offset_y: 0.,
            alpha: 1.,
            scale: 1.,
        };
        match sp.style {
            ShowStyle::Still => (),
            ShowStyle::Fade(_) => {
                rv.alpha = show_alpha(sp.progress);
                rv.scale = show_scale(sp.progress);
            }
            ShowStyle::Slide(distance) => {
                let scale = self.scale.fractional_scale();
                let offset = show_slide_offset(sp.progress, distance);
                rv.offset_y = (offset * scale).round() / scale;
            }
        }
        rv
    }

    /// Where a scratchpad is: the output's area, at zoom 1. It does not move while it fades in
    /// or out; the zoom of the animation is applied at render time only.
    pub(in crate::layout) fn nuri_scratch_geo(&self) -> Rectangle<f64, Logical> {
        Rectangle::from_size(self.workspace_size(1.))
    }

    /// The crop bounds of a scratchpad's offscreen pass, relative to its geometry: the output, so
    /// that the texture is never larger than the output whatever is scrolled out of view.
    pub(in crate::layout) fn nuri_scratch_offscreen_crop(&self) -> Rectangle<i32, Physical> {
        let scale = self.scale.fractional_scale();
        let size: Size<i32, Physical> =
            self.nuri_scratch_geo().size.to_physical_precise_ceil(scale);
        Rectangle::from_size(size)
    }

    /// The shown scratchpad and where it is.
    fn nuri_scratch_shown_geo(&self) -> Option<(&Workspace<W>, Rectangle<f64, Logical>)> {
        let sp = self.nuri_scratchpads.shown_visible()?;
        Some((sp.ws, self.nuri_scratch_geo()))
    }

    /// The shown scratchpad, where it is drawn at this moment, and the position within it, for
    /// hit-testing: its place, moved up by the slide's offset while one with `slide-from-top`
    /// slides in, so that a click lands on what is under the pointer. The same rounded offset as
    /// the render, and the same bound (`nuri_scratch_slide_crop()`): what is below the output's
    /// bottom edge when the scratchpad is in place is not drawn while it slides, so a position
    /// that falls there hits nothing of it (`None` for the position).
    #[allow(clippy::type_complexity)]
    fn nuri_scratch_hit(
        &self,
        pos_within_output: Point<f64, Logical>,
    ) -> Option<(&Workspace<W>, Point<f64, Logical>, Option<Point<f64, Logical>>)> {
        let sp = self.nuri_scratchpads.shown_visible()?;
        let mut geo = self.nuri_scratch_geo();
        geo.loc.y += self.nuri_scratch_show_transform(&sp).offset_y;
        let pos = pos_within_output - geo.loc;
        Some((sp.ws, geo.loc, (pos.y < geo.size.h).then_some(pos)))
    }

    /// The crop bounds of a scratchpad that is drawn directly (not through the fade's offscreen
    /// buffer), relative to its geometry, for the offset it is drawn at.
    ///
    /// Sliding: the rows that are on the output now (those from `-offset` on, the ones above are
    /// still above the screen) and that are on it when the scratchpad is in place (those above
    /// the output's height). Without the second bound a window taller than the output, whose
    /// lower part is never on screen, would show that part during the slide: the slide travels
    /// at most the output's height, so it would be on screen at the first frame and vanish at
    /// the last. Infinite horizontally, like the workspaces during a switch (see the HACK
    /// comment in `render_workspaces()`). Still: no crop.
    pub(in crate::layout) fn nuri_scratch_slide_crop(
        &self,
        sp: &VisibleScratchpad<W>,
    ) -> Rectangle<i32, Physical> {
        if !matches!(sp.style, ShowStyle::Slide(_)) {
            return nuri_no_crop();
        }
        let scale = self.scale.fractional_scale();
        let geo = self.nuri_scratch_geo();
        let offset = Point::from((0., self.nuri_scratch_show_transform(sp).offset_y));
        let loc_px: Point<i32, Physical> = (geo.loc + offset).to_physical_precise_round(scale);
        let size: Size<i32, Physical> = geo.size.to_physical_precise_ceil(scale);
        let top = -loc_px.y;
        let bottom = i32::min(top + size.h, size.h);
        Rectangle::new(
            Point::from((-i32::MAX / 2, top)),
            Size::from((i32::MAX, i32::max(bottom - top, 0))),
        )
    }

    /// Whether a scratchpad on screen is drawn in front of the top layer-shell layer (the bar)
    /// instead of with the workspaces: one with `slide-from-top`, while it slides in or out.
    ///
    /// Never when the workspaces themselves are drawn above the top layer (a fullscreen window):
    /// that render path has no top layer and does not call the hook that draws these.
    ///
    /// Never one that slides out while the shown scratchpad is drawn under the top layer (one
    /// that fades in, or is in place): the one on its way out would cover the one coming in.
    /// The shown one is the topmost, so the others are lifted only with it.
    ///
    /// Never while a window is dragged over this monitor (it has an insert hint then): the
    /// dragged window is drawn with the workspaces, under the top layer, and the insert hint
    /// belongs under it, so the scratchpad stays there with both.
    pub(in crate::layout) fn nuri_scratch_is_above_top_layer(
        &self,
        sp: &VisibleScratchpad<W>,
    ) -> bool {
        let slides = |sp: &VisibleScratchpad<W>| matches!(sp.style, ShowStyle::Slide(_));
        slides(sp)
            && !self.render_above_top_layer()
            && self.insert_hint.is_none()
            && self.nuri_scratchpads.shown_visible().is_none_or(|sp| slides(&sp))
    }

    /// Hook of `Monitor::render_workspaces()`: the scratchpads on screen, topmost first, then the
    /// dim backdrop over the workspaces. Without those drawn above the top layer. Returns the
    /// `focus_ring` for the workspaces, which do not draw one under a focused pinned window.
    pub(super) fn nuri_render_scratchpads<R: NiriRenderer>(
        &self,
        mut ctx: RenderCtx<R>,
        focus_ring: bool,
        push: &mut dyn FnMut(MonitorRenderElement<R>),
    ) -> bool {
        // nuri(pinned): then the pinned windows, under the dim backdrop and above the workspaces.
        self.nuri_render_scratchpads_and_backdrop(ctx.r(), focus_ring, push);
        let rings = self.nuri_focus_rings(focus_ring);
        self.nuri_render_pinned(ctx.r(), rings.pinned, push);
        rings.workspaces
    }

    fn nuri_render_scratchpads_and_backdrop<R: NiriRenderer>(
        &self,
        mut ctx: RenderCtx<R>,
        focus_ring: bool,
        push: &mut dyn FnMut(MonitorRenderElement<R>),
    ) {
        if !self.nuri_scratchpads.is_visible() {
            return;
        }

        self.nuri_render_scratchpads_pass(ctx.r(), focus_ring, false, push);

        // Nothing to dim with: a transparent `backdrop-color`, or the first frame of the fade.
        let alpha = self.nuri_scratchpads.backdrop_alpha();
        if alpha <= 0. {
            return;
        }

        // Like the tile's fullscreen backdrop: a fixed color, faded with the alpha argument, which
        // the damage tracker compares.
        let backdrop = SolidColorRenderElement::from_buffer(
            self.nuri_scratchpads.backdrop(),
            Point::from((0., 0.)),
            alpha,
            Kind::Unspecified,
        );
        let elem = MonitorInnerRenderElement::SolidColor(backdrop);
        let elem = RescaleRenderElement::from_element(elem, Point::from((0, 0)), 1.);
        push(RelocateRenderElement::from_element(
            elem,
            Point::from((0, 0)),
            Relocate::Relative,
        ));
    }

    /// Hook of `Niri::render_inner()`, between the top layer's pop-ups and its surfaces: the
    /// scratchpads that slide from the top, while they slide, so that they pass in front of the
    /// bar. Under the bar's pop-ups, the overlay layer and the built-in UI; the lock screen and
    /// the screenshot UI return before this hook.
    pub fn nuri_render_sliding<R: NiriRenderer>(
        &self,
        ctx: RenderCtx<R>,
        focus_ring: bool,
        push: &mut dyn FnMut(MonitorRenderElement<R>),
    ) {
        if !self.nuri_scratchpads.is_visible() {
            return;
        }
        self.nuri_render_scratchpads_pass(ctx, focus_ring, true, push);
    }

    /// The scratchpads on screen that are drawn above the top layer, or those that are not,
    /// topmost first.
    fn nuri_render_scratchpads_pass<R: NiriRenderer>(
        &self,
        mut ctx: RenderCtx<R>,
        focus_ring: bool,
        above_top_layer: bool,
        push: &mut dyn FnMut(MonitorRenderElement<R>),
    ) {
        let geo = self.nuri_scratch_geo();
        for sp in self.nuri_scratchpads.visible() {
            if self.nuri_scratch_is_above_top_layer(&sp) != above_top_layer {
                continue;
            }
            let transform = self.nuri_scratch_show_transform(&sp);

            // Fading in or out: through an offscreen buffer, so that it fades as one image. Shown
            // and still, or sliding from the top: drawn directly, as the workspaces are.
            if let ShowStyle::Fade(offscreen) = sp.style {
                let res = self.nuri_render_scratchpad_faded(
                    ctx.r(),
                    &sp,
                    offscreen,
                    geo,
                    transform,
                    focus_ring,
                );
                match res {
                    Ok(elem) => {
                        // `None`: nothing of it is on the output, so there is nothing to draw.
                        if let Some(elem) = elem {
                            push(elem);
                        }
                        continue;
                    }
                    Err(err) => warn!("error rendering the scratchpad to offscreen: {err:?}"),
                }
            }

            let scale = self.scale.fractional_scale();
            let loc = geo.loc + Point::from((0., transform.offset_y));
            let loc_px: Point<i32, Physical> = loc.to_physical_precise_round(scale);
            // Sliding: only what is on the output, now and in place.
            let crop = self.nuri_scratch_slide_crop(&sp);
            if crop.size.h <= 0 {
                continue;
            }
            self.nuri_render_scratchpad_contents(
                ctx.r(),
                sp.ws,
                loc,
                focus_ring,
                crop,
                &mut |elem| {
                    let elem = RescaleRenderElement::from_element(elem, Point::from((0, 0)), 1.);
                    push(RelocateRenderElement::from_element(
                        elem,
                        loc_px,
                        Relocate::Relative,
                    ));
                },
            );
        }
    }

    /// The elements of one scratchpad, relative to its geometry and cropped to `crop`: the same
    /// passes and order as `render_workspaces()`. `loc` is where on the output they are drawn.
    pub(super) fn nuri_render_scratchpad_contents<R: NiriRenderer>(
        &self,
        mut ctx: RenderCtx<R>,
        ws: &Workspace<W>,
        loc: Point<f64, Logical>,
        focus_ring: bool,
        crop: Rectangle<i32, Physical>,
        push: &mut dyn FnMut(MonitorInnerRenderElement<R>),
    ) {
        // nuri(scratchpad): mirrors the render passes of Monitor::render_workspaces()
        let scale = self.scale.fractional_scale();
        let xray_pos = XrayPos::new(loc, 1.);
        let insert_hint_render_loc = self
            .insert_hint_render_loc
            .filter(|_| !self.options.layout.insert_hint.off);

        macro_rules! push {
            () => {{
                &mut |elem| {
                    let elem = CropRenderElement::from_element(elem, scale, crop);
                    if let Some(elem) = elem {
                        push(MonitorInnerRenderElement::from(elem));
                    }
                }
            }};
        }

        let moving = RenderLayer::MovingBetweenWorkspaces;
        ws.render_floating(ctx.r(), xray_pos, focus_ring, moving, push!());
        ws.render_floating(ctx.r(), xray_pos, focus_ring, RenderLayer::Normal, push!());
        if let Some(loc) = insert_hint_render_loc {
            if loc.workspace == InsertWorkspace::Existing(ws.id()) {
                self.insert_hint_element
                    .render(ctx.renderer, loc.location, push!());
            }
        }
        ws.render_scrolling(ctx.r(), xray_pos, focus_ring, moving, push!());
        ws.render_scrolling(ctx.r(), xray_pos, focus_ring, RenderLayer::Normal, push!());
    }

    /// One scratchpad fading in or out: rendered to its offscreen buffer (only what is on the
    /// output), then drawn with the show alpha and scaled by the show zoom about the centre of
    /// its working area (like a window's open animation, `src/layout/opening_window.rs`). `None`
    /// when it has nothing on the output (an empty scratchpad): no offscreen pass.
    fn nuri_render_scratchpad_faded<R: NiriRenderer>(
        &self,
        mut ctx: RenderCtx<R>,
        sp: &VisibleScratchpad<W>,
        offscreen: &OffscreenBuffer,
        geo: Rectangle<f64, Logical>,
        transform: ShowTransform,
        focus_ring: bool,
    ) -> anyhow::Result<Option<MonitorRenderElement<R>>> {
        // nuri(scratchpad): mirrors the alpha animation path of Tile::render()
        let scale = Scale::from(self.scale.fractional_scale());

        let mut gles = ctx.as_gles();
        let mut elements = Vec::new();
        let crop = self.nuri_scratch_offscreen_crop();
        self.nuri_render_scratchpad_contents(
            gles.r(),
            sp.ws,
            geo.loc,
            focus_ring,
            crop,
            &mut |elem| elements.push(elem),
        );
        if elements.is_empty() {
            return Ok(None);
        }
        let (elem, _sync_point, data) = offscreen.render(gles.renderer, scale, &elements)?;

        // The windows are drawn only inside the offscreen: frame callbacks and the primary
        // scanout output go through its element (`Niri::update_primary_scanout_output()`).
        for win in sp.ws.windows() {
            let states = RenderElementStates {
                states: data.states.states.clone(),
            };
            let id = data.id.clone();
            win.set_offscreen_data(Some(OffscreenData { id, states }));
        }

        let offset = elem.offset();
        let elem = elem
            .with_alpha(transform.alpha)
            .with_offset(geo.loc + offset);

        // Wrapped as a tile's offscreen element in a workspace, the types that
        // MonitorInnerRenderElement already carries, so that its enum needs no new variant.
        let elem = WorkspaceRenderElement::from(ScrollingSpaceRenderElement::from(
            TileRenderElement::from(elem),
        ));
        let elem = CropRenderElement::from_element(elem, scale, nuri_no_crop())
            .context("the scratchpad's offscreen element is empty")?;
        let elem = MonitorInnerRenderElement::from(elem);

        // The working area's centre: the middle of the band of a scratchpad with a reduced height.
        let area = sp.ws.working_area();
        let center = geo.loc + area.loc + area.size.downscale(2.).to_point();
        let elem = RescaleRenderElement::from_element(
            elem,
            center.to_physical_precise_round(scale),
            transform.scale,
        );
        Ok(Some(RelocateRenderElement::from_element(
            elem,
            Point::from((0, 0)),
            Relocate::Relative,
        )))
    }

    /// For the invariants: whether a drag is scrolling this monitor's workspaces (the overview's
    /// edge scroll, `Monitor::dnd_scroll_gesture_begin()`).
    #[cfg(test)]
    pub(in crate::layout) fn nuri_has_dnd_scroll_gesture(&self) -> bool {
        matches!(
            &self.workspace_switch,
            Some(WorkspaceSwitch::Gesture(gesture)) if gesture.dnd_last_event_time.is_some()
        )
    }

    /// Hook of `Monitor::window_under()`: a shown scratchpad covers the whole output, so with one
    /// shown this is its window under the position, or `Some(None)` on the backdrop.
    #[allow(clippy::type_complexity)]
    pub(super) fn nuri_scratch_window_under(
        &self,
        pos_within_output: Point<f64, Logical>,
    ) -> Option<Option<(&W, HitType)>> {
        let Some((ws, loc, pos)) = self.nuri_scratch_hit(pos_within_output) else {
            // nuri(pinned): without a scratchpad shown, a pinned window before the workspaces.
            return self.nuri_pinned_window_under(pos_within_output).map(Some);
        };
        Some(
            pos.and_then(|pos| ws.window_under(pos))
                .map(|(win, hit)| (win, hit.offset_win_pos(loc))),
        )
    }

    /// Hook of `Monitor::resize_edges_under()`.
    pub(super) fn nuri_scratch_resize_edges_under(
        &self,
        pos_within_output: Point<f64, Logical>,
    ) -> Option<Option<ResizeEdge>> {
        let Some((ws, _, pos)) = self.nuri_scratch_hit(pos_within_output) else {
            // nuri(pinned): without a scratchpad shown, a pinned window before the workspaces.
            return self.nuri_pinned_resize_edges_under(pos_within_output);
        };
        Some(pos.and_then(|pos| ws.resize_edges_under(pos)))
    }

    /// Whether the position is on the backdrop of a shown scratchpad (not on one of its windows).
    pub(in crate::layout) fn nuri_scratch_is_backdrop_under(
        &self,
        pos_within_output: Point<f64, Logical>,
    ) -> bool {
        matches!(self.nuri_scratch_window_under(pos_within_output), Some(None))
    }

    /// Hook of `Monitor::fullscreen_window_above_top_layer()`, past its stationary check: with a
    /// scratchpad on screen, only a fullscreen window of the shown scratchpad goes above the top
    /// layer, and only once its animation has finished. The workspace underneath stays below the
    /// bar.
    pub(super) fn nuri_scratch_fullscreen_window_above_top_layer(&self) -> Option<Option<&W>> {
        if !self.nuri_scratchpads.is_visible() {
            return None;
        }
        if !self.nuri_scratchpads.is_shown_stationary() {
            return Some(None);
        }
        let ws = self.nuri_scratchpads.shown()?;
        Some(ws.fullscreen_window_above_top_layer())
    }

    /// The workspace that is active for windows: the shown scratchpad, or the active workspace.
    /// Like `Monitor::active_workspace()`, unlike `active_workspace_ref()` (the normal workspace,
    /// which callers look up in the workspace list). For `Monitor::active_window()`,
    /// `active_window_visual_rectangle()` and the first size of a new window
    /// (`src/handlers/xdg_shell.rs`), since it opens there.
    pub fn nuri_active_workspace_ref(&self) -> &Workspace<W> {
        match self.nuri_scratchpads.shown() {
            Some(ws) => ws,
            None => self.active_workspace_ref(),
        }
    }

    /// Hook of `Layout::update_insert_hint()`: while a scratchpad is shown, a dragged window drops
    /// into it, so the insert hint goes there. Returns whether it handled the hint.
    pub(in crate::layout) fn nuri_scratch_update_insert_hint(
        &mut self,
        move_: &InteractiveMoveData<W>,
    ) -> bool {
        let Some((ws, geo)) = self.nuri_scratch_shown_geo() else {
            return false;
        };

        let position = if move_.is_floating {
            InsertPosition::Floating
        } else {
            ws.scrolling_insert_position(move_.pointer_pos_within_output - geo.loc)
        };
        let border_width = move_.tile.effective_border_width().unwrap_or(0.);
        let corner_radius = move_
            .tile
            .window()
            .geometry_corner_radius()
            .expanded_by(border_width as f32);
        self.insert_hint = Some(InsertHint {
            workspace: InsertWorkspace::Existing(ws.id()),
            position,
            corner_radius,
        });
        true
    }

    /// Hook of `Monitor::update_render_elements()`, where the insert hint's render location is
    /// computed: the same for an insert hint in the shown scratchpad (the upstream code looks the
    /// workspace up in the workspace list). Returns whether it handled the hint.
    pub(super) fn nuri_scratch_update_insert_hint_render_loc(&mut self) -> bool {
        // nuri(scratchpad): mirrors the insert hint block of Monitor::update_render_elements()
        let Some(hint) = &self.insert_hint else {
            return false;
        };
        let InsertWorkspace::Existing(ws_id) = hint.workspace else {
            return false;
        };
        let Some((ws, geo)) = self.nuri_scratch_shown_geo() else {
            return false;
        };
        if ws.id() != ws_id {
            return false;
        }

        let Some(mut area) = ws.insert_hint_area(hint.position) else {
            return true;
        };
        let scale = ws.scale().fractional_scale();
        let view_size = ws.view_size();

        // Make sure the hint is at least partially visible.
        if matches!(hint.position, InsertPosition::NewColumn(_)) {
            area.loc.x = area.loc.x.max(-geo.loc.x - area.size.w / 2.);
            area.loc.x = area.loc.x.min(geo.loc.x + geo.size.w - area.size.w / 2.);
        }

        // Round to physical pixels.
        area = area.to_physical_precise_round(scale).to_logical(scale);

        let view_rect = Rectangle::new(area.loc.upscale(-1.), view_size);
        let corner_radius = hint.corner_radius;
        let workspace = hint.workspace;
        self.insert_hint_element
            .update_render_elements(area.size, view_rect, corner_radius, scale);
        self.insert_hint_render_loc = Some(InsertHintRenderLoc {
            workspace,
            location: area.loc,
        });
        true
    }

    /// For tests: whether the insert hint has a render location.
    #[cfg(test)]
    pub(in crate::layout) fn nuri_scratch_insert_hint_is_placed(&self) -> bool {
        self.insert_hint_render_loc.is_some()
    }

    /// Hook of `Layout::interactive_move_end()`: drops the dragged window into the shown
    /// scratchpad, where the insert hint showed. Gives the move back if none is shown.
    pub(in crate::layout) fn nuri_scratch_drop(
        &mut self,
        move_: InteractiveMoveData<W>,
    ) -> Option<InteractiveMoveData<W>> {
        let geo = self.nuri_scratch_geo();
        let Some(ws) = self.nuri_scratchpads.shown_mut() else {
            return Some(move_);
        };

        // nuri(scratchpad): mirrors Layout::interactive_move_end()

        let win_id = move_.tile.window().id().clone();
        let tile_render_loc = move_.tile_render_location(1.);
        let position = if move_.is_floating {
            InsertPosition::Floating
        } else {
            ws.scrolling_insert_position(move_.pointer_pos_within_output - geo.loc)
        };

        match position {
            InsertPosition::NewColumn(column_idx) => {
                ws.add_tile(
                    move_.tile,
                    WorkspaceAddWindowTarget::NewColumnAt(column_idx),
                    ActivateWindow::Yes,
                    move_.width,
                    move_.is_full_width,
                    false,
                    None,
                );
            }
            InsertPosition::InColumn(column_idx, tile_idx) => {
                ws.add_tile_to_column(column_idx, Some(tile_idx), move_.tile, true);
            }
            InsertPosition::Floating => {
                nuri_drop_floating(ws, move_, tile_render_loc - geo.loc, ActivateWindow::Yes);
                return None;
            }
        }

        // Animate from where it was dropped, like interactive_move_end().
        if let Some((tile, tile_offset)) = ws
            .tiles_with_render_positions_mut(false)
            .find(|(tile, _)| tile.window().id() == &win_id)
        {
            tile.animate_move_from(tile_render_loc - (geo.loc + tile_offset));
            tile.set_anim_y_between_workspaces();
        }

        None
    }
}

/// Drops a dragged window that floats into `ws`, a scratchpad or a pinned layer, at `pos`
/// within it (the floating space keeps it on screen, and it animates from `pos` if it had to
/// be moved).
pub(super) fn nuri_drop_floating<W: LayoutElement>(
    ws: &mut Workspace<W>,
    move_: InteractiveMoveData<W>,
    pos: Point<f64, Logical>,
    activate: ActivateWindow,
) {
    // nuri(scratchpad): mirrors the floating branch of Layout::interactive_move_end()
    let win_id = move_.tile.window().id().clone();
    let mut tile = move_.tile;
    tile.floating_pos = Some(ws.floating_logical_to_size_frac(pos));

    // Take into account any window resizing that took place during the move.
    if let Some(size) = tile.window().expected_size() {
        tile.floating_window_size = Some(size);
    }

    ws.add_tile(
        tile,
        WorkspaceAddWindowTarget::Auto,
        activate,
        move_.width,
        move_.is_full_width,
        true,
        None,
    );

    if let Some((tile, tile_offset)) = ws
        .tiles_with_render_positions_mut(false)
        .find(|(tile, _)| tile.window().id() == &win_id)
    {
        tile.animate_move_from(pos - tile_offset);
    }
}
