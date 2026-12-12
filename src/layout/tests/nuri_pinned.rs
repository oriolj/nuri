//! nuri(pinned): pinned floating windows, in a per-monitor layer outside the workspace lists. See
//! `src/layout/pinned.rs`.

use super::*;

fn add(id: usize) -> Op {
    Op::AddWindow {
        params: TestWindowParams::new(id),
    }
}

fn add_floating(id: usize) -> Op {
    let mut params = TestWindowParams::new(id);
    params.is_floating = true;
    Op::AddWindow { params }
}

fn window(layout: &Layout<TestWindow>, id: usize) -> TestWindow {
    let (_, win) = layout.windows().find(|(_, win)| win.0.id == id).unwrap();
    win.clone()
}

/// The ids of the windows in the workspace lists, sorted.
fn on_workspaces(layout: &Layout<TestWindow>) -> Vec<usize> {
    let mut ids: Vec<_> = layout
        .workspaces()
        .flat_map(|(_, _, ws)| ws.windows().map(|win| win.0.id))
        .collect();
    ids.sort();
    ids
}

/// The ids of the pinned windows per output name (`None` without outputs), each layer topmost
/// first.
fn pinned(layout: &Layout<TestWindow>) -> Vec<(Option<String>, Vec<usize>)> {
    layout
        .nuri_pinned_iter()
        .map(|(mon, ws)| {
            let name = mon.map(|mon| mon.output_name().clone());
            (name, ws.tiles().map(|tile| tile.window().0.id).collect())
        })
        .filter(|(_, ids): &(_, Vec<usize>)| !ids.is_empty())
        .collect()
}

fn pinned_on(output: usize, ids: &[usize]) -> (Option<String>, Vec<usize>) {
    (Some(format!("output{output}")), ids.to_vec())
}

/// Where a pinned window's tile is on its output.
fn pinned_pos(layout: &Layout<TestWindow>, id: usize) -> Point<f64, Logical> {
    let ws = layout.nuri_pinned_ws(&id).unwrap();
    let (_, pos, _) = ws
        .tiles_with_render_positions()
        .find(|(tile, _, _)| tile.window().0.id == id)
        .unwrap();
    pos
}

/// `Op::NuriToggleWindowPinned`: by id, or the focused window.
pub(super) fn toggle(layout: &mut Layout<TestWindow>, id: Option<usize>) {
    let id = id.filter(|id| layout.has_window(id));
    layout.toggle_window_pinned(id.as_ref());
}

fn pin(id: usize) -> Op {
    Op::NuriToggleWindowPinned { id: Some(id) }
}

/// Pins a window of the layout.
fn seed(layout: &mut Layout<TestWindow>, id: usize) {
    assert!(!layout.nuri_pinned_has_window(&id));
    check_ops_on_layout(layout, [pin(id)]);
    assert!(layout.nuri_pinned_has_window(&id));
}

/// One output with window 1 tiled on the workspace and window 2 pinned.
fn one_pinned() -> Layout<TestWindow> {
    let mut layout = check_ops([Op::AddOutput(1), add(1), add_floating(2)]);
    seed(&mut layout, 2);
    assert_eq!(pinned(&layout), [pinned_on(1, &[2])]);
    assert_eq!(on_workspaces(&layout), [1]);
    layout
}

#[test]
fn a_pinned_layer_is_no_workspace() {
    let before = check_ops([Op::AddOutput(1), add(1), add_floating(2)]);
    let layout = one_pinned();

    // The same workspaces as without it, and its id names no workspace.
    assert_eq!(layout.workspaces().count(), before.workspaces().count());
    let id = layout.nuri_pinned_ws(&2).unwrap().id();
    assert!(layout.workspaces().all(|(_, _, ws)| ws.id() != id));
    assert!(layout.find_workspace_by_id(id).is_none());
    let mut layout = layout;
    let reference = WorkspaceReference::Id(id.get());
    assert!(layout.find_workspace_by_ref(reference).is_none());

    // The window on the workspace keeps the focus.
    assert_eq!(layout.focus().map(|win| win.0.id), Some(1));
}

#[test]
fn lookups_report_pinned_windows() {
    let layout = one_pinned();

    // IPC Windows: present, with no workspace, and with its position on the output.
    let mut seen = vec![];
    layout.with_windows(|win, output, ws_id, layout| {
        seen.push((win.0.id, output.map(|o| o.name()), ws_id.is_some()));
        if win.0.id == 2 {
            assert!(layout.pos_in_scrolling_layout.is_none());
            let pos = layout.tile_pos_in_workspace_view.unwrap();
            assert_eq!(Point::from(pos), pinned_pos(&one_pinned(), 2));
        }
    });
    seen.sort();
    assert_eq!(
        seen,
        [
            (1, Some(String::from("output1")), true),
            (2, Some(String::from("output1")), false),
        ]
    );

    // Frame callbacks, the primary scanout output and the screencasts go through these.
    let output = layout.outputs().next().unwrap().clone();
    let mut ids: Vec<_> = layout.windows_for_output(&output).map(|w| w.0.id).collect();
    ids.sort();
    assert_eq!(ids, [1, 2]);
    let mut layout = layout;
    let mut ids: Vec<_> = (layout.windows_for_output_mut(&output))
        .map(|w| w.0.id)
        .collect();
    ids.sort();
    assert_eq!(ids, [1, 2]);
    let mut ids = vec![];
    layout.with_windows_mut(|win, output| ids.push((win.0.id, output.is_some())));
    ids.sort();
    assert_eq!(ids, [(1, true), (2, true)]);

    assert!(layout.has_window(&2));
    assert_eq!(layout.windows().filter(|(_, win)| win.0.id == 2).count(), 1);
    assert_eq!(layout.scroll_amount_to_activate(&2), 0.);
    // Upstream unwraps these lookups.
    let rect = layout.popup_target_rect(&2, false);
    assert!(rect.size.w > 0. && rect.size.h > 0.);
    assert!(!layout.should_trigger_focus_follows_mouse_on(&2));
    assert!(layout.should_trigger_focus_follows_mouse_on(&1));
}

#[test]
fn window_ops_reach_a_pinned_window() {
    type Check = fn(&mut Layout<TestWindow>);
    let cases: Vec<(&str, Vec<Op>, Check)> = vec![
        (
            "set_window_width + update_window",
            vec![
                Op::SetWindowWidth {
                    id: Some(2),
                    change: SizeChange::SetFixed(345),
                },
                Op::Communicate(2),
            ],
            |l| assert_eq!(window(l, 2).size().w, 345),
        ),
        (
            "set_window_height + update_window",
            vec![
                Op::SetWindowHeight {
                    id: Some(2),
                    change: SizeChange::SetFixed(123),
                },
                Op::Communicate(2),
            ],
            |l| assert_eq!(window(l, 2).size().h, 123),
        ),
        (
            "interactive resize",
            vec![
                Op::InteractiveResizeBegin {
                    window: 2,
                    edges: ResizeEdge::RIGHT,
                },
                Op::InteractiveResizeUpdate {
                    window: 2,
                    dx: 50.,
                    dy: 0.,
                },
                Op::Communicate(2),
                Op::InteractiveResizeEnd { window: 2 },
            ],
            |l| assert_eq!(window(l, 2).size().w, 150),
        ),
        (
            "move_floating_window",
            vec![Op::MoveFloatingWindow {
                id: Some(2),
                x: PositionChange::SetFixed(40.),
                y: PositionChange::SetFixed(60.),
                animate: false,
            }],
            |l| assert_eq!(pinned_pos(l, 2), Point::from((40., 60.))),
        ),
        (
            "set_parent + descendants_added",
            vec![Op::SetParent {
                id: 2,
                new_parent_id: Some(1),
            }],
            |l| assert_eq!(window(l, 2).0.parent_id.get(), Some(1)),
        ),
        (
            "windowed fullscreen",
            vec![Op::ToggleWindowedFullscreen(2)],
            |l| assert!(window(l, 2).is_pending_windowed_fullscreen()),
        ),
        (
            "remove_window",
            vec![Op::CloseWindow(2)],
            |l| {
                assert!(!l.has_window(&2));
                assert_eq!(pinned(l), []);
            },
        ),
        (
            "a config reload reaches the layer",
            vec![Op::UpdateConfig {
                layout_config: Box::new(niri_config::LayoutPart {
                    gaps: Some(FloatOrInt(32.)),
                    ..Default::default()
                }),
            }],
            |l| assert_eq!(l.nuri_pinned_ws(&2).unwrap().options.layout.gaps, 32.),
        ),
        (
            "an output scale change reaches the layer",
            vec![Op::SetOutputScale { id: 1, scale: 2. }],
            |l| {
                let ws = l.nuri_pinned_ws(&2).unwrap();
                assert_eq!(ws.scale().fractional_scale(), 2.);
            },
        ),
        (
            "activating it leaves the focus where it is",
            vec![Op::FocusWindow(2)],
            |l| assert_eq!(l.focus().map(|win| win.0.id), Some(1)),
        ),
        (
            "refresh and animations",
            vec![
                Op::Refresh { is_active: true },
                Op::AdvanceAnimations { msec_delta: 100 },
                Op::CompleteAnimations,
            ],
            |l| assert!(!window(l, 2).0.pending_activated.get()),
        ),
    ];

    for (name, ops, check) in cases {
        eprintln!("case: {name}");
        let mut layout = one_pinned();
        check_ops_on_layout(&mut layout, ops);
        check(&mut layout);
    }
}

#[test]
fn a_pinned_window_is_never_activated() {
    let mut layout = one_pinned();
    check_ops_on_layout(&mut layout, [Op::Refresh { is_active: true }]);
    assert!(window(&layout, 1).0.pending_activated.get());
    assert!(!window(&layout, 2).0.pending_activated.get());
}

#[test]
fn output_removal_merges_into_the_primary_layer() {
    let mut layout = check_ops([
        Op::AddOutput(1),
        add(1),
        add_floating(2),
        Op::AddOutput(2),
        Op::FocusOutput(2),
        add(3),
        add_floating(4),
        add_floating(5),
    ]);
    seed(&mut layout, 2);
    seed(&mut layout, 4);
    seed(&mut layout, 5);
    assert_eq!(
        pinned(&layout),
        [pinned_on(1, &[2]), pinned_on(2, &[5, 4])]
    );

    // A resize going on in the layer that goes away is cancelled.
    check_ops_on_layout(
        &mut layout,
        [Op::InteractiveResizeBegin {
            window: 4,
            edges: ResizeEdge::RIGHT,
        }],
    );

    // The removed output's pinned windows join those of the primary, on top, in their order.
    check_ops_on_layout(&mut layout, [Op::RemoveOutput(2)]);
    assert_eq!(pinned(&layout), [pinned_on(1, &[5, 4, 2])]);
    let output = layout.outputs().next().unwrap().clone();
    let mut ids: Vec<_> = layout.windows_for_output(&output).map(|w| w.0.id).collect();
    ids.sort();
    assert_eq!(ids, [1, 2, 3, 4, 5]);
    check_ops_on_layout(
        &mut layout,
        [
            Op::InteractiveResizeUpdate {
                window: 4,
                dx: 50.,
                dy: 0.,
            },
            Op::Communicate(4),
        ],
    );
    assert_eq!(window(&layout, 4).size().w, 100);

    // No outputs at all: they wait in the layout, still reachable.
    check_ops_on_layout(&mut layout, [Op::RemoveOutput(1)]);
    assert_eq!(pinned(&layout), [(None, vec![5, 4, 2])]);
    assert!(layout.has_window(&4));
    check_ops_on_layout(
        &mut layout,
        [
            Op::SetWindowWidth {
                id: Some(4),
                change: SizeChange::SetFixed(222),
            },
            Op::Communicate(4),
            Op::Refresh { is_active: true },
            Op::CloseWindow(5),
        ],
    );
    assert_eq!(window(&layout, 4).size().w, 222);

    // Back in the pinned layer of the next output.
    check_ops_on_layout(&mut layout, [Op::AddOutput(3)]);
    assert_eq!(pinned(&layout), [pinned_on(3, &[4, 2])]);
    assert_eq!(on_workspaces(&layout), [1, 3]);
}

#[test]
fn a_position_survives_the_move_to_another_output() {
    let mut layout = check_ops([
        Op::AddOutput(1),
        add(1),
        Op::AddOutput(2),
        Op::FocusOutput(2),
        add_floating(2),
        Op::MoveFloatingWindow {
            id: Some(2),
            x: PositionChange::SetFixed(40.),
            y: PositionChange::SetFixed(60.),
            animate: false,
        },
    ]);
    seed(&mut layout, 2);
    assert_eq!(pinned_pos(&layout, 2), Point::from((40., 60.)));

    // Both test outputs have the same size, so the same share of it is the same place.
    check_ops_on_layout(&mut layout, [Op::RemoveOutput(2), Op::CompleteAnimations]);
    assert_eq!(pinned(&layout), [pinned_on(1, &[2])]);
    assert_eq!(pinned_pos(&layout, 2), Point::from((40., 60.)));
}

#[test]
fn an_empty_layer_goes_away_with_its_output() {
    let mut layout = check_ops([
        Op::AddOutput(1),
        add(1),
        Op::AddOutput(2),
        Op::FocusOutput(2),
        add_floating(2),
    ]);
    seed(&mut layout, 2);
    check_ops_on_layout(&mut layout, [Op::CloseWindow(2), Op::RemoveOutput(2)]);
    assert_eq!(pinned(&layout), []);
    assert!(layout.nuri_pinned_iter().next().is_none());
    check_ops_on_layout(&mut layout, [Op::RemoveOutput(1), Op::AddOutput(3)]);
    assert!(layout.nuri_pinned_iter().next().is_none());
}

// Stage 1: the action and what it does.

fn output(layout: &Layout<TestWindow>, idx: usize) -> Output {
    let name = format!("output{idx}");
    layout.outputs().find(|o| o.name() == name).unwrap().clone()
}

/// The window under a position on output 1. (The test windows have no input region, so
/// every hit is one that activates.)
fn under(layout: &Layout<TestWindow>, x: f64, y: f64) -> Option<usize> {
    let output = output(layout, 1);
    let (win, _) = layout.window_under(&output, Point::from((x, y)))?;
    Some(win.0.id)
}

fn edges(layout: &Layout<TestWindow>, x: f64, y: f64) -> Option<ResizeEdge> {
    let output = output(layout, 1);
    layout.resize_edges_under(&output, Point::from((x, y)))
}

fn focus_id(layout: &Layout<TestWindow>) -> Option<usize> {
    layout.focus().map(|win| win.0.id)
}

/// The output and workspace index of a window in the workspace lists, and whether it floats.
fn ws_of(layout: &Layout<TestWindow>, id: usize) -> Option<(String, usize, bool)> {
    layout.workspaces().find_map(|(mon, idx, ws)| {
        let name = mon.map(|mon| mon.output_name().clone()).unwrap_or_default();
        ws.has_window(&id).then(|| (name, idx, ws.is_floating(&id)))
    })
}

fn at(output: usize, idx: usize, floating: bool) -> Option<(String, usize, bool)> {
    Some((format!("output{output}"), idx, floating))
}

/// Where a window of a workspace is on its (still) workspace.
fn ws_pos(layout: &Layout<TestWindow>, id: usize) -> Point<f64, Logical> {
    let (_, _, ws) = (layout.workspaces())
        .find(|(_, _, ws)| ws.has_window(&id))
        .unwrap();
    let (_, pos, _) = ws
        .tiles_with_render_positions()
        .find(|(tile, _, _)| tile.window().0.id == id)
        .unwrap();
    pos
}

fn is_pinned(layout: &Layout<TestWindow>, id: usize) -> bool {
    layout.nuri_pinned_has_window(&id)
}

fn move_to(id: usize, x: f64, y: f64) -> Op {
    Op::MoveFloatingWindow {
        id: Some(id),
        x: PositionChange::SetFixed(x),
        y: PositionChange::SetFixed(y),
        animate: false,
    }
}

fn advance(msec_delta: i32) -> Op {
    Op::AdvanceAnimations { msec_delta }
}

fn activated(layout: &Layout<TestWindow>) -> Vec<usize> {
    let mut ids: Vec<_> = layout
        .windows()
        .filter(|(_, win)| win.0.pending_activated.get())
        .map(|(_, win)| win.0.id)
        .collect();
    ids.sort();
    ids
}

/// One output with window 1 tiled and window 2 pinned at (40, 60), over window 1. Both are
/// 100 × 200; window 1 is at (16, 16), so (30, 100) is on it alone, (130, 100) on window 2
/// alone and (60, 100) on both.
fn pinned_at_40_60() -> Layout<TestWindow> {
    let mut layout = check_ops([
        Op::AddOutput(1),
        add(1),
        add_floating(2),
        move_to(2, 40., 60.),
        pin(2),
        Op::CompleteAnimations,
    ]);
    assert!(is_pinned(&layout, 2));
    assert_eq!(pinned_pos(&layout, 2), Point::from((40., 60.)));
    check_ops_on_layout(&mut layout, [Op::Refresh { is_active: true }]);
    layout
}

#[test]
fn pin_and_unpin_keep_the_place() {
    let mut layout = check_ops([Op::AddOutput(1), add(1), add_floating(2), move_to(2, 40., 60.)]);
    assert_eq!(focus_id(&layout), Some(2));
    assert_eq!(ws_pos(&layout, 2), Point::from((40., 60.)));

    // Pinning the focused window: same place, off the workspace, and the focus goes on.
    check_ops_on_layout(&mut layout, [Op::NuriToggleWindowPinned { id: None }]);
    assert!(is_pinned(&layout, 2));
    assert_eq!(pinned_pos(&layout, 2), Point::from((40., 60.)));
    assert_eq!(ws_of(&layout, 2), None);
    assert_eq!(focus_id(&layout), Some(1));
    assert!(layout.nuri_pinned_ws(&2).unwrap().is_floating(&2));

    // Unpinning: on the active workspace, floating, same place, focused.
    check_ops_on_layout(&mut layout, [pin(2)]);
    assert!(!is_pinned(&layout, 2));
    assert_eq!(ws_of(&layout, 2), at(1, 0, true));
    assert_eq!(ws_pos(&layout, 2), Point::from((40., 60.)));
    assert_eq!(focus_id(&layout), Some(2));
    assert_eq!(pinned(&layout), []);
}

#[test]
fn pinning_a_tiled_window_floats_it_first() {
    let ops = [Op::AddOutput(1), add(1), add(2)];
    let mut floated = check_ops(ops.clone());
    check_ops_on_layout(
        &mut floated,
        [
            Op::ToggleWindowFloating { id: Some(2) },
            Op::CompleteAnimations,
        ],
    );

    let mut layout = check_ops(ops);
    check_ops_on_layout(&mut layout, [pin(2), Op::CompleteAnimations]);
    assert!(is_pinned(&layout, 2));
    assert!(layout.nuri_pinned_ws(&2).unwrap().is_floating(&2));
    // Where toggle-window-floating puts it.
    assert_eq!(pinned_pos(&layout, 2), ws_pos(&floated, 2));
    assert_eq!(on_workspaces(&layout), [1]);
    assert_eq!(focus_id(&layout), Some(1));
}

#[test]
fn what_is_not_pinned() {
    // A fullscreen window, a maximized one.
    for op in [
        Op::FullscreenWindow(2),
        Op::MaximizeWindowToEdges { id: Some(2) },
    ] {
        let mut layout = check_ops([Op::AddOutput(1), add(1), add(2), op, pin(2)]);
        assert!(!is_pinned(&layout, 2));
        assert_eq!(ws_of(&layout, 2), at(1, 0, false));
        assert!(!window(&layout, 2).pending_sizing_mode().is_normal());
        // Windowed fullscreen is no sizing mode of the layout: such a window can be pinned.
        check_ops_on_layout(&mut layout, [Op::ToggleWindowedFullscreen(1), pin(1)]);
        assert!(is_pinned(&layout, 1));
    }

    // A window in a scratchpad, hidden or shown.
    let mut layout = check_ops([
        Op::AddOutput(1),
        add(1),
        add_floating(2),
        Op::MoveWindowToScratchpad {
            window_id: Some(2),
            name: 1,
            focus: false,
        },
        pin(2),
    ]);
    assert!(!is_pinned(&layout, 2));
    check_ops_on_layout(
        &mut layout,
        [Op::ToggleScratchpad(1), Op::NuriToggleWindowPinned { id: None }],
    );
    assert_eq!(focus_id(&layout), Some(2));
    assert!(!is_pinned(&layout, 2));
    assert_eq!(pinned(&layout), []);

    // A window being dragged: about to move, and moving.
    let begin = Op::InteractiveMoveBegin {
        window: 2,
        output_idx: 1,
        px: 50.,
        py: 70.,
    };
    let update = Op::InteractiveMoveUpdate {
        window: 2,
        dx: 300.,
        dy: 100.,
        output_idx: 1,
        px: 350.,
        py: 170.,
    };
    let floating_at_40_60 = [Op::AddOutput(1), add(1), add_floating(2), move_to(2, 40., 60.)];
    let mut layout = check_ops(floating_at_40_60);
    check_ops_on_layout(&mut layout, [begin, pin(2)]);
    assert!(!is_pinned(&layout, 2));
    check_ops_on_layout(&mut layout, [update, pin(2)]);
    assert!(!is_pinned(&layout, 2));
    check_ops_on_layout(&mut layout, [Op::InteractiveMoveEnd { window: 2 }]);
    assert_eq!(ws_of(&layout, 2), at(1, 0, true));
    assert_eq!(pinned(&layout), []);

    // No window at all.
    let mut layout = check_ops([Op::AddOutput(1)]);
    assert!(!layout.toggle_window_pinned(None));
    assert!(!layout.toggle_window_pinned(Some(&7)));
}

#[test]
fn unpinning_lands_on_the_current_workspace() {
    let mut layout = pinned_at_40_60();
    check_ops_on_layout(&mut layout, [Op::FocusWorkspaceDown, Op::CompleteAnimations]);
    assert_eq!(focus_id(&layout), None);

    check_ops_on_layout(&mut layout, [pin(2)]);
    assert_eq!(ws_of(&layout, 2), at(1, 1, true));
    assert_eq!(ws_of(&layout, 1), at(1, 0, false));
    assert_eq!(ws_pos(&layout, 2), Point::from((40., 60.)));
    assert_eq!(focus_id(&layout), Some(2));
    // It was the last workspace: a new empty one follows it, as for any window.
    assert_eq!(layout.workspaces().count(), 3);
}

#[test]
fn a_pinned_window_does_not_fill_the_last_workspace() {
    // With its only window pinned, a workspace is as empty as with that window closed: the
    // same strip of workspaces at every step, and it does not grow while switching down.
    let ops = [Op::AddOutput(1), add_floating(2)];
    let mut closed = check_ops(ops.clone());
    let mut layout = check_ops(ops);
    assert_eq!(layout.workspaces().count(), 2);

    check_ops_on_layout(&mut closed, [Op::CloseWindow(2)]);
    check_ops_on_layout(&mut layout, [pin(2)]);
    assert_eq!(focus_id(&layout), None);
    assert_eq!(layout.workspaces().count(), closed.workspaces().count());

    for _ in 0..3 {
        let ops = [Op::FocusWorkspaceDown, Op::CompleteAnimations];
        check_ops_on_layout(&mut closed, ops.clone());
        check_ops_on_layout(&mut layout, ops);
        assert_eq!(layout.workspaces().count(), 1);
        assert_eq!(closed.workspaces().count(), 1);
    }
    let mon = layout.monitors().next().unwrap();
    assert_eq!(mon.active_workspace_idx(), 0);
    assert!(!mon.active_workspace_ref().has_windows());

    // With a window on the first workspace: two workspaces, and it stays so on the last one.
    check_ops_on_layout(&mut layout, [add(1)]);
    assert_eq!(layout.workspaces().count(), 2);
    for _ in 0..3 {
        check_ops_on_layout(&mut layout, [Op::FocusWorkspaceDown, Op::CompleteAnimations]);
        assert_eq!(layout.workspaces().count(), 2);
    }
    assert_eq!(layout.monitors().next().unwrap().active_workspace_idx(), 1);
    assert!(is_pinned(&layout, 2));
}

#[test]
fn requests_that_tile_unpin_first() {
    type Check = fn(&Layout<TestWindow>);
    let unpinning: Vec<(&str, Op, Check)> = vec![
        (
            "toggle-window-floating",
            Op::ToggleWindowFloating { id: Some(2) },
            |l| assert_eq!(ws_of(l, 2), at(1, 1, false)),
        ),
        (
            "move-window-to-tiling",
            Op::SetWindowFloating {
                id: Some(2),
                floating: false,
            },
            |l| assert_eq!(ws_of(l, 2), at(1, 1, false)),
        ),
        (
            "fullscreen-window",
            Op::FullscreenWindow(2),
            |l| assert!(window(l, 2).pending_sizing_mode().is_fullscreen()),
        ),
        (
            "a fullscreen request of the client",
            Op::SetFullscreenWindow {
                window: 2,
                is_fullscreen: true,
            },
            |l| assert!(window(l, 2).pending_sizing_mode().is_fullscreen()),
        ),
        (
            "maximize-window-to-edges",
            Op::MaximizeWindowToEdges { id: Some(2) },
            |l| assert!(window(l, 2).pending_sizing_mode().is_maximized()),
        ),
    ];
    for (name, op, check) in unpinning {
        eprintln!("case: {name}");
        let mut layout = pinned_at_40_60();
        // On the second workspace: the request is carried out on the current one.
        check_ops_on_layout(
            &mut layout,
            [Op::FocusWorkspaceDown, Op::CompleteAnimations, op],
        );
        assert!(!is_pinned(&layout, 2));
        assert_eq!(pinned(&layout), []);
        assert_eq!(ws_of(&layout, 2).map(|(_, idx, _)| idx), Some(1));
        check(&layout);
        // The layer is left without a column (the invariants), and still there.
        let ws = layout.monitors().next().unwrap().nuri_pinned().unwrap();
        assert!(!ws.has_windows());
    }

    // Requests that tile nothing leave it pinned.
    let staying = [
        Op::SetFullscreenWindow {
            window: 2,
            is_fullscreen: false,
        },
        Op::SetWindowFloating {
            id: Some(2),
            floating: true,
        },
        Op::ToggleWindowedFullscreen(2),
        // Without an id these are for the focused window, which is window 1.
        Op::ToggleWindowFloating { id: None },
        Op::ConsumeOrExpelWindowLeft { id: Some(2) },
        Op::ConsumeOrExpelWindowRight { id: Some(2) },
        Op::CenterWindow { id: Some(2) },
        Op::SwitchPresetWindowWidth { id: Some(2) },
        Op::SwitchPresetWindowHeight { id: Some(2) },
        Op::ResetWindowHeight { id: Some(2) },
    ];
    for op in staying {
        let mut layout = pinned_at_40_60();
        check_ops_on_layout(&mut layout, [op]);
        assert!(is_pinned(&layout, 2));
    }
}

#[test]
fn hit_testing_pinned_before_the_workspace() {
    let mut layout = pinned_at_40_60();
    // Window 1 is the column under it.
    assert_eq!(ws_of(&layout, 1), at(1, 0, false));

    assert_eq!(ws_pos(&layout, 1), Point::from((16., 16.)));

    // On the pinned window: it, also where window 1 is behind it. Beside it: window 1.
    assert_eq!(under(&layout, 60., 100.), Some(2));
    assert_eq!(under(&layout, 130., 100.), Some(2));
    assert_eq!(under(&layout, 30., 100.), Some(1));
    assert_eq!(under(&layout, 60., 30.), Some(1));
    // Past both: nothing.
    assert_eq!(under(&layout, 1000., 100.), None);

    // Resize edges: those of the pinned window on it, not those of the window behind (whose
    // right edge is under the first point and whose bottom right corner under the second, the
    // centre of the pinned window).
    assert_eq!(edges(&layout, 100., 70.), Some(ResizeEdge::TOP));
    assert_eq!(edges(&layout, 90., 160.), Some(ResizeEdge::empty()));
    assert_eq!(edges(&layout, 30., 100.), Some(ResizeEdge::LEFT));
    assert_eq!(edges(&layout, 1000., 100.), None);

    // A click raises it and leaves the focus alone.
    check_ops_on_layout(&mut layout, [Op::FocusWindow(2), Op::Refresh { is_active: true }]);
    assert_eq!(focus_id(&layout), Some(1));
    assert_eq!(activated(&layout), [1]);
}

#[test]
fn pinned_windows_stand_still() {
    let mut layout = pinned_at_40_60();
    let still = |layout: &Layout<TestWindow>| {
        assert_eq!(pinned_pos(layout, 2), Point::from((40., 60.)));
        assert_eq!(under(layout, 60., 100.), Some(2));
    };

    // A workspace switch, half way and done: window 1 leaves, the pinned window stays.
    check_ops_on_layout(&mut layout, [Op::FocusWorkspaceDown, advance(50)]);
    still(&layout);
    assert!(layout.monitors().next().unwrap().workspace_switch.is_some());
    check_ops_on_layout(&mut layout, [Op::CompleteAnimations]);
    still(&layout);
    assert_eq!(under(&layout, 30., 100.), None);
    check_ops_on_layout(&mut layout, [Op::FocusWorkspaceUp, Op::CompleteAnimations]);
    assert_eq!(under(&layout, 30., 100.), Some(1));

    // A touchpad swipe between workspaces: through it, and when it settles back.
    let swipe = |delta: f64, msec: u64| Op::WorkspaceSwitchGestureUpdate {
        delta,
        timestamp: Duration::from_millis(msec),
        is_touchpad: true,
    };
    check_ops_on_layout(
        &mut layout,
        [Op::WorkspaceSwitchGestureBegin {
            output_idx: 1,
            is_touchpad: true,
        }],
    );
    still(&layout);
    for (delta, msec) in [(40., 100), (40., 200)] {
        check_ops_on_layout(&mut layout, [swipe(delta, msec)]);
        still(&layout);
    }
    // Window 1 moved with its workspace; the pinned window did not.
    assert_ne!(ws_render_y(&layout, 1), 0.);
    assert_ne!(under(&layout, 30., 100.), Some(1));
    // Slowly most of the way back, so that it settles where it started.
    check_ops_on_layout(&mut layout, [swipe(-70., 2000)]);
    still(&layout);
    check_ops_on_layout(
        &mut layout,
        [
            Op::WorkspaceSwitchGestureEnd {
                is_touchpad: Some(true),
            },
            advance(20),
        ],
    );
    still(&layout);
    check_ops_on_layout(&mut layout, [Op::CompleteAnimations]);
    still(&layout);
    assert_eq!(layout.monitors().next().unwrap().active_workspace_idx(), 0);
    assert_eq!(ws_render_y(&layout, 1), 0.);

    // Horizontal scrolling of the workspace.
    check_ops_on_layout(
        &mut layout,
        [
            Op::ViewOffsetGestureBegin {
                output_idx: 1,
                workspace_idx: None,
                is_touchpad: true,
            },
            Op::ViewOffsetGestureUpdate {
                delta: 300.,
                timestamp: Duration::from_millis(40),
                is_touchpad: true,
            },
        ],
    );
    still(&layout);
    check_ops_on_layout(
        &mut layout,
        [
            Op::ViewOffsetGestureEnd {
                is_touchpad: Some(true),
            },
            Op::CompleteAnimations,
        ],
    );
    still(&layout);

    // More windows and a focus change that scrolls the view.
    check_ops_on_layout(
        &mut layout,
        [add(3), add(4), Op::FocusColumnLast, Op::CompleteAnimations],
    );
    still(&layout);
}

/// Where the workspace of a window is drawn on its output, vertically.
fn ws_render_y(layout: &Layout<TestWindow>, id: usize) -> f64 {
    let mon = layout.monitors().next().unwrap();
    let (_, geo) = mon
        .workspaces_with_render_geo()
        .find(|(ws, _)| ws.has_window(&id))
        .unwrap();
    geo.loc.y
}

#[test]
fn pinned_windows_in_the_overview() {
    let mut layout = pinned_at_40_60();
    check_ops_on_layout(&mut layout, [Op::ToggleOverview, advance(50)]);
    // In place at zoom 1 while the overview opens and once it is open.
    assert_eq!(pinned_pos(&layout, 2), Point::from((40., 60.)));
    assert_eq!(under(&layout, 60., 100.), Some(2));
    check_ops_on_layout(&mut layout, [Op::CompleteAnimations]);
    assert!(layout.is_overview_open());
    assert_eq!(pinned_pos(&layout, 2), Point::from((40., 60.)));
    assert_eq!(under(&layout, 60., 100.), Some(2));
    assert_eq!(under(&layout, 139., 259.), Some(2));
    assert_ne!(under(&layout, 141., 100.), Some(2));
    // No resize edges there, as for every window.
    assert_eq!(edges(&layout, 45., 65.), None);

    // A click activates it like any window: it is raised, the focus stays.
    check_ops_on_layout(&mut layout, [Op::FocusWindow(2), Op::Refresh { is_active: true }]);
    assert_eq!(focus_id(&layout), Some(1));
    assert!(is_pinned(&layout, 2));

    // No drag from the overview.
    let output = output(&layout, 1);
    assert!(!layout.interactive_move_begin(2, &output, Point::from((60., 100.))));
    assert!(layout.interactive_move.is_none());

    check_ops_on_layout(&mut layout, [Op::ToggleOverview, Op::CompleteAnimations]);
    assert_eq!(under(&layout, 60., 100.), Some(2));
    assert_eq!(
        edges(&layout, 45., 65.),
        Some(ResizeEdge::TOP | ResizeEdge::LEFT)
    );
}

#[test]
fn under_a_shown_scratchpad_pinned_windows_get_no_input() {
    let mut layout = pinned_at_40_60();
    check_ops_on_layout(
        &mut layout,
        [
            add(3),
            Op::MoveWindowToScratchpad {
                window_id: Some(3),
                name: 1,
                focus: true,
            },
            Op::CompleteAnimations,
        ],
    );
    assert!(layout.monitors().next().unwrap().nuri_scratch_is_shown());

    // The scratchpad owns the output: its window (at (16, 16) too), or its backdrop.
    assert_eq!(under(&layout, 60., 100.), Some(3));
    assert_eq!(under(&layout, 130., 100.), None);
    assert_eq!(under(&layout, 130., 250.), None);
    // Not the bottom right corner of the pinned window either.
    assert_eq!(edges(&layout, 130., 250.), None);
    // No drag of a pinned window from under it.
    let output = output(&layout, 1);
    assert!(!layout.interactive_move_begin(2, &output, Point::from((60., 100.))));

    // Unpinning there does not take the focus from the scratchpad.
    check_ops_on_layout(&mut layout, [pin(2)]);
    assert_eq!(ws_of(&layout, 2), at(1, 0, true));
    assert_eq!(focus_id(&layout), Some(3));
    assert!(layout.monitors().next().unwrap().nuri_scratch_is_shown());

    // Hidden again: the pinned window takes input again.
    check_ops_on_layout(
        &mut layout,
        [pin(2), Op::ToggleScratchpad(1), Op::CompleteAnimations],
    );
    assert_eq!(under(&layout, 130., 250.), Some(2));
    assert_eq!(
        edges(&layout, 130., 250.),
        Some(ResizeEdge::BOTTOM | ResizeEdge::RIGHT)
    );
}

#[test]
fn one_active_ring_and_one_activated_client() {
    let mut layout = pinned_at_40_60();
    check_ops_on_layout(
        &mut layout,
        [add_floating(3), pin(3), Op::Refresh { is_active: true }],
    );
    assert_eq!(pinned(&layout), [pinned_on(1, &[3, 2])]);
    assert_eq!(activated(&layout), [1]);

    // Raising one, resizing one, an empty workspace under them: never a pinned window.
    check_ops_on_layout(&mut layout, [Op::FocusWindow(2), Op::Refresh { is_active: true }]);
    assert_eq!(pinned(&layout), [pinned_on(1, &[2, 3])]);
    assert_eq!(activated(&layout), [1]);
    check_ops_on_layout(
        &mut layout,
        [
            Op::FocusWorkspaceDown,
            Op::CompleteAnimations,
            Op::Refresh { is_active: true },
        ],
    );
    assert_eq!(focus_id(&layout), None);
    // (Upstream keeps the windows of the monitor's other workspaces activated.)
    assert_eq!(activated(&layout), [1]);
}

#[test]
fn workspace_actions_hit_the_real_workspace() {
    let mut layout = pinned_at_40_60();
    check_ops_on_layout(
        &mut layout,
        [
            Op::FocusWindow(2),
            Op::SetWorkspaceName {
                new_ws_name: 1,
                ws_name: None,
            },
        ],
    );
    let mon = layout.monitors().next().unwrap();
    assert_eq!(mon.active_workspace_ref().name(), Some(&String::from("ws1")));
    assert!(mon.nuri_pinned().unwrap().name().is_none());
    assert_eq!(layout.active_workspace().unwrap().id(), mon.active_workspace_ref().id());

    // Focused-window actions act on the workspace's window, never on the raised pinned one.
    check_ops_on_layout(
        &mut layout,
        [
            Op::MoveWindowToWorkspaceDown(true),
            Op::CompleteAnimations,
            Op::UnsetWorkspaceName { ws_name: None },
        ],
    );
    assert_eq!(ws_of(&layout, 1), at(1, 1, false));
    assert!(is_pinned(&layout, 2));
    assert_eq!(pinned_pos(&layout, 2), Point::from((40., 60.)));
}

#[test]
fn moving_by_id() {
    let two_outputs = || {
        let mut layout = pinned_at_40_60();
        check_ops_on_layout(&mut layout, [Op::AddOutput(2)]);
        layout
    };

    // move-window-to-monitor keeps it pinned, in the same place of the other monitor.
    let mut layout = two_outputs();
    check_ops_on_layout(
        &mut layout,
        [
            Op::MoveWindowToOutput {
                window_id: Some(2),
                output_id: 2,
                target_ws_idx: None,
            },
            Op::CompleteAnimations,
        ],
    );
    assert_eq!(pinned(&layout), [pinned_on(2, &[2])]);
    assert_eq!(pinned_pos(&layout, 2), Point::from((40., 60.)));
    assert_eq!(focus_id(&layout), Some(1));
    // To the monitor it is on: nothing.
    check_ops_on_layout(
        &mut layout,
        [Op::MoveWindowToOutput {
            window_id: Some(2),
            output_id: 2,
            target_ws_idx: None,
        }],
    );
    assert_eq!(pinned(&layout), [pinned_on(2, &[2])]);

    // move-window-to-workspace unpins: on its monitor, and on another one.
    let mut layout = two_outputs();
    check_ops_on_layout(
        &mut layout,
        [Op::MoveWindowToWorkspace {
            window_id: Some(2),
            workspace_idx: 1,
        }],
    );
    assert_eq!(ws_of(&layout, 2), at(1, 1, true));
    assert_eq!(pinned(&layout), []);
    assert_eq!(focus_id(&layout), Some(1));

    let mut layout = two_outputs();
    check_ops_on_layout(
        &mut layout,
        [Op::MoveWindowToOutput {
            window_id: Some(2),
            output_id: 2,
            target_ws_idx: Some(0),
        }],
    );
    assert_eq!(ws_of(&layout, 2), at(2, 0, true));
    assert_eq!(pinned(&layout), []);

    // move-window-to-scratchpad unpins.
    let mut layout = two_outputs();
    check_ops_on_layout(
        &mut layout,
        [Op::MoveWindowToScratchpad {
            window_id: Some(2),
            name: 1,
            focus: true,
        }],
    );
    assert_eq!(pinned(&layout), []);
    assert_eq!(ws_of(&layout, 2), None);
    assert!(layout.has_window(&2));
    // It was not the focused window, so the scratchpad stays hidden.
    assert!(!layout.monitors().next().unwrap().nuri_scratch_is_shown());
}

fn drag(window: usize, output_idx: usize, from: (f64, f64), to: (f64, f64)) -> [Op; 4] {
    [
        Op::InteractiveMoveBegin {
            window,
            output_idx: 1,
            px: from.0,
            py: from.1,
        },
        Op::InteractiveMoveUpdate {
            window,
            dx: to.0 - from.0,
            dy: to.1 - from.1,
            output_idx,
            px: to.0,
            py: to.1,
        },
        Op::Refresh { is_active: true },
        // The tile has caught up with the pointer (a drop puts it where it is drawn).
        Op::CompleteAnimations,
    ]
}

fn is_moving(layout: &Layout<TestWindow>) -> bool {
    matches!(layout.interactive_move, Some(InteractiveMoveState::Moving(_)))
}

#[test]
fn dragging_keeps_it_pinned() {
    let mut layout = pinned_at_40_60();

    // Within the monitor: dropped where the pointer took it.
    check_ops_on_layout(&mut layout, drag(2, 1, (60., 100.), (360., 300.)));
    assert!(is_moving(&layout));
    assert!(!is_pinned(&layout, 2));
    check_ops_on_layout(
        &mut layout,
        [Op::InteractiveMoveEnd { window: 2 }, Op::CompleteAnimations],
    );
    assert!(layout.interactive_move.is_none());
    assert_eq!(pinned(&layout), [pinned_on(1, &[2])]);
    assert_eq!(pinned_pos(&layout, 2), Point::from((340., 260.)));
    assert_eq!(on_workspaces(&layout), [1]);
    assert_eq!(focus_id(&layout), Some(1));

    // Past the edge of the screen: kept on it.
    check_ops_on_layout(&mut layout, drag(2, 1, (360., 300.), (5000., 5000.)));
    check_ops_on_layout(
        &mut layout,
        [Op::InteractiveMoveEnd { window: 2 }, Op::CompleteAnimations],
    );
    assert!(is_pinned(&layout, 2));
    let pos = pinned_pos(&layout, 2);
    assert!(pos.x < 1280. && pos.y < 720., "{pos:?}");

    // To another monitor: pinned there.
    check_ops_on_layout(&mut layout, [Op::AddOutput(2), move_to(2, 40., 60.)]);
    check_ops_on_layout(&mut layout, drag(2, 2, (60., 100.), (360., 300.)));
    check_ops_on_layout(
        &mut layout,
        [Op::InteractiveMoveEnd { window: 2 }, Op::CompleteAnimations],
    );
    assert_eq!(pinned(&layout), [pinned_on(2, &[2])]);
    assert_eq!(pinned_pos(&layout, 2), Point::from((340., 260.)));
    assert_eq!(on_workspaces(&layout), [1]);
}

#[test]
fn a_drag_that_ends_tiled_or_in_a_scratchpad_unpins() {
    // Un-floated on the way: it drops as a tiled window.
    let mut layout = pinned_at_40_60();
    check_ops_on_layout(&mut layout, drag(2, 1, (60., 100.), (360., 300.)));
    check_ops_on_layout(
        &mut layout,
        [
            Op::ToggleWindowFloating { id: Some(2) },
            Op::InteractiveMoveEnd { window: 2 },
            Op::CompleteAnimations,
        ],
    );
    assert_eq!(pinned(&layout), []);
    assert_eq!(ws_of(&layout, 2), at(1, 0, false));

    // The same with the bind, which acts on the window that is being dragged.
    let mut layout = pinned_at_40_60();
    check_ops_on_layout(&mut layout, drag(2, 1, (60., 100.), (360., 300.)));
    check_ops_on_layout(
        &mut layout,
        [
            Op::ToggleWindowFloating { id: None },
            Op::InteractiveMoveEnd { window: 2 },
            Op::CompleteAnimations,
        ],
    );
    assert_eq!(pinned(&layout), []);
    assert_eq!(ws_of(&layout, 2), at(1, 0, false));

    // Dropped on a monitor that shows a scratchpad: it joins the scratchpad.
    let mut layout = pinned_at_40_60();
    check_ops_on_layout(&mut layout, drag(2, 1, (60., 100.), (360., 300.)));
    check_ops_on_layout(
        &mut layout,
        [
            Op::ToggleScratchpad(1),
            Op::InteractiveMoveEnd { window: 2 },
            Op::CompleteAnimations,
        ],
    );
    assert_eq!(pinned(&layout), []);
    assert_eq!(ws_of(&layout, 2), None);
    assert!(layout.nuri_scratch_ws(&2).is_some());
    assert!(layout.monitors().next().unwrap().nuri_scratch_is_shown());
}

#[test]
fn only_a_window_dragged_out_of_the_layer_drops_into_it() {
    // A drag that never left its start: still pinned, and nothing remembered.
    let mut layout = pinned_at_40_60();
    check_ops_on_layout(
        &mut layout,
        [
            Op::InteractiveMoveBegin {
                window: 2,
                output_idx: 1,
                px: 60.,
                py: 100.,
            },
            Op::Refresh { is_active: true },
            Op::InteractiveMoveEnd { window: 2 },
        ],
    );
    assert!(is_pinned(&layout, 2));
    assert_eq!(pinned_pos(&layout, 2), Point::from((40., 60.)));

    // Unpinned, then dragged: it drops on the workspace.
    check_ops_on_layout(&mut layout, [pin(2), Op::CompleteAnimations]);
    check_ops_on_layout(&mut layout, drag(2, 1, (60., 100.), (360., 300.)));
    check_ops_on_layout(
        &mut layout,
        [Op::InteractiveMoveEnd { window: 2 }, Op::CompleteAnimations],
    );
    assert_eq!(pinned(&layout), []);
    assert_eq!(ws_of(&layout, 2), at(1, 0, true));

    // A drag that was about to start and never did, then a move to a workspace by id, then
    // a real drag: what the first one remembered is gone.
    let mut layout = pinned_at_40_60();
    check_ops_on_layout(
        &mut layout,
        [
            Op::InteractiveMoveBegin {
                window: 2,
                output_idx: 1,
                px: 60.,
                py: 100.,
            },
            Op::InteractiveMoveEnd { window: 2 },
            Op::MoveWindowToWorkspace {
                window_id: Some(2),
                workspace_idx: 0,
            },
            Op::CompleteAnimations,
        ],
    );
    assert_eq!(pinned(&layout), []);
    check_ops_on_layout(&mut layout, drag(2, 1, (60., 100.), (360., 300.)));
    check_ops_on_layout(
        &mut layout,
        [Op::InteractiveMoveEnd { window: 2 }, Op::CompleteAnimations],
    );
    assert_eq!(pinned(&layout), []);
    assert_eq!(ws_of(&layout, 2), at(1, 0, true));

    // Unpinned by a request while its drag was about to start: the same.
    let mut layout = pinned_at_40_60();
    check_ops_on_layout(
        &mut layout,
        [
            Op::InteractiveMoveBegin {
                window: 2,
                output_idx: 1,
                px: 60.,
                py: 100.,
            },
            Op::SetWindowFloating {
                id: Some(2),
                floating: false,
            },
            Op::SetWindowFloating {
                id: Some(2),
                floating: true,
            },
            Op::InteractiveMoveUpdate {
                window: 2,
                dx: 300.,
                dy: 200.,
                output_idx: 1,
                px: 360.,
                py: 300.,
            },
            Op::InteractiveMoveEnd { window: 2 },
            Op::CompleteAnimations,
        ],
    );
    assert_eq!(pinned(&layout), []);
    assert_eq!(ws_of(&layout, 2), at(1, 0, true));

    // A window of a workspace dragged over a pinned window drops on the workspace.
    let mut layout = pinned_at_40_60();
    check_ops_on_layout(&mut layout, [add_floating(3), move_to(3, 600., 300.)]);
    check_ops_on_layout(&mut layout, drag(3, 1, (620., 320.), (60., 100.)));
    check_ops_on_layout(
        &mut layout,
        [Op::InteractiveMoveEnd { window: 3 }, Op::CompleteAnimations],
    );
    assert_eq!(pinned(&layout), [pinned_on(1, &[2])]);
    assert_eq!(ws_of(&layout, 3), at(1, 0, true));
}

#[test]
fn crash_refresh_while_a_move_starts_on_a_pinned_window() {
    // Layout::refresh() looks the window of a move about to start up in the workspace lists.
    let mut layout = pinned_at_40_60();
    check_ops_on_layout(
        &mut layout,
        [
            Op::InteractiveMoveBegin {
                window: 2,
                output_idx: 1,
                px: 60.,
                py: 100.,
            },
            Op::Refresh { is_active: true },
            advance(10),
            Op::InteractiveMoveUpdate {
                window: 2,
                dx: 1.,
                dy: 1.,
                output_idx: 1,
                px: 61.,
                py: 101.,
            },
            Op::Refresh { is_active: true },
            // Closed in the middle of it.
            Op::CloseWindow(2),
            Op::Refresh { is_active: true },
        ],
    );
    assert!(layout.interactive_move.is_none());
    assert_eq!(pinned(&layout), []);
}

#[test]
fn the_titlebar_drag_lookup_finds_a_pinned_window() {
    // src/input/move_grab.rs looks the window up here to tell a floating window (always a
    // move) from a tiled one (a sideways drag scrolls its workspace).
    let layout = pinned_at_40_60();
    let found = layout.nuri_workspaces().find_map(|(mon, idx, ws)| {
        ws.has_window(&2)
            .then(|| (mon.map(|mon| mon.output_name().clone()), idx, ws.is_floating(&2)))
    });
    assert_eq!(found, Some((Some(String::from("output1")), 0, true)));
    // The workspace lists still do not have it.
    assert!(layout.workspaces().all(|(_, _, ws)| !ws.has_window(&2)));
}

#[test]
fn crash_drag_and_drop_over_a_pinned_window() {
    // Held still over a window for 750 ms, a drag-and-drop activates it: upstream looks that
    // window up in `workspaces` and unwraps.
    let mut layout = pinned_at_40_60();
    check_ops_on_layout(
        &mut layout,
        [
            Op::DndUpdate {
                output_idx: 1,
                px: 60.,
                py: 100.,
            },
            advance(100),
            advance(800),
            advance(800),
            Op::Refresh { is_active: true },
        ],
    );
    assert_eq!(focus_id(&layout), Some(1));
    assert!(is_pinned(&layout, 2));

    // Off the pinned window, the hold works as ever (on the window behind).
    check_ops_on_layout(&mut layout, [add(3), Op::CompleteAnimations]);
    assert_eq!(focus_id(&layout), Some(3));
    // (Away from the screen's edge, where a drag scrolls the view instead.)
    let x = ws_pos(&layout, 1).x + 80.;
    assert_eq!(under(&layout, x, 30.), Some(1));
    check_ops_on_layout(
        &mut layout,
        [
            Op::DndUpdate {
                output_idx: 1,
                px: x,
                py: 30.,
            },
            advance(100),
            advance(800),
        ],
    );
    assert_eq!(focus_id(&layout), Some(1));
    check_ops_on_layout(&mut layout, [Op::DndEnd]);
}

#[test]
fn drag_and_drop_edge_scroll_with_a_pinned_window_at_the_edge() {
    let mut layout = pinned_at_40_60();
    check_ops_on_layout(
        &mut layout,
        [
            move_to(2, 0., 60.),
            add(3),
            add(4),
            add(5),
            Op::FocusColumnLast,
            Op::CompleteAnimations,
        ],
    );
    let before = view_pos(&layout);
    // Over the pinned window at the left edge: the workspace behind it scrolls.
    assert_eq!(under(&layout, 2., 100.), Some(2));
    check_ops_on_layout(
        &mut layout,
        [
            Op::DndUpdate {
                output_idx: 1,
                px: 2.,
                py: 100.,
            },
            Op::Refresh { is_active: true },
            advance(300),
            advance(300),
            advance(300),
        ],
    );
    assert!(view_pos(&layout) < before, "{} < {before}", view_pos(&layout));
    assert_eq!(pinned_pos(&layout, 2), Point::from((0., 60.)));
    check_ops_on_layout(&mut layout, [Op::DndEnd, Op::Refresh { is_active: true }]);
    assert!(is_pinned(&layout, 2));
}

fn view_pos(layout: &Layout<TestWindow>) -> f64 {
    let mon = layout.monitors().next().unwrap();
    mon.active_workspace_ref().scrolling().view_pos()
}

#[test]
fn output_removal_while_dragging_a_pinned_window() {
    let mut layout = pinned_at_40_60();
    check_ops_on_layout(&mut layout, [Op::AddOutput(2)]);
    check_ops_on_layout(&mut layout, drag(2, 1, (60., 100.), (360., 300.)));
    assert!(is_moving(&layout));

    // The output it is dragged on goes away: it drops pinned on the one that is left.
    check_ops_on_layout(
        &mut layout,
        [
            Op::RemoveOutput(1),
            Op::Refresh { is_active: true },
            Op::InteractiveMoveEnd { window: 2 },
            Op::CompleteAnimations,
        ],
    );
    assert_eq!(pinned(&layout), [pinned_on(2, &[2])]);

    // Every output goes away in the middle of a drag: it waits with the layout, pinned.
    let pos = pinned_pos(&layout, 2);
    check_ops_on_layout(
        &mut layout,
        [
            Op::InteractiveMoveBegin {
                window: 2,
                output_idx: 2,
                px: pos.x + 10.,
                py: pos.y + 10.,
            },
            Op::InteractiveMoveUpdate {
                window: 2,
                dx: 100.,
                dy: 100.,
                output_idx: 2,
                px: 500.,
                py: 500.,
            },
        ],
    );
    assert!(is_moving(&layout));
    check_ops_on_layout(
        &mut layout,
        [
            Op::RemoveOutput(2),
            Op::Refresh { is_active: true },
            Op::InteractiveMoveEnd { window: 2 },
        ],
    );
    assert_eq!(pinned(&layout), [(None, vec![2])]);
    check_ops_on_layout(&mut layout, [Op::AddOutput(3), Op::CompleteAnimations]);
    assert_eq!(pinned(&layout), [pinned_on(3, &[2])]);
}

#[test]
fn the_layer_outlives_its_last_window() {
    // The close animation of the last pinned window is drawn by the layer: it stays.
    let mut layout = pinned_at_40_60();
    check_ops_on_layout(&mut layout, [Op::CloseWindow(2), Op::Refresh { is_active: true }]);
    let mon = layout.monitors().next().unwrap();
    assert!(mon.nuri_pinned().is_some_and(|ws| !ws.has_windows()));
    assert_eq!(under(&layout, 60., 100.), Some(1));
    check_ops_on_layout(&mut layout, [advance(1000), Op::CompleteAnimations]);
    assert!(!layout.are_animations_ongoing(None));
}

#[test]
fn new_windows_do_not_open_pinned() {
    let mut layout = pinned_at_40_60();
    let mut floating = TestWindowParams::new(4);
    floating.is_floating = true;
    check_ops_on_layout(
        &mut layout,
        [
            add(3),
            Op::AddWindow { params: floating },
        ],
    );
    assert_eq!(pinned(&layout), [pinned_on(1, &[2])]);
    assert_eq!(on_workspaces(&layout), [1, 3, 4]);
}

#[test]
fn a_child_of_a_pinned_window() {
    let child = |floating: bool| {
        let mut params = TestWindowParams::new(3);
        params.is_floating = floating;
        params.parent_id = Some(2);
        Op::AddWindowNextTo {
            params,
            next_to_id: 2,
        }
    };

    // One that opens floating: pinned too, right above its parent.
    let mut layout = pinned_at_40_60();
    check_ops_on_layout(&mut layout, [add_floating(4), pin(4), child(true)]);
    assert_eq!(pinned(&layout), [pinned_on(1, &[4, 3, 2])]);
    assert_eq!(on_workspaces(&layout), [1]);
    assert_eq!(focus_id(&layout), Some(1));
    check_ops_on_layout(&mut layout, [Op::Refresh { is_active: true }]);
    assert_eq!(activated(&layout), [1]);

    // One that opens tiled: on the current workspace of the parent's monitor, focused as a
    // new window is; the parent stays pinned.
    let mut layout = pinned_at_40_60();
    check_ops_on_layout(
        &mut layout,
        [Op::FocusWorkspaceDown, Op::CompleteAnimations, child(false)],
    );
    assert_eq!(pinned(&layout), [pinned_on(1, &[2])]);
    assert_eq!(ws_of(&layout, 3), at(1, 1, false));
    assert_eq!(focus_id(&layout), Some(3));

    // The parent's monitor, not the focused one.
    let mut layout = pinned_at_40_60();
    check_ops_on_layout(&mut layout, [Op::AddOutput(2), Op::FocusOutput(2), child(false)]);
    assert_eq!(ws_of(&layout, 3), at(1, 0, false));
    let mut layout = pinned_at_40_60();
    check_ops_on_layout(&mut layout, [Op::AddOutput(2), Op::FocusOutput(2), child(true)]);
    assert_eq!(pinned(&layout), [pinned_on(1, &[3, 2])]);

    // Over a shown scratchpad a tiled child opens in the scratchpad, like any new window.
    let mut layout = pinned_at_40_60();
    check_ops_on_layout(&mut layout, [Op::ToggleScratchpad(1), child(false)]);
    assert!(layout.nuri_scratch_ws(&3).is_some());
    assert!(!is_pinned(&layout, 3));

    // Without outputs.
    let mut layout = pinned_at_40_60();
    check_ops_on_layout(&mut layout, [Op::RemoveOutput(1), child(true)]);
    assert_eq!(pinned(&layout), [(None, vec![3, 2])]);
    let mut layout = pinned_at_40_60();
    check_ops_on_layout(&mut layout, [Op::RemoveOutput(1), child(false)]);
    assert_eq!(pinned(&layout), [(None, vec![2])]);
    assert_eq!(on_workspaces(&layout), [1, 3]);
}

#[test]
fn pinning_without_outputs() {
    let mut layout = check_ops([add(1), add_floating(2), pin(2)]);
    assert_eq!(pinned(&layout), [(None, vec![2])]);
    assert_eq!(on_workspaces(&layout), [1]);
    check_ops_on_layout(&mut layout, [pin(2)]);
    assert_eq!(pinned(&layout), []);
    assert_eq!(on_workspaces(&layout), [1, 2]);
    check_ops_on_layout(&mut layout, [pin(2), pin(1), Op::AddOutput(1)]);
    assert_eq!(pinned(&layout), [pinned_on(1, &[1, 2])]);
    assert!(on_workspaces(&layout).is_empty());
}
