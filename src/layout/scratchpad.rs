//! nuri(scratchpad): named scratchpads, Hyprland's "special workspaces" (niri issue #845).
//!
//! A scratchpad is a real [`Workspace`] (scrolling columns and a floating layer) that is not in
//! any workspace list: not in a monitor's `workspaces`, so not in IPC `Workspaces`, ext-workspace,
//! the overview or index switching. `toggle-scratchpad "name"` shows it on the focused monitor on
//! top of that monitor's workspace and hides it again; `move-window-to-scratchpad "name"` moves a
//! window into it. Scratchpads are created lazily by name, or up front (hidden) when the config
//! has a `scratchpad "name" { … }` section for them, and live until the compositor exits.
//!
//! A section can reduce the scratchpad's `height` and `width` (a centred modal, or with
//! `position "top"` a Quake-style console): that shrinks only the workspace's working area
//! (`Workspace::nuri_band`, applied where the workspace computes its working area,
//! `Workspace::update_output_size()`). Its view size and position stay those of the output, so
//! the overlay geometry, hit-testing and rendering do not change: windows are simply laid out
//! in the band, fullscreen still covers the output, and the rest is backdrop.
//! `slide-from-top` makes it slide down from above the screen instead of fading in
//! (`show_slide_offset()`, drawn in `src/layout/monitor/scratchpad_overlay.rs`).
//!
//! The `open-in-scratchpad` window rule opens a window inside a scratchpad without showing it:
//! `nuri_ws_configure()` sizes its first configure, `nuri_scratch_rule_target()` makes
//! it an `AddWindowTarget::Workspace` at map, and `nuri_scratch_add_window()` never shows a
//! hidden scratchpad: a window that opens in one (by the rule, or next to its parent there) stays
//! hidden with it, whatever focus it asks for. A scratchpad is shown by the user's actions, and
//! by a window already mapped in it that is activated (`nuri_scratch_activate_window()`).
//!
//! Storage: each monitor holds its scratchpads (`Monitor::nuri_scratchpads`), so a hidden one
//! keeps an output like an inactive workspace does (frame callbacks, dmabuf feedback and
//! scale go through the monitor's windows). With no outputs at all they wait in
//! `Layout::nuri_scratchpads`. When an output goes away its scratchpads move to the monitor that
//! becomes primary, hidden; showing one on another monitor moves it there.
//!
//! The guiding rule: a HIDDEN scratchpad behaves like an inactive workspace, a SHOWN one like its
//! monitor's active workspace (`Monitor::active_workspace()`, `Monitor::active_window()` and
//! `Layout::active_workspace_mut()` return it, so keyboard focus, every focused-window action and
//! new windows go into it). `Layout::active_workspace()` and `Monitor::active_workspace_ref()`
//! deliberately keep returning the normal workspace underneath: IPC reports it as the focused
//! workspace, and callers outside the layout look it up by id in the workspace list.
//!
//! A shown scratchpad hides on any workspace index switch (the hook in
//! `Monitor::activate_workspace_with_anim_config`), at a workspace switch gesture, when the
//! overview opens, when its output goes away, and at the next refresh after its last window left.
//!
//! Upstream files only carry `// nuri(scratchpad)` hooks that call into this module; the list of
//! hooks and why each exists is in NIRI_NOTES.md § Scratchpad hook map.

use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

use niri_config::scratchpad::ScratchpadPosition;
use niri_config::utils::MergeWith as _;
use niri_config::Color;

use niri_ipc::{SizeChange, WindowLayout};
use smithay::output::Output;
use smithay::reexports::wayland_server::protocol::wl_surface::WlSurface;
use smithay::reexports::wayland_protocols::xdg::shell::server::xdg_toplevel;
use smithay::utils::{Logical, Point, Rectangle, Size};
use smithay::wayland::shell::xdg::ToplevelSurface;

use super::monitor::{Monitor, MonitorAddWindowTarget};
use super::pinned::{config_opens_pinned, OffListActive, Pinned};
use super::tile::Tile;
use super::workspace::{Workspace, WorkspaceAddWindowTarget, WorkspaceId};
use super::{
    ActivateWindow, AddWindowTarget, DndHoldTarget, InteractiveMoveData, InteractiveMoveState,
    Layout, LayoutElement, MonitorSet, Options, RemovedTile, RenderLayer,
};
use crate::animation::{Animation, Clock};
use crate::render_helpers::offscreen::OffscreenBuffer;
use crate::render_helpers::solid_color::SolidColorBuffer;
use crate::render_helpers::xray::XrayPos;
use crate::utils::transaction::Transaction;
use crate::window::ResolvedWindowRules;

/// The `scratchpad "name" { … }` config section.
pub type ScratchpadConfig = niri_config::scratchpad::Scratchpad;

/// Scale of a scratchpad at the start of its show animation (and the end of its hide animation):
/// it fades in while settling from slightly larger, as if from in front of the screen.
const SHOW_ZOOM_FROM: f64 = 1.04;

/// The scale a scratchpad is drawn at, about the centre of its working area, at show progress
/// `progress`. Never below 1: the faded image is cropped to the output, so a smaller one would
/// show its cut edges inside the screen.
pub(super) fn show_scale(progress: f64) -> f64 {
    1. + (SHOW_ZOOM_FROM - 1.) * (1. - progress.clamp(0., 1.))
}

/// The opacity a scratchpad is drawn with at show progress `progress`.
pub(super) fn show_alpha(progress: f64) -> f32 {
    progress.clamp(0., 1.) as f32
}

/// How far above its place a scratchpad that slides from the top (`slide-from-top`) is drawn at
/// show progress `progress`: from `-distance` (hidden above the screen) to 0 (in place).
/// `distance` is what hides it fully (`Scratchpad::slide_distance()`).
///
/// Clamped at both ends: sliding past its place would open a gap between the top of the screen
/// (or the bar) and the windows, with the backdrop showing in it. The show progress already
/// stops when it first arrives (`Scratchpad::progress()`); this is the hard limit.
pub(super) fn show_slide_offset(progress: f64, distance: f64) -> f64 {
    -distance * (1. - progress.clamp(0., 1.))
}

/// How a scratchpad on screen is drawn at this moment of its show or hide animation.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct ShowTransform {
    /// Vertical offset from its place (`Monitor::nuri_scratch_geo()`), rounded to physical
    /// pixels: negative, above it, while one with `slide-from-top` slides; 0 otherwise.
    pub offset_y: f64,
    /// Opacity; below 1 only while it fades.
    pub alpha: f32,
    /// Zoom about the centre of its working area; above 1 only while it fades.
    pub scale: f64,
}

/// The way a scratchpad on screen is drawn: the one place that says whether it fades or slides.
#[derive(Debug, Clone, Copy)]
pub(super) enum ShowStyle<'a> {
    /// Shown and not animating: drawn directly, in place.
    Still,
    /// Fading and zooming in or out, through this offscreen buffer (to fade it as one image).
    Fade(&'a OffscreenBuffer),
    /// Sliding in or out (`slide-from-top`), drawn directly: the distance that hides it fully
    /// above the screen.
    Slide(f64),
}

/// One named scratchpad.
#[derive(Debug)]
pub struct Scratchpad<W: LayoutElement> {
    /// Its name and settings: its `scratchpad "name" { … }` section, or the defaults without one
    /// (`apply_config()`). Read through the section's accessors, which hold the defaults.
    config: ScratchpadConfig,
    ws: Workspace<W>,
    /// Whether it is shown on its monitor. At most one per monitor. This is the logical state:
    /// input and focus follow it at once, the show or hide animation catches up.
    shown: bool,
    /// The show (towards 1) or hide (towards 0) animation of the fade and zoom (or of the slide,
    /// with `slide-from-top`) and of the backdrop.
    anim: Option<ShowAnim>,
    /// Whether it has had windows since it was shown (as of the last refresh, or since one
    /// arrived, `window_arrived()`), to hide it once its last window leaves.
    had_windows: bool,
    /// When its `spawn-when-empty` command was last run (the unadjusted clock), until a window
    /// arrives: no second run while the first one's window is still on its way
    /// (`spawn_is_pending()`).
    spawn_pending: Option<Duration>,
}

/// The part of the output's working area a workspace lays its windows out in: all of it for
/// every normal workspace, a band of it for a scratchpad with a reduced `width` or `height`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Band {
    /// Share of the width, centred.
    pub width: f64,
    /// Share of the height.
    pub height: f64,
    /// Where a reduced height sits.
    pub position: ScratchpadPosition,
}

impl Band {
    /// The band a `scratchpad` section asks for.
    fn of(config: &ScratchpadConfig) -> Self {
        Self {
            width: config.width(),
            height: config.height(),
            position: config.position(),
        }
    }
}

impl Default for Band {
    /// The whole working area, which is also what a section's defaults give.
    fn default() -> Self {
        Self {
            width: ScratchpadConfig::DEFAULT_WIDTH,
            height: ScratchpadConfig::DEFAULT_HEIGHT,
            position: ScratchpadPosition::default(),
        }
    }
}

/// How long after running a scratchpad's `spawn-when-empty` command a toggle does not run it
/// again, unless its window arrived in between.
pub(super) const SPAWN_PENDING: Duration = Duration::from_secs(2);

/// Whether a scratchpad's `spawn-when-empty` command is still on its way: run less than
/// `SPAWN_PENDING` ago (`pending_since`, which a window arriving clears).
pub(super) fn spawn_is_pending(pending_since: Option<Duration>, now: Duration) -> bool {
    pending_since.is_some_and(|since| now.saturating_sub(since) < SPAWN_PENDING)
}

/// What a `toggle-scratchpad` did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Toggled {
    /// Nothing: there is no output to show a scratchpad on.
    Nothing,
    /// It was shown on the focused monitor and is now hidden.
    Hidden,
    /// It was hidden and is now shown on the focused monitor.
    Shown,
    /// It was shown on another monitor and is now shown on the focused one.
    MovedHere,
}

/// A running show or hide animation, with the buffer the scratchpad is rendered to while it lasts
/// (to fade it as one image). The buffer lives and dies with the animation, like a tile's alpha
/// animation owns its buffer, so a still scratchpad holds no texture.
#[derive(Debug)]
struct ShowAnim {
    anim: Animation,
    offscreen: OffscreenBuffer,
    /// For `slide_from_top`: the distance that hides the scratchpad above the screen, measured
    /// when the animation started (`Scratchpad::slide_distance()`), so that it does not change
    /// under the slide when a window inside resizes. A reversed animation keeps it. Measured
    /// again only for a window moved in before anything is on screen (`measure_unseen_slide()`).
    slide_distance: f64,
}

/// The scratchpads of one monitor, or of the layout while there are no outputs.
#[derive(Debug)]
pub struct Scratchpads<W: LayoutElement> {
    list: Vec<Scratchpad<W>>,
    /// The dim backdrop drawn under a shown scratchpad.
    backdrop: SolidColorBuffer,
    /// Used on the layout's own list only: a dragged window was dropped into a scratchpad since
    /// the IPC last looked (`Layout::nuri_scratch_take_ipc_resync()`).
    ipc_resync: Cell<bool>,
    /// The pinned layer of this monitor (or the pinned windows waiting without outputs): not a
    /// scratchpad and never in `list`, see `src/layout/pinned.rs`. It is held here so that the
    /// hooks that call this struct reach it too.
    pub(super) pinned: Pinned<W>,
}

/// A scratchpad on screen, for rendering.
pub(super) struct VisibleScratchpad<'a, W: LayoutElement> {
    pub ws: &'a Workspace<W>,
    /// Its show progress.
    pub progress: f64,
    /// How it is drawn at this moment.
    pub style: ShowStyle<'a>,
}

/// The current workspace as `focus-window-previous` sees it (`Layout::nuri_current_workspace()`).
pub struct CurrentWorkspace<'a, W: LayoutElement> {
    ws: &'a Workspace<W>,
    pinned: Option<&'a Workspace<W>>,
}

impl<W: LayoutElement> CurrentWorkspace<'_, W> {
    pub fn has_window(&self, window: &W::Id) -> bool {
        self.ws.has_window(window) || self.pinned.is_some_and(|ws| ws.has_window(window))
    }
}

/// Where a window that is in no workspace list is (`Layout::nuri_scratch_find_window()`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum OffList {
    /// In this scratchpad.
    Scratchpad(Loc),
    /// In a pinned layer (`src/layout/pinned.rs`).
    Pinned,
}

/// Where a scratchpad is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Loc {
    /// Monitor index, index in its list.
    Monitor(usize, usize),
    /// Index in the layout's no-outputs list.
    NoOutputs(usize),
}

impl<W: LayoutElement> Default for Scratchpads<W> {
    fn default() -> Self {
        Self {
            list: Vec::new(),
            backdrop: SolidColorBuffer::new((0., 0.), [0., 0., 0., 1.]),
            ipc_resync: Cell::new(false),
            pinned: Pinned::default(),
        }
    }
}

impl<W: LayoutElement> Scratchpad<W> {
    fn new(name: &str, ws: Workspace<W>) -> Self {
        Self {
            config: ScratchpadConfig::with_defaults(name),
            ws,
            shown: false,
            anim: None,
            had_windows: false,
            spawn_pending: None,
        }
    }

    /// Applies its config section, or the defaults without one (a scratchpad used only by name,
    /// or whose section was removed from the config).
    fn apply_config(&mut self, config: Option<&ScratchpadConfig>) {
        self.config = match config {
            Some(config) => config.clone(),
            None => ScratchpadConfig::with_defaults(&self.config.name),
        };
        let layout = self.config.layout.clone();
        self.ws.update_layout_config(layout.map(|x| x.0));
        self.ws.nuri_set_band(Band::of(&self.config));
    }

    /// The progress it is at or animates towards: 1 shown, 0 hidden.
    fn target(&self) -> f64 {
        f64::from(u8::from(self.shown))
    }

    /// How far it is shown: 1 in place, 0 invisible. It stops where it first arrives (the
    /// clamped value, as for a tile's alpha animation), and the animation is dropped then
    /// (`Scratchpads::advance_animations()`): an underdamped spring would otherwise bring a
    /// hidden console back into view for a moment, and keep input waiting while it settles.
    fn progress(&self) -> f64 {
        match &self.anim {
            Some(show) => show.anim.clamped_value(),
            None => self.target(),
        }
    }

    /// How it is drawn at this moment. The style is read from the config here at every frame,
    /// so a reload in the middle of the animation switches it at the same progress (with a jump
    /// on screen).
    fn style(&self) -> ShowStyle<'_> {
        match &self.anim {
            None => ShowStyle::Still,
            Some(show) if self.config.slide_from_top() => ShowStyle::Slide(show.slide_distance),
            Some(show) => ShowStyle::Fade(&show.offscreen),
        }
    }

    /// As one of the scratchpads on screen, for rendering and hit-testing.
    fn as_visible(&self) -> VisibleScratchpad<'_, W> {
        VisibleScratchpad {
            ws: &self.ws,
            progress: self.progress(),
            style: self.style(),
        }
    }

    /// How far up a scratchpad that slides from the top has to go to be off the screen: to the
    /// bottom edge of its band (the working area, of one with a reduced `height`, wherever its
    /// `position` puts it), or the whole output at full height. The band is where windows are
    /// laid out, not where they are drawn: when a window reaches below it (fullscreen, a tall
    /// floating window or dialog), the distance is the lowest window bottom instead, at most the
    /// output's height (the rest is off the screen anyway, and is not drawn during the slide:
    /// `Monitor::nuri_scratch_slide_crop()`).
    ///
    /// A window's bottom is that of what is drawn for it: its tile, plus the focus ring and the
    /// shadow under it (`tile_overhang_below()`), or a strip of shadow would hang over the bar
    /// at the first frame. Windows scrolled out of view sideways (no part of their tile within
    /// the output's width) do not count: nobody sees them leave.
    fn slide_distance(&self) -> f64 {
        let view_size = self.ws.view_size();
        if self.ws.nuri_band.height >= 1. {
            return view_size.h;
        }

        let area = self.ws.working_area();
        let band = area.loc.y + area.size.h;
        let lowest = self
            .ws
            .tiles_with_render_positions()
            .filter(|(_, _, visible)| *visible)
            .filter(|(tile, pos, _)| pos.x < view_size.w && pos.x + tile.tile_size().w > 0.)
            .map(|(tile, pos, _)| pos.y + tile.tile_size().h + self.tile_overhang_below(tile))
            .fold(band, f64::max);
        f64::min(lowest, view_size.h)
    }

    /// How far below its own rectangle a tile may draw: the width of its focus ring, or the
    /// reach of its shadow (as `Shadow::update_render_elements()` sizes it: the vertical offset,
    /// the spread and three sigma of the softness), whichever is more. An upper bound, from the
    /// settings: a fullscreen tile draws neither, and logical pixels are rounded up whole.
    fn tile_overhang_below(&self, tile: &Tile<W>) -> f64 {
        // nuri(scratchpad): mirrors the extents in Shadow::update_render_elements() and the focus
        // ring around the tile in Tile::update_render_elements()
        let ring = tile.focus_ring();
        let ring = if ring.is_off() { 0. } else { ring.width() };

        let shadow = self.ws.options.layout.shadow;
        let shadow = shadow.merged_with(&tile.window().rules().shadow);
        let shadow = if shadow.on {
            let blur = (shadow.softness / 2. * 3.).ceil();
            let spread = shadow.spread.abs().ceil().copysign(shadow.spread);
            shadow.offset.y.0.ceil() + spread + blur
        } else {
            0.
        };

        f64::max(ring, shadow).max(0.)
    }

    /// Measures the slide's distance again, for a window that was put in right after the
    /// scratchpad was shown (`Layout::move_window_to_scratchpad()` shows it first, which is when
    /// the distance is measured). The window still has the size it had on its workspace, usually
    /// taller than the band, so it would be on screen at the first frame. Only while nothing of
    /// the scratchpad is on screen yet (progress 0): one that is on its way keeps its distance
    /// and turns back from where it is.
    fn measure_unseen_slide(&mut self) {
        if self.progress() > 0. {
            return;
        }
        let distance = self.slide_distance();
        if let Some(show) = &mut self.anim {
            show.slide_distance = distance;
        }
    }

    /// Whether it is on screen: shown, or still fading or sliding out.
    fn is_visible(&self) -> bool {
        self.shown || self.anim.is_some()
    }

    /// Shows or hides it with the `scratchpad-open-close` animation timing, starting from where
    /// it is now, so a toggle in the middle of the animation reverses smoothly.
    fn set_shown(&mut self, shown: bool) {
        // An animation always runs towards the logical state (an invariant), so there is nothing
        // to do when the state does not change.
        if self.shown == shown {
            return;
        }

        let from = self.progress();
        self.shown = shown;
        if shown {
            // What it holds now is what `refresh()` compares with: one whose last window left
            // while it was hidden is shown empty, and must not auto-hide at the next refresh.
            self.had_windows = self.ws.has_windows();
        }
        // Already there (a second toggle in the same tick): nothing to animate. An easing
        // animation from a value to itself would still last its whole duration, with redraws,
        // frozen pointer focus and a console in front of the bar for nothing.
        if (from - self.target()).abs() <= f64::EPSILON {
            self.anim = None;
            return;
        }
        let config = self.ws.options.animations.scratchpad_open_close.0;
        let anim = Animation::new(self.ws.clock.clone(), from, self.target(), 0., config);
        // A reversed animation keeps its buffer and its slide distance, so that it turns back
        // from where it is on screen.
        let (offscreen, slide_distance) = match self.anim.take() {
            Some(show) => (show.offscreen, show.slide_distance),
            None => (OffscreenBuffer::default(), self.slide_distance()),
        };
        self.anim = Some(ShowAnim {
            anim,
            offscreen,
            slide_distance,
        });
    }

    /// A window was put into it (opened, moved in or dropped): it has had windows, so it hides
    /// when the last one leaves, even if that happens before the next refresh sees the window;
    /// and its `spawn-when-empty` command, if one was on its way, has arrived.
    fn window_arrived(&mut self) {
        self.had_windows = true;
        self.spawn_pending = None;
    }

    /// Hides it at once, without the animation.
    fn hide_instantly(&mut self) {
        self.shown = false;
        self.anim = None;
    }
}

impl<W: LayoutElement> Scratchpads<W> {
    fn position_of_window(&self, window: &W::Id) -> Option<usize> {
        self.list.iter().position(|sp| sp.ws.has_window(window))
    }

    fn shown_idx(&self) -> Option<usize> {
        self.list.iter().position(|sp| sp.shown)
    }

    pub fn is_shown(&self) -> bool {
        self.shown_idx().is_some()
    }

    pub fn shown(&self) -> Option<&Workspace<W>> {
        Some(&self.list[self.shown_idx()?].ws)
    }

    /// Takes a window out of its scratchpad or out of the pinned layer.
    fn take_window(&mut self, window: &W::Id) -> Option<RemovedTile<W>> {
        if let Some(removed) = self.pinned.take_window(window, Transaction::new()) {
            return Some(removed);
        }
        let idx = self.position_of_window(window)?;
        Some(self.list[idx].ws.remove_tile(window, Transaction::new()))
    }

    pub fn shown_mut(&mut self) -> Option<&mut Workspace<W>> {
        let idx = self.shown_idx()?;
        Some(&mut self.list[idx].ws)
    }

    /// Hides the shown scratchpad with the animation. Returns whether one was shown.
    pub fn hide(&mut self) -> bool {
        let was_shown = self.is_shown();
        for sp in &mut self.list {
            sp.set_shown(false);
        }
        was_shown
    }

    fn hide_instantly(&mut self) {
        for sp in &mut self.list {
            sp.hide_instantly();
        }
    }

    fn show(&mut self, idx: usize) {
        for (i, sp) in self.list.iter_mut().enumerate() {
            sp.set_shown(i == idx);
        }
        // The shown scratchpad has the keyboard focus.
        self.pinned_unfocus();
    }

    /// The shown scratchpad, as it is drawn at this moment.
    pub(super) fn shown_visible(&self) -> Option<VisibleScratchpad<'_, W>> {
        Some(self.list[self.shown_idx()?].as_visible())
    }

    /// The scratchpads on screen, topmost first: the shown one, then those still on their way
    /// out.
    pub(super) fn visible(&self) -> impl Iterator<Item = VisibleScratchpad<'_, W>> + '_ {
        let hiding = self.list.iter().filter(|sp| !sp.shown && sp.anim.is_some());
        let hiding = hiding.map(|sp| sp.as_visible());
        self.shown_visible().into_iter().chain(hiding)
    }

    /// Whether a scratchpad is on screen (shown or on its way out).
    pub(super) fn is_visible(&self) -> bool {
        self.list.iter().any(|sp| sp.is_visible())
    }

    /// Whether a click on the backdrop hides the shown scratchpad.
    fn shown_hides_on_backdrop_click(&self) -> bool {
        self.list
            .iter()
            .any(|sp| sp.shown && sp.config.hide_on_backdrop_click())
    }

    /// Whether a scratchpad is shown and not animating.
    pub(super) fn is_shown_stationary(&self) -> bool {
        self.list.iter().any(|sp| sp.shown && sp.anim.is_none())
    }

    pub(super) fn backdrop(&self) -> &SolidColorBuffer {
        &self.backdrop
    }

    /// The backdrop to draw: each scratchpad on screen asks for its own color, with its alpha
    /// times how far it is shown, and the strongest wins (color and alpha), so that the dimming
    /// does not dip to nothing when one replaces another. `None` with no scratchpad on screen.
    fn backdrop_pick(&self) -> Option<(Color, f32)> {
        self.list
            .iter()
            .filter(|sp| sp.is_visible())
            .map(|sp| {
                let color = sp.config.backdrop_color();
                (color, show_alpha(sp.progress()) * color.a)
            })
            .reduce(|best, next| if next.1 > best.1 { next } else { best })
    }

    /// The opacity the backdrop is drawn with: the alpha of the color, animated.
    pub(super) fn backdrop_alpha(&self) -> f32 {
        self.backdrop_pick().map_or(0., |(_, alpha)| alpha)
    }

    /// The workspaces that are in no workspace list: the scratchpads', then the pinned layer.
    pub fn workspaces(&self) -> impl Iterator<Item = &Workspace<W>> + '_ {
        let scratchpads = self.list.iter().map(|sp| &sp.ws);
        scratchpads.chain(self.pinned.workspace())
    }

    /// `workspaces()`, mutable.
    pub fn workspaces_mut(&mut self) -> impl Iterator<Item = &mut Workspace<W>> + '_ {
        let scratchpads = self.list.iter_mut().map(|sp| &mut sp.ws);
        scratchpads.chain(self.pinned.workspace_mut())
    }

    pub fn windows(&self) -> impl Iterator<Item = &W> + '_ {
        self.workspaces().flat_map(|ws| ws.windows())
    }

    pub fn windows_mut(&mut self) -> impl Iterator<Item = &mut W> + '_ {
        self.workspaces_mut().flat_map(|ws| ws.windows_mut())
    }

    pub fn advance_animations(&mut self) {
        for sp in &mut self.list {
            // Over when it first arrives, like the progress.
            if sp.anim.as_ref().is_some_and(|show| show.anim.is_clamped_done()) {
                sp.anim = None;
            }
            sp.ws.advance_animations();
        }
        if let Some(ws) = self.pinned.workspace_mut() {
            ws.advance_animations();
        }
    }

    pub fn are_animations_ongoing(&self) -> bool {
        let pinned = self.pinned.workspace();
        self.list
            .iter()
            .any(|sp| sp.anim.is_some() || sp.ws.are_animations_ongoing())
            || pinned.is_some_and(|ws| ws.are_animations_ongoing())
    }

    /// Like a switching workspace: pointer focus is not refreshed during the show or hide
    /// animation.
    pub fn are_transitions_ongoing(&self) -> bool {
        // The pinned layer is always on screen, like the active workspace.
        let pinned = self.pinned.workspace();
        self.list
            .iter()
            .any(|sp| sp.anim.is_some() || (sp.shown && sp.ws.are_transitions_ongoing()))
            || pinned.is_some_and(|ws| ws.are_transitions_ongoing())
    }

    /// Like `Monitor::update_render_elements()`: every scratchpad for windows moving between
    /// workspaces, only those on screen for the rest. `active.scratchpad`: the monitor is the
    /// active one; only its shown scratchpad draws as active, not one on its way out, whose
    /// window has lost the focus (see `Monitor::nuri_split_active()`, which also says whether
    /// the pinned layer draws as active: with a shown scratchpad the workspaces do not, so a
    /// light or transparent `backdrop-color` shows a single active ring).
    pub(super) fn update_render_elements(
        &mut self,
        active: OffListActive,
        view_size: Size<f64, Logical>,
    ) {
        for sp in &mut self.list {
            let is_active = active.scratchpad && sp.shown;
            sp.ws
                .update_render_elements(is_active, RenderLayer::MovingBetweenWorkspaces);
            if sp.is_visible() {
                sp.ws.update_render_elements(is_active, RenderLayer::Normal);
            }
        }
        self.pinned.update_render_elements(active.pinned);

        // The backdrop covers the monitor's view, whatever the scratchpads' own sizes. The buffer
        // holds the color at full opacity; its alpha and its fade are the alpha it is rendered
        // with (`backdrop_alpha()`).
        let color = self.backdrop_pick().map_or(Color::default(), |(color, _)| color);
        let color = Color::new_unpremul(color.r, color.g, color.b, 1.);
        self.backdrop.update(view_size, color.to_array_premul());
    }

    pub fn update_config(&mut self, options: Rc<Options>) {
        for ws in self.workspaces_mut() {
            ws.update_config(options.clone());
        }
    }

    pub fn update_shaders(&mut self) {
        for ws in self.workspaces_mut() {
            ws.update_shaders();
        }
    }

    pub fn update_output_size(&mut self) {
        for ws in self.workspaces_mut() {
            ws.update_output_size();
        }
    }

    /// Mirrors what `Layout::refresh()` does for a monitor's workspaces. `is_moving`: a window is
    /// being dragged, maybe out of a scratchpad that it will be dropped back into.
    /// `pinned_active`: the pinned layer has the keyboard focus on the active monitor.
    fn refresh(
        &mut self,
        is_active: bool,
        pinned_active: bool,
        ongoing_scrolling_dnd: Option<bool>,
        is_moving: bool,
    ) {
        // nuri(scratchpad): mirrors the per-workspace loop of Layout::refresh()
        for sp in &mut self.list {
            if !is_moving {
                let has_windows = sp.ws.has_windows();
                if sp.shown && sp.had_windows && !has_windows {
                    sp.set_shown(false);
                }
                sp.had_windows = has_windows;
                // The window of its spawn-when-empty command arrived (or another one did).
                if has_windows {
                    sp.spawn_pending = None;
                }
            }

            sp.ws.refresh(is_active, is_active && sp.shown);

            match ongoing_scrolling_dnd {
                Some(true) => sp.ws.dnd_scroll_gesture_begin(),
                Some(false) => sp.ws.dnd_scroll_gesture_end(),
                // Like an inactive workspace: a hidden scratchpad has no view offset gesture.
                None => {
                    if !sp.shown {
                        sp.ws.view_offset_gesture_end(None);
                    }
                }
            }
        }
        self.pinned.refresh(pinned_active, ongoing_scrolling_dnd);
    }

    /// Moves a scratchpad onto another output (or none), hidden.
    fn adopt(&mut self, mut sp: Scratchpad<W>, output: Option<Output>, options: Rc<Options>) {
        sp.hide_instantly();
        sp.ws.set_output(output);
        sp.ws.update_config(options);
        self.list.push(sp);
    }
}

impl<W: LayoutElement> Scratchpads<W> {
    /// The scratchpads the config names (`config_names()`), hidden and without an output: for a
    /// new `Layout`, which starts with no outputs.
    pub(super) fn from_config(
        config: &niri_config::Config,
        clock: &Clock,
        options: &Rc<Options>,
    ) -> Self {
        let mut rv = Self::default();
        for name in config_names(config) {
            let ws = Workspace::new_no_outputs(clock.clone(), options.clone());
            rv.list.push(Scratchpad::new(name, ws));
        }
        rv.apply_configs(&config.nuri_scratchpads);
        rv.pinned.by_rule = config_opens_pinned(config);
        rv
    }

    fn apply_configs(&mut self, configs: &[ScratchpadConfig]) {
        for sp in &mut self.list {
            sp.apply_config(configs.iter().find(|config| config.name == sp.config.name));
        }
    }
}

impl<W: LayoutElement> Workspace<W> {
    /// Hook of `Workspace::update_output_size()`: the working area of a workspace that uses only
    /// a band of it (a scratchpad with a `height` or a `width`): the output's working area, with
    /// the height cut and placed by the `position` (centre, top or bottom), and the width cut and
    /// centred. Sizes are rounded to physical pixels, and at least one pixel is left; offsets are
    /// rounded down to them, so that the band never reaches past the area (which need not be a
    /// whole number of physical pixels at a fractional scale).
    pub(super) fn nuri_working_area(
        &self,
        mut area: Rectangle<f64, Logical>,
        scale: f64,
    ) -> Rectangle<f64, Logical> {
        let band = self.nuri_band;
        let round = |x: f64| (x * scale).round() / scale;
        // Down to a physical pixel, where a millionth short of one is float noise and counts as
        // that pixel (1544 pixels to share out must not give 771 and 773); never more than `x`.
        let floor = |x: f64| f64::min((x * scale + 1e-6).floor() / scale, x);
        // A share of a length: at least one physical pixel, at most all of it.
        let cut = |length: f64, share: f64| f64::min(length, round(length * share).max(1. / scale));
        if band.height < 1. {
            let height = cut(area.size.h, band.height);
            let free = area.size.h - height;
            let top = match band.position {
                ScratchpadPosition::Top => 0.,
                ScratchpadPosition::Center => free / 2.,
                ScratchpadPosition::Bottom => free,
            };
            area.loc.y += floor(top);
            area.size.h = height;
        }
        if band.width < 1. {
            let width = cut(area.size.w, band.width);
            area.loc.x += floor((area.size.w - width) / 2.);
            area.size.w = width;
        }
        area
    }

    /// Adds a new window to this workspace, a scratchpad or a pinned layer, as
    /// `Layout::add_window()` does on a workspace of a monitor.
    pub(super) fn nuri_add_new_window(
        &mut self,
        window: W,
        target: WorkspaceAddWindowTarget<W>,
        activate: ActivateWindow,
        width: Option<niri_config::PresetSize>,
        is_full_width: bool,
        is_floating: bool,
    ) {
        // nuri(scratchpad): mirrors Layout::add_window()
        let width = self.resolve_scrolling_width(&window, width);
        let tile = self.make_tile(window);
        self.add_tile(
            tile,
            target,
            activate,
            width,
            is_full_width,
            is_floating,
            None,
        );
    }

    /// Sets the band of the working area this workspace uses and resizes it.
    fn nuri_set_band(&mut self, band: Band) {
        if self.nuri_band == band {
            return;
        }
        self.nuri_band = band;
        // Without an output the size is a placeholder; set_output() will compute it.
        if self.current_output().is_some() {
            self.update_output_size();
        }
    }
}

/// The x to give `Workspace::dnd_scroll_gesture_scroll()` for a drag at `x` on an output
/// `view_width` wide, so that the edge strips (`trigger_width` wide) are at the output's edges
/// and not at those of the workspace's working `area` (the band of a narrow scratchpad): in a
/// strip, as far from the area's edge as the pointer is from the output's, for the same speed
/// ramp (in proportion when the area is too narrow for two whole strips, which the workspace
/// then shortens); anywhere else, the middle of the area, which requests no scroll.
fn dnd_scroll_x(
    x: f64,
    view_width: f64,
    area: Rectangle<f64, Logical>,
    trigger_width: f64,
) -> f64 {
    // nuri(scratchpad): mirrors the strip arithmetic of Workspace::dnd_scroll_gesture_scroll()
    let middle = area.loc.x + area.size.w / 2.;
    if trigger_width <= 0. {
        return middle;
    }
    // The strip the workspace will use, and how far into it the pointer is, 0 to 1.
    let strip = f64::min(trigger_width, area.size.w / 2.);
    let from_left = x.max(0.);
    let from_right = (view_width - x).max(0.);
    if from_left < trigger_width {
        area.loc.x + strip * (from_left / trigger_width)
    } else if from_right < trigger_width {
        area.loc.x + area.size.w - strip * (from_right / trigger_width)
    } else {
        middle
    }
}

/// The scratchpads a config names, which exist (hidden) from startup or the reload on: those with
/// a `scratchpad` section and those an `open-in-scratchpad` window rule opens windows in. So the
/// first configure of a window sent there by rule finds the scratchpad and its size.
fn config_names(config: &niri_config::Config) -> Vec<&str> {
    let sections = config.nuri_scratchpads.iter().map(|sp| &*sp.name);
    let rules = config
        .window_rules
        .iter()
        .filter_map(|rule| rule.open_in_scratchpad.as_deref());
    let mut names = Vec::new();
    for name in sections.chain(rules) {
        if !names.contains(&name) {
            names.push(name);
        }
    }
    names
}

/// The monitors of a monitor set: a free function, so that `Layout::nuri_scratchpads` stays
/// borrowable next to it.
pub(super) fn monitors_mut<W: LayoutElement>(set: &mut MonitorSet<W>) -> &mut [Monitor<W>] {
    match set {
        MonitorSet::Normal { monitors, .. } => monitors,
        MonitorSet::NoOutputs { .. } => &mut [],
    }
}

impl<W: LayoutElement> Monitor<W> {
    /// The monitor's workspaces followed by its scratchpads and its pinned layer, for
    /// `Layout::workspaces_mut()`.
    pub(super) fn nuri_workspaces_mut(&mut self) -> impl Iterator<Item = &mut Workspace<W>> + '_ {
        self.workspaces
            .iter_mut()
            .chain(self.nuri_scratchpads.workspaces_mut())
    }

    /// Whether a scratchpad is shown on this monitor (it is then its current workspace; the
    /// Alt-Tab list, `src/ui/mru.rs`).
    pub fn nuri_scratch_is_shown(&self) -> bool {
        self.nuri_scratchpads.is_shown()
    }

    /// Hook of `Niri::contents_under()`, where it looks for a background or bottom layer-shell
    /// surface: `None` (no surface there) while a scratchpad is shown, whose backdrop covers
    /// those layers, so hover, scroll, clicks, taps, pen tips and focus-follows-mouse do not reach
    /// a widget behind the dim. Their pop-ups are drawn above the overlay and stay reachable. It
    /// follows the logical state: once the scratchpad hides, even while it still fades out, the
    /// layers are reachable again, like the windows of the workspace.
    pub fn nuri_scratch_layer_under_backdrop(&self, popup: bool) -> Option<()> {
        (popup || !self.nuri_scratchpads.is_shown()).then_some(())
    }

    /// Hook of `Layout::advance_animations()`: a drag-and-drop held still over a window activates
    /// it, and upstream finds that window in `workspaces` and unwraps. A window of a scratchpad
    /// is not there, so it is no hold target (it is already on the shown scratchpad). Neither is
    /// a pinned window, which is on screen already.
    pub(super) fn nuri_scratch_dnd_hold_target(
        &self,
        target: Option<DndHoldTarget<W::Id>>,
    ) -> Option<DndHoldTarget<W::Id>> {
        target.filter(|target| match target {
            DndHoldTarget::Window(id) => {
                self.nuri_scratchpads.position_of_window(id).is_none()
                    && !self.nuri_pinned_has_window(id)
            }
            DndHoldTarget::Workspace(_) => true,
        })
    }

    /// Hook of `Layout::advance_animations()`: a drag near the left or right edge of the screen
    /// scrolls the shown scratchpad, which covers the output, and not the workspace under it.
    /// Returns whether a scratchpad took the scroll (upstream then leaves the workspace under the
    /// pointer alone).
    ///
    /// The edges are the output's, not the band's: `Workspace::dnd_scroll_gesture_scroll()`
    /// clamps the position to its working area, so with a reduced `width` the whole backdrop
    /// beside the band would count as "at the edge" and scroll at full speed, and a
    /// drag-and-drop held there would never hide the scratchpad (upstream starts no hold while
    /// it scrolls).
    pub(super) fn nuri_scratch_dnd_scroll(
        &mut self,
        pos_within_output: Point<f64, Logical>,
        scrolled: &mut bool,
    ) -> bool {
        let Some(ws) = self.nuri_scratchpads.shown_mut() else {
            return false;
        };
        let x = dnd_scroll_x(
            pos_within_output.x,
            ws.view_size().w,
            ws.working_area(),
            ws.options.gestures.dnd_edge_view_scroll.trigger_width,
        );
        let pos = Point::from((x, pos_within_output.y));
        *scrolled |= ws.dnd_scroll_gesture_scroll(pos, 1.);
        true
    }

    /// Hook of `Monitor::switch_workspace_auto_back_and_forth()`, when the target is the current
    /// workspace: with a scratchpad shown, `focus-workspace <the current one>` hides it and stays,
    /// as without `workspace-auto-back-and-forth` (where the switch to the same index hides).
    /// Returns whether it did. The same for the pinned layer's keyboard focus, which goes back
    /// to the workspace, but only when there is no previous workspace to jump to (with one,
    /// upstream's switch takes the focus from the layer anyway).
    pub(super) fn nuri_scratch_hide_on_current_workspace(&mut self, idx: usize) -> bool {
        if idx != self.active_workspace_idx {
            return false;
        }
        if self.nuri_scratchpads.hide() {
            return true;
        }
        let previous = self.previous_workspace_id.and_then(|id| self.idx_of_ws(id));
        if previous.is_none() && self.nuri_pinned_focused() {
            self.nuri_scratchpads.pinned_unfocus();
            return true;
        }
        false
    }

    /// Moves a scratchpad here, hidden, and returns its index in this monitor's list.
    fn nuri_scratch_adopt(&mut self, sp: Scratchpad<W>) -> usize {
        let (output, options) = (self.output.clone(), self.options.clone());
        self.nuri_scratchpads.adopt(sp, Some(output), options);
        self.nuri_scratchpads.list.len() - 1
    }

    /// The window of this monitor that is in no workspace list which an action is for: the
    /// given one, in a scratchpad or the pinned layer, or without an id the focused window of
    /// the shown scratchpad or of the pinned layer that has the keyboard focus. `None`: the
    /// action is for a window of a workspace. `Some(None)`: the shown scratchpad is empty.
    pub(super) fn nuri_off_list_window(&self, window: Option<&W::Id>) -> Option<Option<W::Id>> {
        let Some(window) = window else {
            let ws = self.nuri_off_list_focus()?;
            return Some(ws.active_window().map(|win| win.id().clone()));
        };
        let mut off_list = self.nuri_scratchpads.workspaces();
        off_list
            .any(|ws| ws.has_window(window))
            .then(|| Some(window.clone()))
    }

    /// Takes a window out of the scratchpad or the pinned layer of this monitor that it is in,
    /// with whether it was this monitor's focused window.
    pub(super) fn nuri_off_list_take_window(
        &mut self,
        window: &W::Id,
    ) -> Option<(RemovedTile<W>, bool)> {
        let was_focused = self.active_window().is_some_and(|win| win.id() == window);
        Some((self.nuri_scratchpads.take_window(window)?, was_focused))
    }

    /// Adds a tile taken out of a scratchpad (or a pinned layer) to workspace `ws_id` of this
    /// monitor.
    pub(super) fn nuri_scratch_put_tile(
        &mut self,
        removed: RemovedTile<W>,
        ws_id: WorkspaceId,
        activate: bool,
    ) {
        self.add_tile(
            removed.tile,
            MonitorAddWindowTarget::Workspace {
                id: ws_id,
                column_idx: None,
            },
            if activate {
                ActivateWindow::Yes
            } else {
                ActivateWindow::No
            },
            true,
            removed.width,
            removed.is_full_width,
            removed.is_floating,
            None,
        );
    }

    /// Hook of `Monitor::move_to_workspace()`: moves a window out of a scratchpad of this monitor
    /// or out of its pinned layer, unpinned (the given one, or the focused one of the shown
    /// scratchpad or of the pinned layer with the keyboard focus) to workspace `idx`. Unlike
    /// upstream, without the animation between workspaces. Returns whether it was its business.
    pub(super) fn nuri_scratch_move_to_workspace(
        &mut self,
        window: Option<&W::Id>,
        idx: usize,
        activate: ActivateWindow,
    ) -> bool {
        let Some(window) = self.nuri_off_list_window(window) else {
            return false;
        };

        let new_idx = idx.min(self.workspaces.len() - 1);
        let new_id = self.workspaces[new_idx].id();

        let taken = window.and_then(|window| self.nuri_off_list_take_window(&window));
        let Some((mut removed, was_focused)) = taken else {
            return true;
        };
        // Upstream animates the tile from its old workspace to the new one; out of the overlay
        // it is placed as a new window, so a move still running inside the scratchpad must not
        // carry on in the workspace.
        removed.tile.stop_move_animations();
        // The focus follows the focused window, as upstream's does.
        self.nuri_scratch_put_tile(removed, new_id, activate.map_smart(|| was_focused));

        if self.workspace_switch.is_none() {
            self.clean_up_workspaces();
        }

        true
    }

    /// Hook of `Monitor::move_column_to_workspace()`: moves the focused column of the shown
    /// scratchpad to workspace `idx`.
    pub(super) fn nuri_scratch_move_column_to_workspace(
        &mut self,
        idx: usize,
        activate: bool,
    ) -> bool {
        // The focused pinned window is floating: upstream moves the window then, not a column.
        let active = self.workspaces[self.active_workspace_idx].id();
        let Some(ws) = self.nuri_scratchpads.focus_mut(active) else {
            return false;
        };

        if ws.floating_is_active() {
            let activate = if activate {
                ActivateWindow::Smart
            } else {
                ActivateWindow::No
            };
            self.move_to_workspace(None, idx, activate);
            return true;
        }

        let Some(column) = ws.remove_active_column() else {
            return true;
        };

        let new_idx = idx.min(self.workspaces.len() - 1);
        self.add_column(new_idx, column, activate, None);
        true
    }
}

impl<W: LayoutElement> Layout<W> {
    pub(super) fn nuri_monitors(&self) -> &[Monitor<W>] {
        match &self.monitor_set {
            MonitorSet::Normal { monitors, .. } => monitors,
            MonitorSet::NoOutputs { .. } => &[],
        }
    }

    fn nuri_active_monitor_idx(&self) -> Option<usize> {
        match &self.monitor_set {
            MonitorSet::Normal {
                active_monitor_idx, ..
            } => Some(*active_monitor_idx),
            MonitorSet::NoOutputs { .. } => None,
        }
    }

    /// Every scratchpad with its monitor.
    fn nuri_scratch_iter(&self) -> impl Iterator<Item = (Option<&Monitor<W>>, &Scratchpad<W>)> {
        let on_monitors = self
            .nuri_monitors()
            .iter()
            .flat_map(|mon| mon.nuri_scratchpads.list.iter().map(move |sp| (Some(mon), sp)));
        let no_outputs = self.nuri_scratchpads.list.iter().map(|sp| (None, sp));
        on_monitors.chain(no_outputs)
    }

    fn nuri_scratch_get(&self, loc: Loc) -> &Scratchpad<W> {
        match loc {
            Loc::Monitor(mon_idx, idx) => &self.nuri_monitors()[mon_idx].nuri_scratchpads.list[idx],
            Loc::NoOutputs(idx) => &self.nuri_scratchpads.list[idx],
        }
    }

    /// The list a scratchpad is in, and its index there.
    fn nuri_scratch_list_mut(&mut self, loc: Loc) -> (&mut Vec<Scratchpad<W>>, usize) {
        match loc {
            Loc::Monitor(mon_idx, idx) => {
                let mon = &mut monitors_mut(&mut self.monitor_set)[mon_idx];
                (&mut mon.nuri_scratchpads.list, idx)
            }
            Loc::NoOutputs(idx) => (&mut self.nuri_scratchpads.list, idx),
        }
    }

    fn nuri_scratch_get_mut(&mut self, loc: Loc) -> &mut Scratchpad<W> {
        let (list, idx) = self.nuri_scratch_list_mut(loc);
        &mut list[idx]
    }

    fn nuri_scratch_find(&self, pred: impl Fn(&Scratchpad<W>) -> bool) -> Option<Loc> {
        for (mon_idx, mon) in self.nuri_monitors().iter().enumerate() {
            if let Some(idx) = mon.nuri_scratchpads.list.iter().position(&pred) {
                return Some(Loc::Monitor(mon_idx, idx));
            }
        }
        let idx = self.nuri_scratchpads.list.iter().position(&pred)?;
        Some(Loc::NoOutputs(idx))
    }

    fn nuri_scratch_find_by_name(&self, name: &str) -> Option<Loc> {
        self.nuri_scratch_find(|sp| sp.config.name == name)
    }

    /// The scratchpad a window is in.
    pub(super) fn nuri_scratch_loc_of_window(&self, window: &W::Id) -> Option<Loc> {
        self.nuri_scratch_find(|sp| sp.ws.has_window(window))
    }

    /// Hook of `Layout::remove_window()` and `store_unmap_snapshot()`: where a window that is
    /// in no workspace list is, a scratchpad or a pinned layer.
    pub(super) fn nuri_scratch_find_window(&self, window: &W::Id) -> Option<OffList> {
        if let Some(loc) = self.nuri_scratch_loc_of_window(window) {
            return Some(OffList::Scratchpad(loc));
        }
        self.nuri_pinned_has_window(window).then_some(OffList::Pinned)
    }

    /// The workspace of a window that is in no workspace list: its scratchpad's, or the pinned
    /// layer it is in. For the per-window hooks, which do the same for both.
    pub(super) fn nuri_scratch_ws(&self, window: &W::Id) -> Option<&Workspace<W>> {
        match self.nuri_scratch_loc_of_window(window) {
            Some(loc) => Some(&self.nuri_scratch_get(loc).ws),
            None => self.nuri_pinned_ws(window),
        }
    }

    /// `nuri_scratch_ws()`, mutable.
    pub(super) fn nuri_scratch_ws_mut(&mut self, window: &W::Id) -> Option<&mut Workspace<W>> {
        let on_monitors = monitors_mut(&mut self.monitor_set)
            .iter_mut()
            .flat_map(|mon| mon.nuri_scratchpads.workspaces_mut());
        let mut all = on_monitors.chain(self.nuri_scratchpads.workspaces_mut());
        all.find(|ws| ws.has_window(window))
    }

    /// Takes a scratchpad out of wherever it is.
    fn nuri_scratch_take(&mut self, loc: Loc) -> Scratchpad<W> {
        let (list, idx) = self.nuri_scratch_list_mut(loc);
        list.remove(idx)
    }

    /// Shows the scratchpad at `loc` on the active monitor, moving it there if needed, and returns
    /// where it is now. Needs outputs.
    fn nuri_scratch_show_on_active(&mut self, loc: Loc) -> Loc {
        let Some(active_monitor_idx) = self.nuri_active_monitor_idx() else {
            return loc;
        };

        let loc = match loc {
            Loc::Monitor(mon_idx, _) if mon_idx == active_monitor_idx => loc,
            _ => {
                let sp = self.nuri_scratch_take(loc);
                let mon = &mut monitors_mut(&mut self.monitor_set)[active_monitor_idx];
                Loc::Monitor(active_monitor_idx, mon.nuri_scratch_adopt(sp))
            }
        };

        self.nuri_scratch_show(loc);
        loc
    }

    /// Shows the scratchpad at `loc` on its own monitor and focuses that monitor.
    fn nuri_scratch_show(&mut self, loc: Loc) {
        // A shown scratchpad and the overview exclude each other.
        self.close_overview();

        let Loc::Monitor(mon_idx, idx) = loc else {
            return;
        };
        let MonitorSet::Normal {
            monitors,
            active_monitor_idx,
            ..
        } = &mut self.monitor_set
        else {
            return;
        };
        // The vertical workspace scroll of a drag exists only in the overview, which has just
        // closed; upstream ends it at the next refresh. End it now, so that a drag held at the
        // top or bottom edge cannot scroll or switch the workspaces under the scratchpad.
        monitors[mon_idx].dnd_scroll_gesture_end();
        monitors[mon_idx].nuri_scratchpads.show(idx);
        *active_monitor_idx = mon_idx;
    }

    fn nuri_scratch_find_or_create(&mut self, name: &str) -> Loc {
        self.nuri_scratch_find_by_name(name)
            .unwrap_or_else(|| self.nuri_scratch_create(name))
    }

    /// Creates an empty scratchpad on the active monitor (or in the no-outputs list), hidden.
    fn nuri_scratch_create(&mut self, name: &str) -> Loc {
        match &mut self.monitor_set {
            MonitorSet::Normal {
                monitors,
                active_monitor_idx,
                ..
            } => {
                let mon = &mut monitors[*active_monitor_idx];
                let ws = Workspace::new(mon.output.clone(), mon.clock.clone(), mon.options.clone());
                mon.nuri_scratchpads.list.push(Scratchpad::new(name, ws));
                Loc::Monitor(*active_monitor_idx, mon.nuri_scratchpads.list.len() - 1)
            }
            MonitorSet::NoOutputs { .. } => {
                let ws = Workspace::new_no_outputs(self.clock.clone(), self.options.clone());
                self.nuri_scratchpads.list.push(Scratchpad::new(name, ws));
                Loc::NoOutputs(self.nuri_scratchpads.list.len() - 1)
            }
        }
    }

    /// Hook of `Layout::update_config()` (a config reload; a new `Layout` goes through
    /// `Scratchpads::from_config()`): creates, hidden, the scratchpads the config names that do
    /// not exist yet, and gives every scratchpad the settings of its `scratchpad` section. One
    /// without a section, or whose section is gone, gets the defaults and keeps its windows.
    pub(super) fn nuri_scratch_update_config(&mut self, config: &niri_config::Config) {
        for name in config_names(config) {
            self.nuri_scratch_find_or_create(name);
        }
        self.nuri_scratchpads.pinned.by_rule = config_opens_pinned(config);
        self.nuri_pinned_ensure_for_rule();
        let configs = &config.nuri_scratchpads;
        for mon in monitors_mut(&mut self.monitor_set) {
            mon.nuri_scratchpads.apply_configs(configs);
        }
        self.nuri_scratchpads.apply_configs(configs);
    }

    /// `toggle-scratchpad "name"`: shows the scratchpad on the focused monitor (moving it here if
    /// it is elsewhere, creating it if it does not exist), or hides it if it is shown here.
    /// Returns what it did.
    pub fn toggle_scratchpad(&mut self, name: &str) -> Toggled {
        self.nuri_scratch_toggle_at(name).0
    }

    /// `toggle_scratchpad()`, with where the scratchpad is afterwards (`None` without outputs).
    fn nuri_scratch_toggle_at(&mut self, name: &str) -> (Toggled, Option<Loc>) {
        let Some(active_monitor_idx) = self.nuri_active_monitor_idx() else {
            return (Toggled::Nothing, None);
        };

        let loc = self.nuri_scratch_find_or_create(name);
        let sp = self.nuri_scratch_get_mut(loc);
        // Read before the move to this monitor, which hides it on the way.
        let was_shown = sp.shown;
        if was_shown && matches!(loc, Loc::Monitor(mon_idx, _) if mon_idx == active_monitor_idx) {
            sp.set_shown(false);
            return (Toggled::Hidden, Some(loc));
        }

        let loc = self.nuri_scratch_show_on_active(loc);
        let toggled = if was_shown {
            Toggled::MovedHere
        } else {
            Toggled::Shown
        };
        (toggled, Some(loc))
    }

    /// `toggle-scratchpad "name"` as the action runs it: the toggle, then the scratchpad's
    /// `spawn-when-empty` command if this toggle took it from hidden to shown (not one that only
    /// moved it here from another monitor), it has no windows and the command is not already on
    /// its way (`spawn_is_pending()`). The caller spawns the command it gets; its window opens
    /// in the scratchpad because the scratchpad is shown.
    ///
    /// Never while a window is being dragged: a dragged window is in no workspace until it is
    /// dropped, so the scratchpad it was taken out of only looks empty (`Scratchpads::refresh()`
    /// keeps it shown for the same reason), and the drop puts the window back into it.
    pub fn nuri_scratch_toggle(&mut self, name: &str) -> Option<Vec<String>> {
        let (Toggled::Shown, Some(loc)) = self.nuri_scratch_toggle_at(name) else {
            return None;
        };
        if matches!(self.interactive_move, Some(InteractiveMoveState::Moving(_))) {
            return None;
        }

        let now = self.clock.now_unadjusted();
        let sp = self.nuri_scratch_get_mut(loc);
        if sp.ws.has_windows() || spawn_is_pending(sp.spawn_pending, now) {
            return None;
        }
        let command = sp.config.spawn_when_empty()?.to_vec();
        sp.spawn_pending = Some(now);
        Some(command)
    }

    /// `move-window-to-scratchpad "name"`: moves the window (the focused one if `None`) into the
    /// scratchpad, creating it if needed. With `focus`, if the window was focused, the scratchpad
    /// is shown on the focused monitor with the window focused; otherwise the window goes in
    /// quietly and the scratchpad keeps its state. A toggle, like Hyprland's
    /// `movetoworkspace special`: a window already in that scratchpad moves back out
    /// (`nuri_scratch_move_out()`).
    ///
    /// Returns whether it showed the scratchpad with the window (the keyboard then goes to the
    /// layout, `src/input/nuri_scratchpad.rs`).
    pub fn move_window_to_scratchpad(
        &mut self,
        window: Option<&W::Id>,
        name: &str,
        focus: bool,
    ) -> bool {
        if let Some(InteractiveMoveState::Moving(move_)) = &self.interactive_move {
            if window.is_none_or(|win| win == move_.tile.window().id()) {
                return false;
            }
        }

        let id = match window {
            Some(window) => window.clone(),
            None => {
                let Some(win) = self.focus() else {
                    return false;
                };
                win.id().clone()
            }
        };
        if !self.has_window(&id) {
            return false;
        }

        let was_focused = self.focus().is_some_and(|win| *win.id() == id);
        let activate = focus && was_focused;

        // Already there: back out.
        if let Some(loc) = self.nuri_scratch_loc_of_window(&id) {
            if self.nuri_scratch_get(loc).config.name == name {
                self.nuri_scratch_move_out(loc, &id, activate);
                return false;
            }
        }

        // A move about to start on the window ends first, as in Layout::remove_window(): the
        // window changes place under the pointer, so the drag would start from a stale position.
        if let Some(InteractiveMoveState::Starting { window_id, .. }) = &self.interactive_move {
            if *window_id == id {
                self.interactive_move_end(&id);
            }
        }

        let Some(removed) = self.remove_window(&id, Transaction::new()) else {
            return false;
        };
        let RemovedTile {
            mut tile,
            width,
            is_full_width,
            is_floating,
        } = removed;
        tile.stop_move_animations();

        let loc = self.nuri_scratch_find_or_create(name);
        let loc = if activate {
            self.nuri_scratch_show_on_active(loc)
        } else {
            loc
        };

        let activate_window = if activate {
            ActivateWindow::Yes
        } else {
            ActivateWindow::No
        };
        let sp = self.nuri_scratch_get_mut(loc);
        sp.ws.add_tile(
            tile,
            WorkspaceAddWindowTarget::Auto,
            activate_window,
            width,
            is_full_width,
            is_floating,
            None,
        );
        sp.window_arrived();
        if activate {
            sp.measure_unseen_slide();
        }

        // Without outputs nothing can be shown.
        activate && self.nuri_scratch_get(loc).shown
    }

    /// Moves a window out of the scratchpad at `loc` onto the active workspace of the scratchpad's
    /// monitor (the one under the overlay), placed as a new window. If that leaves the scratchpad
    /// empty, it hides, and `activate` focuses the window; otherwise the scratchpad keeps its
    /// state and its focus moves to its next window. Without outputs it does nothing.
    fn nuri_scratch_move_out(&mut self, loc: Loc, window: &W::Id, activate: bool) {
        let Loc::Monitor(mon_idx, sp_idx) = loc else {
            return;
        };
        let MonitorSet::Normal {
            monitors,
            active_monitor_idx,
            ..
        } = &mut self.monitor_set
        else {
            return;
        };
        let mon = &mut monitors[mon_idx];

        let Some((mut removed, _)) = mon.nuri_off_list_take_window(window) else {
            return;
        };
        // Placed as a new window: a move still running inside the scratchpad ends here.
        removed.tile.stop_move_animations();
        let sp = &mut mon.nuri_scratchpads.list[sp_idx];
        let is_empty = !sp.ws.has_windows();
        if is_empty {
            sp.set_shown(false);
        }

        let activate = activate && is_empty;
        let ws_id = mon.workspaces[mon.active_workspace_idx].id();
        mon.nuri_scratch_put_tile(removed, ws_id, activate);
        if activate {
            *active_monitor_idx = mon_idx;
        }
    }

    /// Hook of `send_initial_configure()` (`src/handlers/xdg_shell.rs`), after upstream picked
    /// the workspace `ws` to size the window for: the workspace it will really open on
    /// (`nuri_ws_configure()`).
    pub fn nuri_ws_initial<'a>(
        &'a self,
        toplevel: &ToplevelSurface,
        output: &Option<Output>,
        rules: &ResolvedWindowRules,
        ws: Option<&'a Workspace<W>>,
        wants_fullscreen: &Option<Option<Output>>,
        wants_maximized: &bool,
    ) -> Option<&'a Workspace<W>> {
        // nuri(pinned): mirrors the fullscreen and maximized conditions of
        // send_initial_configure()
        let fullscreen = (wants_fullscreen.is_some() && rules.open_fullscreen.is_none())
            || rules.open_fullscreen == Some(true);
        let maximized = (*wants_maximized && rules.open_maximized_to_edges.is_none())
            || rules.open_maximized_to_edges == Some(true);
        let normal = !fullscreen && !maximized;
        self.nuri_ws_configure(toplevel, output, rules, ws, normal)
    }

    /// The same hook in `unmaximize_request()` for a window that is not mapped yet: it will be
    /// normal, unless it is pending fullscreen, which this request leaves alone.
    pub fn nuri_ws_unmaximize<'a>(
        &'a self,
        toplevel: &ToplevelSurface,
        output: &Option<Output>,
        rules: &ResolvedWindowRules,
        ws: Option<&'a Workspace<W>>,
    ) -> Option<&'a Workspace<W>> {
        let normal = toplevel
            .with_pending_state(|state| !state.states.contains(xdg_toplevel::State::Fullscreen));
        self.nuri_ws_configure(toplevel, output, rules, ws, normal)
    }

    /// The hook of the five places that configure an unmapped window
    /// (`src/handlers/xdg_shell.rs`), after upstream picked the workspace `ws` to size it for:
    /// the workspace it will really open on, in the order the map follows
    /// (`src/handlers/compositor.rs`). `normal`: after this configure the window is to open
    /// neither fullscreen nor maximized. The hook runs before the site sets the pending state,
    /// so each site says it: `false` in `maximize_request()` and `fullscreen_request()`,
    /// `!is_pending_maximized` in `unfullscreen_request()`, and `nuri_ws_initial()` and
    /// `nuri_ws_unmaximize()` work it out.
    ///
    /// 1. Its parent, when the map will put it next to it (the same filter as there: the window
    ///    was configured for no output, or for the parent's). A parent in a scratchpad, shown or
    ///    hidden: that scratchpad. A pinned parent: its pinned layer for a `normal` window that
    ///    opens floating, `ws` otherwise. A parent on a workspace: `ws`, and the rules do not
    ///    apply; if `ws` is the scratchpad shown over the parent's monitor, the parent's own
    ///    workspace.
    /// 2. The `open-in-scratchpad` rule.
    /// 3. The `open-pinned` rule: for a `normal` window the pinned layer of `output` (not the
    ///    named workspace's, `nuri_pinned_rule_output()`); for another one the rule's
    ///    `open-on-workspace`, whose name upstream may not have saved
    ///    (`nuri_pinned_rule_named_workspace()`).
    /// 4. `ws`.
    pub fn nuri_ws_configure<'a>(
        &'a self,
        toplevel: &ToplevelSurface,
        output: &Option<Output>,
        rules: &ResolvedWindowRules,
        ws: Option<&'a Workspace<W>>,
        normal: bool,
    ) -> Option<&'a Workspace<W>> {
        let output = output.as_ref();
        // nuri(scratchpad): mirrors the target choice at map in src/handlers/compositor.rs (the
        // parent filter, and the parent before a rule's workspace)
        let parent = (toplevel.parent())
            .and_then(|parent| self.find_window_and_output(&parent))
            .filter(|(_, parent_output)| {
                parent_output.is_none() || output.is_none() || output == *parent_output
            });
        let Some((parent, _)) = parent else {
            let by_rule = self
                .nuri_scratch_rule_workspace(rules)
                .or_else(|| self.nuri_pinned_rule_workspace(rules, normal, output))
                .or_else(|| self.nuri_pinned_rule_named_workspace(rules, normal));
            return by_rule.or(ws);
        };

        if let Some(loc) = self.nuri_scratch_loc_of_window(parent.id()) {
            return Some(&self.nuri_scratch_get(loc).ws);
        }
        // A pinned parent: a window that opens floating joins its layer; one that opens tiled,
        // fullscreen or maximized goes where upstream picked
        // (`Layout::nuri_pinned_add_window()`).
        if let Some(pinned_ws) = self.nuri_pinned_ws(parent.id()) {
            return if rules.compute_open_floating(toplevel) && normal {
                Some(pinned_ws)
            } else {
                ws
            };
        }
        let is_scratch =
            |ws: &Workspace<W>| self.nuri_scratch_iter().any(|(_, sp)| sp.ws.id() == ws.id());
        if ws.is_some_and(is_scratch) {
            let mut workspaces = self.workspaces();
            return workspaces.find_map(|(_, _, ws)| ws.has_window(parent.id()).then_some(ws));
        }
        ws
    }

    /// The `open-in-scratchpad` window rule, at a new window's configure
    /// (`nuri_ws_configure()`): the workspace of the scratchpad it will open in, to size
    /// it for. The scratchpad exists: those named by a rule are created with the config.
    pub fn nuri_scratch_rule_workspace(
        &self,
        rules: &ResolvedWindowRules,
    ) -> Option<&Workspace<W>> {
        self.nuri_scratch_workspace(rules.open_in_scratchpad.as_deref()?)
    }

    /// The `open-in-scratchpad` window rule, when the window is mapped
    /// (`src/handlers/compositor.rs`): the id of the workspace of the scratchpad it opens in
    /// for `AddWindowTarget::Workspace`. `Layout::add_window()` then puts the window there
    /// without showing the scratchpad (`nuri_scratch_add_window()`).
    ///
    /// The find-or-create is defensive: in the compositor the scratchpad always exists here,
    /// because `config_names()` creates every scratchpad a rule names at startup and at each
    /// reload (before the window rules are recomputed), and scratchpads are never removed. Only
    /// tests that skip the config reach the creation. A scratchpad created here has no
    /// `scratchpad` section (those are created with the config too), so the defaults
    /// `Scratchpad::new()` gives it are its settings, as on every other creation by name.
    pub fn nuri_scratch_rule_target(&mut self, rules: &ResolvedWindowRules) -> Option<WorkspaceId> {
        let loc = self.nuri_scratch_find_or_create(rules.open_in_scratchpad.as_deref()?);
        Some(self.nuri_scratch_get(loc).ws.id())
    }

    /// Hook at the map of a new window (`src/handlers/compositor.rs`), over the workspace or
    /// output upstream picked: where a window rule of the fork sends it. The
    /// `open-in-scratchpad` rule first (`nuri_scratch_rule_target()`), then `open-pinned`
    /// (`nuri_pinned_rule_target()`) for a window that opens neither fullscreen nor maximized;
    /// else `workspace_id`, else the named workspace of an `open-pinned` rule that upstream
    /// did not save (`nuri_pinned_rule_named_workspace()`). Upstream puts a window with a
    /// parent next to its parent before it looks at this.
    pub fn nuri_rule_target(
        &mut self,
        rules: &ResolvedWindowRules,
        toplevel: &ToplevelSurface,
        output: Option<&Output>,
        workspace_id: Option<WorkspaceId>,
    ) -> Option<WorkspaceId> {
        if let Some(id) = self.nuri_scratch_rule_target(rules) {
            return Some(id);
        }
        let normal = toplevel.with_pending_state(|state| {
            !state.states.contains(xdg_toplevel::State::Fullscreen)
                && !state.states.contains(xdg_toplevel::State::Maximized)
        });
        self.nuri_pinned_rule_target(rules, normal, output).or(workspace_id).or_else(|| {
            let named = self.nuri_pinned_rule_named_workspace(rules, normal);
            named.map(|ws| ws.id())
        })
    }

    /// Hook of `Layout::add_window()`: the scratchpad the window goes into, if any, or
    /// `OffList::Pinned` for the child of a pinned window (upstream looks the parent up in the
    /// workspace lists and unwraps).
    pub(super) fn nuri_scratch_resolve_target(
        &self,
        target: &AddWindowTarget<W>,
    ) -> Option<OffList> {
        let shown_on = |mon_idx: usize| {
            let idx = self.nuri_monitors()[mon_idx].nuri_scratchpads.shown_idx()?;
            Some(Loc::Monitor(mon_idx, idx))
        };

        let in_pinned = match target {
            AddWindowTarget::NextTo(next_to) => self.nuri_pinned_has_window(next_to),
            // The open-pinned window rule.
            AddWindowTarget::Workspace(id) => self.nuri_pinned_iter().any(|(_, ws)| ws.id() == *id),
            _ => false,
        };
        if in_pinned {
            return Some(OffList::Pinned);
        }

        let loc = match target {
            AddWindowTarget::Auto => shown_on(self.nuri_active_monitor_idx()?),
            AddWindowTarget::Output(output) => {
                let mon_idx = self
                    .nuri_monitors()
                    .iter()
                    .position(|mon| mon.output == **output)?;
                shown_on(mon_idx)
            }
            AddWindowTarget::Workspace(id) => self.nuri_scratch_find(|sp| sp.ws.id() == *id),
            AddWindowTarget::NextTo(next_to) => self.nuri_scratch_loc_of_window(next_to),
        };
        loc.map(OffList::Scratchpad)
    }

    /// Hook of `Layout::add_window()`: adds a new window to the scratchpad at `loc` (from
    /// `nuri_scratch_resolve_target()`).
    #[allow(clippy::too_many_arguments)]
    pub(super) fn nuri_scratch_add_window(
        &mut self,
        loc: OffList,
        window: W,
        target: AddWindowTarget<W>,
        width: Option<niri_config::PresetSize>,
        height: Option<niri_config::PresetSize>,
        is_full_width: bool,
        is_floating: bool,
        activate: ActivateWindow,
    ) -> Option<&Output> {
        let OffList::Scratchpad(loc) = loc else {
            return self.nuri_pinned_add_window(
                window,
                target,
                width,
                height,
                is_full_width,
                is_floating,
                activate,
            );
        };
        let id = window.id().clone();

        // A window never shows a hidden scratchpad by opening in it, whatever brought it there
        // (the open-in-scratchpad rule, or a parent in the scratchpad) and whatever focus it asks
        // for (an activation token, open-focused true), like Hyprland's "silent".
        let is_shown = self.nuri_scratch_get(loc).shown;

        let sp = self.nuri_scratch_get_mut(loc);
        sp.window_arrived();
        let ws = &mut sp.ws;
        let ws_target = match target {
            AddWindowTarget::NextTo(next_to) => WorkspaceAddWindowTarget::NextTo(next_to),
            _ => WorkspaceAddWindowTarget::Auto,
        };
        ws.nuri_add_new_window(window, ws_target, activate, width, is_full_width, is_floating);

        // Set the default height for scrolling windows.
        if !is_floating {
            if let Some(height) = height {
                ws.set_window_height(Some(&id), SizeChange::from(height));
            }
        }

        // In a shown scratchpad, like upstream: an activated window focuses its monitor.
        if is_shown && activate.map_smart(|| false) {
            self.nuri_scratch_show(loc);
        }

        match loc {
            Loc::Monitor(mon_idx, _) => Some(&self.nuri_monitors()[mon_idx].output),
            Loc::NoOutputs(_) => None,
        }
    }

    /// Hook of `Layout::remove_window()`, for a window in the scratchpad at `loc`. Like
    /// upstream, a move about to start on the window ends first (the hook runs before upstream's
    /// own check).
    pub(super) fn nuri_scratch_remove_window(
        &mut self,
        loc: OffList,
        window: &W::Id,
        transaction: Transaction,
    ) -> Option<RemovedTile<W>> {
        if let Some(InteractiveMoveState::Starting { window_id, .. }) = &self.interactive_move {
            if window_id == window {
                // Ends a move that has not started: no window changes place.
                self.interactive_move_end(window);
            }
        }
        let ws = match loc {
            OffList::Scratchpad(loc) => &mut self.nuri_scratch_get_mut(loc).ws,
            OffList::Pinned => return self.nuri_pinned_remove_window(window, transaction),
        };
        Some(ws.remove_tile(window, transaction))
    }

    /// Hook of `Layout::interactive_move_begin()`: a drag starting on a window of a scratchpad
    /// (only in a shown one, on its own output: hidden scratchpads are not under the pointer),
    /// or on a pinned window.
    pub(super) fn nuri_scratch_interactive_move_begin(
        &mut self,
        window_id: &W::Id,
        output: &Output,
        start_pos_within_output: Point<f64, Logical>,
    ) -> Option<bool> {
        let pinned_pos = self.nuri_pinned_move_begin(window_id, output);
        let tile_pos = match self.nuri_scratch_loc_of_window(window_id) {
            Some(loc) => self
                .nuri_scratch_shown_tile(loc, window_id, output)
                .map(|(_, tile_pos)| tile_pos),
            // A pinned window; `None` for a window of a workspace, which upstream handles.
            None => pinned_pos?,
        };
        let Some(tile_pos) = tile_pos else {
            return Some(false);
        };
        let ws = self.nuri_scratch_ws(window_id)?;
        let tile = ws.tiles().find(|tile| tile.window().id() == window_id)?;

        // nuri(scratchpad): mirrors Layout::interactive_move_begin(), at zoom 1
        let is_floating = ws.is_floating(window_id);
        let window_offset = tile.window_loc();

        let pointer_offset_within_window = start_pos_within_output - tile_pos - window_offset;
        let window_size = tile.window_size();
        let pointer_ratio_within_window = (
            f64::clamp(pointer_offset_within_window.x / window_size.w, 0., 1.),
            f64::clamp(pointer_offset_within_window.y / window_size.h, 0., 1.),
        );

        self.interactive_move = Some(InteractiveMoveState::Starting {
            window_id: window_id.clone(),
            pointer_delta: Point::from((0., 0.)),
            pointer_ratio_within_window,
        });

        for mon in self.monitors_mut() {
            mon.dnd_scroll_gesture_begin();
        }

        // Lock the view for scrolling interactive move.
        if !is_floating {
            for ws in self.workspaces_mut() {
                ws.dnd_scroll_gesture_begin();
            }
        }

        Some(true)
    }

    /// The window's tile in the scratchpad at `loc` and where it is drawn on `output`, if the
    /// scratchpad is shown there (hidden scratchpads are not under the pointer).
    fn nuri_scratch_shown_tile(
        &self,
        loc: Loc,
        window: &W::Id,
        output: &Output,
    ) -> Option<(&Tile<W>, Point<f64, Logical>)> {
        let Loc::Monitor(mon_idx, idx) = loc else {
            return None;
        };
        let mon = &self.nuri_monitors()[mon_idx];
        let sp = &mon.nuri_scratchpads.list[idx];
        if !sp.shown || mon.output() != output {
            return None;
        }
        let geo = mon.nuri_scratch_geo();
        let (tile, tile_offset, _) = sp
            .ws
            .tiles_with_render_positions()
            .find(|(tile, _, _)| tile.window().id() == window)?;
        Some((tile, geo.loc + tile_offset))
    }

    /// Hook of `Layout::interactive_move_update()`: where the tile of a window starting to move in
    /// a shown scratchpad is drawn, to animate it to the pointer (`(position, zoom)`).
    pub(super) fn nuri_scratch_tile_render_pos(
        &self,
        window: &W::Id,
        output: &Output,
    ) -> Option<(Point<f64, Logical>, f64)> {
        let Some(loc) = self.nuri_scratch_loc_of_window(window) else {
            return self.nuri_pinned_tile_render_pos(window, output);
        };
        let (_, tile_pos) = self.nuri_scratch_shown_tile(loc, window, output)?;
        Some((tile_pos, 1.))
    }

    /// Hook at the start of `Layout::refresh()`: whether the window of a move about to start in a
    /// scratchpad is scrolling (upstream looks it up in the workspace list and unwraps).
    pub(super) fn nuri_scratch_starting_move_is_scrolling(&self) -> Option<bool> {
        let Some(InteractiveMoveState::Starting { window_id, .. }) = &self.interactive_move else {
            return None;
        };
        let ws = self.nuri_scratch_ws(window_id)?;
        Some(!ws.is_floating(window_id))
    }

    /// Hook of `Layout::update_insert_hint()`: with a scratchpad shown on the output of the move,
    /// the insert hint goes into it. Puts the move back and returns `None` if it handled it.
    pub(super) fn nuri_scratch_update_insert_hint(
        &mut self,
        move_: InteractiveMoveData<W>,
    ) -> Option<InteractiveMoveData<W>> {
        let handled = self
            .monitor_for_output_mut(&move_.output)
            .is_some_and(|mon| mon.nuri_scratch_update_insert_hint(&move_));
        if !handled {
            return Some(move_);
        }
        self.interactive_move = Some(InteractiveMoveState::Moving(move_));
        None
    }

    /// Hook of `Layout::interactive_move_update()`: the workspace a window dragged over `output`
    /// would drop into is the scratchpad shown there, not the workspace under it that
    /// `Monitor::insert_position()` finds. Upstream compares that id with the workspace whose
    /// `layout { }` override the dragged tile uses, and drops the override when they differ.
    pub(super) fn nuri_scratch_insert_ws_id(&self, output: &Output) -> Option<WorkspaceId> {
        let mon_idx = self.nuri_scratch_shown_mon_idx(output)?;
        let ws = self.nuri_monitors()[mon_idx].nuri_scratchpads.shown()?;
        Some(ws.id())
    }

    /// Hook of `Layout::interactive_move_end()`: a window dropped on a monitor showing a
    /// scratchpad goes into the scratchpad; otherwise one that was dragged out of a pinned
    /// layer goes back into one. Gives the move back if neither.
    pub(super) fn nuri_scratch_interactive_move_end(
        &mut self,
        move_: InteractiveMoveData<W>,
    ) -> Option<InteractiveMoveData<W>> {
        let MonitorSet::Normal {
            monitors,
            active_monitor_idx,
            ..
        } = &mut self.monitor_set
        else {
            return self.nuri_pinned_move_end(move_);
        };
        let Some(mon_idx) = monitors.iter().position(|mon| mon.output == move_.output) else {
            return self.nuri_pinned_move_end(move_);
        };
        let rv = monitors[mon_idx].nuri_scratch_drop(move_);
        if rv.is_none() {
            if let Some(idx) = monitors[mon_idx].nuri_scratchpads.shown_idx() {
                monitors[mon_idx].nuri_scratchpads.list[idx].window_arrived();
            }
            *active_monitor_idx = mon_idx;
            self.nuri_scratchpads.ipc_resync.set(true);
        }
        // No scratchpad shown there: a window dragged out of a pinned layer is pinned again.
        rv.and_then(|move_| self.nuri_pinned_move_end(move_))
    }

    /// For the IPC (`src/ipc/server/nuri_scratchpad.rs`): whether a dragged window was dropped
    /// into a scratchpad since the last call. A window has no workspace in IPC while it is
    /// dragged and none in a scratchpad, so no window event tells that it left its workspace
    /// for good.
    pub fn nuri_scratch_take_ipc_resync(&self) -> bool {
        self.nuri_scratchpads.ipc_resync.replace(false)
    }

    /// `Layout::workspaces()` followed by the shown scratchpads, each with the index of its
    /// monitor's active workspace: what a horizontal gesture names to reach the scratchpad
    /// (`nuri_scratch_view_offset_gesture_begin()`). For `src/input/move_grab.rs`, which looks the
    /// dragged window up to tell whether it floats and which workspace it would scroll. Then the
    /// pinned layers: without them a pinned window would count as tiled there, and a sideways
    /// drag of its titlebar would try to scroll a workspace and give up.
    pub fn nuri_workspaces(
        &self,
    ) -> impl Iterator<Item = (Option<&Monitor<W>>, usize, &Workspace<W>)> + '_ {
        let shown = self.nuri_monitors().iter().filter_map(|mon| {
            let ws = mon.nuri_scratchpads.shown()?;
            Some((Some(mon), mon.active_workspace_idx(), ws))
        });
        (self.workspaces().chain(shown)).chain(self.nuri_pinned_workspaces())
    }

    /// The workspace the focused window is in: the shown scratchpad of the active monitor, its
    /// pinned layer when that has the keyboard focus, or its active workspace. Unlike
    /// `Layout::active_workspace()`, which stays the normal workspace under them (IPC and
    /// accessibility report that one as focused and look its id up in the workspace list). For
    /// callers outside the layout: `set-dynamic-cast-window` (`src/input/mod.rs`).
    pub fn nuri_focus_workspace(&self) -> Option<&Workspace<W>> {
        Some(self.active_monitor_ref()?.nuri_focus_workspace_ref())
    }

    /// The windows that count as on the current workspace for `focus-window-previous` with the
    /// workspace scope (`src/input/mod.rs`): those of the shown scratchpad, or else those of
    /// the active workspace and the monitor's pinned windows, which are on every workspace.
    pub fn nuri_current_workspace(&self) -> Option<CurrentWorkspace<'_, W>> {
        let mon = self.active_monitor_ref()?;
        Some(CurrentWorkspace {
            ws: mon.nuri_active_workspace_ref(),
            pinned: mon.nuri_pinned_uncovered(),
        })
    }

    /// Whether a scratchpad is shown on `output`.
    pub fn nuri_scratch_is_shown_on(&self, output: &Output) -> bool {
        self.nuri_scratch_shown_mon_idx(output).is_some()
    }

    /// The monitor showing a scratchpad on `output`, if any.
    fn nuri_scratch_shown_mon_idx(&self, output: &Output) -> Option<usize> {
        self.nuri_monitors()
            .iter()
            .position(|mon| mon.output == *output && mon.nuri_scratchpads.is_shown())
    }

    /// Hook of `Layout::view_offset_gesture_begin()`: a horizontal gesture on the active workspace
    /// of a monitor showing a scratchpad scrolls the scratchpad instead. Returns whether it
    /// handled the gesture.
    pub(super) fn nuri_scratch_view_offset_gesture_begin(
        &mut self,
        output: &Output,
        workspace_idx: Option<usize>,
        is_touchpad: bool,
    ) -> bool {
        if self.overview_open {
            return false;
        }
        let Some(mon_idx) = self.nuri_scratch_shown_mon_idx(output) else {
            return false;
        };
        let monitors = monitors_mut(&mut self.monitor_set);
        if workspace_idx.is_some_and(|idx| idx != monitors[mon_idx].active_workspace_idx) {
            return false;
        }

        // Cancel the gesture everywhere else, like view_offset_gesture_begin().
        for mon in monitors.iter_mut() {
            for ws in mon.nuri_workspaces_mut() {
                ws.view_offset_gesture_end(None);
            }
        }
        if let Some(ws) = monitors[mon_idx].nuri_scratchpads.shown_mut() {
            ws.view_offset_gesture_begin(is_touchpad);
        }
        true
    }

    /// Hook of `Layout::view_offset_gesture_update()`: a gesture going on in a scratchpad.
    pub(super) fn nuri_scratch_view_offset_gesture_update(
        &mut self,
        delta_x: f64,
        timestamp: std::time::Duration,
        is_touchpad: bool,
    ) -> Option<Option<Output>> {
        for mon in self.monitors_mut() {
            for ws in mon.nuri_scratchpads.workspaces_mut() {
                let rv = ws.view_offset_gesture_update(delta_x, timestamp, is_touchpad);
                if let Some(refresh) = rv {
                    return Some(refresh.then(|| mon.output.clone()));
                }
            }
        }
        None
    }

    /// Hook of `Layout::view_offset_gesture_end()`.
    pub(super) fn nuri_scratch_view_offset_gesture_end(
        &mut self,
        is_touchpad: Option<bool>,
    ) -> Option<Output> {
        for mon in self.monitors_mut() {
            for ws in mon.nuri_scratchpads.workspaces_mut() {
                if ws.view_offset_gesture_end(is_touchpad) {
                    return Some(mon.output.clone());
                }
            }
        }
        None
    }

    /// A press (click, tap or pen tip) at this position of `output`: whether it was on the dim
    /// backdrop of a scratchpad shown there (a position with no scratchpad window). Such a press
    /// hides the scratchpad, unless its `hide-on-backdrop-click` is off, and the caller consumes
    /// it, hidden or not, so that it never reaches what is under the backdrop. The caller checks
    /// that nothing above the layout (layer-shell surfaces, grabs, the lock screen) takes the
    /// press.
    pub fn nuri_scratch_press_on_backdrop(
        &mut self,
        output: &Output,
        pos_within_output: Point<f64, Logical>,
    ) -> bool {
        if self
            .interactive_moved_window_under(output, pos_within_output)
            .is_some()
        {
            return false;
        }
        let Some(mon) = self.monitor_for_output_mut(output) else {
            return false;
        };
        if !mon.nuri_scratch_is_backdrop_under(pos_within_output) {
            return false;
        }
        if mon.nuri_scratchpads.shown_hides_on_backdrop_click() {
            mon.nuri_scratchpads.hide();
        }
        true
    }

    /// Hook of `Layout::find_window_and_output()`.
    pub(super) fn nuri_scratch_find_wl_surface(
        &self,
        wl_surface: &WlSurface,
    ) -> Option<(&W, Option<&Output>)> {
        let scratchpads = self.nuri_scratch_iter().map(|(mon, sp)| (mon, &sp.ws));
        scratchpads.chain(self.nuri_pinned_iter()).find_map(|(mon, ws)| {
            let window = ws.find_wl_surface(wl_surface)?;
            Some((window, mon.map(|mon| &mon.output)))
        })
    }

    /// Hook of `Layout::find_window_and_output_mut()`.
    pub(super) fn nuri_scratch_find_wl_surface_mut(
        &mut self,
        wl_surface: &WlSurface,
    ) -> Option<(&mut W, Option<&Output>)> {
        for mon in monitors_mut(&mut self.monitor_set) {
            for ws in mon.nuri_scratchpads.workspaces_mut() {
                if let Some(window) = ws.find_wl_surface_mut(wl_surface) {
                    return Some((window, Some(&mon.output)));
                }
            }
        }
        for ws in self.nuri_scratchpads.workspaces_mut() {
            if let Some(window) = ws.find_wl_surface_mut(wl_surface) {
                return Some((window, None));
            }
        }
        None
    }

    /// Hook of `Layout::popup_target_rect()`.
    pub(super) fn nuri_scratch_popup_target_rect(
        &self,
        window: &W::Id,
        overflow: bool,
    ) -> Option<Rectangle<f64, Logical>> {
        self.nuri_scratch_ws(window)?
            .popup_target_rect(window, overflow)
    }

    /// Hook of `Layout::should_trigger_focus_follows_mouse_on()`: only on a shown scratchpad;
    /// on a pinned window whenever no scratchpad is shown over it, since it is on every
    /// workspace, the one a switch is animating to included (upstream looks the window up in
    /// the workspace lists and unwraps).
    pub(super) fn nuri_scratch_window_is_shown(&self, window: &W::Id) -> Option<bool> {
        let Some(loc) = self.nuri_scratch_loc_of_window(window) else {
            let (mon, _) = (self.nuri_pinned_iter()).find(|(_, ws)| ws.has_window(window))?;
            return Some(mon.is_some_and(|mon| mon.nuri_pinned_uncovered().is_some()));
        };
        Some(self.nuri_scratch_get(loc).shown)
    }

    /// Hook of `Layout::activate_window()` and `activate_window_without_raising()`: activating a
    /// window of a hidden scratchpad shows the scratchpad on its monitor. Activating a pinned
    /// window gives its layer the keyboard focus, and activating a window of a workspace takes
    /// it from the layer.
    pub(super) fn nuri_scratch_activate_window(&mut self, window: &W::Id, raise: bool) -> bool {
        let Some(loc) = self.nuri_scratch_loc_of_window(window) else {
            if self.nuri_pinned_activate_window(window, raise) {
                return true;
            }
            self.nuri_pinned_unfocus_for(window);
            return false;
        };

        let ws = &mut self.nuri_scratch_get_mut(loc).ws;
        if raise {
            ws.activate_window(window);
        } else {
            ws.activate_window_without_raising(window);
        }

        self.nuri_scratch_show(loc);
        true
    }

    /// Hook of `Layout::with_windows()`: scratchpad windows have no workspace in IPC and no
    /// position, like an interactively moved window.
    pub(super) fn nuri_scratch_with_windows(
        &self,
        f: &mut impl FnMut(&W, Option<&Output>, Option<WorkspaceId>, WindowLayout),
    ) {
        for (mon, sp) in self.nuri_scratch_iter() {
            for tile in sp.ws.tiles() {
                let layout = tile.ipc_layout_template();
                f(tile.window(), mon.map(|mon| &mon.output), None, layout);
            }
        }
        // Pinned windows have no workspace either, but they are on screen: with their position.
        for (mon, ws) in self.nuri_pinned_iter() {
            for (tile, layout) in ws.tiles_with_ipc_layouts() {
                f(tile.window(), mon.map(|mon| &mon.output), None, layout);
            }
        }
    }

    /// Hook of `Layout::with_windows_mut()`.
    pub(super) fn nuri_scratch_with_windows_mut(
        &mut self,
        f: &mut impl FnMut(&mut W, Option<&Output>),
    ) {
        for mon in monitors_mut(&mut self.monitor_set) {
            for win in mon.nuri_scratchpads.windows_mut() {
                f(win, Some(&mon.output));
            }
        }
        for win in self.nuri_scratchpads.windows_mut() {
            f(win, None);
        }
    }

    /// Hook of `Layout::windows()`, and the IPC event stream (`src/ipc/server/nuri_scratchpad.rs`):
    /// the windows that are in no workspace list, those of the scratchpads and the pinned ones.
    pub fn nuri_scratch_windows(&self) -> impl Iterator<Item = (Option<&Monitor<W>>, &W)> + '_ {
        let scratchpads = self.nuri_scratch_iter().map(|(mon, sp)| (mon, &sp.ws));
        scratchpads
            .chain(self.nuri_pinned_iter())
            .flat_map(|(mon, ws)| ws.windows().map(move |win| (mon, win)))
    }

    /// Hook of the Alt-Tab list (`src/ui/mru.rs`): every scratchpad window with its output and
    /// whether its scratchpad is shown, then every pinned window with its output and whether it
    /// counts as on the current workspace there (it is on all of them, unless a scratchpad is
    /// shown, which is then the current workspace).
    pub fn nuri_scratch_windows_for_mru(
        &self,
    ) -> impl Iterator<Item = (Option<&Output>, bool, &W)> + '_ {
        let scratchpads = self.nuri_scratch_iter().flat_map(|(mon, sp)| {
            let output = mon.map(|mon| &mon.output);
            sp.ws.windows().map(move |win| (output, sp.shown, win))
        });
        let pinned = self.nuri_pinned_iter().flat_map(|(mon, ws)| {
            let output = mon.map(|mon| &mon.output);
            let is_current = mon.is_some_and(|mon| mon.nuri_pinned_uncovered().is_some());
            ws.windows().map(move |win| (output, is_current, win))
        });
        scratchpads.chain(pinned)
    }

    /// Hook of `Layout::set_workspace_name()` and `unset_workspace_name()`: they name the active
    /// workspace through `active_workspace_mut()`, which is the shown scratchpad or the pinned
    /// layer that has the keyboard focus; then this is a reference to the normal workspace
    /// underneath instead.
    pub(super) fn nuri_scratch_underlying_ref(&self) -> Option<niri_config::WorkspaceReference> {
        let mon = self.active_monitor_ref()?;
        mon.nuri_off_list_focus()?;
        let id = mon.active_workspace_ref().id();
        Some(niri_config::WorkspaceReference::Id(id.get()))
    }

    /// Hook of `Layout::find_workspace_by_ref()`: a scratchpad's workspace is never a target,
    /// nor is a pinned layer.
    pub(super) fn nuri_scratch_is_ref(&self, reference: &niri_config::WorkspaceReference) -> bool {
        let niri_config::WorkspaceReference::Id(id) = reference else {
            return false;
        };
        let scratchpads = self.nuri_scratch_iter().map(|(_, sp)| &sp.ws);
        let pinned = self.nuri_pinned_iter().map(|(_, ws)| ws);
        scratchpads.chain(pinned).any(|ws| ws.id().get() == *id)
    }

    /// Hook of `Layout::move_to_output()`: moves a window out of a scratchpad or a pinned layer
    /// (the given one, or the focused one of the active monitor's shown scratchpad or focused
    /// pinned layer) to a workspace of `output`. A pinned window stays pinned on the monitor it
    /// moves to (`move-window-to-monitor`), and is unpinned onto workspace `target_ws_idx`
    /// there when one is given (`move-window-to-workspace` across monitors). The focus follows
    /// the focused window, as upstream's does. Returns whether it was its business.
    pub(super) fn nuri_scratch_move_to_output(
        &mut self,
        window: Option<&W::Id>,
        output: &Output,
        target_ws_idx: Option<usize>,
        activate: ActivateWindow,
    ) -> bool {
        if let Some(InteractiveMoveState::Moving(move_)) = &self.interactive_move {
            if window.is_none_or(|win| win == move_.tile.window().id()) {
                return false;
            }
        }

        // Waiting without an output: off the lists, and nowhere to go.
        let waits = |window: &W::Id| {
            let mut off_list = self.nuri_scratchpads.workspaces();
            off_list.any(|ws| ws.has_window(window))
        };
        let MonitorSet::Normal {
            monitors,
            active_monitor_idx,
            ..
        } = &mut self.monitor_set
        else {
            return window.is_some_and(waits);
        };

        let mon_idx = match window {
            Some(window) => {
                let has = |mon: &Monitor<W>| mon.nuri_off_list_window(Some(window)).is_some();
                match monitors.iter().position(has) {
                    Some(mon_idx) => mon_idx,
                    None => return waits(window),
                }
            }
            None => *active_monitor_idx,
        };
        let Some(window) = monitors[mon_idx].nuri_off_list_window(window) else {
            return false;
        };
        let Some(new_idx) = monitors.iter().position(|mon| &mon.output == output) else {
            return true;
        };
        let Some(window) = window else {
            return true;
        };

        // Where it goes: a workspace, or for a pinned window without one given, the pinned
        // layer of the other monitor.
        let is_pinned = monitors[mon_idx].nuri_pinned_has_window(&window);
        let stays_pinned = is_pinned && target_ws_idx.is_none();
        let ws_id = if stays_pinned {
            if new_idx == mon_idx {
                return true;
            }
            None
        } else {
            let workspace_idx = target_ws_idx.unwrap_or(monitors[new_idx].active_workspace_idx);
            let Some(ws) = monitors[new_idx].workspaces.get(workspace_idx) else {
                return true;
            };
            Some(ws.id())
        };

        let Some((mut removed, was_focused)) = monitors[mon_idx].nuri_off_list_take_window(&window)
        else {
            return true;
        };
        // nuri(scratchpad): mirrors Layout::move_to_output() (Monitor::move_to_workspace() animates
        // the move instead, so the Monitor hook does not stop the move animations).
        removed.tile.stop_move_animations();

        let activate = activate.map_smart(|| mon_idx == *active_monitor_idx && was_focused);
        let mon = &mut monitors[new_idx];
        let focused = match ws_id {
            Some(ws_id) => {
                mon.nuri_scratch_put_tile(removed, ws_id, activate);
                activate
            }
            None => mon.nuri_pinned_put_tile(removed, activate),
        };
        if focused {
            *active_monitor_idx = new_idx;
        }

        true
    }

    /// Hook of `Layout::store_unmap_snapshot()`, for a window in the scratchpad at `loc`.
    pub(super) fn nuri_scratch_store_unmap_snapshot(
        &mut self,
        loc: OffList,
        renderer: &mut smithay::backend::renderer::gles::GlesRenderer,
        xray: Option<&mut crate::render_helpers::xray::Xray>,
        xray_has_blocked_out_layers: bool,
        window: &W::Id,
    ) {
        // Where the overlay is drawn (zoom 1), like a workspace's render geometry.
        let xray_pos = match loc {
            OffList::Scratchpad(Loc::Monitor(mon_idx, _)) => {
                let mon = &self.nuri_monitors()[mon_idx];
                XrayPos::new(mon.nuri_scratch_geo().loc, 1.)
            }
            // A pinned layer is drawn at the output's origin at zoom 1 too.
            OffList::Scratchpad(Loc::NoOutputs(_)) | OffList::Pinned => XrayPos::default(),
        };
        let Some(ws) = self.nuri_scratch_ws_mut(window) else {
            return;
        };
        ws.store_unmap_snapshot_if_empty(
            renderer,
            xray,
            xray_has_blocked_out_layers,
            xray_pos,
            window,
        );
    }

    /// Hook at the end of `Layout::refresh()`, with the `ongoing_scrolling_dnd` it computed.
    pub(super) fn nuri_scratch_refresh(&mut self, ongoing_scrolling_dnd: Option<bool>) {
        let is_moving = matches!(self.interactive_move, Some(InteractiveMoveState::Moving(_)));
        match &mut self.monitor_set {
            MonitorSet::Normal {
                monitors,
                active_monitor_idx,
                ..
            } => {
                for (idx, mon) in monitors.iter_mut().enumerate() {
                    let is_active = self.is_active && idx == *active_monitor_idx && !is_moving;
                    mon.nuri_pinned_drop_stale_focus();
                    let pinned_active = is_active && mon.nuri_pinned_focused();
                    mon.nuri_scratchpads.refresh(
                        is_active,
                        pinned_active,
                        ongoing_scrolling_dnd,
                        is_moving,
                    );
                }
            }
            MonitorSet::NoOutputs { .. } => (),
        }
        self.nuri_scratchpads
            .refresh(false, false, ongoing_scrolling_dnd, is_moving);
    }

    /// Hook of `Layout::set_monitors_overview_state()`: opening the overview hides scratchpads,
    /// without the animation (the overview zooms the workspaces out at the same time).
    pub(super) fn nuri_scratch_hide_for_overview(&mut self) {
        if !self.overview_open {
            return;
        }
        for mon in self.monitors_mut() {
            mon.nuri_scratchpads.hide_instantly();
            // The overview belongs to the workspaces.
            mon.nuri_scratchpads.pinned_unfocus();
        }
    }

    /// Hook at the start of `Layout::remove_output()`: the output's scratchpads wait in the
    /// no-outputs list until `nuri_scratch_attach_waiting()` at the end.
    pub(super) fn nuri_scratch_remove_output(&mut self, output: &Output) {
        let Some(mon) = self.monitor_for_output_mut(output) else {
            return;
        };
        let list = std::mem::take(&mut mon.nuri_scratchpads.list);
        self.nuri_scratchpads.list.extend(list);
        self.nuri_pinned_remove_output(output);
    }

    /// Hook at the end of `Layout::add_output()` and `remove_output()`: the scratchpads waiting in
    /// the no-outputs list go, hidden, to the primary monitor (after an add_output() it is the
    /// only one, since with outputs the list is empty), or stay there without an output.
    pub(super) fn nuri_scratch_attach_waiting(&mut self) {
        self.nuri_pinned_attach_waiting();
        self.nuri_pinned_ensure_for_rule();
        let waiting = std::mem::take(&mut self.nuri_scratchpads.list);
        match &mut self.monitor_set {
            MonitorSet::Normal {
                monitors,
                primary_idx,
                ..
            } => {
                let mon = &mut monitors[*primary_idx];
                for sp in waiting {
                    mon.nuri_scratch_adopt(sp);
                }
            }
            MonitorSet::NoOutputs { .. } => {
                for sp in waiting {
                    self.nuri_scratchpads.adopt(sp, None, self.options.clone());
                }
            }
        }
    }

    /// What holds for every workspace off the lists, a scratchpad or a pinned layer, on monitor
    /// `mon` or waiting without outputs. `ids`: the workspace ids seen so far.
    #[cfg(test)]
    fn nuri_off_list_verify_invariants(
        &self,
        mon: Option<&Monitor<W>>,
        ws: &Workspace<W>,
        ids: &mut std::collections::HashSet<WorkspaceId>,
        move_win_id: Option<&W::Id>,
    ) {
        assert!(ids.insert(ws.id()), "the id of a workspace off the lists is unique");
        assert!(ws.name().is_none(), "a workspace off the lists has no name");
        assert_eq!(self.clock, ws.clock);
        match mon {
            Some(mon) => {
                assert_eq!(ws.current_output(), Some(&mon.output));
                // Its view is the output; only its working area follows its band.
                assert_eq!(ws.view_size(), super::output_size(&mon.output));
                let scale = mon.output.current_scale().fractional_scale();
                let area = super::workspace::compute_working_area(&mon.output);
                assert_eq!(
                    ws.working_area(),
                    ws.nuri_working_area(area, scale),
                    "its working area follows its output and its band"
                );
                assert_eq!(
                    ws.base_options, mon.options,
                    "its base options are its monitor's options"
                );
            }
            None => {
                assert!(ws.current_output().is_none());
                assert_eq!(ws.base_options, self.options);
            }
        }
        ws.verify_invariants(move_win_id);
    }

    /// Hook at the start of `Layout::verify_invariants()`.
    #[cfg(test)]
    pub(super) fn nuri_scratch_verify_invariants(&self) {
        use std::collections::HashSet;

        let move_win_id = match &self.interactive_move {
            Some(InteractiveMoveState::Starting { window_id, .. }) => Some(window_id.clone()),
            _ => None,
        };

        let mut names = HashSet::new();
        let mut ids: HashSet<_> = self.workspaces().map(|(_, _, ws)| ws.id()).collect();
        for (mon, sp) in self.nuri_scratch_iter() {
            assert!(names.insert(sp.config.name.clone()), "scratchpad names must be unique");
            self.nuri_off_list_verify_invariants(mon, &sp.ws, &mut ids, move_win_id.as_ref());

            let band = sp.ws.nuri_band;
            assert_eq!(band, Band::of(&sp.config), "the band must follow the config");
            assert!(band.width > 0. && band.width <= 1.);
            assert!(band.height > 0. && band.height <= 1.);
            if mon.is_none() {
                assert!(!sp.shown, "a scratchpad without an output cannot be shown");
                assert!(sp.anim.is_none(), "a scratchpad without an output cannot animate");
            }
            if self.overview_open {
                assert!(!sp.shown, "the overview and a shown scratchpad exclude each other");
            }
            if let Some(show) = &sp.anim {
                assert_eq!(
                    show.anim.to(),
                    sp.target(),
                    "a scratchpad animates towards its logical state"
                );
            }
        }
        for (mon, ws) in self.nuri_pinned_iter() {
            self.nuri_off_list_verify_invariants(mon, ws, &mut ids, move_win_id.as_ref());
        }

        if matches!(self.monitor_set, MonitorSet::Normal { .. }) {
            assert!(
                self.nuri_scratchpads.list.is_empty(),
                "with outputs, every scratchpad is on a monitor"
            );
        }

        for mon in self.nuri_monitors() {
            let shown = mon.nuri_scratchpads.list.iter().filter(|sp| sp.shown);
            assert!(shown.count() <= 1, "at most one shown scratchpad per monitor");
            if mon.nuri_scratchpads.is_shown() {
                assert!(
                    !mon.nuri_has_dnd_scroll_gesture(),
                    "no drag scrolls the workspaces under a shown scratchpad"
                );
            }
        }

        self.nuri_pinned_verify_invariants();

        let mut seen = Vec::new();
        for (_, win) in self.windows() {
            assert!(!seen.contains(&win.id()), "a window must be in one place");
            seen.push(win.id());
        }
    }

    /// For tests: the names of the scratchpads shown, per monitor output name.
    #[cfg(test)]
    pub(super) fn nuri_scratch_shown_names(&self) -> Vec<(String, String)> {
        self.nuri_monitors()
            .iter()
            .flat_map(|mon| {
                mon.nuri_scratchpads
                    .list
                    .iter()
                    .filter(|sp| sp.shown)
                    .map(|sp| (mon.output_name().clone(), sp.config.name.clone()))
            })
            .collect()
    }

    /// For tests: the scratchpad a window is in.
    #[cfg(test)]
    pub(super) fn nuri_scratch_name_of_window(&self, window: &W::Id) -> Option<String> {
        let loc = self.nuri_scratch_loc_of_window(window)?;
        Some(self.nuri_scratch_get(loc).config.name.clone())
    }

    /// For tests: whether a scratchpad is shown, whether it is animating and its show progress.
    #[cfg(test)]
    pub(super) fn nuri_scratch_anim_state(&self, name: &str) -> Option<(bool, bool, f64)> {
        let sp = self.nuri_scratch_get(self.nuri_scratch_find_by_name(name)?);
        Some((sp.shown, sp.anim.is_some(), sp.progress()))
    }

    /// The workspace of a scratchpad.
    pub(super) fn nuri_scratch_workspace(&self, name: &str) -> Option<&Workspace<W>> {
        let loc = self.nuri_scratch_find_by_name(name)?;
        Some(&self.nuri_scratch_get(loc).ws)
    }
}
