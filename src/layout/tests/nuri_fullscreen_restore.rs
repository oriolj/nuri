//! nuri(fullscreen-restore): a window expelled from its column by fullscreen or maximize goes back
//! when it returns to normal. See `src/layout/scrolling/fullscreen_restore.rs`.

use super::*;

/// Window ids per column, left to right, top to bottom.
fn columns(layout: &Layout<TestWindow>) -> Vec<Vec<usize>> {
    layout
        .active_workspace()
        .unwrap()
        .scrolling()
        .columns()
        .map(|col| col.tiles().map(|(tile, _)| *tile.window().id()).collect())
        .collect()
}

/// Tile heights of the first column, top to bottom.
fn first_column_heights(layout: &Layout<TestWindow>) -> Vec<f64> {
    let scrolling = layout.active_workspace().unwrap().scrolling();
    let col = scrolling.columns().next().unwrap();
    col.tiles().map(|(tile, _)| tile.tile_size().h).collect()
}

/// One column holding windows 1..=n, top to bottom.
fn stacked(n: usize) -> Vec<Op> {
    let mut ops = vec![Op::AddOutput(1)];
    for id in 1..=n {
        ops.push(Op::AddWindow {
            params: TestWindowParams::new(id),
        });
        if id > 1 {
            ops.push(Op::ConsumeOrExpelWindowLeft { id: None });
        }
    }
    ops
}

#[test]
fn fullscreen_returns_to_column() {
    let mut layout = check_ops(stacked(2));
    assert_eq!(columns(&layout), [vec![1, 2]]);

    check_ops_on_layout(&mut layout, [Op::FullscreenWindow(2)]);
    assert_eq!(columns(&layout), [vec![1], vec![2]]);

    check_ops_on_layout(&mut layout, [Op::FullscreenWindow(2)]);
    assert_eq!(columns(&layout), [vec![1, 2]]);
}

#[test]
fn fullscreen_returns_to_middle_row() {
    let mut layout = check_ops(stacked(3));

    check_ops_on_layout(&mut layout, [Op::FullscreenWindow(2)]);
    assert_eq!(columns(&layout), [vec![1, 3], vec![2]]);

    check_ops_on_layout(&mut layout, [Op::FullscreenWindow(2)]);
    assert_eq!(columns(&layout), [vec![1, 2, 3]]);
}

#[test]
fn maximize_returns_to_column() {
    let mut layout = check_ops(stacked(2));

    check_ops_on_layout(&mut layout, [Op::MaximizeWindowToEdges { id: Some(1) }]);
    assert_eq!(columns(&layout), [vec![2], vec![1]]);

    check_ops_on_layout(&mut layout, [Op::MaximizeWindowToEdges { id: Some(1) }]);
    assert_eq!(columns(&layout), [vec![1, 2]]);
}

#[test]
fn maximize_then_fullscreen_returns_only_when_normal() {
    let mut layout = check_ops(stacked(2));

    check_ops_on_layout(
        &mut layout,
        [
            Op::MaximizeWindowToEdges { id: Some(2) },
            Op::FullscreenWindow(2),
        ],
    );
    assert_eq!(columns(&layout), [vec![1], vec![2]]);

    // Unfullscreen goes back to maximized: still in its own column.
    check_ops_on_layout(&mut layout, [Op::FullscreenWindow(2)]);
    assert_eq!(columns(&layout), [vec![1], vec![2]]);

    // Unmaximize: back to normal, back into the column.
    check_ops_on_layout(&mut layout, [Op::MaximizeWindowToEdges { id: Some(2) }]);
    assert_eq!(columns(&layout), [vec![1, 2]]);
}

#[test]
fn no_return_when_original_column_is_gone() {
    let mut layout = check_ops(stacked(2));

    check_ops_on_layout(
        &mut layout,
        [
            Op::FullscreenWindow(2),
            Op::CloseWindow(1),
            Op::FullscreenWindow(2),
        ],
    );
    assert_eq!(columns(&layout), [vec![2]]);
}

#[test]
fn no_return_into_a_fullscreen_column() {
    let mut layout = check_ops(stacked(2));

    check_ops_on_layout(
        &mut layout,
        [
            Op::FullscreenWindow(2),
            // Window 1 is now alone in the original column; fullscreen it too.
            Op::FullscreenWindow(1),
            Op::FullscreenWindow(2),
        ],
    );
    assert_eq!(columns(&layout), [vec![1], vec![2]]);
}

#[test]
fn stale_record_is_not_used() {
    let mut layout = check_ops(stacked(2));

    check_ops_on_layout(
        &mut layout,
        [
            Op::MaximizeWindowToEdges { id: Some(2) },
            Op::FocusWindow(2),
            // A width action leaves maximized without set_maximized(false).
            Op::SwitchPresetColumnWidth,
        ],
    );
    assert_eq!(columns(&layout), [vec![1], vec![2]]);

    // A new, unrelated maximize of the lone window must not pull it back on unmaximize.
    check_ops_on_layout(
        &mut layout,
        [
            Op::MaximizeWindowToEdges { id: Some(2) },
            Op::MaximizeWindowToEdges { id: Some(2) },
        ],
    );
    assert_eq!(columns(&layout), [vec![1], vec![2]]);
}

#[test]
fn return_keeps_focus_elsewhere() {
    let mut ops = stacked(2);
    ops.extend([
        Op::AddWindow {
            params: TestWindowParams::new(3),
        },
        Op::SetFullscreenWindow {
            window: 2,
            is_fullscreen: true,
        },
        Op::FocusWindow(3),
        Op::SetFullscreenWindow {
            window: 2,
            is_fullscreen: false,
        },
    ]);
    let layout = check_ops(ops);

    assert_eq!(columns(&layout), [vec![1, 2], vec![3]]);
    assert_eq!(layout.focus().map(|win| *win.id()), Some(3));
}

#[test]
fn return_restores_unequal_heights() {
    let mut ops = stacked(2);
    ops.extend([
        // Setting a height on window 1, then on window 2, turns window 1's fixed height into an
        // auto weight. A lone window's weight resets to 1, so this is the case that loses its
        // ratio when window 2 leaves the column.
        Op::SetWindowHeight {
            id: Some(1),
            change: SizeChange::SetProportion(70.),
        },
        Op::SetWindowHeight {
            id: Some(2),
            change: SizeChange::SetProportion(20.),
        },
        Op::Communicate(1),
        Op::Communicate(2),
        Op::CompleteAnimations,
    ]);
    let mut layout = check_ops(ops);
    let before = first_column_heights(&layout);
    assert!(before[0] > before[1], "window 1 should be taller: {before:?}");

    check_ops_on_layout(
        &mut layout,
        [
            Op::FullscreenWindow(2),
            Op::Communicate(1),
            Op::Communicate(2),
            Op::FullscreenWindow(2),
            Op::Communicate(1),
            Op::Communicate(2),
            Op::CompleteAnimations,
        ],
    );
    assert_eq!(columns(&layout), [vec![1, 2]]);
    assert_eq!(first_column_heights(&layout), before);
}

#[test]
fn return_animates_from_where_the_window_was() {
    // Focus stays on a column right of the returning window, so removing the window's own column
    // shifts the active column index (and the view's reference column).
    let mut ops = stacked(2);
    ops.extend([
        Op::AddWindow {
            params: TestWindowParams::new(3),
        },
        Op::SetFullscreenWindow {
            window: 2,
            is_fullscreen: true,
        },
        Op::Communicate(2),
        Op::FocusWindow(3),
        Op::CompleteAnimations,
    ]);
    let mut layout = check_ops(ops);

    let pos_of_2 = |layout: &Layout<TestWindow>| {
        let (_, pos, _) = layout
            .active_workspace()
            .unwrap()
            .tiles_with_render_positions()
            .find(|(tile, _, _)| *tile.window().id() == 2)
            .unwrap();
        pos
    };
    let before = pos_of_2(&layout);

    check_ops_on_layout(
        &mut layout,
        [Op::SetFullscreenWindow {
            window: 2,
            is_fullscreen: false,
        }],
    );
    assert_eq!(columns(&layout), [vec![1, 2], vec![3]]);

    let after = pos_of_2(&layout);
    assert!(
        (after.x - before.x).abs() <= 1. && (after.y - before.y).abs() <= 1.,
        "the returning window must start its move where it was: {before:?} -> {after:?}"
    );
}

#[test]
fn record_is_not_used_for_another_window() {
    // The expelled column turns tabbed and takes a second window while still fullscreen (adding
    // to a tabbed column keeps it fullscreen), then the expelled window leaves it.
    let mut layout = check_ops(stacked(2));
    check_ops_on_layout(
        &mut layout,
        [
            Op::AddWindow {
                params: TestWindowParams::new(3),
            },
            Op::FullscreenWindow(2),
            Op::FocusWindow(2),
            Op::ToggleColumnTabbedDisplay,
            Op::FocusWindow(3),
            Op::ConsumeOrExpelWindowLeft { id: None },
            Op::CloseWindow(2),
        ],
    );
    assert_eq!(columns(&layout), [vec![1], vec![3]]);

    // Window 3 never left window 1's column, so it must not be moved there.
    check_ops_on_layout(
        &mut layout,
        [Op::SetFullscreenWindow {
            window: 3,
            is_fullscreen: false,
        }],
    );
    assert_eq!(columns(&layout), [vec![1], vec![3]]);
}

#[test]
fn heights_are_not_given_to_other_windows() {
    let mut ops = stacked(3);
    ops.extend([
        Op::SetWindowHeight {
            id: Some(3),
            change: SizeChange::SetProportion(20.),
        },
        Op::Communicate(1),
        Op::Communicate(2),
        Op::Communicate(3),
        Op::CompleteAnimations,
    ]);
    let mut layout = check_ops(ops);

    check_ops_on_layout(
        &mut layout,
        [
            Op::FullscreenWindow(2),
            // Window 3, the short one, is replaced by window 4 at the same position.
            Op::CloseWindow(3),
            Op::AddWindow {
                params: TestWindowParams::new(4),
            },
            Op::FocusWindow(4),
            Op::ConsumeOrExpelWindowLeft { id: None },
        ],
    );
    assert_eq!(columns(&layout), [vec![1, 4], vec![2]]);

    check_ops_on_layout(
        &mut layout,
        [
            Op::FullscreenWindow(2),
            Op::Communicate(1),
            Op::Communicate(2),
            Op::Communicate(4),
            Op::CompleteAnimations,
        ],
    );
    assert_eq!(columns(&layout), [vec![1, 2, 4]]);

    // Window 4 did not inherit window 3's short height: all three share the column equally.
    let heights = first_column_heights(&layout);
    assert!(
        (heights[2] - heights[0]).abs() <= 1.,
        "window 4 must not get window 3's height: {heights:?}"
    );
}

fn set_fullscreen(window: usize, is_fullscreen: bool) -> Op {
    Op::SetFullscreenWindow {
        window,
        is_fullscreen,
    }
}

#[test]
fn two_windows_away_return_to_their_rows() {
    for second_back in [1, 2] {
        let first_back = 3 - second_back;
        let mut layout = check_ops(stacked(3));
        check_ops_on_layout(
            &mut layout,
            [
                set_fullscreen(2, true),
                set_fullscreen(1, true),
                set_fullscreen(first_back, false),
                set_fullscreen(second_back, false),
            ],
        );
        assert_eq!(
            columns(&layout),
            [vec![1, 2, 3]],
            "window {first_back} returned first"
        );
    }
}

#[test]
fn return_after_a_window_above_closed() {
    let mut layout = check_ops(stacked(4));
    check_ops_on_layout(
        &mut layout,
        [
            set_fullscreen(3, true),
            Op::CloseWindow(1),
            set_fullscreen(3, false),
        ],
    );
    assert_eq!(columns(&layout), [vec![2, 3, 4]]);
}

#[test]
fn return_keeps_a_height_changed_while_away() {
    let mut layout = check_ops(stacked(3));
    check_ops_on_layout(
        &mut layout,
        [
            set_fullscreen(3, true),
            Op::SetWindowHeight {
                id: Some(1),
                change: SizeChange::SetProportion(60.),
            },
            Op::Communicate(1),
            Op::Communicate(2),
            Op::CompleteAnimations,
        ],
    );
    let edited = first_column_heights(&layout)[0];

    check_ops_on_layout(
        &mut layout,
        [
            set_fullscreen(3, false),
            Op::Communicate(1),
            Op::Communicate(2),
            Op::Communicate(3),
            Op::CompleteAnimations,
        ],
    );
    assert_eq!(columns(&layout), [vec![1, 2, 3]]);
    let heights = first_column_heights(&layout);
    assert_eq!(heights[0], edited, "window 1 must keep its new height: {heights:?}");
}

#[test]
fn return_restores_unequal_heights_of_three() {
    let mut ops = stacked(3);
    ops.extend([
        // Window 2 ends up with an auto weight other than 1, window 3 with a fixed height, so the
        // column left behind has real heights to compare.
        Op::SetWindowHeight {
            id: Some(2),
            change: SizeChange::SetProportion(60.),
        },
        Op::Communicate(1),
        Op::Communicate(2),
        Op::Communicate(3),
        Op::SetWindowHeight {
            id: Some(3),
            change: SizeChange::SetProportion(20.),
        },
        Op::Communicate(1),
        Op::Communicate(2),
        Op::Communicate(3),
        Op::CompleteAnimations,
    ]);
    let mut layout = check_ops(ops);
    let before = first_column_heights(&layout);
    assert!(before[1] > before[0] + 1., "window 2 should be taller: {before:?}");

    check_ops_on_layout(
        &mut layout,
        [
            Op::FullscreenWindow(2),
            Op::Communicate(1),
            Op::Communicate(2),
            Op::Communicate(3),
            Op::FullscreenWindow(2),
            Op::Communicate(1),
            Op::Communicate(2),
            Op::Communicate(3),
            Op::CompleteAnimations,
        ],
    );
    assert_eq!(columns(&layout), [vec![1, 2, 3]]);
    assert_eq!(first_column_heights(&layout), before);
}

#[test]
fn interactive_move_does_not_return_the_window() {
    let mut layout = check_ops(stacked(2));
    check_ops_on_layout(
        &mut layout,
        [
            set_fullscreen(2, true),
            Op::FocusWindow(1),
            Op::SetColumnWidth(SizeChange::SetFixed(300)),
            Op::InteractiveMoveBegin {
                window: 2,
                output_idx: 1,
                px: 0.,
                py: 0.,
            },
            Op::InteractiveMoveUpdate {
                window: 2,
                dx: 1000.,
                dy: 0.,
                output_idx: 1,
                px: 0.,
                py: 0.,
            },
        ],
    );

    let Some(InteractiveMoveState::Moving(move_)) = &layout.interactive_move else {
        panic!("window 2 should be moving");
    };
    // Moved back into window 1's column first, it would have left with that column's width.
    assert_ne!(move_.width, ColumnWidth::Fixed(300.));
    assert_eq!(columns(&layout), [vec![1]]);
}

#[test]
fn return_cancels_a_resize_of_the_target_column() {
    let mut layout = check_ops(stacked(2));
    check_ops_on_layout(
        &mut layout,
        [
            Op::AddWindow {
                params: TestWindowParams::new(3),
            },
            set_fullscreen(2, true),
            // Activating another column ends a resize too: keep the focus away from both.
            Op::FocusWindow(3),
            Op::InteractiveResizeBegin {
                window: 1,
                edges: ResizeEdge::BOTTOM,
            },
            set_fullscreen(2, false),
            Op::InteractiveResizeUpdate {
                window: 1,
                dx: 0.,
                dy: -200.,
            },
            Op::Communicate(1),
            Op::Communicate(2),
            Op::CompleteAnimations,
        ],
    );
    assert_eq!(columns(&layout), [vec![1, 2], vec![3]]);
    let heights = first_column_heights(&layout);
    assert!(
        (heights[0] - heights[1]).abs() <= 1.,
        "the resize must have ended with the return: {heights:?}"
    );
}
