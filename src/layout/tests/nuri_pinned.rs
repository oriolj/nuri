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

/// Puts a window into the pinned layer of its monitor, behind the feature's back.
fn seed(layout: &mut Layout<TestWindow>, id: usize) {
    assert!(layout.nuri_pinned_seed(&id));
    layout.verify_invariants();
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
