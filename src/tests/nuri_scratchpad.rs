//! nuri(scratchpad): the handler side of scratchpads, with a real client: the `scratchpad`
//! config section and the `open-in-scratchpad` window rule at a window's configure and map.
//! The layout side is tested in `src/layout/tests/nuri_scratchpad.rs`.

use niri_config::{Action, Config};
use smithay::backend::input::{InputTime, MouseButton};
use smithay::reexports::wayland_protocols::xdg::shell::client::xdg_toplevel::XdgToplevel;
use smithay::reexports::wayland_protocols_wlr::layer_shell::v1::client::zwlr_layer_shell_v1::Layer;
use smithay::reexports::wayland_protocols_wlr::layer_shell::v1::client::zwlr_layer_surface_v1::{
    Anchor, KeyboardInteractivity,
};

use smithay::utils::Point;
use wayland_client::protocol::wl_surface::WlSurface;

use super::client::{ClientId, LayerConfigureProps};
use super::*;

const CONFIG: &str = r#"
scratchpad "console" {
    height 0.5
}

workspace "ws"

window-rule {
    match title="console"
    open-in-scratchpad "console"
    // The scratchpad wins over a workspace, and a window that asks for focus does not show it.
    open-on-workspace "ws"
    open-focused true
}
"#;

pub(super) fn fixture(config: &str) -> (Fixture, ClientId) {
    let mut f = Fixture::with_config(Config::parse_mem(config).unwrap());
    f.add_output(1, (1920, 1080));
    let id = f.add_client();
    (f, id)
}

fn scratch_window_count(f: &mut Fixture) -> usize {
    f.niri().layout.nuri_scratch_windows().count()
}

fn is_scratchpad_shown(f: &mut Fixture) -> bool {
    let mon = f.niri().layout.active_monitor_ref().unwrap();
    mon.nuri_scratch_is_shown()
}

#[test]
fn rule_opens_in_a_hidden_console_with_its_size() {
    let (mut f, id) = fixture(CONFIG);

    let window = f.client(id).create_window();
    let surface = window.surface.clone();
    window.set_title("console");
    window.commit();
    f.roundtrip(id);

    // The first configure is for the console's band: half of the 1080 px, minus the gaps.
    let window = f.client(id).window(&surface);
    assert_eq!(
        window.format_recent_configures(),
        "size: 936 × 508, bounds: 1888 × 508, states: []"
    );

    window.attach_new_buffer();
    window.ack_last_and_commit();
    f.double_roundtrip(id);

    // It opened inside the scratchpad, which stays hidden, and did not take the focus.
    assert_eq!(scratch_window_count(&mut f), 1);
    assert!(!is_scratchpad_shown(&mut f));
    assert!(f.niri().layout.focus().is_none());
    assert_eq!(f.niri().layout.windows().count(), 1);
    let on_workspaces: usize = (f.niri().layout.workspaces())
        .map(|(_, _, ws)| ws.windows().count())
        .sum();
    assert_eq!(on_workspaces, 0);

    // Showing the scratchpad focuses the window.
    f.niri().layout.toggle_scratchpad("console");
    assert!(is_scratchpad_shown(&mut f));
    assert!(f.niri().layout.focus().is_some());

    // A window the rule does not match opens on the workspace, at the full height, once the
    // scratchpad is hidden again.
    f.niri().layout.toggle_scratchpad("console");
    let window = f.client(id).create_window();
    let surface = window.surface.clone();
    window.commit();
    f.roundtrip(id);
    let window = f.client(id).window(&surface);
    assert_eq!(
        window.format_recent_configures(),
        "size: 936 × 1048, bounds: 1888 × 1048, states: []"
    );
}

#[test]
fn rule_window_maximized_before_it_maps_fills_the_band() {
    let (mut f, id) = fixture(CONFIG);

    let window = f.client(id).create_window();
    let surface = window.surface.clone();
    window.set_title("console");
    window.commit();
    f.roundtrip(id);
    let window = f.client(id).window(&surface);
    let _ = window.format_recent_configures();

    // The reconfigure of an unmapped window is sized for the scratchpad too.
    window.set_maximized();
    f.roundtrip(id);
    let window = f.client(id).window(&surface);
    assert_eq!(
        window.format_recent_configures(),
        "size: 1920 × 540, bounds: 1888 × 508, states: [Maximized]"
    );

    window.unset_maximized();
    f.roundtrip(id);
    let window = f.client(id).window(&surface);
    assert_eq!(
        window.format_recent_configures(),
        "size: 936 × 508, bounds: 1888 × 508, states: []"
    );

    window.attach_new_buffer();
    window.ack_last_and_commit();
    f.double_roundtrip(id);
    assert_eq!(scratch_window_count(&mut f), 1);
    assert!(!is_scratchpad_shown(&mut f));
}

#[test]
fn rule_window_fullscreened_before_it_maps_keeps_the_band_for_later() {
    let (mut f, id) = fixture(CONFIG);

    let window = f.client(id).create_window();
    let surface = window.surface.clone();
    window.set_title("console");
    window.commit();
    f.roundtrip(id);
    let window = f.client(id).window(&surface);
    let _ = window.format_recent_configures();

    // Fullscreen covers the output; the bounds are still the scratchpad's band.
    window.set_fullscreen(None);
    f.roundtrip(id);
    let window = f.client(id).window(&surface);
    assert_eq!(
        window.format_recent_configures(),
        "size: 1920 × 1080, bounds: 1888 × 508, states: [Fullscreen]"
    );

    window.unset_fullscreen();
    f.roundtrip(id);
    let window = f.client(id).window(&surface);
    assert_eq!(
        window.format_recent_configures(),
        "size: 936 × 508, bounds: 1888 × 508, states: []"
    );
}

#[test]
fn toggle_takes_the_keyboard_from_an_on_demand_layer_surface() {
    let (mut f, id) = fixture(CONFIG);

    // A panel with on-demand keyboard focus that was clicked: it has the keyboard.
    let layer = f.client(id).create_layer(None, Layer::Top, "");
    let surface = layer.surface.clone();
    layer.set_configure_props(LayerConfigureProps {
        anchor: Some(Anchor::Left | Anchor::Right | Anchor::Top),
        size: Some((0, 50)),
        kb_interactivity: Some(KeyboardInteractivity::OnDemand),
        ..Default::default()
    });
    layer.commit();
    f.roundtrip(id);
    let layer = f.client(id).layer(&surface);
    layer.attach_new_buffer();
    layer.set_size(100, 100);
    layer.ack_last_and_commit();
    f.double_roundtrip(id);

    let panel = f.niri().mapped_layer_surfaces.keys().next().cloned();
    assert!(panel.is_some());
    f.niri().focus_layer_surface_if_on_demand(panel);
    assert!(f.niri().layer_shell_on_demand_focus.is_some());

    // Showing a scratchpad gives the keyboard to the layout, like switching workspaces does.
    let toggle = Action::ToggleScratchpad("console".to_owned());
    f.niri_state().do_action(toggle, false, InputTime::now());
    assert!(is_scratchpad_shown(&mut f));
    assert!(f.niri().layer_shell_on_demand_focus.is_none());
}

// The second review round (2026-12-12).

/// Creates a window, with a title and a parent, and returns it with its first configure.
pub(super) fn create_window(
    f: &mut Fixture,
    id: ClientId,
    title: Option<&str>,
    parent: Option<&XdgToplevel>,
) -> (WlSurface, XdgToplevel, String) {
    let window = f.client(id).create_window();
    let surface = window.surface.clone();
    let toplevel = window.xdg_toplevel.clone();
    if let Some(title) = title {
        window.set_title(title);
    }
    window.set_parent(parent);
    window.commit();
    f.roundtrip(id);
    let configure = f.client(id).window(&surface).format_recent_configures();
    (surface, toplevel, configure)
}

fn map(f: &mut Fixture, id: ClientId, surface: &WlSurface) {
    let window = f.client(id).window(surface);
    window.attach_new_buffer();
    window.ack_last_and_commit();
    f.double_roundtrip(id);
}

fn workspace_window_count(f: &mut Fixture) -> usize {
    (f.niri().layout.workspaces())
        .map(|(_, _, ws)| ws.windows().count())
        .sum()
}

#[test]
fn a_matching_dialog_of_a_window_in_the_hidden_console_does_not_show_it() {
    let (mut f, id) = fixture(CONFIG);

    let (parent, parent_toplevel, _) = create_window(&mut f, id, Some("console"), None);
    map(&mut f, id, &parent);
    assert_eq!(scratch_window_count(&mut f), 1);
    assert!(!is_scratchpad_shown(&mut f));

    // The dialog matches the rule too (open-focused true) and has its parent in the hidden
    // console: it opens next to it, sized for the band, and the console stays hidden.
    let (child, _, configure) =
        create_window(&mut f, id, Some("console"), Some(&parent_toplevel));
    assert_eq!(configure, "size: 0 × 0, bounds: 1920 × 540, states: []");
    map(&mut f, id, &child);
    assert_eq!(scratch_window_count(&mut f), 2);
    assert_eq!(workspace_window_count(&mut f), 0);
    assert!(!is_scratchpad_shown(&mut f));
    assert!(f.niri().layout.focus().is_none());
}

#[test]
fn a_dialog_is_configured_for_where_its_parent_is() {
    let (mut f, id) = fixture(CONFIG);

    // A parent on the workspace: the dialog opens next to it, whatever the rule says, so its
    // first configure is for the workspace.
    let (parent, parent_toplevel, _) = create_window(&mut f, id, None, None);
    map(&mut f, id, &parent);
    assert_eq!(workspace_window_count(&mut f), 1);
    let (child, _, configure) =
        create_window(&mut f, id, Some("console"), Some(&parent_toplevel));
    assert_eq!(configure, "size: 0 × 0, bounds: 1920 × 1080, states: []");
    map(&mut f, id, &child);
    assert_eq!(workspace_window_count(&mut f), 2);
    assert_eq!(scratch_window_count(&mut f), 0);

    // The same with the console shown over the parent's workspace.
    f.niri().layout.toggle_scratchpad("console");
    assert!(is_scratchpad_shown(&mut f));
    let (_, _, configure) = create_window(&mut f, id, None, Some(&parent_toplevel));
    assert_eq!(configure, "size: 0 × 0, bounds: 1920 × 1080, states: []");
    f.niri().layout.toggle_scratchpad("console");

    // A parent in the hidden console: a dialog without the rule is sized for the band.
    let (parent, parent_toplevel, _) = create_window(&mut f, id, Some("console"), None);
    map(&mut f, id, &parent);
    assert_eq!(scratch_window_count(&mut f), 1);
    assert!(!is_scratchpad_shown(&mut f));
    let (child, _, configure) = create_window(&mut f, id, None, Some(&parent_toplevel));
    assert_eq!(configure, "size: 0 × 0, bounds: 1920 × 540, states: []");

    // The reconfigure of the unmapped dialog follows the parent as well.
    let window = f.client(id).window(&child);
    window.set_maximized();
    f.roundtrip(id);
    let window = f.client(id).window(&child);
    assert_eq!(
        window.format_recent_configures(),
        "size: 1920 × 540, bounds: 1888 × 508, states: [Maximized]"
    );
    map(&mut f, id, &child);
    assert_eq!(scratch_window_count(&mut f), 2);
    assert!(!is_scratchpad_shown(&mut f));
}

/// A panel on the top edge with on-demand keyboard focus that was clicked: it has the keyboard.
fn focused_on_demand_panel(f: &mut Fixture, id: ClientId) {
    let layer = f.client(id).create_layer(None, Layer::Top, "");
    let surface = layer.surface.clone();
    layer.set_configure_props(LayerConfigureProps {
        anchor: Some(Anchor::Left | Anchor::Right | Anchor::Top),
        size: Some((0, 50)),
        kb_interactivity: Some(KeyboardInteractivity::OnDemand),
        ..Default::default()
    });
    layer.commit();
    f.roundtrip(id);
    let layer = f.client(id).layer(&surface);
    layer.attach_new_buffer();
    layer.set_size(100, 100);
    layer.ack_last_and_commit();
    f.double_roundtrip(id);

    let panel = f.niri().mapped_layer_surfaces.keys().next().cloned();
    assert!(panel.is_some());
    f.niri().focus_layer_surface_if_on_demand(panel);
    assert!(f.niri().layer_shell_on_demand_focus.is_some());
}

/// The ids of the mapped windows, oldest first.
fn window_ids(f: &mut Fixture) -> Vec<u64> {
    let windows = f.niri().layout.windows();
    let mut ids: Vec<_> = windows.map(|(_, mapped)| mapped.id().get()).collect();
    ids.sort();
    ids
}

pub(super) fn pointer_location(f: &mut Fixture) -> Point<f64, smithay::utils::Logical> {
    f.niri().seat.get_pointer().unwrap().current_location()
}

#[test]
fn moving_a_window_takes_the_keyboard_from_a_panel_only_when_it_shows_the_scratchpad() {
    let (mut f, id) = fixture(CONFIG);

    let (first, _, _) = create_window(&mut f, id, None, None);
    map(&mut f, id, &first);
    let (second, _, _) = create_window(&mut f, id, None, None);
    map(&mut f, id, &second);
    let ids = window_ids(&mut f);
    let (first_id, second_id) = (ids[0], ids[1]);
    let focus = f.niri().layout.focus().map(|mapped| mapped.id().get());
    assert_eq!(focus, Some(second_id));
    focused_on_demand_panel(&mut f, id);

    // A quiet move, by id, of a window that is not focused: the panel keeps the keyboard.
    let quiet = Action::MoveWindowToScratchpadById {
        window_id: first_id,
        name: "notes".to_owned(),
        focus: true,
    };
    f.niri_state().do_action(quiet, false, InputTime::now());
    assert_eq!(scratch_window_count(&mut f), 1);
    assert!(!is_scratchpad_shown(&mut f));
    assert!(f.niri().layer_shell_on_demand_focus.is_some());

    // The focused window with focus=false: quiet as well.
    let quiet = Action::MoveWindowToScratchpad("notes".to_owned(), false);
    f.niri_state().do_action(quiet, false, InputTime::now());
    assert_eq!(scratch_window_count(&mut f), 2);
    assert!(!is_scratchpad_shown(&mut f));
    assert!(f.niri().layer_shell_on_demand_focus.is_some());

    // Back out by id, quietly, then the focused window with focus: the scratchpad is shown
    // with it, so the keyboard goes to the layout, as with toggle-scratchpad.
    let out = Action::MoveWindowToScratchpadById {
        window_id: second_id,
        name: "notes".to_owned(),
        focus: false,
    };
    f.niri_state().do_action(out, false, InputTime::now());
    assert_eq!(scratch_window_count(&mut f), 1);
    assert!(f.niri().layer_shell_on_demand_focus.is_some());
    let focus = f.niri().layout.focus().map(|mapped| mapped.id().get());
    assert_eq!(focus, Some(second_id));

    let show = Action::MoveWindowToScratchpad("notes".to_owned(), true);
    f.niri_state().do_action(show, false, InputTime::now());
    assert_eq!(scratch_window_count(&mut f), 2);
    assert!(is_scratchpad_shown(&mut f));
    assert!(f.niri().layer_shell_on_demand_focus.is_none());
}

#[test]
fn moving_a_window_warps_the_pointer_only_when_the_focus_changed() {
    let config = format!("{CONFIG}\ninput {{ warp-mouse-to-focus; }}");
    let mut f = Fixture::with_config(Config::parse_mem(&config).unwrap());
    f.add_output(1, (1920, 1080));
    let id = f.add_client();

    let (first, _, _) = create_window(&mut f, id, None, None);
    map(&mut f, id, &first);
    let (second, _, _) = create_window(&mut f, id, None, None);
    map(&mut f, id, &second);
    let ids = window_ids(&mut f);
    let focus = f.niri().layout.focus().map(|mapped| mapped.id().get());
    assert_eq!(focus, Some(ids[1]));
    assert!(f.niri().keyboard_focus.is_layout());
    // The pointer is outside both windows, in the gap at the bottom right corner.
    let pointer = Point::from((1915., 1075.));
    f.niri_state().move_cursor(pointer);
    assert_eq!(pointer_location(&mut f), pointer);

    // By id, a window that is not focused goes in quietly: the focus did not change, so the
    // pointer stays (like upstream's move-window-to-workspace by id).
    let quiet = Action::MoveWindowToScratchpadById {
        window_id: ids[0],
        name: "notes".to_owned(),
        focus: true,
    };
    f.niri_state().do_action(quiet, false, InputTime::now());
    assert_eq!(scratch_window_count(&mut f), 1);
    assert!(!is_scratchpad_shown(&mut f));
    assert_eq!(pointer_location(&mut f), pointer);

    // The focused window moves and stays focused, in its new place: the pointer follows it.
    let show = Action::MoveWindowToScratchpad("notes".to_owned(), true);
    f.niri_state().do_action(show, false, InputTime::now());
    assert!(is_scratchpad_shown(&mut f));
    assert_ne!(pointer_location(&mut f), pointer);
}

#[test]
fn a_click_on_the_backdrop_focuses_its_output_and_the_layout() {
    let (mut f, id) = fixture(CONFIG);
    f.add_output(2, (1920, 1080));
    focused_on_demand_panel(&mut f, id);

    // The console is shown on output 2, and output 1 is focused again.
    f.niri_focus_output(2);
    f.niri().layout.toggle_scratchpad("console");
    f.niri_focus_output(1);
    let (output1, output2) = (f.niri_output(1), f.niri_output(2));
    assert_eq!(f.niri().layout.active_output(), Some(&output1));
    assert!(f.niri().layout.nuri_scratch_is_shown_on(&output2));

    // A click on the backdrop on output 2, as a touch tap there does.
    let geo = f.niri().global_space.output_geometry(&output2).unwrap();
    let pos = geo.loc.to_f64() + Point::from((960., 900.));
    f.niri_state().move_cursor(pos);
    // Other buttons do nothing.
    assert!(!f.niri().nuri_scratch_backdrop_click(Some(MouseButton::Middle)));
    assert!(f.niri().layer_shell_on_demand_focus.is_some());
    assert!(f.niri().nuri_scratch_backdrop_click(Some(MouseButton::Left)));
    assert!(!f.niri().layout.nuri_scratch_is_shown_on(&output2));
    assert_eq!(f.niri().layout.active_output(), Some(&output2));
    assert!(f.niri().layer_shell_on_demand_focus.is_none());
}

#[test]
fn the_backdrop_covers_the_bottom_and_background_layers() {
    for layer_kind in [Layer::Bottom, Layer::Background] {
        let (mut f, id) = fixture(CONFIG);

        // A widget on the whole output, under the windows.
        let layer = f.client(id).create_layer(None, layer_kind, "");
        let surface = layer.surface.clone();
        layer.set_configure_props(LayerConfigureProps {
            anchor: Some(Anchor::all()),
            kb_interactivity: Some(KeyboardInteractivity::OnDemand),
            ..Default::default()
        });
        layer.commit();
        f.roundtrip(id);
        let layer = f.client(id).layer(&surface);
        layer.attach_new_buffer();
        layer.set_size(1920, 1080);
        layer.ack_last_and_commit();
        f.double_roundtrip(id);

        let pos = Point::from((960., 900.));
        let under = f.niri().contents_under(pos);
        assert!(under.layer.is_some() && under.surface.is_some());

        // Under the backdrop of a shown scratchpad it gets no hover, scroll, tap or pen tip:
        // every input path asks contents_under().
        f.niri().layout.toggle_scratchpad("console");
        let under = f.niri().contents_under(pos);
        assert!(under.layer.is_none(), "{layer_kind:?}");
        assert!(under.surface.is_none(), "{layer_kind:?}");
        assert!(under.window.is_none());

        // A tap there hides the scratchpad and is not delivered to the widget.
        f.niri().nuri_scratch_backdrop_tap(&under, pos, false);
        assert!(!is_scratchpad_shown(&mut f));

        // Hidden (even while it still fades out), the widget is reachable again.
        let under = f.niri().contents_under(pos);
        assert!(under.layer.is_some() && under.surface.is_some());
    }
}

// The `width` and `hide-on-backdrop-click` options (2026-12-12).

#[test]
fn rule_opens_in_a_narrow_console_with_its_size() {
    let config = CONFIG.replace("height 0.5", "height 0.5\n    width 0.5");
    let mut f = Fixture::with_config(Config::parse_mem(&config).unwrap());
    f.add_output(1, (1920, 1080));
    let id = f.add_client();

    // The first configure is for the band: half of the width and of the height, minus the gaps
    // (a column of half the band).
    let (surface, _, configure) = create_window(&mut f, id, Some("console"), None);
    assert_eq!(configure, "size: 456 × 508, bounds: 928 × 508, states: []");

    // Maximized before it maps: the band, not the output's width.
    let window = f.client(id).window(&surface);
    window.set_maximized();
    f.roundtrip(id);
    let window = f.client(id).window(&surface);
    assert_eq!(
        window.format_recent_configures(),
        "size: 960 × 540, bounds: 928 × 508, states: [Maximized]"
    );

    // Fullscreen covers the output.
    window.unset_maximized();
    f.roundtrip(id);
    let window = f.client(id).window(&surface);
    let _ = window.format_recent_configures();
    window.set_fullscreen(None);
    f.roundtrip(id);
    let window = f.client(id).window(&surface);
    assert_eq!(
        window.format_recent_configures(),
        "size: 1920 × 1080, bounds: 928 × 508, states: [Fullscreen]"
    );
}

#[test]
fn a_backdrop_click_with_the_flag_off_keeps_the_scratchpad_and_reaches_nothing() {
    for layer_kind in [Layer::Bottom, Layer::Background] {
        let config = CONFIG.replace("height 0.5", "height 0.5\n    hide-on-backdrop-click false");
        let mut f = Fixture::with_config(Config::parse_mem(&config).unwrap());
        f.add_output(1, (1920, 1080));
        let id = f.add_client();

        // A widget on the whole output, under the windows.
        let layer = f.client(id).create_layer(None, layer_kind, "");
        let surface = layer.surface.clone();
        layer.set_configure_props(LayerConfigureProps {
            anchor: Some(Anchor::all()),
            kb_interactivity: Some(KeyboardInteractivity::OnDemand),
            ..Default::default()
        });
        layer.commit();
        f.roundtrip(id);
        let layer = f.client(id).layer(&surface);
        layer.attach_new_buffer();
        layer.set_size(1920, 1080);
        layer.ack_last_and_commit();
        f.double_roundtrip(id);

        f.niri().layout.toggle_scratchpad("console");
        let pos = Point::from((960., 900.));
        f.niri_state().move_cursor(pos);

        // A click: taken (the caller consumes it), and the scratchpad stays shown.
        assert!(!f.niri().nuri_scratch_backdrop_click(Some(MouseButton::Middle)));
        assert!(f.niri().nuri_scratch_backdrop_click(Some(MouseButton::Left)));
        assert!(f.niri().nuri_scratch_backdrop_click(Some(MouseButton::Right)));
        assert!(is_scratchpad_shown(&mut f));

        // A tap or a pen tip: the same, and what is under the backdrop is still out of reach.
        let under = f.niri().contents_under(pos);
        assert!(under.layer.is_none() && under.surface.is_none() && under.window.is_none());
        f.niri().nuri_scratch_backdrop_tap(&under, pos, false);
        assert!(is_scratchpad_shown(&mut f));
        let under = f.niri().contents_under(pos);
        assert!(under.layer.is_none() && under.surface.is_none() && under.window.is_none());

        // The toggle hides it.
        f.niri().layout.toggle_scratchpad("console");
        assert!(!is_scratchpad_shown(&mut f));
    }
}

// The third review round (2026-12-12).

/// A surface over the whole output on `layer_kind`, mapped. Returns its surface.
fn full_layer(
    f: &mut Fixture,
    id: ClientId,
    layer_kind: Layer,
    interactivity: KeyboardInteractivity,
) -> WlSurface {
    let layer = f.client(id).create_layer(None, layer_kind, "");
    let surface = layer.surface.clone();
    layer.set_configure_props(LayerConfigureProps {
        anchor: Some(Anchor::all()),
        kb_interactivity: Some(interactivity),
        ..Default::default()
    });
    layer.commit();
    f.roundtrip(id);
    let layer = f.client(id).layer(&surface);
    layer.attach_new_buffer();
    layer.set_size(1920, 1080);
    layer.ack_last_and_commit();
    f.double_roundtrip(id);
    surface
}

/// What has the keyboard: `"layer"`, `"window"` or `"nothing"` (the layout without a window).
fn keyboard(f: &mut Fixture, id: ClientId) -> &'static str {
    use crate::niri::KeyboardFocus;

    // The keyboard focus is recomputed at the refresh that ends each dispatch.
    f.double_roundtrip(id);
    match &f.niri().keyboard_focus {
        KeyboardFocus::LayerShell { .. } => "layer",
        KeyboardFocus::Layout { surface: Some(_) } => "window",
        KeyboardFocus::Layout { surface: None } => "nothing",
        _ => "other",
    }
}

#[test]
fn an_empty_shown_scratchpad_keeps_the_keyboard_from_the_widgets_under_it() {
    use KeyboardInteractivity::{Exclusive, OnDemand};

    for (layer_kind, interactivity) in [
        (Layer::Background, Exclusive),
        (Layer::Bottom, Exclusive),
        (Layer::Background, OnDemand),
        (Layer::Bottom, OnDemand),
    ] {
        let what = format!("{layer_kind:?} {interactivity:?}");
        let (mut f, id) = fixture(CONFIG);

        // A desktop widget that wants the keyboard, under a focused window.
        let widget = full_layer(&mut f, id, layer_kind, interactivity);
        if interactivity == Exclusive {
            // Upstream: with no window, an exclusive surface under the windows has the keyboard.
            assert_eq!(keyboard(&mut f, id), "layer", "{what}");
        }
        let (window, _, _) = create_window(&mut f, id, None, None);
        map(&mut f, id, &window);
        assert_eq!(keyboard(&mut f, id), "window", "{what}");
        if interactivity == OnDemand {
            // The widget was clicked: an on-demand surface then has the keyboard.
            let clicked = f.niri().mapped_layer_surfaces.keys().next().cloned();
            assert!(clicked.is_some());
            f.niri().focus_layer_surface_if_on_demand(clicked);
            assert_eq!(keyboard(&mut f, id), "layer", "{what}");
        }

        // The console is shown empty (its terminal has not mapped yet). The widget is behind
        // the backdrop: the keys must not go to it.
        let _ = f.client(id).state.format_recent_keyboard_events(&widget);
        f.niri().layout.toggle_scratchpad("console");
        assert!(is_scratchpad_shown(&mut f));
        assert!(f.niri().layout.focus().is_none());
        assert_eq!(keyboard(&mut f, id), "nothing", "{what}");
        // As the widget's client sees it on the seat: no `enter` (an exclusive one, which
        // upstream gives the keyboard when no window has the focus), and a `leave` for the
        // on-demand one that had it.
        let events = f.client(id).state.format_recent_keyboard_events(&widget);
        let expected = if interactivity == OnDemand { "leave" } else { "" };
        assert_eq!(events, expected, "{what}");

        // A window maps in the console and gets the keyboard.
        let (terminal, _, _) = create_window(&mut f, id, None, None);
        map(&mut f, id, &terminal);
        assert_eq!(scratch_window_count(&mut f), 1);
        assert!(is_scratchpad_shown(&mut f));
        assert_eq!(keyboard(&mut f, id), "window", "{what}");
        let focus = f.niri().keyboard_focus.surface().cloned();
        let terminal_id = f.niri().layout.nuri_scratch_windows().next().map(|(_, win)| win.id());
        let focused_id = focus.and_then(|surface| {
            let (mapped, _) = f.niri().layout.find_window_and_output(&surface)?;
            Some(mapped.id())
        });
        assert!(terminal_id.is_some());
        assert_eq!(focused_id, terminal_id, "{what}");

        // Hidden: the window on the workspace has the keyboard again (the terminal's map took
        // it from the clicked on-demand widget for good: upstream clears the on-demand focus
        // when a new window takes the focus, `src/handlers/compositor.rs`).
        f.niri().layout.toggle_scratchpad("console");
        assert_eq!(keyboard(&mut f, id), "window", "{what}");
    }
}

#[test]
fn layers_above_the_windows_keep_the_keyboard_over_an_empty_scratchpad() {
    for layer_kind in [Layer::Top, Layer::Overlay] {
        let (mut f, id) = fixture(CONFIG);
        full_layer(&mut f, id, layer_kind, KeyboardInteractivity::Exclusive);
        assert_eq!(keyboard(&mut f, id), "layer");
        f.niri().layout.toggle_scratchpad("console");
        assert!(is_scratchpad_shown(&mut f));
        assert_eq!(keyboard(&mut f, id), "layer", "{layer_kind:?}");
    }
}
