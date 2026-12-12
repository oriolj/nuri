//! nuri(pinned): pinned floating windows, in a per-monitor layer outside the workspace lists. See
//! `src/layout/pinned.rs`.

use smithay::backend::renderer::Color32F;

use super::nuri_scratchpad::{add, advance, focus_id, on_workspaces, output, under, window};
use super::*;

fn add_floating(id: usize) -> Op {
    let mut params = TestWindowParams::new(id);
    params.is_floating = true;
    Op::AddWindow { params }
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

/// The resolved rules of a window with `open-pinned true`.
fn open_pinned() -> ResolvedWindowRules {
    let mut rules = ResolvedWindowRules {
        open_pinned: Some(true),
        ..Default::default()
    };
    rules.nuri_pinned_implies_floating();
    rules
}

/// `Op::NuriAddWindowPinned`: maps a window as the compositor does for one with the
/// open-pinned rule and no parent, on the active monitor. `activate`: 0 `No` (open-focused
/// false), 1 `Smart`, 2 `Yes`. A window that is not floating (never from the compositor)
/// takes the way out of `Layout::nuri_pinned_add_window()`.
pub(super) fn add_by_rule(
    layout: &mut Layout<TestWindow>,
    mut params: TestWindowParams,
    activate: u8,
) {
    if layout.has_window(&params.id) {
        return;
    }
    params.parent_id = None;
    let activate = match activate {
        0 => ActivateWindow::No,
        1 => ActivateWindow::Smart,
        _ => ActivateWindow::Yes,
    };
    let is_floating = params.is_floating;
    let Some(id) = layout.nuri_pinned_rule_target(&open_pinned(), true, None) else {
        return;
    };
    let target = AddWindowTarget::Workspace(id);
    let win = TestWindow::new(params);
    layout.add_window(win, target, None, None, false, is_floating, activate);
}

/// A window that opens pinned by the rule, with this activation.
fn add_pinned(id: usize, activate: ActivateWindow) -> Op {
    let mut params = TestWindowParams::new(id);
    params.is_floating = true;
    let activate = match activate {
        ActivateWindow::No => 0,
        ActivateWindow::Smart => 1,
        ActivateWindow::Yes => 2,
    };
    Op::NuriAddWindowPinned { params, activate }
}

fn pin(id: usize) -> Op {
    Op::NuriToggleWindowPinned { id: Some(id) }
}

/// Pins a window of the layout, and leaves the keyboard focus on the workspaces (pinning the
/// focused window keeps it focused) if the active one has a tiled window to take it.
fn seed(layout: &mut Layout<TestWindow>, id: usize) {
    assert!(!layout.nuri_pinned_has_window(&id));
    check_ops_on_layout(layout, [pin(id), Op::FocusTiling]);
    assert!(layout.nuri_pinned_has_window(&id));
    let has_tiled = (layout.active_monitor_ref())
        .is_some_and(|mon| !mon.active_workspace_ref().scrolling().is_empty());
    assert!(!has_tiled || !pinned_focused(layout));
}

/// Whether the pinned layer of the active monitor has the keyboard focus.
fn pinned_focused(layout: &Layout<TestWindow>) -> bool {
    (layout.active_monitor_ref()).is_some_and(|mon| mon.nuri_pinned_focused())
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
    assert!(layout.should_trigger_focus_follows_mouse_on(&2));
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
            "activating it gives it the focus",
            vec![Op::FocusWindow(2)],
            |l| assert_eq!(l.focus().map(|win| win.0.id), Some(2)),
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
fn a_pinned_window_without_the_focus_is_not_activated() {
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

fn edges(layout: &Layout<TestWindow>, x: f64, y: f64) -> Option<ResizeEdge> {
    let output = output(layout, 1);
    layout.resize_edges_under(&output, Point::from((x, y)))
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
        Op::FocusTiling,
        Op::CompleteAnimations,
    ]);
    assert!(is_pinned(&layout, 2));
    assert!(!pinned_focused(&layout));
    assert_eq!(pinned_pos(&layout, 2), Point::from((40., 60.)));
    check_ops_on_layout(&mut layout, [Op::Refresh { is_active: true }]);
    layout
}

#[test]
fn pin_and_unpin_keep_the_place() {
    let mut layout = check_ops([Op::AddOutput(1), add(1), add_floating(2), move_to(2, 40., 60.)]);
    assert_eq!(focus_id(&layout), Some(2));
    assert_eq!(ws_pos(&layout, 2), Point::from((40., 60.)));

    // Pinning the focused window: same place, off the workspace, and it keeps the focus.
    check_ops_on_layout(&mut layout, [Op::NuriToggleWindowPinned { id: None }]);
    assert!(is_pinned(&layout, 2));
    assert_eq!(pinned_pos(&layout, 2), Point::from((40., 60.)));
    assert_eq!(ws_of(&layout, 2), None);
    assert_eq!(focus_id(&layout), Some(2));
    assert!(layout.nuri_pinned_ws(&2).unwrap().is_floating(&2));

    // Unpinning, as the focused window: on the active workspace, floating, same place, focused.
    check_ops_on_layout(&mut layout, [Op::NuriToggleWindowPinned { id: None }]);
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
    // It was the focused window and still is.
    assert_eq!(focus_id(&layout), Some(2));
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
    // It was the focused window, and still is.
    assert_eq!(focus_id(&layout), Some(2));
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

    // A click raises it and gives it the focus.
    check_ops_on_layout(&mut layout, [Op::FocusWindow(2), Op::Refresh { is_active: true }]);
    assert_eq!(focus_id(&layout), Some(2));
    assert_eq!(activated(&layout), [2]);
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

    // A click raises it, and the focus stays with the workspaces, to which the overview
    // belongs.
    check_ops_on_layout(&mut layout, [Op::FocusWindow(2), Op::Refresh { is_active: true }]);
    assert_eq!(focus_id(&layout), Some(1));
    assert!(!pinned_focused(&layout));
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

    // Nor the keyboard: focus-follows-mouse does not trigger on it, the Alt-Tab list does not
    // count it as on the current workspace (the scratchpad is that), and the focus keys stay
    // in the scratchpad.
    assert!(!layout.should_trigger_focus_follows_mouse_on(&2));
    let listed: Vec<_> = (layout.nuri_scratch_windows_for_mru())
        .map(|(output, is_current, win)| (output.is_some(), is_current, win.0.id))
        .collect();
    assert_eq!(listed, [(true, true, 3), (true, false, 2)]);
    let current = layout.nuri_current_workspace().unwrap();
    assert!(current.has_window(&3) && !current.has_window(&2));
    check_ops_on_layout(&mut layout, [Op::FocusFloating, Op::SwitchFocusFloatingTiling]);
    assert_eq!(focus_id(&layout), Some(3));
    assert!(layout.monitors().next().unwrap().nuri_scratch_is_shown());
    assert!(!pinned_focused(&layout));
    // Activating it by id (focus-window, Alt-Tab) hides the scratchpad, as activating a
    // window of a workspace does.
    let mut activated_by_id = pinned_at_40_60();
    check_ops_on_layout(
        &mut activated_by_id,
        [
            add(3),
            Op::MoveWindowToScratchpad {
                window_id: Some(3),
                name: 1,
                focus: true,
            },
            Op::FocusWindow(2),
        ],
    );
    assert!(!(activated_by_id.monitors().next().unwrap()).nuri_scratch_is_shown());
    assert_eq!(focus_id(&activated_by_id), Some(2));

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

/// The ids of the windows whose focus ring is drawn in the active color, sorted: the render
/// half of "who has the focus" (`update_render_elements()`), read from the ring's buffers
/// through its `Debug` output since upstream has no accessor.
fn active_rings(layout: &mut Layout<TestWindow>) -> Vec<usize> {
    layout.update_render_elements(None);
    let config = layout.options.layout.focus_ring;
    assert_ne!(config.active_color, config.inactive_color);
    let active = format!("{:?}", Color32F::from(config.active_color));
    let listed = layout.workspaces().map(|(_, _, ws)| ws);
    let pinned = layout.nuri_pinned_iter().map(|(_, ws)| ws);
    let mut ids: Vec<_> = listed
        .chain(pinned)
        .flat_map(|ws| ws.tiles())
        .filter(|tile| format!("{:?}", tile.focus_ring()).contains(&active))
        .map(|tile| tile.window().0.id)
        .collect();
    ids.sort();
    ids
}

#[test]
fn at_most_one_focus_ring_is_drawn_per_monitor() {
    // (the pinned layer draws one, the workspaces draw one), given the `focus_ring` that
    // `Monitor::render_workspaces()` is called with.
    let rings = |layout: &Layout<TestWindow>, focus_ring: bool| {
        let mon = layout.active_monitor_ref().unwrap();
        let rings = mon.nuri_focus_rings(focus_ring);
        (rings.pinned, rings.workspaces)
    };

    // A pinned window without the focus draws none, although it is the active window of its
    // layer (a picture-in-picture window would have a ring in the inactive colour for good).
    let layout = pinned_at_40_60();
    assert!(!pinned_focused(&layout));
    assert_eq!(rings(&layout, true), (false, true));
    assert_eq!(rings(&layout, false), (false, false));

    // With the focus it does, and the window of the workspace under it draws none.
    let mut layout = focused_pinned();
    assert_eq!(rings(&layout, true), (true, false));
    assert_eq!(rings(&layout, false), (false, false));

    // Under a shown scratchpad the workspace is drawn as it was.
    check_ops_on_layout(&mut layout, [Op::ToggleScratchpad(1), Op::CompleteAnimations]);
    assert_eq!(rings(&layout, true), (false, true));
}

#[test]
fn one_active_ring_and_one_activated_client() {
    let mut layout = pinned_at_40_60();
    check_ops_on_layout(
        &mut layout,
        [
            add_floating(3),
            pin(3),
            Op::FocusTiling,
            Op::Refresh { is_active: true },
        ],
    );
    assert_eq!(pinned(&layout), [pinned_on(1, &[3, 2])]);
    // Both halves, at every step: the window that is activated for its client
    // (`Layout::refresh()`) and the one that draws the active ring
    // (`update_render_elements()`).
    let both = |layout: &mut Layout<TestWindow>, expected: &[usize]| {
        check_ops_on_layout(layout, [Op::Refresh { is_active: true }]);
        assert_eq!(activated(layout), expected, "activated");
        assert_eq!(active_rings(layout), expected, "active rings");
    };
    both(&mut layout, &[1]);

    // A pinned window takes the focus: it alone, not the window of the workspace under it.
    check_ops_on_layout(&mut layout, [Op::FocusWindow(2)]);
    assert_eq!(pinned(&layout), [pinned_on(1, &[2, 3])]);
    both(&mut layout, &[2]);
    // The other pinned window.
    check_ops_on_layout(&mut layout, [Op::FocusWindow(3)]);
    both(&mut layout, &[3]);
    // Back to the window of the workspace.
    check_ops_on_layout(&mut layout, [Op::FocusWindow(1)]);
    both(&mut layout, &[1]);

    // The layout as a whole loses the focus (a layer-shell surface has the keyboard).
    check_ops_on_layout(&mut layout, [Op::FocusWindow(2), Op::Refresh { is_active: false }]);
    assert!(activated(&layout).is_empty());
    both(&mut layout, &[2]);

    // Another monitor is the active one: nothing here is active.
    check_ops_on_layout(&mut layout, [Op::AddOutput(2), Op::FocusOutput(2)]);
    both(&mut layout, &[]);
    check_ops_on_layout(&mut layout, [Op::FocusOutput(1)]);
    both(&mut layout, &[2]);

    // An empty workspace under them, switched to: no pinned window is active any more.
    // (Upstream keeps the focused window of the monitor's other workspaces activated, here
    // window 1 on the workspace above, which is off screen and so not drawn again.)
    check_ops_on_layout(
        &mut layout,
        [
            Op::FocusWorkspaceDown,
            Op::CompleteAnimations,
            Op::Refresh { is_active: true },
        ],
    );
    assert_eq!(focus_id(&layout), None);
    assert_eq!(activated(&layout), [1]);
    assert!(active_rings(&mut layout).is_empty());
    // From the empty workspace into the layer: only the pinned window. This is the one case
    // that differs from a workspace, whose other workspaces stay activated: the layer is on
    // screen with the workspace under it, so the window under it is not active, and the
    // off-screen workspaces follow the same flag.
    check_ops_on_layout(&mut layout, [Op::FocusFloating]);
    assert_eq!(focus_id(&layout), Some(2));
    check_ops_on_layout(&mut layout, [Op::Refresh { is_active: true }]);
    assert_eq!(active_rings(&mut layout), [2]);
    assert!(activated(&layout).contains(&2));
    assert!(!activated(&layout).contains(&3));
}

/// One output (and a second, empty one) with windows 1 and 3 tiled in two columns, 3 the
/// focused one of the workspace, and window 2 pinned at (40, 60) with the keyboard focus.
fn focused_pinned() -> Layout<TestWindow> {
    let mut layout = pinned_at_40_60();
    check_ops_on_layout(
        &mut layout,
        [
            add(3),
            Op::AddOutput(2),
            Op::FocusOutput(1),
            Op::FocusWindow(2),
            Op::CompleteAnimations,
            Op::Refresh { is_active: true },
        ],
    );
    assert_eq!(focus_id(&layout), Some(2));
    assert!(pinned_focused(&layout));
    assert_eq!(under_selection(&layout), Some(3));
    layout
}

/// The focused window of the active workspace of output 1 itself, whoever has the keyboard:
/// what IPC reports as that workspace's `active_window_id`.
fn under_selection(layout: &Layout<TestWindow>) -> Option<usize> {
    let mon = layout.monitors().next().unwrap();
    mon.active_workspace_ref().active_window().map(|win| win.0.id)
}

/// Everything about the windows of the workspaces: where each is, its size, and which one
/// each workspace has selected.
fn workspaces_snapshot(layout: &Layout<TestWindow>) -> String {
    let mut out = String::new();
    for (mon, idx, ws) in layout.workspaces() {
        let name = mon.map(|mon| mon.output_name().clone());
        let active = ws.active_window().map(|win| win.0.id);
        out += &format!("{name:?} {idx} name={:?} active={active:?}\n", ws.name());
        for (tile, pos, _) in ws.tiles_with_render_positions() {
            let win = tile.window();
            let floating = ws.is_floating(&win.0.id);
            let size = win.0.requested_size.get();
            let mode = win.pending_sizing_mode();
            out += &format!("  {} {pos:?} {size:?} {mode:?} floating={floating}\n", win.0.id);
        }
    }
    out
}

#[test]
fn focused_window_ops_act_on_the_focused_pinned_window() {
    /// What the action must have done, apart from leaving every window of the workspaces
    /// alone unless it says otherwise.
    enum Then {
        /// Window 2 is still pinned and focused, and the check holds.
        Pinned(fn(&Layout<TestWindow>)),
        /// Window 2 left the layer, is the focused window, and the check holds. The windows
        /// of the workspaces may have made room for it.
        Unpinned(fn(&Layout<TestWindow>)),
    }
    let nothing: fn(&Layout<TestWindow>) = |l| {
        assert_eq!(pinned_pos(l, 2), Point::from((40., 60.)));
        let size = window(l, 2).0.requested_size.get();
        assert_eq!(size, Some(Size::from((100, 200))));
    };
    let anything: fn(&Layout<TestWindow>) = |_| ();

    let mut cases: Vec<(&str, Vec<Op>, Then)> = vec![];
    // Column-only actions: no-ops, and never on the column of the window underneath.
    let column_only = [
        ("focus-column-left", Op::FocusColumnLeft),
        ("focus-column-right", Op::FocusColumnRight),
        ("focus-column-first", Op::FocusColumnFirst),
        ("focus-column-last", Op::FocusColumnLast),
        ("focus-column-right-or-first", Op::FocusColumnRightOrFirst),
        ("focus-column-left-or-last", Op::FocusColumnLeftOrLast),
        ("focus-column", Op::FocusColumn(1)),
        ("focus-window-in-column", Op::FocusWindowInColumn(1)),
        ("focus-window-top", Op::FocusWindowTop),
        ("focus-window-bottom", Op::FocusWindowBottom),
        ("focus-window-down-or-top", Op::FocusWindowDownOrTop),
        ("focus-window-up-or-bottom", Op::FocusWindowUpOrBottom),
        ("focus-window-down", Op::FocusWindowDown),
        ("focus-window-up", Op::FocusWindowUp),
        ("focus-window-down-or-column-left", Op::FocusWindowDownOrColumnLeft),
        ("focus-window-up-or-column-right", Op::FocusWindowUpOrColumnRight),
        ("move-column-to-first", Op::MoveColumnToFirst { focus: true }),
        ("move-column-to-last", Op::MoveColumnToLast { focus: true }),
        (
            "move-column-to-index",
            Op::MoveColumnToIndex {
                index: 1,
                focus: true,
            },
        ),
        (
            "consume-or-expel-window-left",
            Op::ConsumeOrExpelWindowLeft { id: None },
        ),
        (
            "consume-or-expel-window-right",
            Op::ConsumeOrExpelWindowRight { id: None },
        ),
        ("consume-window-into-column", Op::ConsumeWindowIntoColumn),
        ("expel-window-from-column", Op::ExpelWindowFromColumn),
        (
            "swap-window-left",
            Op::SwapWindowInDirection {
                direction: ScrollDirection::Left,
                focus: true,
            },
        ),
        ("toggle-column-tabbed-display", Op::ToggleColumnTabbedDisplay),
        ("set-column-display", Op::SetColumnDisplay(ColumnDisplay::Tabbed)),
        ("center-visible-columns", Op::CenterVisibleColumns),
        ("maximize-column", Op::MaximizeColumn),
        (
            "expand-column-to-available-width",
            Op::ExpandColumnToAvailableWidth,
        ),
        // A request that tiles nothing.
        (
            "move-window-to-floating",
            Op::SetWindowFloating {
                id: None,
                floating: true,
            },
        ),
    ];
    for (name, op) in column_only {
        cases.push((name, vec![op], Then::Pinned(nothing)));
    }
    // Actions that upstream gives a meaning on a floating window: they act on window 2, as
    // they would on a floating window of a workspace.
    let floating = [
        ("move-column-left", Op::MoveColumnLeft { focus: true }),
        ("move-column-right", Op::MoveColumnRight { focus: true }),
        ("move-window-down", Op::MoveWindowDown(true)),
        ("move-window-up", Op::MoveWindowUp(true)),
        ("move-window-down-or-to-workspace-down", Op::MoveWindowDownOrToWorkspaceDown),
        ("center-column", Op::CenterColumn),
        ("center-window", Op::CenterWindow { id: None }),
        ("switch-preset-column-width", Op::SwitchPresetColumnWidth),
        ("switch-preset-window-width", Op::SwitchPresetWindowWidth { id: None }),
        ("switch-preset-window-height", Op::SwitchPresetWindowHeight { id: None }),
        ("reset-window-height", Op::ResetWindowHeight { id: None }),
    ];
    for (name, op) in floating {
        cases.push((name, vec![op], Then::Pinned(anything)));
    }
    cases.extend([
        (
            "set-column-width",
            vec![Op::SetColumnWidth(SizeChange::SetFixed(321)), Op::Communicate(2)],
            Then::Pinned(|l| assert_eq!(window(l, 2).size().w, 321)),
        ),
        (
            "set-window-width",
            vec![
                Op::SetWindowWidth {
                    id: None,
                    change: SizeChange::SetFixed(322),
                },
                Op::Communicate(2),
            ],
            Then::Pinned(|l| assert_eq!(window(l, 2).size().w, 322)),
        ),
        (
            "set-window-height",
            vec![
                Op::SetWindowHeight {
                    id: None,
                    change: SizeChange::SetFixed(323),
                },
                Op::Communicate(2),
            ],
            Then::Pinned(|l| assert_eq!(window(l, 2).size().h, 323)),
        ),
        (
            "move-floating-window",
            vec![Op::MoveFloatingWindow {
                id: None,
                x: PositionChange::SetFixed(300.),
                y: PositionChange::SetFixed(200.),
                animate: false,
            }],
            Then::Pinned(|l| assert_eq!(pinned_pos(l, 2), Point::from((300., 200.)))),
        ),
        // To another monitor: still pinned, there, and still the focused window.
        (
            "move-window-to-monitor",
            vec![Op::MoveWindowToOutput {
                window_id: None,
                output_id: 2,
                target_ws_idx: None,
            }],
            Then::Pinned(|l| {
                assert_eq!(pinned(l), [pinned_on(2, &[2])]);
                assert_eq!(l.active_output().map(|o| o.name()), Some("output2".into()));
            }),
        ),
        (
            "move-column-to-monitor",
            vec![Op::MoveColumnToOutput {
                output_id: 2,
                target_ws_idx: None,
                activate: true,
            }],
            Then::Pinned(|l| {
                assert_eq!(pinned(l), [pinned_on(2, &[2])]);
                assert_eq!(l.active_output().map(|o| o.name()), Some("output2".into()));
            }),
        ),
        // To a workspace: unpinned onto it, floating, and the focus follows it.
        (
            "move-window-to-workspace-down",
            vec![Op::MoveWindowToWorkspaceDown(true)],
            Then::Unpinned(|l| assert_eq!(ws_of(l, 2), at(1, 1, true))),
        ),
        (
            "move-window-to-workspace-up",
            vec![Op::MoveWindowToWorkspaceUp(true)],
            Then::Unpinned(|l| assert_eq!(ws_of(l, 2), at(1, 0, true))),
        ),
        (
            "move-window-to-workspace",
            vec![Op::MoveWindowToWorkspace {
                window_id: None,
                workspace_idx: 1,
            }],
            Then::Unpinned(|l| assert_eq!(ws_of(l, 2), at(1, 1, true))),
        ),
        (
            "move-column-to-workspace-down",
            vec![Op::MoveColumnToWorkspaceDown(true)],
            Then::Unpinned(|l| assert_eq!(ws_of(l, 2), at(1, 1, true))),
        ),
        (
            "move-column-to-workspace",
            vec![Op::MoveColumnToWorkspace(1, true)],
            Then::Unpinned(|l| assert_eq!(ws_of(l, 2), at(1, 1, true))),
        ),
        (
            "move-window-to-workspace on another monitor",
            vec![Op::MoveWindowToOutput {
                window_id: None,
                output_id: 2,
                target_ws_idx: Some(0),
            }],
            Then::Unpinned(|l| assert_eq!(ws_of(l, 2), at(2, 0, true))),
        ),
        // Requests that tile: unpinned first, then carried out on it.
        (
            "toggle-window-floating",
            vec![Op::ToggleWindowFloating { id: None }],
            Then::Unpinned(|l| assert_eq!(ws_of(l, 2), at(1, 0, false))),
        ),
        (
            "move-window-to-tiling",
            vec![Op::SetWindowFloating {
                id: None,
                floating: false,
            }],
            Then::Unpinned(|l| assert_eq!(ws_of(l, 2), at(1, 0, false))),
        ),
        // These reach the layout with the id of the focused window (`src/input/mod.rs`).
        (
            "fullscreen-window",
            vec![Op::FullscreenWindow(2)],
            Then::Unpinned(|l| assert!(window(l, 2).pending_sizing_mode().is_fullscreen())),
        ),
        (
            "maximize-window-to-edges",
            vec![Op::MaximizeWindowToEdges { id: None }],
            Then::Unpinned(|l| assert!(window(l, 2).pending_sizing_mode().is_maximized())),
        ),
    ]);

    for (name, ops, then) in cases {
        eprintln!("case: {name}");
        let mut layout = focused_pinned();
        let before = workspaces_snapshot(&layout);
        check_ops_on_layout(&mut layout, ops);
        check_ops_on_layout(&mut layout, [Op::CompleteAnimations]);

        assert_eq!(focus_id(&layout), Some(2), "{name}");
        match then {
            Then::Pinned(check) => {
                assert!(is_pinned(&layout, 2), "{name}");
                assert!(pinned_focused(&layout), "{name}");
                check(&layout);
                // No window of a workspace moved, was resized or lost its place as its
                // workspace's selection.
                assert_eq!(workspaces_snapshot(&layout), before, "{name}");
            }
            Then::Unpinned(check) => {
                assert!(!is_pinned(&layout, 2), "{name}");
                assert_eq!(pinned(&layout), [], "{name}");
                assert!(!pinned_focused(&layout), "{name}");
                check(&layout);
                // The windows under it are where they were, tiled, in their sizes.
                for id in [1, 3] {
                    assert_eq!(ws_of(&layout, id), at(1, 0, false), "{name}");
                    assert!(window(&layout, id).pending_sizing_mode().is_normal(), "{name}");
                }
            }
        }
    }
}

#[test]
fn workspace_actions_hit_the_real_workspace() {
    let mut layout = focused_pinned();
    check_ops_on_layout(
        &mut layout,
        [Op::SetWorkspaceName {
            new_ws_name: 1,
            ws_name: None,
        }],
    );
    let mon = layout.monitors().next().unwrap();
    assert_eq!(mon.active_workspace_ref().name(), Some(&String::from("ws1")));
    assert!(mon.nuri_pinned().unwrap().name().is_none());
    // What IPC reports as the focused workspace, and its own selection.
    assert_eq!(layout.active_workspace().unwrap().id(), mon.active_workspace_ref().id());
    assert_eq!(under_selection(&layout), Some(3));
    assert_eq!(focus_id(&layout), Some(2));

    check_ops_on_layout(&mut layout, [Op::UnsetWorkspaceName { ws_name: None }]);
    let mon = layout.monitors().next().unwrap();
    assert_eq!(mon.active_workspace_ref().name(), None);
    assert!(pinned_focused(&layout));

    // Where a new window opens (its first configure is sized for that workspace), and the
    // workspace `focus-window-previous` takes as the current one: the real one, with the
    // pinned windows counted in.
    let mon = layout.monitors().next().unwrap();
    assert_eq!(mon.nuri_active_workspace_ref().id(), mon.active_workspace_ref().id());
    let current = layout.nuri_current_workspace().unwrap();
    assert!(current.has_window(&1) && current.has_window(&2) && current.has_window(&3));
    // The workspace the focused window is in (`set-dynamic-cast-window`): the layer.
    let focused = layout.nuri_focus_workspace().unwrap();
    assert_eq!(focused.active_window().map(|win| win.0.id), Some(2));

    // A new window opens on the workspace and takes the focus from the pinned window.
    check_ops_on_layout(&mut layout, [add(4)]);
    assert_eq!(ws_of(&layout, 4), at(1, 0, false));
    assert_eq!(pinned(&layout), [pinned_on(1, &[2])]);
    assert_eq!(focus_id(&layout), Some(4));
    assert!(!pinned_focused(&layout));

    // One that must not take the focus (open-focused false) leaves it on the pinned window,
    // also on an empty workspace, where the new window is the selection at once. And where
    // the focused window is, for the pointer warp and the screen reader: the pinned one.
    let mut layout = check_ops([
        Op::AddOutput(1),
        add_floating(2),
        move_to(2, 40., 60.),
        Op::NuriToggleWindowPinned { id: None },
        Op::CompleteAnimations,
    ]);
    assert!(pinned_focused(&layout));
    let rect = |layout: &Layout<TestWindow>| {
        let mon = layout.monitors().next().unwrap();
        mon.active_window_visual_rectangle().map(|rect| rect.loc)
    };
    assert_eq!(rect(&layout), Some(Point::from((40., 60.))));
    layout.add_window(
        TestWindow::new(TestWindowParams::new(5)),
        AddWindowTarget::Auto,
        None,
        None,
        false,
        false,
        ActivateWindow::No,
    );
    layout.verify_invariants();
    assert_eq!(ws_of(&layout, 5), at(1, 0, false));
    assert_eq!(under_selection(&layout), Some(5));
    assert_eq!(focus_id(&layout), Some(2));
    assert_eq!(rect(&layout), Some(Point::from((40., 60.))));
}

#[test]
fn the_focus_enters_the_layer() {
    // Pinning the focused window keeps it focused; pinning another one by id does not.
    let mut layout = check_ops([Op::AddOutput(1), add_floating(2), add(1)]);
    assert_eq!(focus_id(&layout), Some(1));
    check_ops_on_layout(&mut layout, [pin(2)]);
    assert_eq!(focus_id(&layout), Some(1));
    assert!(!pinned_focused(&layout));
    check_ops_on_layout(&mut layout, [Op::NuriToggleWindowPinned { id: None }]);
    assert_eq!(pinned(&layout), [pinned_on(1, &[1, 2])]);
    assert_eq!(focus_id(&layout), Some(1));
    assert!(pinned_focused(&layout));

    // focus-window, a click, Alt-Tab: `activate_window()`.
    let mut layout = pinned_at_40_60();
    check_ops_on_layout(&mut layout, [Op::FocusWindow(2)]);
    assert_eq!(focus_id(&layout), Some(2));

    // Focus-follows-mouse: `activate_window_without_raising()`, which leaves the stacking.
    let mut layout = pinned_at_40_60();
    check_ops_on_layout(&mut layout, [add_floating(3), pin(3), Op::FocusTiling]);
    assert_eq!(pinned(&layout), [pinned_on(1, &[3, 2])]);
    assert!(layout.should_trigger_focus_follows_mouse_on(&2));
    layout.activate_window_without_raising(&2);
    layout.verify_invariants();
    assert_eq!(focus_id(&layout), Some(2));
    assert_eq!(pinned(&layout), [pinned_on(1, &[3, 2])]);

    // On another monitor: that monitor becomes the active one, on the workspace it shows.
    let mut layout = pinned_at_40_60();
    check_ops_on_layout(
        &mut layout,
        [
            Op::FocusWorkspaceDown,
            Op::CompleteAnimations,
            Op::AddOutput(2),
            Op::FocusOutput(2),
            Op::FocusWindow(2),
        ],
    );
    assert_eq!(focus_id(&layout), Some(2));
    assert_eq!(layout.active_output().map(|o| o.name()), Some("output1".into()));
    assert_eq!(layout.monitors().next().unwrap().active_workspace_idx(), 1);

    // focus-floating and switch-focus-between-floating-and-tiling, from a workspace without
    // a floating window of its own.
    for op in [Op::FocusFloating, Op::SwitchFocusFloatingTiling] {
        let mut layout = pinned_at_40_60();
        check_ops_on_layout(&mut layout, [op.clone()]);
        assert_eq!(focus_id(&layout), Some(2), "{op:?}");
        assert!(pinned_focused(&layout));
        // From an empty workspace too.
        let mut layout = pinned_at_40_60();
        check_ops_on_layout(
            &mut layout,
            [Op::FocusWorkspaceDown, Op::CompleteAnimations, op.clone()],
        );
        assert_eq!(focus_id(&layout), Some(2), "{op:?}");

        // With a floating window on the workspace they go to that one, as upstream has it.
        let mut layout = pinned_at_40_60();
        check_ops_on_layout(&mut layout, [add_floating(3), Op::FocusTiling, op.clone()]);
        assert_eq!(focus_id(&layout), Some(3), "{op:?}");
        assert!(!pinned_focused(&layout));
    }
    // focus-floating again does not leave it.
    let mut layout = pinned_at_40_60();
    check_ops_on_layout(&mut layout, [Op::FocusFloating, Op::FocusFloating]);
    assert_eq!(focus_id(&layout), Some(2));

    // Without a pinned window they stay what they are.
    let mut layout = check_ops([Op::AddOutput(1), add(1)]);
    check_ops_on_layout(&mut layout, [Op::FocusFloating, Op::SwitchFocusFloatingTiling]);
    assert_eq!(focus_id(&layout), Some(1));
    assert!(!pinned_focused(&layout));
}

#[test]
fn a_swipe_away_ends_the_focus_even_if_the_old_workspace_is_active_again_before_a_refresh() {
    // The focus is keyed to the active workspace's id. A swipe ends on the next workspace, and
    // in the same batch of events that workspace goes to another monitor, which makes the old
    // one active again through no hook: the focus must already be gone.
    let mut layout = focused_pinned();
    let swipe = |delta: f64, msec: u64| Op::WorkspaceSwitchGestureUpdate {
        delta,
        timestamp: Duration::from_millis(msec),
        is_touchpad: true,
    };
    check_ops_on_layout(
        &mut layout,
        [
            Op::WorkspaceSwitchGestureBegin {
                output_idx: 1,
                is_touchpad: true,
            },
            swipe(400., 100),
            swipe(400., 200),
            Op::WorkspaceSwitchGestureEnd {
                is_touchpad: Some(true),
            },
        ],
    );
    assert_eq!(layout.monitors().next().unwrap().active_workspace_idx(), 1);
    check_ops_on_layout(&mut layout, [Op::MoveWorkspaceToOutput(2)]);
    let mon = layout.monitors().next().unwrap();
    assert_eq!(mon.active_workspace_idx(), 0);
    assert!(!mon.nuri_pinned_focused());

    check_ops_on_layout(
        &mut layout,
        [
            Op::CompleteAnimations,
            Op::Refresh { is_active: true },
            Op::FocusOutput(1),
            Op::Refresh { is_active: true },
        ],
    );
    assert!(!pinned_focused(&layout));
    assert_eq!(focus_id(&layout), Some(3));
}

#[test]
fn the_focus_leaves_the_layer() {
    type Check = fn(&Layout<TestWindow>);
    let swipe = |delta: f64, msec: u64| Op::WorkspaceSwitchGestureUpdate {
        delta,
        timestamp: Duration::from_millis(msec),
        is_touchpad: true,
    };
    let swipe_begin = Op::WorkspaceSwitchGestureBegin {
        output_idx: 1,
        is_touchpad: true,
    };
    let swipe_end = Op::WorkspaceSwitchGestureEnd {
        is_touchpad: Some(true),
    };
    let cases: Vec<(&str, Vec<Op>, Check)> = vec![
        (
            "focus-tiling",
            vec![Op::FocusTiling],
            |l| assert_eq!(focus_id(l), Some(3)),
        ),
        (
            "switch-focus-between-floating-and-tiling",
            vec![Op::SwitchFocusFloatingTiling],
            |l| assert_eq!(focus_id(l), Some(3)),
        ),
        (
            "switch-focus, the workspace having a floating window of its own by now",
            vec![
                add_floating(4),
                Op::FocusWindow(2),
                Op::SwitchFocusFloatingTiling,
            ],
            |l| assert_eq!(focus_id(l), Some(3)),
        ),
        (
            "switch-focus, the workspace's floating window not being its selection",
            vec![
                add_floating(4),
                Op::FocusTiling,
                Op::FocusWindow(2),
                Op::SwitchFocusFloatingTiling,
            ],
            |l| assert_eq!(focus_id(l), Some(3)),
        ),
        (
            "switch-focus over a workspace with floating windows only: its floating window",
            vec![
                Op::CloseWindow(1),
                Op::CloseWindow(3),
                add_floating(4),
                Op::FocusWindow(2),
                Op::SwitchFocusFloatingTiling,
            ],
            |l| assert_eq!(focus_id(l), Some(4)),
        ),
        (
            "focus-tiling, the same",
            vec![add_floating(4), Op::FocusWindow(2), Op::FocusTiling],
            |l| assert_eq!(focus_id(l), Some(3)),
        ),
        (
            "a workspace switch",
            vec![Op::FocusWorkspaceDown],
            |l| assert_eq!(focus_id(l), None),
        ),
        (
            "a workspace switch and back",
            vec![Op::FocusWorkspaceDown, Op::FocusWorkspaceUp],
            |l| assert_eq!(focus_id(l), Some(3)),
        ),
        (
            "focus-workspace with the index of the current one",
            vec![Op::FocusWorkspace(0)],
            |l| assert_eq!(focus_id(l), Some(3)),
        ),
        (
            "focus-workspace with the index of the current one, as workspace-auto-back-and-forth \
             does it without a previous workspace",
            vec![Op::FocusWorkspaceAutoBackAndForth(0)],
            |l| assert_eq!(focus_id(l), Some(3)),
        ),
        (
            "the same with a previous workspace: it goes there",
            vec![
                Op::FocusWorkspaceDown,
                Op::FocusWorkspaceUp,
                Op::FocusWindow(2),
                Op::FocusWorkspaceAutoBackAndForth(0),
            ],
            |l| {
                assert_eq!(l.monitors().next().unwrap().active_workspace_idx(), 1);
                assert_eq!(focus_id(l), None);
            },
        ),
        (
            "a swipe that ends on another workspace",
            vec![
                swipe_begin.clone(),
                swipe(400., 100),
                swipe(400., 200),
                swipe_end.clone(),
            ],
            |l| {
                assert_eq!(l.monitors().next().unwrap().active_workspace_idx(), 1);
                assert_eq!(focus_id(l), None);
            },
        ),
        (
            "a swipe that ends on another workspace, and one back, without a refresh between",
            vec![
                swipe_begin.clone(),
                swipe(400., 100),
                swipe(400., 200),
                swipe_end.clone(),
                Op::CompleteAnimations,
                swipe_begin.clone(),
                swipe(-400., 1100),
                swipe(-400., 1200),
                swipe_end.clone(),
            ],
            |l| {
                assert_eq!(l.monitors().next().unwrap().active_workspace_idx(), 0);
                assert_eq!(focus_id(l), Some(3));
            },
        ),
        (
            "activating a window of the workspace",
            vec![Op::FocusWindow(1)],
            |l| assert_eq!(focus_id(l), Some(1)),
        ),
        (
            "activating a window of the workspace in the middle of a swipe",
            vec![swipe_begin.clone(), swipe(40., 100), Op::FocusWindow(1)],
            |l| assert_eq!(focus_id(l), Some(1)),
        ),
        (
            "activating a window of another workspace",
            vec![
                Op::MoveWindowToWorkspace {
                    window_id: Some(1),
                    workspace_idx: 1,
                },
                Op::FocusWindow(2),
                Op::FocusWindow(1),
            ],
            |l| {
                assert_eq!(focus_id(l), Some(1));
                assert_eq!(l.monitors().next().unwrap().active_workspace_idx(), 1);
            },
        ),
        (
            "a new window",
            vec![add(4)],
            |l| assert_eq!(focus_id(l), Some(4)),
        ),
        (
            "a scratchpad shown",
            vec![
                add(4),
                Op::MoveWindowToScratchpad {
                    window_id: Some(4),
                    name: 1,
                    focus: false,
                },
                Op::FocusWindow(2),
                Op::ToggleScratchpad(1),
            ],
            |l| assert_eq!(focus_id(l), Some(4)),
        ),
        (
            "a scratchpad shown and hidden again",
            vec![
                add(4),
                Op::MoveWindowToScratchpad {
                    window_id: Some(4),
                    name: 1,
                    focus: false,
                },
                Op::FocusWindow(2),
                Op::ToggleScratchpad(1),
                Op::ToggleScratchpad(1),
            ],
            |l| assert_eq!(focus_id(l), Some(3)),
        ),
        (
            "the overview opening",
            vec![Op::ToggleOverview],
            |l| assert_eq!(focus_id(l), Some(3)),
        ),
        (
            "the overview opening and closing",
            vec![Op::ToggleOverview, Op::CompleteAnimations, Op::ToggleOverview],
            |l| assert_eq!(focus_id(l), Some(3)),
        ),
        // A known limit: upstream re-activates the workspace it moves, which is a switch.
        (
            "moving the workspace under it",
            vec![Op::MoveWorkspaceDown],
            |l| assert_eq!(focus_id(l), Some(3)),
        ),
        (
            "the last pinned window closing",
            vec![Op::CloseWindow(2)],
            |l| assert_eq!(focus_id(l), Some(3)),
        ),
        (
            "the last pinned window unpinned by id, which takes the focus with it",
            vec![pin(2)],
            |l| assert_eq!(focus_id(l), Some(2)),
        ),
        (
            "the last pinned window moved to a scratchpad",
            vec![Op::MoveWindowToScratchpad {
                window_id: Some(2),
                name: 1,
                focus: false,
            }],
            |l| assert_eq!(focus_id(l), Some(3)),
        ),
        (
            "the last pinned window moved to another monitor without the focus",
            vec![
                Op::FocusOutput(2),
                Op::MoveWindowToOutput {
                    window_id: Some(2),
                    output_id: 2,
                    target_ws_idx: None,
                },
                Op::FocusOutput(1),
            ],
            |l| assert_eq!(focus_id(l), Some(3)),
        ),
    ];
    for (name, ops, check) in cases {
        eprintln!("case: {name}");
        let mut layout = focused_pinned();
        check_ops_on_layout(&mut layout, ops);
        assert!(!pinned_focused(&layout), "{name}");
        check(&layout);
        // And for good: the next refresh and whatever comes after find it gone.
        check_ops_on_layout(&mut layout, [Op::CompleteAnimations, Op::Refresh { is_active: true }]);
        assert!(!pinned_focused(&layout), "{name}");
        let pinned_activated = is_pinned(&layout, 2) && activated(&layout).contains(&2);
        assert!(!pinned_activated, "{name}");
    }

    // What does not take it: a swipe that settles back, horizontal scrolling of the workspace
    // under it, another pinned window closing, a window that opens without the focus on
    // another workspace, the focus going to another monitor and back.
    let staying: Vec<(&str, Vec<Op>)> = vec![
        (
            "a swipe that settles back",
            vec![
                swipe_begin.clone(),
                swipe(40., 100),
                swipe(40., 200),
                swipe(-70., 2000),
                swipe_end.clone(),
                Op::CompleteAnimations,
            ],
        ),
        (
            "horizontal scrolling",
            vec![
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
                Op::ViewOffsetGestureEnd {
                    is_touchpad: Some(true),
                },
            ],
        ),
        (
            "another pinned window closing",
            vec![add_floating(4), pin(4), Op::FocusWindow(2), Op::CloseWindow(4)],
        ),
        (
            "a window of the workspace closing",
            vec![Op::CloseWindow(3)],
        ),
        (
            "the focus going to another monitor and back",
            vec![Op::FocusOutput(2), Op::FocusOutput(1)],
        ),
        // Nowhere to go: the focus would be on no window.
        (
            "focus-tiling over an empty workspace",
            vec![Op::CloseWindow(1), Op::CloseWindow(3), Op::FocusTiling],
        ),
        (
            "switch-focus over an empty workspace",
            vec![
                Op::CloseWindow(1),
                Op::CloseWindow(3),
                Op::SwitchFocusFloatingTiling,
            ],
        ),
        (
            "focus-tiling over a workspace with floating windows only",
            vec![
                Op::CloseWindow(1),
                Op::CloseWindow(3),
                add_floating(4),
                Op::FocusWindow(2),
                Op::FocusTiling,
            ],
        ),
    ];
    for (name, ops) in staying {
        eprintln!("case: {name}");
        let mut layout = focused_pinned();
        check_ops_on_layout(&mut layout, ops);
        check_ops_on_layout(&mut layout, [Op::Refresh { is_active: true }]);
        assert!(pinned_focused(&layout), "{name}");
        assert_eq!(focus_id(&layout), Some(2), "{name}");
        assert_eq!(activated(&layout), [2], "{name}");
    }

    // The focused pinned window closing with another one left: the focus stays in the layer.
    let mut layout = focused_pinned();
    check_ops_on_layout(
        &mut layout,
        [add_floating(4), pin(4), Op::FocusTiling, Op::FocusWindow(2), Op::CloseWindow(2)],
    );
    assert_eq!(focus_id(&layout), Some(4));
    assert!(pinned_focused(&layout));
}

#[test]
fn the_focus_is_per_monitor() {
    // A pinned window on each of two monitors, each focused on its own.
    let mut layout = focused_pinned();
    check_ops_on_layout(
        &mut layout,
        [
            Op::FocusOutput(2),
            add_floating(4),
            Op::NuriToggleWindowPinned { id: None },
            Op::Refresh { is_active: true },
        ],
    );
    assert_eq!(pinned(&layout), [pinned_on(1, &[2]), pinned_on(2, &[4])]);
    assert_eq!(focus_id(&layout), Some(4));
    assert_eq!(activated(&layout), [4]);
    assert_eq!(active_rings(&mut layout), [4]);
    check_ops_on_layout(&mut layout, [Op::FocusOutput(1), Op::Refresh { is_active: true }]);
    assert_eq!(focus_id(&layout), Some(2));
    assert_eq!(activated(&layout), [2]);
    assert_eq!(active_rings(&mut layout), [2]);

    // An output removed: its pinned windows join the primary monitor's layer, without the
    // focus they had.
    check_ops_on_layout(
        &mut layout,
        [Op::FocusTiling, Op::RemoveOutput(2), Op::Refresh { is_active: true }],
    );
    assert_eq!(pinned(&layout), [pinned_on(1, &[4, 2])]);
    assert_eq!(focus_id(&layout), Some(3));
    assert!(!pinned_focused(&layout));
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
    // The dropped window is the focused one, as a window dropped on a workspace is.
    assert_eq!(focus_id(&layout), Some(2));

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
    // The first motion was already on the other output, so nothing else focused it: the drop
    // does, as the drop into a scratchpad there would.
    check_ops_on_layout(&mut layout, [Op::Refresh { is_active: true }]);
    assert_eq!(layout.active_output().map(|o| o.name()), Some("output2".into()));
    assert_eq!(focus_id(&layout), Some(2));
    assert!(pinned_focused(&layout));
    assert_eq!(activated(&layout), [2]);

    // In the overview the drop does not take the focus, and the active monitor stays.
    let mut layout = pinned_at_40_60();
    check_ops_on_layout(&mut layout, [Op::AddOutput(2), Op::FocusOutput(1)]);
    check_ops_on_layout(&mut layout, drag(2, 2, (60., 100.), (360., 300.)));
    check_ops_on_layout(
        &mut layout,
        [
            Op::ToggleOverview,
            Op::CompleteAnimations,
            Op::InteractiveMoveEnd { window: 2 },
            Op::CompleteAnimations,
            Op::Refresh { is_active: true },
        ],
    );
    assert_eq!(pinned(&layout), [pinned_on(2, &[2])]);
    assert_eq!(layout.active_output().map(|o| o.name()), Some("output1".into()));
    // Where the pointer has it at full size, as the layer is drawn, not where the corner of
    // the zoomed-out window was.
    assert_eq!(pinned_pos(&layout, 2), Point::from((340., 260.)));
}

#[test]
fn a_window_unpinned_while_a_drag_starts_is_not_pinned_again_by_the_drop() {
    // Between the press and the first pointer motion the window is still in its layer; an
    // action that takes it out then (a bind, IPC) must not be undone by the drop.
    type Check = fn(&Layout<TestWindow>);
    let cases: Vec<(&str, Op, Check)> = vec![
        (
            "move-window-to-workspace",
            Op::MoveWindowToWorkspace {
                window_id: Some(2),
                workspace_idx: 0,
            },
            |l| assert!(on_workspaces(l).contains(&2)),
        ),
        (
            "move-window-to-scratchpad",
            Op::MoveWindowToScratchpad {
                window_id: Some(2),
                name: 1,
                focus: false,
            },
            |l| assert!(l.nuri_scratch_loc_of_window(&2).is_some()),
        ),
        (
            "toggle-window-floating",
            Op::ToggleWindowFloating { id: Some(2) },
            |l| assert!(on_workspaces(l).contains(&2)),
        ),
        ("fullscreen-window", Op::FullscreenWindow(2), |l| {
            assert!(on_workspaces(l).contains(&2))
        }),
    ];
    for (name, op, check) in cases {
        let mut layout = pinned_at_40_60();
        let [begin, update, refresh, complete] = drag(2, 1, (60., 100.), (360., 300.));
        check_ops_on_layout(&mut layout, [begin, op]);
        assert!(!is_pinned(&layout, 2), "{name}");
        check_ops_on_layout(
            &mut layout,
            [
                update,
                refresh,
                complete,
                Op::InteractiveMoveEnd { window: 2 },
                Op::CompleteAnimations,
            ],
        );
        assert!(layout.interactive_move.is_none(), "{name}");
        assert_eq!(pinned(&layout), [], "{name}");
        check(&layout);
    }

    // Moved to another monitor it stays pinned, and so does a drag from there.
    let mut layout = pinned_at_40_60();
    let [begin, update, refresh, complete] = drag(2, 2, (60., 100.), (360., 300.));
    let to_output = Op::MoveWindowToOutput {
        window_id: Some(2),
        output_id: 2,
        target_ws_idx: None,
    };
    check_ops_on_layout(&mut layout, [Op::AddOutput(2), begin, to_output]);
    assert_eq!(pinned(&layout), [pinned_on(2, &[2])]);
    check_ops_on_layout(
        &mut layout,
        [
            update,
            refresh,
            complete,
            Op::InteractiveMoveEnd { window: 2 },
            Op::CompleteAnimations,
        ],
    );
    assert!(layout.interactive_move.is_none());
    assert_eq!(pinned(&layout), [pinned_on(2, &[2])]);

    // Closed after the press: gone, and the next drag of another window is not affected.
    let mut layout = pinned_at_40_60();
    let [begin, update, ..] = drag(2, 1, (60., 100.), (360., 300.));
    check_ops_on_layout(&mut layout, [begin, Op::CloseWindow(2), update]);
    assert!(layout.interactive_move.is_none());
    assert_eq!(pinned(&layout), []);

    // Another pinned window that closes between the press and the first motion does not
    // unpin the dragged one.
    let mut layout = pinned_at_40_60();
    check_ops_on_layout(&mut layout, [add_floating(3), pin(3), Op::CompleteAnimations]);
    let [begin, update, refresh, complete] = drag(2, 1, (60., 100.), (360., 300.));
    check_ops_on_layout(
        &mut layout,
        [
            begin,
            Op::CloseWindow(3),
            update,
            refresh,
            complete,
            Op::InteractiveMoveEnd { window: 2 },
            Op::CompleteAnimations,
        ],
    );
    assert_eq!(pinned(&layout), [pinned_on(1, &[2])]);

    // Another pinned window that closes during a drag does not unpin the dragged one.
    let mut layout = pinned_at_40_60();
    check_ops_on_layout(&mut layout, [add_floating(3), pin(3), Op::CompleteAnimations]);
    check_ops_on_layout(&mut layout, drag(2, 1, (60., 100.), (360., 300.)));
    check_ops_on_layout(
        &mut layout,
        [
            Op::CloseWindow(3),
            Op::InteractiveMoveEnd { window: 2 },
            Op::CompleteAnimations,
        ],
    );
    assert_eq!(pinned(&layout), [pinned_on(1, &[2])]);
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

    // Also with another pinned window, which stays where it is: the layer keeps the focus
    // while the drag has taken the focused window out of it.
    for op in [
        Op::ToggleWindowFloating { id: None },
        Op::SetWindowFloating {
            id: None,
            floating: false,
        },
    ] {
        let mut layout = pinned_at_40_60();
        check_ops_on_layout(&mut layout, [add_floating(4), pin(4), Op::FocusWindow(2)]);
        check_ops_on_layout(&mut layout, drag(2, 1, (60., 100.), (360., 300.)));
        check_ops_on_layout(
            &mut layout,
            [op, Op::InteractiveMoveEnd { window: 2 }, Op::CompleteAnimations],
        );
        assert_eq!(pinned(&layout), [pinned_on(1, &[4])]);
        assert_eq!(ws_of(&layout, 2), at(1, 0, false));
    }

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
    check_ops_on_layout(
        &mut layout,
        [add_floating(4), pin(4), Op::FocusTiling, child(true)],
    );
    assert_eq!(pinned(&layout), [pinned_on(1, &[4, 3, 2])]);
    assert_eq!(on_workspaces(&layout), [1]);
    assert_eq!(focus_id(&layout), Some(1));
    check_ops_on_layout(&mut layout, [Op::Refresh { is_active: true }]);
    assert_eq!(activated(&layout), [1]);

    // The dialog of the focused pinned window takes the focus, as a dialog of the focused
    // window of a workspace does, and the layer keeps it.
    let mut layout = pinned_at_40_60();
    check_ops_on_layout(&mut layout, [Op::FocusWindow(2), child(true)]);
    assert_eq!(pinned(&layout), [pinned_on(1, &[3, 2])]);
    assert_eq!(focus_id(&layout), Some(3));
    assert!(pinned_focused(&layout));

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

/// Maps a floating window 5 next to its parent, with this activation.
fn add_dialog(layout: &mut Layout<TestWindow>, parent: usize, activate: ActivateWindow) {
    let mut params = TestWindowParams::new(5);
    params.is_floating = true;
    params.parent_id = Some(parent);
    let target = AddWindowTarget::NextTo(&parent);
    layout.add_window(TestWindow::new(params), target, None, None, false, true, activate);
    layout.verify_invariants();
}

#[test]
fn a_dialog_of_a_pinned_window_that_asks_for_the_focus() {
    // An activation token or open-focused true: focused, also when its parent is not, and its
    // monitor becomes the active one.
    let mut layout = pinned_at_40_60();
    check_ops_on_layout(&mut layout, [Op::FocusTiling, Op::AddOutput(2), Op::FocusOutput(2)]);
    add_dialog(&mut layout, 2, ActivateWindow::Yes);
    assert_eq!(pinned(&layout), [pinned_on(1, &[5, 2])]);
    assert_eq!(focus_id(&layout), Some(5));
    assert!(pinned_focused(&layout));

    // Its parent under another pinned window: it comes to the top, since it has the keyboard.
    // One that does not ask stays right above its parent.
    for (activate, order, focus) in [
        (ActivateWindow::Yes, [5, 3, 2], 5),
        (ActivateWindow::Smart, [3, 5, 2], 3),
        (ActivateWindow::No, [3, 5, 2], 3),
    ] {
        let mut layout = pinned_at_40_60();
        check_ops_on_layout(&mut layout, [add_floating(3), pin(3), Op::CompleteAnimations]);
        assert_eq!(pinned(&layout), [pinned_on(1, &[3, 2])]);
        assert_eq!(focus_id(&layout), Some(3));
        add_dialog(&mut layout, 2, activate);
        assert_eq!(pinned(&layout), [pinned_on(1, &order)]);
        assert_eq!(focus_id(&layout), Some(focus));
    }

    // Without asking, or asking not to be focused, it does not take the focus from another
    // window.
    for activate in [ActivateWindow::Smart, ActivateWindow::No] {
        let mut layout = pinned_at_40_60();
        check_ops_on_layout(&mut layout, [Op::FocusTiling]);
        add_dialog(&mut layout, 2, activate);
        assert_eq!(pinned(&layout), [pinned_on(1, &[5, 2])]);
        assert_eq!(focus_id(&layout), Some(1));
    }
}

#[test]
fn pinning_a_window_takes_its_open_dialogs_along() {
    // Window 2 floats with a dialog (5), which has one of its own (4); 3 is unrelated.
    let dialogs = || {
        let mut layout = check_ops([Op::AddOutput(1), add(1), add_floating(2), add_floating(3)]);
        check_ops_on_layout(&mut layout, [Op::FocusWindow(2)]);
        add_dialog(&mut layout, 2, ActivateWindow::Smart);
        let mut params = TestWindowParams::new(4);
        params.is_floating = true;
        params.parent_id = Some(5);
        let op = Op::AddWindowNextTo {
            params,
            next_to_id: 5,
        };
        check_ops_on_layout(&mut layout, [op, Op::CompleteAnimations]);
        assert_eq!(focus_id(&layout), Some(4));
        layout
    };

    // With the focus on the window: it keeps it, and the dialogs are above it.
    let mut layout = dialogs();
    check_ops_on_layout(
        &mut layout,
        [Op::FocusWindow(2), Op::NuriToggleWindowPinned { id: None }],
    );
    assert_eq!(pinned(&layout), [pinned_on(1, &[4, 5, 2])]);
    assert_eq!(on_workspaces(&layout), [1, 3]);
    assert_eq!(focus_id(&layout), Some(2));

    // By id, with the focus on a dialog: that one keeps it.
    let mut layout = dialogs();
    check_ops_on_layout(&mut layout, [pin(2)]);
    assert_eq!(pinned(&layout), [pinned_on(1, &[4, 5, 2])]);
    assert_eq!(focus_id(&layout), Some(4));
    assert!(pinned_focused(&layout));

    // By id, with the focus elsewhere: it stays there.
    let mut layout = dialogs();
    check_ops_on_layout(&mut layout, [Op::FocusWindow(3), pin(2)]);
    assert_eq!(pinned(&layout), [pinned_on(1, &[4, 5, 2])]);
    assert_eq!(focus_id(&layout), Some(3));

    // A dialog pinned itself leaves its parent on the workspace; a tiled dialog stays too.
    let mut layout = dialogs();
    check_ops_on_layout(
        &mut layout,
        [
            Op::SetWindowFloating {
                id: Some(4),
                floating: false,
            },
            pin(5),
        ],
    );
    assert_eq!(pinned(&layout), [pinned_on(1, &[5])]);

    // Without outputs.
    let mut layout = dialogs();
    check_ops_on_layout(&mut layout, [Op::RemoveOutput(1), pin(2)]);
    assert_eq!(pinned(&layout), [(None, vec![4, 5, 2])]);
}

#[test]
fn a_dialog_of_the_window_under_a_focused_pinned_window() {
    // Its parent does not have the focus, so it does not take it from the pinned window, as a
    // dialog of an unfocused window does not anywhere; it is the workspace's selection.
    let mut layout = focused_pinned();
    assert_eq!(under_selection(&layout), Some(3));
    add_dialog(&mut layout, 3, ActivateWindow::Smart);
    assert_eq!(focus_id(&layout), Some(2));
    assert!(pinned_focused(&layout));
    assert_eq!(under_selection(&layout), Some(5));

    // With an activation token or open-focused true it does.
    let mut layout = focused_pinned();
    add_dialog(&mut layout, 3, ActivateWindow::Yes);
    assert_eq!(focus_id(&layout), Some(5));
    assert!(!pinned_focused(&layout));
}

#[test]
fn first_last_top_and_bottom_focus_among_the_pinned_windows() {
    // As among the floating windows of a workspace: by position, and never the columns.
    let mut layout = pinned_at_40_60();
    let at_300_300 = Op::MoveFloatingWindow {
        id: Some(3),
        x: PositionChange::SetFixed(300.),
        y: PositionChange::SetFixed(300.),
        animate: false,
    };
    check_ops_on_layout(&mut layout, [add_floating(3), at_300_300, pin(3)]);
    assert_eq!(focus_id(&layout), Some(3));
    for (op, expected) in [
        (Op::FocusColumnFirst, 2),
        (Op::FocusColumnLast, 3),
        (Op::FocusWindowTop, 2),
        (Op::FocusWindowBottom, 3),
    ] {
        check_ops_on_layout(&mut layout, [op.clone()]);
        assert_eq!(focus_id(&layout), Some(expected), "{op:?}");
        assert!(pinned_focused(&layout));
    }
}

#[test]
fn unpinning_by_id_leaves_the_focus_where_it_is() {
    // As pinning by id does: only a window that had its monitor's focus keeps it.
    let two_pinned = || {
        let mut layout = pinned_at_40_60();
        check_ops_on_layout(&mut layout, [add_floating(3), pin(3), Op::CompleteAnimations]);
        assert_eq!(pinned(&layout), [pinned_on(1, &[3, 2])]);
        assert_eq!(focus_id(&layout), Some(3));
        layout
    };

    // The focus on another pinned window: it stays there, in the layer.
    let mut layout = two_pinned();
    check_ops_on_layout(&mut layout, [pin(2), Op::Refresh { is_active: true }]);
    assert_eq!(pinned(&layout), [pinned_on(1, &[3])]);
    assert_eq!(on_workspaces(&layout), [1, 2]);
    assert_eq!(focus_id(&layout), Some(3));
    assert!(pinned_focused(&layout));
    assert_eq!(activated(&layout), [3]);

    // The focus on a window of the workspace: it stays there.
    let mut layout = two_pinned();
    check_ops_on_layout(&mut layout, [Op::FocusWindow(1), pin(2)]);
    assert_eq!(on_workspaces(&layout), [1, 2]);
    assert_eq!(focus_id(&layout), Some(1));

    // The focused pinned window, by id or without one: it keeps the focus on the workspace.
    for op in [pin(3), Op::NuriToggleWindowPinned { id: None }] {
        let mut layout = two_pinned();
        check_ops_on_layout(&mut layout, [op]);
        assert_eq!(pinned(&layout), [pinned_on(1, &[2])]);
        assert_eq!(focus_id(&layout), Some(3));
        assert!(!pinned_focused(&layout));
    }

    // On a monitor that is not the active one: that monitor's own focus decides.
    let mut layout = two_pinned();
    check_ops_on_layout(&mut layout, [Op::AddOutput(2), Op::FocusOutput(2), pin(3)]);
    check_ops_on_layout(&mut layout, [Op::FocusOutput(1)]);
    assert_eq!(focus_id(&layout), Some(3));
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

// The open-pinned window rule.

#[test]
fn the_rule_resolves() {
    // Implies floating, also against open-floating false; open-in-scratchpad wins.
    let mut rules = ResolvedWindowRules {
        open_pinned: Some(true),
        open_floating: Some(false),
        ..Default::default()
    };
    rules.nuri_pinned_implies_floating();
    assert!(rules.nuri_open_pinned());
    assert_eq!(rules.open_floating, Some(true));

    let mut rules = ResolvedWindowRules {
        open_pinned: Some(true),
        open_floating: Some(false),
        open_in_scratchpad: Some(String::from("console")),
        ..Default::default()
    };
    rules.nuri_pinned_implies_floating();
    assert!(!rules.nuri_open_pinned());
    assert_eq!(rules.open_floating, Some(false));

    for open_pinned in [None, Some(false)] {
        let mut rules = ResolvedWindowRules {
            open_pinned,
            ..Default::default()
        };
        rules.nuri_pinned_implies_floating();
        assert!(!rules.nuri_open_pinned());
        assert_eq!(rules.open_floating, None);
    }
}

#[test]
fn a_rule_in_the_config_creates_the_layer_of_every_monitor() {
    let parse = |text: &str| niri_config::Config::parse_mem(text).unwrap();
    let layers = |layout: &Layout<TestWindow>| -> Vec<bool> {
        let monitors = layout.monitors();
        monitors.map(|mon| mon.nuri_pinned().is_some()).collect()
    };
    let with_rule = parse("window-rule { open-pinned true; }");

    // From the start: the first configure of the first such window finds the layer.
    let mut layout = Layout::<TestWindow>::new(Clock::with_time(Duration::ZERO), &with_rule);
    check_ops_on_layout(&mut layout, [Op::AddOutput(1), Op::AddOutput(2)]);
    assert_eq!(layers(&layout), [true, true]);
    let output = layout.outputs().nth(1).cloned();
    let ws = layout.nuri_pinned_rule_workspace(&open_pinned(), true, output.as_ref());
    let layer = layout.monitors().nth(1).unwrap().nuri_pinned();
    assert_eq!(ws.map(|ws| ws.id()), layer.map(|ws| ws.id()));
    assert!(ws.is_some());
    // Not for a window that will be fullscreen or maximized, nor without the rule, nor
    // without an output (it follows its parent, or there is none).
    let rule = open_pinned();
    assert!(layout.nuri_pinned_rule_workspace(&rule, false, output.as_ref()).is_none());
    assert!(layout.nuri_pinned_rule_workspace(&rule, true, None).is_none());
    let none = ResolvedWindowRules::default();
    assert!(layout.nuri_pinned_rule_workspace(&none, true, output.as_ref()).is_none());
    assert!(layout.nuri_pinned_rule_target(&rule, false, output.as_ref()).is_none());
    assert!(layout.nuri_pinned_rule_target(&none, true, output.as_ref()).is_none());
    // The target at the map is the same layer; without an output, the active monitor's.
    let target = layout.nuri_pinned_rule_target(&rule, true, output.as_ref());
    assert_eq!(target, layer_id(&layout, 1));
    check_ops_on_layout(&mut layout, [Op::FocusOutput(1)]);
    assert_eq!(layout.nuri_pinned_rule_target(&rule, true, None), layer_id(&layout, 0));
    // An output that is gone by the map: the active monitor's too.
    check_ops_on_layout(&mut layout, [Op::RemoveOutput(2)]);
    let target = layout.nuri_pinned_rule_target(&rule, true, output.as_ref());
    assert_eq!(target, layer_id(&layout, 0));

    // By a reload, and none without the rule ("open-pinned false" is not one).
    let without = parse("window-rule { open-pinned false; }");
    let mut layout = Layout::<TestWindow>::new(Clock::with_time(Duration::ZERO), &without);
    check_ops_on_layout(&mut layout, [Op::AddOutput(1), Op::AddOutput(2)]);
    assert_eq!(layers(&layout), [false, false]);
    layout.update_config(&with_rule);
    layout.verify_invariants();
    assert_eq!(layers(&layout), [true, true]);
    // Outputs that come later get theirs.
    check_ops_on_layout(&mut layout, [Op::AddOutput(3)]);
    assert_eq!(layers(&layout), [true, true, true]);
    // A reload without the rule leaves the layers and stops making them.
    layout.update_config(&without);
    check_ops_on_layout(&mut layout, [Op::AddOutput(4)]);
    assert_eq!(layers(&layout), [true, true, true, false]);
}

fn layer_id(layout: &Layout<TestWindow>, mon_idx: usize) -> Option<WorkspaceId> {
    let mon = layout.monitors().nth(mon_idx).unwrap();
    mon.nuri_pinned().map(|ws| ws.id())
}

#[test]
fn the_rule_and_who_gets_the_focus() {
    use ActivateWindow::{No, Smart, Yes};
    type Setup = fn() -> Layout<TestWindow>;
    // The focused window after a window 9 opened pinned by the rule, and whether it is the
    // active window of its layer, per activation.
    let plain: Setup = || check_ops([Op::AddOutput(1), add(1), Op::CompleteAnimations]);
    let fullscreen: Setup = || {
        check_ops([
            Op::AddOutput(1),
            add(1),
            Op::FullscreenWindow(1),
            Op::Communicate(1),
            Op::CompleteAnimations,
        ])
    };
    let scratchpad: Setup = || {
        check_ops([
            Op::AddOutput(1),
            add(1),
            add(3),
            Op::MoveWindowToScratchpad {
                window_id: Some(3),
                name: 1,
                focus: true,
            },
            Op::CompleteAnimations,
        ])
    };
    let overview: Setup = || check_ops([Op::AddOutput(1), add(1), Op::ToggleOverview]);
    let layer_focused: Setup = || {
        let layout = focused_pinned();
        assert_eq!(focus_id(&layout), Some(2));
        layout
    };
    let layer_focused_over_fullscreen: Setup = || {
        check_ops([
            Op::AddOutput(1),
            add(1),
            Op::FullscreenWindow(1),
            Op::Communicate(1),
            add_floating(2),
            pin(2),
            Op::FocusWindow(2),
            Op::CompleteAnimations,
        ])
    };
    let cases: [(&str, Setup, [(ActivateWindow, Option<usize>); 3]); 6] = [
        ("plain", plain, [(Yes, Some(9)), (Smart, Some(9)), (No, Some(1))]),
        (
            "over a fullscreen window",
            fullscreen,
            [(Yes, Some(9)), (Smart, Some(1)), (No, Some(1))],
        ),
        (
            "under a shown scratchpad",
            scratchpad,
            [(Yes, Some(9)), (Smart, Some(3)), (No, Some(3))],
        ),
        (
            "in the overview",
            overview,
            [(Yes, Some(1)), (Smart, Some(1)), (No, Some(1))],
        ),
        (
            "with a pinned window focused",
            layer_focused,
            [(Yes, Some(9)), (Smart, Some(9)), (No, Some(2))],
        ),
        (
            "with a pinned window focused over a fullscreen window",
            layer_focused_over_fullscreen,
            [(Yes, Some(9)), (Smart, Some(2)), (No, Some(2))],
        ),
    ];
    for (name, setup, expected) in cases {
        for (activate, focus) in expected {
            let mut layout = setup();
            let before = focus_id(&layout);
            let was_shown = layout.monitors().next().unwrap().nuri_scratch_is_shown();
            check_ops_on_layout(&mut layout, [add_pinned(9, activate)]);
            assert!(is_pinned(&layout, 9), "{name}, {activate:?}");
            assert_eq!(focus_id(&layout), focus, "{name}, {activate:?}");
            assert_eq!(on_workspaces(&layout).contains(&9), false);
            let mon = layout.monitors().next().unwrap();
            // The scratchpad hides only for a window that takes the focus; the overview
            // stays open.
            let hidden = was_shown && focus == Some(9);
            assert_eq!(mon.nuri_scratch_is_shown(), was_shown && !hidden, "{name}");
            assert_eq!(pinned_focused(&layout), matches!(focus, Some(9 | 2)), "{name}");
            if focus == before {
                // The window that was the layer's own selection stays it.
                check_ops_on_layout(&mut layout, [Op::Refresh { is_active: true }]);
                assert!(!activated(&layout).contains(&9), "{name}, {activate:?}");
            }
        }
    }

    // On another monitor than the focused one (the rule's open-on-output): only an
    // explicit focus request moves the focus there. Otherwise the new window is the focused
    // one of its own monitor, as a window that opens on another monitor's workspace is.
    let cases = [(Yes, 9, "output2"), (Smart, 1, "output1"), (No, 1, "output1")];
    for (activate, focus, active_output) in cases {
        let two_outputs = [Op::AddOutput(1), Op::AddOutput(2), Op::FocusOutput(1), add(1)];
        let mut layout = check_ops(two_outputs);
        let output = layout.outputs().nth(1).cloned();
        let target = layout.nuri_pinned_rule_target(&open_pinned(), true, output.as_ref());
        let win = TestWindow::new(TestWindowParams::new(9));
        let target = AddWindowTarget::Workspace(target.unwrap());
        layout.add_window(win, target, None, None, false, true, activate);
        layout.verify_invariants();
        assert_eq!(pinned(&layout), [pinned_on(2, &[9])]);
        assert_eq!(focus_id(&layout), Some(focus), "{activate:?}");
        assert_eq!(layout.active_output().map(|o| o.name()).as_deref(), Some(active_output));
        let other = layout.monitors().nth(1).unwrap();
        assert_eq!(other.nuri_pinned_focused(), activate != No, "{activate:?}");
    }
}

#[test]
fn the_rule_without_outputs_and_for_a_window_that_cannot_float() {
    // Without outputs the window waits with the pinned windows, and joins the first output.
    let mut layout = check_ops([add_pinned(1, ActivateWindow::Smart)]);
    assert_eq!(pinned(&layout), [(None, vec![1])]);
    assert!(on_workspaces(&layout).is_empty());
    check_ops_on_layout(&mut layout, [Op::AddOutput(1), add_pinned(2, ActivateWindow::No)]);
    assert_eq!(pinned(&layout), [pinned_on(1, &[2, 1])]);

    // The layout's own guard: a window that is not floating opens on a workspace of the
    // layer's monitor.
    let mut layout = check_ops([Op::AddOutput(1), Op::AddOutput(2), Op::FocusOutput(1)]);
    let output = layout.outputs().nth(1).cloned();
    let target = layout.nuri_pinned_rule_target(&open_pinned(), true, output.as_ref());
    let win = TestWindow::new(TestWindowParams::new(9));
    let target = AddWindowTarget::Workspace(target.unwrap());
    layout.add_window(win, target, None, None, false, false, ActivateWindow::Smart);
    layout.verify_invariants();
    assert!(pinned(&layout).is_empty());
    assert_eq!(ws_of(&layout, 9), at(2, 0, false));
}
