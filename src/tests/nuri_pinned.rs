//! nuri(pinned): the handler side of pinned windows, with a real client: the action, a dialog
//! of a pinned window at its configure and map, requests of the client, the keyboard and the
//! pointer. The layout side is tested in `src/layout/tests/nuri_pinned.rs`.

use niri_config::{Action, Config};
use smithay::backend::input::InputTime;
use smithay::reexports::wayland_protocols::xdg::shell::client::xdg_toplevel::XdgToplevel;
use smithay::utils::Point;
use wayland_client::protocol::wl_surface::WlSurface;

use super::client::ClientId;
use super::*;
use crate::niri::KeyboardFocus;

const CONFIG: &str = r#"
scratchpad "console" {
    height 0.5
}

binds {
    Mod+P { toggle-window-pinned; }
}

window-rule {
    match title="tiled"
    open-floating false
}
"#;

fn fixture() -> (Fixture, ClientId) {
    let mut f = Fixture::with_config(Config::parse_mem(CONFIG).unwrap());
    f.add_output(1, (1920, 1080));
    let id = f.add_client();
    (f, id)
}

/// Creates a window, with a title and a parent, and returns it with its first configure.
fn create_window(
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
    window.set_size(200, 200);
    window.ack_last_and_commit();
    f.double_roundtrip(id);
}

/// A mapped window without a parent, and its niri id.
fn open(f: &mut Fixture, id: ClientId) -> (WlSurface, XdgToplevel, u64) {
    let before = window_ids(f);
    let (surface, toplevel, _) = create_window(f, id, None, None);
    map(f, id, &surface);
    let new = window_ids(f).into_iter().find(|id| !before.contains(id));
    (surface, toplevel, new.unwrap())
}

fn window_ids(f: &mut Fixture) -> Vec<u64> {
    let windows = f.niri().layout.windows();
    windows.map(|(_, mapped)| mapped.id().get()).collect()
}

fn pinned_ids(f: &mut Fixture) -> Vec<u64> {
    let layout = &f.niri().layout;
    let mut ids: Vec<_> = (layout.windows())
        .filter(|(_, mapped)| layout.nuri_pinned_has_window(&mapped.window))
        .map(|(_, mapped)| mapped.id().get())
        .collect();
    ids.sort();
    ids
}

fn workspace_ids(f: &mut Fixture) -> Vec<u64> {
    let mut ids: Vec<_> = (f.niri().layout.workspaces())
        .flat_map(|(_, _, ws)| ws.windows().map(|mapped| mapped.id().get()))
        .collect();
    ids.sort();
    ids
}

fn toggle(f: &mut Fixture, id: Option<u64>) {
    let action = match id {
        Some(id) => Action::ToggleWindowPinnedById(id),
        None => Action::ToggleWindowPinned,
    };
    f.niri_state().do_action(action, false, InputTime::now());
}

/// The niri id of the window that has the keyboard.
fn keyboard_window(f: &mut Fixture, id: ClientId) -> Option<u64> {
    // The keyboard focus is recomputed at the refresh that ends each dispatch.
    f.double_roundtrip(id);
    let KeyboardFocus::Layout {
        surface: Some(surface),
    } = f.niri().keyboard_focus.clone()
    else {
        return None;
    };
    let (mapped, _) = f.niri().layout.find_window_and_output(&surface)?;
    Some(mapped.id().get())
}

/// The windows as the IPC lists them: id, whether it has a workspace, whether it floats.
fn ipc_windows(f: &mut Fixture) -> Vec<(u64, bool, bool)> {
    let mut rv = vec![];
    f.niri().layout.with_windows(|mapped, _, ws_id, _| {
        rv.push((mapped.id().get(), ws_id.is_some(), mapped.is_floating()));
    });
    rv.sort();
    rv
}

#[test]
fn the_action_parses_and_converts() {
    let config = Config::parse_mem(CONFIG).unwrap();
    let bound = niri_config::BoundAction::Press(Action::ToggleWindowPinned);
    assert_eq!(config.binds.0[0].action, bound);

    let ipc = niri_ipc::Action::ToggleWindowPinned { id: None };
    assert_eq!(Action::from(ipc), Action::ToggleWindowPinned);
    let ipc = niri_ipc::Action::ToggleWindowPinned { id: Some(7) };
    assert_eq!(Action::from(ipc), Action::ToggleWindowPinnedById(7));

    // As `niri msg --json action` sends it.
    let json = r#"{"ToggleWindowPinned":{"id":7}}"#;
    let ipc: niri_ipc::Action = serde_json::from_str(json).unwrap();
    assert!(matches!(
        ipc,
        niri_ipc::Action::ToggleWindowPinned { id: Some(7) }
    ));
}

#[test]
fn the_bind_pins_the_focused_window_and_unpins_the_one_under_the_pointer() {
    let (mut f, id) = fixture();
    let (_, _, a) = open(&mut f, id);
    let (surface_b, _, b) = open(&mut f, id);
    assert_eq!(keyboard_window(&mut f, id), Some(b));
    let _ = f.client(id).window(&surface_b).format_recent_configures();

    // The pointer is over no pinned window (it is over window a): the focused window is
    // pinned. The keyboard goes to the next window of the workspace, and the pinned client is
    // told it is not active.
    f.niri_state().move_cursor(Point::from((100., 100.)));
    assert_eq!(
        f.niri().window_under_cursor().map(|m| m.id().get()),
        Some(a)
    );
    toggle(&mut f, None);
    assert_eq!(pinned_ids(&mut f), [b]);
    assert_eq!(workspace_ids(&mut f), [a]);
    assert_eq!(keyboard_window(&mut f, id), Some(a));
    let configures = f.client(id).window(&surface_b).format_recent_configures();
    assert!(!configures.is_empty());
    assert!(!configures.contains("Activated"), "{configures}");

    // In the IPC it has no workspace and floats.
    assert_eq!(ipc_windows(&mut f), [(a, true, false), (b, false, true)]);

    // Again, with the pointer elsewhere: the focused window is pinned too.
    toggle(&mut f, None);
    assert_eq!(pinned_ids(&mut f), [a, b]);
    assert_eq!(keyboard_window(&mut f, id), None);
    // Nothing focused and no pinned window under the pointer: nothing to do.
    f.niri_state().move_cursor(Point::from((1900., 1000.)));
    toggle(&mut f, None);
    assert_eq!(pinned_ids(&mut f), [a, b]);

    // With the pointer over a pinned window: that one is unpinned, and focused.
    let layout = &f.niri().layout;
    let mon = layout.monitors().next().unwrap();
    let (tile, pos, _) = (mon.nuri_pinned().unwrap())
        .tiles_with_render_positions()
        .find(|(tile, _, _)| tile.window().id().get() == b)
        .unwrap();
    let centre = pos + tile.tile_size().downscale(2.).to_point();
    // Window a may be over it: bring b up as a click does.
    let window_b = tile.window().window.clone();
    f.niri().layout.activate_window(&window_b);
    f.niri_state().move_cursor(centre);
    toggle(&mut f, None);
    assert_eq!(pinned_ids(&mut f), [a]);
    assert_eq!(workspace_ids(&mut f), [b]);
    assert_eq!(keyboard_window(&mut f, id), Some(b));
    assert_eq!(ipc_windows(&mut f), [(a, false, true), (b, true, true)]);

    // By id, as over IPC.
    toggle(&mut f, Some(a));
    assert!(pinned_ids(&mut f).is_empty());
    toggle(&mut f, Some(a));
    assert_eq!(pinned_ids(&mut f), [a]);
    toggle(&mut f, Some(4242));
    assert_eq!(pinned_ids(&mut f), [a]);
}

#[test]
fn unpinning_under_the_pointer_focuses_that_output() {
    let (mut f, id) = fixture();
    f.add_output(2, (1920, 1080));
    let (_, _, a) = open(&mut f, id);
    f.niri_focus_output(2);
    let (_, _, b) = open(&mut f, id);
    toggle(&mut f, Some(b));
    assert_eq!(pinned_ids(&mut f), [b]);
    f.niri_focus_output(1);
    assert_eq!(keyboard_window(&mut f, id), Some(a));

    // The pointer is over the pinned window, on the output that is not focused.
    let (output1, output2) = (f.niri_output(1), f.niri_output(2));
    assert_eq!(f.niri().layout.active_output(), Some(&output1));
    let mon = (f.niri().layout.monitors())
        .find(|mon| mon.output() == &output2)
        .unwrap();
    let (tile, pos, _) = (mon.nuri_pinned().unwrap())
        .tiles_with_render_positions()
        .next()
        .unwrap();
    let centre = pos + tile.tile_size().downscale(2.).to_point();
    let geo = f.niri().global_space.output_geometry(&output2).unwrap();
    f.niri_state().move_cursor(geo.loc.to_f64() + centre);

    toggle(&mut f, None);
    assert!(pinned_ids(&mut f).is_empty());
    assert_eq!(f.niri().layout.active_output(), Some(&output2));
    assert_eq!(keyboard_window(&mut f, id), Some(b));
}

#[test]
fn a_pinned_window_takes_the_pointer_and_not_the_keyboard() {
    let (mut f, id) = fixture();
    let (_, _, a) = open(&mut f, id);
    let (_, _, b) = open(&mut f, id);
    toggle(&mut f, Some(b));
    assert_eq!(pinned_ids(&mut f), [b]);
    assert_eq!(keyboard_window(&mut f, id), Some(a));

    let mon = f.niri().layout.monitors().next().unwrap();
    let (tile, pos, _) = (mon.nuri_pinned().unwrap())
        .tiles_with_render_positions()
        .next()
        .unwrap();
    let centre = pos + tile.tile_size().downscale(2.).to_point();
    let window_b = tile.window().window.clone();

    // Under the pointer it is the pinned window, with input (its surface is found).
    let under = f.niri().contents_under(centre);
    let (window, hit) = under.window.unwrap();
    assert_eq!(window, window_b);
    assert!(matches!(hit, crate::layout::HitType::Input { .. }));
    assert!(under.surface.is_some());
    assert_eq!(f.niri().window_under(centre).map(|m| m.id().get()), Some(b));

    // A click activates the window under it: the pinned window is raised, the keyboard stays.
    f.niri().layout.activate_window(&window_b);
    assert_eq!(keyboard_window(&mut f, id), Some(a));
    assert_eq!(pinned_ids(&mut f), [b]);
    // Focus-follows-mouse does not trigger on it.
    let layout = &f.niri().layout;
    assert!(!layout.should_trigger_focus_follows_mouse_on(&window_b));

    // In the overview a hit on it only activates, as for the windows of the workspaces.
    f.niri().layout.toggle_overview();
    let under = f.niri().contents_under(centre);
    let (window, hit) = under.window.unwrap();
    assert_eq!(window, window_b);
    assert!(matches!(hit, crate::layout::HitType::Activate { .. }));
}

#[test]
fn a_dialog_of_a_pinned_window_under_a_shown_scratchpad() {
    // The console is a band of half the height, so a window configured for it gets other
    // bounds than one configured for the pinned layer.
    let (mut f, id) = fixture();
    let (_, parent_toplevel, b) = open(&mut f, id);
    toggle(&mut f, Some(b));
    f.niri().layout.toggle_scratchpad("console");
    f.niri_complete_animations();
    let output = f.niri_output(1);
    assert!(f.niri().layout.nuri_scratch_is_shown_on(&output));

    // A floating dialog: configured for the pinned layer, and it opens there.
    let (child, _, configure) = create_window(&mut f, id, None, Some(&parent_toplevel));
    assert_eq!(configure, "size: 0 × 0, bounds: 1920 × 1080, states: []");
    map(&mut f, id, &child);
    assert_eq!(pinned_ids(&mut f).len(), 2);
    assert!(f.niri().layout.nuri_scratch_is_shown_on(&output));

    // A tiled child: configured for the shown scratchpad, where new windows open, and it
    // opens there.
    let (child, _, configure) = create_window(&mut f, id, Some("tiled"), Some(&parent_toplevel));
    assert_eq!(configure, "size: 936 × 508, bounds: 1888 × 508, states: []");
    map(&mut f, id, &child);
    assert_eq!(pinned_ids(&mut f).len(), 2);
    assert!(workspace_ids(&mut f).is_empty());
    assert_eq!(window_ids(&mut f).len(), 3);

    // A known limit: a child that asks to be maximized before it maps is first sized for the
    // pinned layer (the whole output), since the hook cannot see the request; it opens in the
    // console, as a window that cannot float does, and is sized again for it there.
    let (child, _, _) = create_window(&mut f, id, None, Some(&parent_toplevel));
    f.client(id).window(&child).set_maximized();
    f.roundtrip(id);
    let configure = f.client(id).window(&child).format_recent_configures();
    assert_eq!(
        configure,
        "size: 1920 × 1080, bounds: 1888 × 1048, states: [Maximized]"
    );
    map(&mut f, id, &child);
    assert_eq!(pinned_ids(&mut f).len(), 2);
    assert!(workspace_ids(&mut f).is_empty());
    assert_eq!(window_ids(&mut f).len(), 4);
    let configure = f.client(id).window(&child).format_recent_configures();
    assert!(configure.contains("size: 1920 × 540"), "{configure}");
}

#[test]
fn a_dialog_of_a_pinned_window_is_configured_for_where_it_opens() {
    let (mut f, id) = fixture();
    let (_, _, a) = open(&mut f, id);
    let (_, parent_toplevel, b) = open(&mut f, id);
    toggle(&mut f, Some(b));
    assert_eq!(pinned_ids(&mut f), [b]);

    // A dialog opens floating: pinned, right above its parent, sized as a floating window.
    let (child, _, configure) = create_window(&mut f, id, None, Some(&parent_toplevel));
    assert_eq!(configure, "size: 0 × 0, bounds: 1920 × 1080, states: []");
    map(&mut f, id, &child);
    let pinned = pinned_ids(&mut f);
    assert_eq!(pinned.len(), 2);
    let c = pinned.into_iter().find(|id| *id != b).unwrap();
    assert_eq!(workspace_ids(&mut f), [a]);
    let mon = f.niri().layout.monitors().next().unwrap();
    let order: Vec<_> = (mon.nuri_pinned().unwrap().tiles())
        .map(|tile| tile.window().id().get())
        .collect();
    assert_eq!(order, [c, b]);
    // It does not take the keyboard: no pinned window does.
    assert_eq!(keyboard_window(&mut f, id), Some(a));

    // A child that opens tiled (a rule here): configured for a column of the workspace, and
    // it opens there; its parent stays pinned.
    let (child, _, configure) = create_window(&mut f, id, Some("tiled"), Some(&parent_toplevel));
    assert_eq!(configure, "size: 936 × 1048, bounds: 1888 × 1048, states: []");
    map(&mut f, id, &child);
    assert_eq!(pinned_ids(&mut f), [b, c]);
    let on_workspace = workspace_ids(&mut f);
    assert_eq!(on_workspace.len(), 2);
    let d = on_workspace.into_iter().find(|id| *id != a).unwrap();
    assert_eq!(keyboard_window(&mut f, id), Some(d));
    assert_eq!(
        ipc_windows(&mut f),
        [
            (a, true, false),
            (b, false, true),
            (c, false, true),
            (d, true, false)
        ]
    );

    // A dialog that is maximized before it maps cannot float: it opens on the workspace.
    let (child, _, _) = create_window(&mut f, id, None, Some(&parent_toplevel));
    let window = f.client(id).window(&child);
    window.set_maximized();
    f.roundtrip(id);
    let configure = f.client(id).window(&child).format_recent_configures();
    assert_eq!(
        configure,
        "size: 1920 × 1080, bounds: 1888 × 1048, states: [Maximized]"
    );
    map(&mut f, id, &child);
    assert_eq!(pinned_ids(&mut f), [b, c]);
    assert_eq!(workspace_ids(&mut f).len(), 3);
}

#[test]
fn a_fullscreen_or_maximize_request_of_the_client_unpins() {
    let (mut f, id) = fixture();
    let (_, _, a) = open(&mut f, id);
    let (surface_b, _, b) = open(&mut f, id);
    toggle(&mut f, Some(b));
    assert_eq!(pinned_ids(&mut f), [b]);
    let _ = f.client(id).window(&surface_b).format_recent_configures();

    f.client(id).window(&surface_b).set_fullscreen(None);
    f.double_roundtrip(id);
    assert!(pinned_ids(&mut f).is_empty());
    assert_eq!(workspace_ids(&mut f), [a, b]);
    let configures = f.client(id).window(&surface_b).format_recent_configures();
    assert!(configures.contains("Fullscreen"), "{configures}");
    // The layer is left empty, with no column (what the layout's invariants check).
    let mon = f.niri().layout.monitors().next().unwrap();
    let layer = mon.nuri_pinned().unwrap();
    assert!(!layer.has_windows());
    assert!(layer.scrolling().columns().next().is_none());

    // Back to normal it can be pinned again, and maximizing unpins as well.
    f.client(id).window(&surface_b).unset_fullscreen();
    f.double_roundtrip(id);
    toggle(&mut f, Some(b));
    assert_eq!(pinned_ids(&mut f), [b]);
    f.client(id).window(&surface_b).set_maximized();
    f.double_roundtrip(id);
    assert!(pinned_ids(&mut f).is_empty());
    assert_eq!(workspace_ids(&mut f), [a, b]);
}

#[test]
fn closing_the_last_pinned_window_leaves_the_layer() {
    let (mut f, id) = fixture();
    let (surface, _, a) = open(&mut f, id);
    toggle(&mut f, Some(a));
    assert_eq!(pinned_ids(&mut f), [a]);

    // The client unmaps it: the window is gone, the layer stays to draw its close animation.
    let window = f.client(id).window(&surface);
    window.attach_null();
    window.commit();
    f.double_roundtrip(id);
    assert!(window_ids(&mut f).is_empty());
    let mon = f.niri().layout.monitors().next().unwrap();
    assert!(mon.nuri_pinned().is_some_and(|ws| !ws.has_windows()));
}
