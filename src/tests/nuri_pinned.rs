//! nuri(pinned): the handler side of pinned windows, with a real client: the action, a dialog
//! of a pinned window at its configure and map, requests of the client, the keyboard and the
//! pointer. The layout side is tested in `src/layout/tests/nuri_pinned.rs`.

use niri_config::recent_windows::{MruFilter, MruScope};
use niri_config::{Action, Config};
use smithay::backend::input::InputTime;
use smithay::reexports::wayland_protocols::xdg::shell::client::xdg_toplevel::XdgToplevel;
use smithay::utils::Point;
use wayland_client::protocol::wl_surface::WlSurface;

use super::client::ClientId;
use super::nuri_scratchpad::{create_window, fixture, pointer_location};
use super::*;
use crate::layout::LayoutElement as _;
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

window-rule {
    match title="faded"
    opacity 0.5
}
"#;

fn map(f: &mut Fixture, id: ClientId, surface: &WlSurface) {
    let window = f.client(id).window(surface);
    window.attach_new_buffer();
    window.set_size(200, 200);
    window.ack_last_and_commit();
    f.double_roundtrip(id);
}

/// A mapped window without a parent, and its niri id.
fn open(f: &mut Fixture, id: ClientId) -> (WlSurface, XdgToplevel, u64) {
    let (surface, toplevel, _) = create_window(f, id, None, None);
    let (new, _) = map_new(f, id, &surface);
    (surface, toplevel, new)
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

#[test]
fn toggling_by_id_warps_the_pointer_only_when_the_focus_changed() {
    let config = format!("{CONFIG}\ninput {{ warp-mouse-to-focus; }}");
    let (mut f, id) = fixture(&config);
    let (_, _, a) = open(&mut f, id);
    let (_, _, b) = open(&mut f, id);
    assert_eq!(keyboard_window(&mut f, id), Some(b));
    // The pointer is outside both windows, in the gap at the bottom right corner.
    let pointer = Point::from((1915., 1075.));
    f.niri_state().move_cursor(pointer);
    assert_eq!(pointer_location(&mut f), pointer);

    // A window that is not focused, pinned and unpinned by id: the focus does not change, so
    // the pointer stays (like upstream's move-window-to-workspace by id).
    toggle(&mut f, Some(a));
    assert_eq!(pinned_ids(&mut f), [a]);
    assert_eq!(keyboard_window(&mut f, id), Some(b));
    assert_eq!(pointer_location(&mut f), pointer);
    toggle(&mut f, Some(a));
    assert!(pinned_ids(&mut f).is_empty());
    assert_eq!(keyboard_window(&mut f, id), Some(b));
    assert_eq!(pointer_location(&mut f), pointer);

    // The focused window: it keeps the focus in its new place, and the pointer follows it.
    toggle(&mut f, Some(b));
    assert_eq!(pinned_ids(&mut f), [b]);
    assert_ne!(pointer_location(&mut f), pointer);

    // Without an id it is the focused window by definition.
    f.niri_state().move_cursor(pointer);
    toggle(&mut f, None);
    assert!(pinned_ids(&mut f).is_empty());
    assert_ne!(pointer_location(&mut f), pointer);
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
fn the_bind_toggles_the_focused_window() {
    let (mut f, id) = fixture(CONFIG);
    let (_, _, a) = open(&mut f, id);
    let (surface_b, _, b) = open(&mut f, id);
    assert_eq!(keyboard_window(&mut f, id), Some(b));
    let _ = f.client(id).window(&surface_b).format_recent_configures();

    // The focused window is pinned and keeps the keyboard; its client is not told that it
    // lost the focus on the way. Where the pointer is does not matter (it is over window a).
    f.niri_state().move_cursor(Point::from((100., 100.)));
    assert_eq!(
        f.niri().window_under_cursor().map(|m| m.id().get()),
        Some(a)
    );
    toggle(&mut f, None);
    assert_eq!(pinned_ids(&mut f), [b]);
    assert_eq!(workspace_ids(&mut f), [a]);
    assert_eq!(keyboard_window(&mut f, id), Some(b));
    let configures = f.client(id).window(&surface_b).format_recent_configures();
    for configure in configures.lines() {
        assert!(configure.contains("Activated"), "{configures}");
    }

    // In the IPC it has no workspace and floats; it is the focused window, and the
    // workspace's own focused window is still window a.
    assert_eq!(ipc_windows(&mut f), [(a, true, false), (b, false, true)]);
    let layout = &f.niri().layout;
    assert_eq!(layout.focus().map(|m| m.id().get()), Some(b));
    let ws = layout.active_workspace().unwrap();
    assert_eq!(ws.active_window().map(|m| m.id().get()), Some(a));

    // Again: it is the focused pinned window, so it is unpinned, and keeps the keyboard.
    toggle(&mut f, None);
    assert!(pinned_ids(&mut f).is_empty());
    assert_eq!(workspace_ids(&mut f), [a, b]);
    assert_eq!(keyboard_window(&mut f, id), Some(b));
    assert_eq!(ipc_windows(&mut f), [(a, true, false), (b, true, true)]);

    // With the pointer over a pinned window that does not have the focus: the bind is for the
    // focused window all the same, which is pinned too.
    toggle(&mut f, None);
    f.niri().layout.focus_tiling();
    assert_eq!(keyboard_window(&mut f, id), Some(a));
    let layout = &f.niri().layout;
    let mon = layout.monitors().next().unwrap();
    let (tile, pos, _) = (mon.nuri_pinned().unwrap())
        .tiles_with_render_positions()
        .find(|(tile, _, _)| tile.window().id().get() == b)
        .unwrap();
    let centre = pos + tile.tile_size().downscale(2.).to_point();
    f.niri_state().move_cursor(centre);
    assert_eq!(
        f.niri().window_under_cursor().map(|m| m.id().get()),
        Some(b)
    );
    toggle(&mut f, None);
    assert_eq!(pinned_ids(&mut f), [a, b]);
    assert_eq!(keyboard_window(&mut f, id), Some(a));

    // By id, as over IPC: a window that is not the focused one is unpinned and pinned without
    // the focus, which stays where it is; the focused one keeps it.
    toggle(&mut f, Some(b));
    assert_eq!(pinned_ids(&mut f), [a]);
    assert_eq!(keyboard_window(&mut f, id), Some(a));
    toggle(&mut f, Some(a));
    assert!(pinned_ids(&mut f).is_empty());
    assert_eq!(keyboard_window(&mut f, id), Some(a));
    toggle(&mut f, Some(b));
    assert_eq!(pinned_ids(&mut f), [b]);
    assert_eq!(keyboard_window(&mut f, id), Some(a));
    toggle(&mut f, Some(4242));
    assert_eq!(pinned_ids(&mut f), [b]);
}

#[test]
fn activating_a_pinned_window_on_another_output_focuses_that_output() {
    let (mut f, id) = fixture(CONFIG);
    f.add_output(2, (1920, 1080));
    let (_, _, a) = open(&mut f, id);
    f.niri_focus_output(2);
    let (_, _, b) = open(&mut f, id);
    toggle(&mut f, None);
    assert_eq!(pinned_ids(&mut f), [b]);
    assert_eq!(keyboard_window(&mut f, id), Some(b));
    f.niri_focus_output(1);
    assert_eq!(keyboard_window(&mut f, id), Some(a));

    // focus-window, Alt-Tab, a click: its output becomes the focused one.
    let (output1, output2) = (f.niri_output(1), f.niri_output(2));
    assert_eq!(f.niri().layout.active_output(), Some(&output1));
    let window_b = f.niri().layout.windows().find(|(_, m)| m.id().get() == b);
    let window_b = window_b.unwrap().1.window.clone();
    f.niri_state().focus_window(&window_b);
    assert_eq!(f.niri().layout.active_output(), Some(&output2));
    assert_eq!(keyboard_window(&mut f, id), Some(b));
}

#[test]
fn a_pinned_window_takes_the_pointer_and_the_keyboard() {
    let (mut f, id) = fixture(CONFIG);
    let (_, _, a) = open(&mut f, id);
    let (_, _, b) = open(&mut f, id);
    toggle(&mut f, Some(b));
    assert_eq!(pinned_ids(&mut f), [b]);
    // It was the focused window; give the keyboard back to the workspace.
    assert_eq!(keyboard_window(&mut f, id), Some(b));
    f.niri().layout.focus_tiling();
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

    // Focus-follows-mouse triggers on it, and a click activates the window under it: the
    // pinned window gets the keyboard.
    let layout = &f.niri().layout;
    assert!(layout.should_trigger_focus_follows_mouse_on(&window_b));
    f.niri().layout.activate_window(&window_b);
    assert_eq!(keyboard_window(&mut f, id), Some(b));
    assert_eq!(pinned_ids(&mut f), [b]);

    // focus-window-previous within the workspace: the pinned windows are on it, so it goes
    // from the pinned window to window a and back.
    let previous = Action::FocusWindowPrevious(MruScope::Workspace, MruFilter::All);
    f.niri_state().do_action(previous.clone(), false, InputTime::now());
    assert_eq!(keyboard_window(&mut f, id), Some(a));
    f.niri_state().do_action(previous, false, InputTime::now());
    assert_eq!(keyboard_window(&mut f, id), Some(b));
    assert_eq!(pinned_ids(&mut f), [b]);

    // In the overview a hit on it only activates, as for the windows of the workspaces, and
    // the keyboard goes back to the workspace.
    f.niri().layout.toggle_overview();
    let under = f.niri().contents_under(centre);
    let (window, hit) = under.window.unwrap();
    assert_eq!(window, window_b);
    assert!(matches!(hit, crate::layout::HitType::Activate { .. }));
    assert_eq!(f.niri().layout.focus().map(|m| m.id().get()), Some(a));
}

#[test]
fn actions_of_the_input_layer_act_on_the_focused_pinned_window() {
    let (mut f, id) = fixture(CONFIG);
    let (surface_a, _, _) = create_window(&mut f, id, Some("faded"), None);
    map(&mut f, id, &surface_a);
    let a = window_ids(&mut f)[0];
    let (surface_b, _, _) = create_window(&mut f, id, Some("faded"), None);
    map(&mut f, id, &surface_b);
    let b = window_ids(&mut f).into_iter().find(|id| *id != a).unwrap();
    toggle(&mut f, None);
    assert_eq!(pinned_ids(&mut f), [b]);
    assert_eq!(keyboard_window(&mut f, id), Some(b));

    let ignoring = |f: &mut Fixture| {
        let mut ids: Vec<_> = (f.niri().layout.windows())
            .filter(|(_, mapped)| mapped.is_ignoring_opacity_window_rule())
            .map(|(_, mapped)| mapped.id().get())
            .collect();
        ids.sort();
        ids
    };

    // toggle-window-rule-opacity: the pinned window, not the window of the workspace.
    let opacity = Action::ToggleWindowRuleOpacity;
    f.niri_state().do_action(opacity, false, InputTime::now());
    assert_eq!(ignoring(&mut f), [b]);

    // The Alt-Tab list has the pinned window, once, as a window of the current workspace.
    let listed: Vec<_> = (f.niri().layout.nuri_scratch_windows_for_mru())
        .map(|(output, is_current, mapped)| (output.is_some(), is_current, mapped.id().get()))
        .collect();
    assert_eq!(listed, [(true, true, b)]);
    assert!(!workspace_ids(&mut f).contains(&b));
    assert!(!crate::ui::mru::WindowMru::new(f.niri()).is_empty());

    // fullscreen-window: it leaves the layer and is the fullscreen, focused window.
    f.niri_state().do_action(Action::FullscreenWindow, false, InputTime::now());
    assert!(pinned_ids(&mut f).is_empty());
    assert_eq!(keyboard_window(&mut f, id), Some(b));
    let configures = f.client(id).window(&surface_b).format_recent_configures();
    assert!(configures.contains("Fullscreen"), "{configures}");
    f.niri_state().do_action(Action::FullscreenWindow, false, InputTime::now());
    f.double_roundtrip(id);

    // close-window: the pinned window is asked to close, not the window under it.
    toggle(&mut f, None);
    assert_eq!(pinned_ids(&mut f), [b]);
    assert_eq!(keyboard_window(&mut f, id), Some(b));
    f.niri_state().do_action(Action::CloseWindow, false, InputTime::now());
    f.double_roundtrip(id);
    assert_eq!(f.client(id).window(&surface_b).close_requested, true);
    assert_eq!(f.client(id).window(&surface_a).close_requested, false);
}

#[test]
fn a_dialog_of_a_pinned_window_under_a_shown_scratchpad() {
    // The console is a band of half the height, so a window configured for it gets other
    // bounds than one configured for the pinned layer.
    let (mut f, id) = fixture(CONFIG);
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

    // A child that asks to be maximized before it maps cannot float: it is sized for the
    // console, where it opens, and not for the pinned layer (the whole output).
    let (child, _, _) = create_window(&mut f, id, None, Some(&parent_toplevel));
    f.client(id).window(&child).set_maximized();
    f.roundtrip(id);
    let configure = f.client(id).window(&child).format_recent_configures();
    assert_eq!(
        configure,
        "size: 1920 × 540, bounds: 1888 × 508, states: [Maximized]"
    );
    map(&mut f, id, &child);
    assert_eq!(pinned_ids(&mut f).len(), 2);
    assert!(workspace_ids(&mut f).is_empty());
    assert_eq!(window_ids(&mut f).len(), 4);
    let configure = f.client(id).window(&child).format_recent_configures();
    assert!(!configure.contains("1080"), "{configure}");
}

#[test]
fn a_dialog_of_a_pinned_window_is_configured_for_where_it_opens() {
    let (mut f, id) = fixture(CONFIG);
    let (_, _, a) = open(&mut f, id);
    let (_, parent_toplevel, b) = open(&mut f, id);
    toggle(&mut f, Some(b));
    assert_eq!(pinned_ids(&mut f), [b]);
    f.niri().layout.focus_tiling();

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
    // Its parent does not have the keyboard, so it does not take it.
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
    let (mut f, id) = fixture(CONFIG);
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
    let (mut f, id) = fixture(CONFIG);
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

// The open-pinned window rule.

const RULE_CONFIG: &str = r#"
scratchpad "console" {
    height 0.5
}

workspace "named"

window-rule {
    match title="^pip$"
    open-pinned true
    default-floating-position x=16 y=16 relative-to="bottom-right"
    default-column-width { fixed 320; }
    default-window-height { fixed 180; }
}

window-rule {
    match title="^quiet$"
    open-pinned true
    open-focused false
}

window-rule {
    match title="^eager$"
    open-pinned true
    open-focused true
}

window-rule {
    match title="^console$"
    open-pinned true
    open-in-scratchpad "console"
}

window-rule {
    match title="^second$"
    open-pinned true
    open-on-output "headless-2"
}

window-rule {
    match title="^named$"
    open-pinned true
    open-on-workspace "named"
}

window-rule {
    match title="^tiled-pip$"
    open-pinned true
    open-floating false
}

window-rule {
    match title="^not$"
    open-pinned true
}

window-rule {
    match title="^not$"
    open-pinned false
}
"#;

type Request = fn(&super::client::Window);

/// Creates a window with a title; `before` runs before its initial commit and each of `after`
/// after its first configure, with a roundtrip each. Returns its last configure.
fn create_with(
    f: &mut Fixture,
    id: ClientId,
    title: &str,
    before: Option<Request>,
    after: &[Request],
) -> (WlSurface, String) {
    let window = f.client(id).create_window();
    let surface = window.surface.clone();
    window.set_title(title);
    if let Some(before) = before {
        before(window);
    }
    window.commit();
    f.roundtrip(id);
    for request in after {
        request(f.client(id).window(&surface));
        f.roundtrip(id);
    }
    let configures = f.client(id).window(&surface).format_recent_configures();
    let last = configures.lines().last().unwrap_or_default().to_owned();
    (surface, last)
}

/// Maps the window and returns its niri id and the configures it got after the map.
fn map_new(f: &mut Fixture, id: ClientId, surface: &WlSurface) -> (u64, String) {
    let before = window_ids(f);
    map(f, id, surface);
    let new = window_ids(f).into_iter().find(|id| !before.contains(id));
    let configures = f.client(id).window(surface).format_recent_configures();
    (new.unwrap(), configures)
}

fn open_titled(f: &mut Fixture, id: ClientId, title: &str) -> u64 {
    let (surface, _) = create_with(f, id, title, None, &[]);
    map_new(f, id, &surface).0
}

/// The ids of the windows in the console, the only scratchpad: neither pinned nor on a
/// workspace.
fn console_ids(f: &mut Fixture) -> Vec<u64> {
    let (pinned, on_workspaces) = (pinned_ids(f), workspace_ids(f));
    let mut ids = window_ids(f);
    ids.retain(|id| !pinned.contains(id) && !on_workspaces.contains(id));
    ids.sort();
    ids
}

/// The ids of the windows pinned on the output.
fn pinned_on(f: &mut Fixture, n: u8) -> Vec<u64> {
    let output = f.niri_output(n);
    let mon = f.niri().layout.monitor_for_output(&output).unwrap();
    let mut ids: Vec<_> = (mon.nuri_pinned().into_iter())
        .flat_map(|ws| ws.windows().map(|mapped| mapped.id().get()))
        .collect();
    ids.sort();
    ids
}

#[test]
fn the_rule_opens_the_first_window_pinned() {
    let (mut f, id) = fixture(RULE_CONFIG);
    let (_, _, a) = open(&mut f, id);

    // Sized as a floating window with the rule's default size, with the output as bounds.
    let (surface, configure) = create_with(&mut f, id, "pip", None, &[]);
    assert_eq!(configure, "size: 320 × 180, bounds: 1920 × 1080, states: []");
    let (pip, after) = map_new(&mut f, id, &surface);
    assert_eq!(pinned_ids(&mut f), [pip]);
    assert_eq!(workspace_ids(&mut f), [a]);
    assert_eq!(ipc_windows(&mut f), [(a, true, false), (pip, false, true)]);
    // It was not sized again.
    assert!(!after.contains("bounds: 1888"), "{after}");

    // At the rule's default-floating-position (the window made itself 200 × 200).
    let mon = f.niri().layout.monitors().next().unwrap();
    let pos = (mon.nuri_pinned().unwrap().tiles_with_render_positions())
        .map(|(_, pos, _)| pos)
        .next();
    assert_eq!(pos, Some(Point::from((1704., 864.))));

    // As a new window does, it takes the keyboard.
    assert_eq!(keyboard_window(&mut f, id), Some(pip));

    // Only at the map: a window that gets the title later is not pinned.
    let (surface, _, late) = open(&mut f, id);
    f.client(id).window(&surface).set_title("pip");
    f.client(id).window(&surface).commit();
    f.double_roundtrip(id);
    assert_eq!(pinned_ids(&mut f), [pip]);
    assert!(workspace_ids(&mut f).contains(&late));
}

#[test]
fn the_rule_sizes_the_window_for_where_it_opens() {
    // Under a shown console of half the height, the pinned layer and the place where other
    // new windows open (the console) differ in size, so a configure for the wrong one shows.
    type Case = (&'static str, Option<Request>, &'static [Request], &'static str, bool);
    let cases: &[Case] = &[
        (
            "normal",
            None,
            &[],
            "size: 320 × 180, bounds: 1920 × 1080, states: []",
            true,
        ),
        (
            "fullscreen from the start",
            Some(|w| w.set_fullscreen(None)),
            &[],
            "size: 1920 × 1080, bounds: 1920 × 540, states: [Fullscreen]",
            false,
        ),
        (
            "maximized from the start",
            Some(|w| w.set_maximized()),
            &[],
            "size: 1920 × 540, bounds: 1920 × 540, states: [Maximized]",
            false,
        ),
        (
            "fullscreen before the map",
            None,
            &[|w| w.set_fullscreen(None)],
            "size: 1920 × 1080, bounds: 1888 × 508, states: [Fullscreen]",
            false,
        ),
        (
            "maximized before the map",
            None,
            &[|w| w.set_maximized()],
            "size: 1920 × 540, bounds: 1888 × 508, states: [Maximized]",
            false,
        ),
        (
            "fullscreen and back",
            None,
            &[|w| w.set_fullscreen(None), |w| w.unset_fullscreen()],
            "size: 320 × 180, bounds: 1920 × 1080, states: []",
            true,
        ),
        (
            "maximized and back",
            Some(|w| w.set_maximized()),
            &[|w| w.unset_maximized()],
            "size: 320 × 180, bounds: 1920 × 1080, states: []",
            true,
        ),
        (
            "maximized, fullscreen, and back to maximized",
            None,
            &[|w| w.set_maximized(), |w| w.set_fullscreen(None), |w| w.unset_fullscreen()],
            "size: 1920 × 540, bounds: 1920 × 540, states: [Maximized]",
            false,
        ),
        (
            "fullscreen, maximized, no longer maximized: still fullscreen",
            None,
            &[|w| w.set_fullscreen(None), |w| w.set_maximized(), |w| w.unset_maximized()],
            "size: 1920 × 1080, bounds: 1920 × 540, states: [Fullscreen]",
            false,
        ),
    ];

    for (name, before, after, expected, opens_pinned) in cases {
        let (mut f, id) = fixture(RULE_CONFIG);
        let (_, _, a) = open(&mut f, id);
        f.niri().layout.toggle_scratchpad("console");
        f.niri_complete_animations();
        let output = f.niri_output(1);
        assert!(f.niri().layout.nuri_scratch_is_shown_on(&output));

        let (surface, configure) = create_with(&mut f, id, "pip", *before, after);
        assert_eq!(configure, *expected, "{name}");
        let (pip, after_map) = map_new(&mut f, id, &surface);
        // The map and the configure agree: it opens there, and what it is sent afterwards
        // has the same bounds (pinned) or the same size (fullscreen or maximized; upstream
        // sends such a window the bounds of a floating window first and of a tiled one then).
        if *opens_pinned {
            assert_eq!(pinned_ids(&mut f), [pip], "{name}");
            assert!(console_ids(&mut f).is_empty(), "{name}");
        } else {
            assert!(pinned_ids(&mut f).is_empty(), "{name}");
            assert_eq!(console_ids(&mut f), [pip], "{name}");
        }
        let mut parts = expected.split(", ");
        let (size, bounds) = (parts.next().unwrap(), parts.next().unwrap());
        for line in after_map.lines() {
            let same = if *opens_pinned { bounds } else { size };
            assert!(line.contains(same), "{name}: {after_map}");
        }
        assert_eq!(workspace_ids(&mut f), [a], "{name}");
        // A new window does not take the focus from the shown scratchpad by opening pinned
        // under it, and the scratchpad stays.
        assert!(f.niri().layout.nuri_scratch_is_shown_on(&output), "{name}");
        if *opens_pinned {
            assert_ne!(keyboard_window(&mut f, id), Some(pip), "{name}");
        }
    }
}

#[test]
fn the_rule_and_the_keyboard_focus() {
    // open-focused false: pinned, and the keyboard stays where it was.
    let (mut f, id) = fixture(RULE_CONFIG);
    let (_, _, a) = open(&mut f, id);
    let quiet = open_titled(&mut f, id, "quiet");
    assert_eq!(pinned_ids(&mut f), [quiet]);
    assert_eq!(keyboard_window(&mut f, id), Some(a));

    // Over a fullscreen window, a new pinned window does not take the keyboard by itself
    // (as a new window of the workspace would not)...
    f.niri_state().do_action(Action::FullscreenWindow, false, InputTime::now());
    f.double_roundtrip(id);
    let pip = open_titled(&mut f, id, "pip");
    assert_eq!(pinned_ids(&mut f), [quiet, pip]);
    assert_eq!(keyboard_window(&mut f, id), Some(a));
    // ...and it does with open-focused true.
    let eager = open_titled(&mut f, id, "eager");
    assert_eq!(pinned_ids(&mut f), [quiet, pip, eager]);
    assert_eq!(keyboard_window(&mut f, id), Some(eager));

    // open-focused true under a shown scratchpad: the scratchpad hides, as it does when a
    // window of a workspace is focused.
    let (mut f, id) = fixture(RULE_CONFIG);
    let (_, _, _) = open(&mut f, id);
    f.niri().layout.toggle_scratchpad("console");
    f.niri_complete_animations();
    let eager = open_titled(&mut f, id, "eager");
    let output = f.niri_output(1);
    assert!(!f.niri().layout.nuri_scratch_is_shown_on(&output));
    assert_eq!(keyboard_window(&mut f, id), Some(eager));
}

#[test]
fn the_rule_and_the_other_rules() {
    let (mut f, id) = fixture(RULE_CONFIG);
    f.add_output(2, (1280, 720));
    let (_, _, a) = open(&mut f, id);

    // open-on-output: pinned on that output; the focused output does not change.
    let (surface, configure) = create_with(&mut f, id, "second", None, &[]);
    assert_eq!(configure, "size: 0 × 0, bounds: 1280 × 720, states: []");
    let (second, _) = map_new(&mut f, id, &surface);
    assert_eq!(pinned_on(&mut f, 2), [second]);
    assert!(pinned_on(&mut f, 1).is_empty());
    assert_eq!(keyboard_window(&mut f, id), Some(a));

    // open-on-workspace is ignored: a pinned window is on no workspace.
    let named = open_titled(&mut f, id, "named");
    assert_eq!(pinned_on(&mut f, 1), [named]);
    assert_eq!(workspace_ids(&mut f), [a]);

    // open-in-scratchpad wins.
    let console = open_titled(&mut f, id, "console");
    assert_eq!(console_ids(&mut f), [console]);
    assert_eq!(pinned_on(&mut f, 1), [named]);

    // open-pinned implies floating, also against open-floating false.
    let (surface, configure) = create_with(&mut f, id, "tiled-pip", None, &[]);
    assert_eq!(configure, "size: 0 × 0, bounds: 1920 × 1080, states: []");
    let (tiled_pip, _) = map_new(&mut f, id, &surface);
    assert_eq!(pinned_on(&mut f, 1), [named, tiled_pip]);

    // The last matching rule decides: open-pinned false.
    let not = open_titled(&mut f, id, "not");
    assert_eq!(workspace_ids(&mut f), [a, not]);
    assert_eq!(ipc_windows(&mut f).iter().find(|win| win.0 == not), Some(&(not, true, false)));

    // A window with a parent on a workspace follows its parent: next to it, not pinned.
    let (_, parent_toplevel, parent) = open(&mut f, id);
    let (child, _, _) = create_window(&mut f, id, Some("pip"), Some(&parent_toplevel));
    let (child, _) = map_new(&mut f, id, &child);
    assert_eq!(workspace_ids(&mut f), [a, not, parent, child]);
    assert_eq!(pinned_on(&mut f, 1), [named, tiled_pip]);

    // open-on-workspace counts again for a window that opens fullscreen or maximized, so not
    // pinned.
    // (The named workspace is the one the windows above are on; open from the next one.)
    f.niri().layout.switch_workspace_down();
    let requests: [Request; 2] = [|w| w.set_fullscreen(None), |w| w.set_maximized()];
    for request in requests {
        let (surface, _) = create_with(&mut f, id, "named", Some(request), &[]);
        let (win, _) = map_new(&mut f, id, &surface);
        let mut workspaces = f.niri().layout.workspaces();
        let ws = workspaces.find(|(_, _, ws)| ws.windows().any(|m| m.id().get() == win));
        let (_, _, ws) = ws.unwrap();
        assert_eq!(ws.name().map(String::as_str), Some("named"));
    }
    assert_eq!(pinned_on(&mut f, 1), [named, tiled_pip]);
}

const NAMED_CONFIG: &str = r#"
workspace "chat" {
    open-on-output "headless-2"
}

window-rule {
    match title="^chat"
    open-pinned true
    open-on-workspace "chat"
    default-column-width { fixed 320; }
    default-window-height { fixed 180; }
}

window-rule {
    match title="^chat-out$"
    open-on-output "headless-1"
}
"#;

#[test]
fn the_rule_with_a_named_workspace_on_another_output() {
    // The named workspace is on output 2, which is smaller, so a configure for the wrong
    // output shows. Where it opens: pinned on output 1 or 2, or on the named workspace.
    #[derive(Debug, PartialEq, Clone, Copy)]
    enum Opens {
        Pinned(u8),
        Named,
    }
    // The name, the title, the focused output, the requests before the first commit and after
    // the first configure, the last configure and where it opens.
    type Case = (
        &'static str,
        &'static str,
        u8,
        Option<Request>,
        &'static [Request],
        &'static str,
        Opens,
    );
    let pinned_1 = "size: 320 × 180, bounds: 1920 × 1080, states: []";
    let cases: &[Case] = &[
        // open-on-workspace does not choose the monitor of a window that opens pinned: the
        // focused output, or the one open-on-output names.
        ("normal", "chat", 1, None, &[], pinned_1, Opens::Pinned(1)),
        (
            "normal, from the output of the named workspace",
            "chat",
            2,
            None,
            &[],
            "size: 320 × 180, bounds: 1280 × 720, states: []",
            Opens::Pinned(2),
        ),
        ("with open-on-output", "chat-out", 2, None, &[], pinned_1, Opens::Pinned(1)),
        // Fullscreen or maximized it opens on the named workspace, also when it asks late.
        (
            "fullscreen from the start",
            "chat",
            1,
            Some(|w| w.set_fullscreen(None)),
            &[],
            "size: 1280 × 720, bounds: 1280 × 720, states: [Fullscreen]",
            Opens::Named,
        ),
        (
            "fullscreen before the map",
            "chat",
            1,
            None,
            &[|w| w.set_fullscreen(None)],
            "size: 1280 × 720, bounds: 1248 × 688, states: [Fullscreen]",
            Opens::Named,
        ),
        (
            "maximized before the map",
            "chat",
            1,
            None,
            &[|w| w.set_maximized()],
            "size: 1280 × 720, bounds: 1248 × 688, states: [Maximized]",
            Opens::Named,
        ),
        (
            "fullscreen before the map, with open-on-output",
            "chat-out",
            2,
            None,
            &[|w| w.set_fullscreen(None)],
            "size: 1280 × 720, bounds: 1248 × 688, states: [Fullscreen]",
            Opens::Named,
        ),
        // And back to normal before the map: pinned, on the output a normal one opens on.
        (
            "fullscreen from the start and back",
            "chat",
            1,
            Some(|w| w.set_fullscreen(None)),
            &[|w| w.unset_fullscreen()],
            pinned_1,
            Opens::Pinned(1),
        ),
        (
            "maximized from the start and back",
            "chat",
            1,
            Some(|w| w.set_maximized()),
            &[|w| w.unset_maximized()],
            pinned_1,
            Opens::Pinned(1),
        ),
        (
            "fullscreen before the map and back",
            "chat",
            1,
            None,
            &[|w| w.set_fullscreen(None), |w| w.unset_fullscreen()],
            pinned_1,
            Opens::Pinned(1),
        ),
        (
            "fullscreen from the start and back, with open-on-output",
            "chat-out",
            2,
            Some(|w| w.set_fullscreen(None)),
            &[|w| w.unset_fullscreen()],
            pinned_1,
            Opens::Pinned(1),
        ),
    ];

    // Every case runs, so that a failure names all the wrong ones.
    let mut wrong = Vec::new();
    for (name, title, focused, before, after, expected, opens) in cases {
        let (mut f, id) = fixture(NAMED_CONFIG);
        f.add_output(2, (1280, 720));
        let (output1, output2) = (f.niri_output(1), f.niri_output(2));
        let named_on = (f.niri().layout.monitor_for_workspace("chat")).map(|mon| mon.output());
        assert_eq!(named_on, Some(&output2));
        // The named workspace is not the active one of its output, so a window that lands
        // on that output without the name does not get there by accident.
        f.niri_focus_output(2);
        f.niri().layout.switch_workspace_down();
        f.niri_focus_output(*focused);

        let (surface, configure) = create_with(&mut f, id, title, *before, after);
        if configure != *expected {
            wrong.push(format!("{name}: configure {configure}"));
        }
        let (win, _) = map_new(&mut f, id, &surface);
        let layout = &f.niri().layout;
        let named = (layout.workspaces())
            .find(|(_, _, ws)| ws.windows().any(|m| m.id().get() == win))
            .map(|(_, _, ws)| ws.name().map(String::as_str) == Some("chat"));
        let opened = match named {
            Some(true) => Some(Opens::Named),
            Some(false) => None,
            None => [(1, &output1), (2, &output2)].into_iter().find_map(|(n, output)| {
                let ws = layout.monitor_for_output(output)?.nuri_pinned()?;
                ws.windows().any(|m| m.id().get() == win).then_some(Opens::Pinned(n))
            }),
        };
        if opened != Some(*opens) {
            wrong.push(format!("{name}: opened {opened:?}"));
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

#[test]
fn the_rule_without_outputs() {
    let mut f = Fixture::with_config(Config::parse_mem(RULE_CONFIG).unwrap());
    let id = f.add_client();
    let pip = open_titled(&mut f, id, "pip");
    assert_eq!(pinned_ids(&mut f), [pip]);
    assert!(workspace_ids(&mut f).is_empty());

    f.add_output(1, (1920, 1080));
    assert_eq!(pinned_on(&mut f, 1), [pip]);
    assert!(workspace_ids(&mut f).is_empty());
}
