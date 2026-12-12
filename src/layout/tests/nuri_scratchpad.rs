//! nuri(scratchpad): named scratchpads outside the workspace list. See
//! `src/layout/scratchpad.rs`.

use super::*;
use niri_config::scratchpad::ScratchpadPosition;

use crate::layout::scratchpad::ScratchpadConfig;
use crate::window::ResolvedWindowRules;

/// Hook at the start of `Op::apply()`: the test ops that search the workspace list for a window
/// by hand also need to find it in a scratchpad. Returns whether the op was handled here.
pub(super) fn apply_in_scratchpad(op: &Op, layout: &mut Layout<TestWindow>) -> bool {
    // nuri(scratchpad): mirrors those ops in Op::apply()
    match op {
        Op::AddWindowNextTo { params, next_to_id } => {
            // Upstream's op also does nothing when the window exists.
            if layout.has_window(&params.id) {
                return true;
            }
            let Some(ws) = layout.nuri_scratch_ws(next_to_id) else {
                return false;
            };
            let width = ws.resolve_default_width(None, false);

            let mut params = params.clone();
            if let Some(parent_id) = params.parent_id {
                if parent_id_causes_loop(layout, params.id, parent_id) {
                    params.parent_id = None;
                }
            }
            let is_floating = params.is_floating;
            let win = TestWindow::new(params);
            layout.add_window(
                win,
                AddWindowTarget::NextTo(next_to_id),
                width,
                None,
                false,
                is_floating,
                ActivateWindow::default(),
            );
            true
        }
        Op::AddWindowToNamedWorkspace { params, .. } => {
            layout.nuri_scratch_ws(&params.id).is_some()
        }
        Op::SetParent { id, new_parent_id } => {
            let Some(win) = scratch_window(layout, *id) else {
                return false;
            };
            let new_parent_id =
                new_parent_id.filter(|parent_id| !parent_id_causes_loop(layout, *id, *parent_id));
            win.0.parent_id.set(new_parent_id);
            if let Some(new_parent_id) = new_parent_id {
                layout.descendants_added(&new_parent_id);
            }
            true
        }
        Op::Communicate(id) => {
            let Some(win) = scratch_window(layout, *id) else {
                return false;
            };
            if win.communicate() {
                layout.update_window(id, None);
            }
            true
        }
        _ => false,
    }
}

/// `Op::ToggleScratchpad`: the toggle as the action runs it, so that the randomized tests run
/// the `spawn-when-empty` decision too. The command it may return is not run.
pub(super) fn toggle(layout: &mut Layout<TestWindow>, name: usize) {
    let _command = layout.nuri_scratch_toggle(&format!("sp{name}"));
}

/// `Op::NuriScratchpadConfig`: a config reload whose only `scratchpad` section is this one (the
/// other scratchpads go back to the defaults, as when their section is removed). The op has only
/// a height (more would add lines to an upstream file), so the rest of the section follows from
/// it, by this table: the three heights the op draws give a narrow centred band that spawns a
/// command when it is shown empty, a bottom band of the full width that slides from the top, and
/// a narrow one of full height.
pub(super) fn apply_config(
    layout: &mut Layout<TestWindow>,
    name: usize,
    height: f64,
    layout_config: Option<Box<niri_config::LayoutPart>>,
) {
    use ScratchpadPosition::{Bottom, Center, Top};

    // Tenths of the height, width, position, slide-from-top, spawn-when-empty.
    const SECTIONS: [(i32, f64, ScratchpadPosition, bool, bool); 3] = [
        (3, 0.7, Center, false, true),
        (5, 1., Bottom, true, false),
        (10, 0.6, Top, false, false),
    ];
    let tenths = (height * 10.).round() as i32;
    let section = SECTIONS.iter().find(|section| section.0 == tenths);
    let &(_, width, position, slide, spawn) = section.unwrap_or(&SECTIONS[2]);

    reload_with(layout, name, |config| {
        band(width, height, position)(config);
        config.slide_from_top = Some(niri_config::utils::Flag(slide));
        config.spawn_when_empty = spawn.then(|| vec!["console".to_owned()]);
        config.layout = layout_config.map(|part| niri_config::WorkspaceLayoutPart(*part));
    });
}

/// A config reload whose only `scratchpad` section is that of scratchpad `spN`: the defaults,
/// as `edit` changes them.
fn reload_with(
    layout: &mut Layout<TestWindow>,
    name: usize,
    edit: impl FnOnce(&mut ScratchpadConfig),
) {
    let mut config = ScratchpadConfig::with_defaults(&format!("sp{name}"));
    edit(&mut config);
    reload_scratchpads(layout, vec![config]);
    layout.verify_invariants();
}

/// For `reload_with()`: these shares of the width and the height, at this position.
fn band(width: f64, height: f64, position: ScratchpadPosition) -> impl Fn(&mut ScratchpadConfig) {
    use niri_config::scratchpad::ScratchpadShare;

    move |config| {
        config.width = Some(ScratchpadShare(width));
        config.height = Some(ScratchpadShare(height));
        config.position = Some(position);
    }
}

/// For `reload_with()`: a band of this height at the top, with `slide-from-top` on or off.
fn sliding(height: f64, slide: bool) -> impl Fn(&mut ScratchpadConfig) {
    move |config| {
        band(1., height, ScratchpadPosition::Top)(config);
        config.slide_from_top = Some(niri_config::utils::Flag(slide));
    }
}

/// A config reload with these `scratchpad` sections, as far as the scratchpads go.
fn reload_scratchpads(layout: &mut Layout<TestWindow>, sections: Vec<ScratchpadConfig>) {
    let config = niri_config::Config {
        nuri_scratchpads: sections,
        ..Default::default()
    };
    layout.nuri_scratch_update_config(&config);
}

fn scratch_window(layout: &Layout<TestWindow>, id: usize) -> Option<TestWindow> {
    let ws = layout.nuri_scratch_ws(&id)?;
    ws.windows().find(|win| win.0.id == id).cloned()
}

pub(super) fn window(layout: &Layout<TestWindow>, id: usize) -> TestWindow {
    layout
        .windows()
        .find(|(_, win)| win.0.id == id)
        .unwrap()
        .1
        .clone()
}

pub(super) fn add(id: usize) -> Op {
    Op::AddWindow {
        params: TestWindowParams::new(id),
    }
}

fn to_scratch(id: Option<usize>, name: usize, focus: bool) -> Op {
    Op::MoveWindowToScratchpad {
        window_id: id,
        name,
        focus,
    }
}

fn shown(layout: &Layout<TestWindow>) -> Vec<(String, String)> {
    layout.nuri_scratch_shown_names()
}

fn shown_on(output: usize, name: usize) -> Vec<(String, String)> {
    vec![(format!("output{output}"), format!("sp{name}"))]
}

pub(super) fn focus_id(layout: &Layout<TestWindow>) -> Option<usize> {
    layout.focus().map(|win| win.0.id)
}

fn in_scratch(layout: &Layout<TestWindow>, id: usize) -> Option<String> {
    layout.nuri_scratch_name_of_window(&id)
}

/// What `in_scratch()` returns for a window in scratchpad `spN`.
fn sp(name: usize) -> Option<String> {
    Some(format!("sp{name}"))
}

/// Window ids on the normal workspaces of every monitor.
pub(super) fn on_workspaces(layout: &Layout<TestWindow>) -> Vec<usize> {
    let mut ids: Vec<_> = layout
        .workspaces()
        .flat_map(|(_, _, ws)| ws.windows().map(|win| win.0.id))
        .collect();
    ids.sort();
    ids
}

/// One output with windows 1 (stays on the workspace) and 2 (hidden in scratchpad sp1).
fn one_hidden() -> Layout<TestWindow> {
    let layout = check_ops([
        Op::AddOutput(1),
        add(1),
        add(2),
        to_scratch(Some(2), 1, false),
    ]);
    assert_eq!(in_scratch(&layout, 2), sp(1));
    assert_eq!(shown(&layout), []);
    assert_eq!(focus_id(&layout), Some(1));
    layout
}

#[test]
fn toggle_shows_and_hides_and_routes_focus() {
    let mut layout = one_hidden();

    check_ops_on_layout(&mut layout, [Op::ToggleScratchpad(1)]);
    assert_eq!(shown(&layout), shown_on(1, 1));
    assert_eq!(focus_id(&layout), Some(2));

    check_ops_on_layout(&mut layout, [Op::ToggleScratchpad(1)]);
    assert_eq!(shown(&layout), []);
    assert_eq!(focus_id(&layout), Some(1));
}

#[test]
fn move_with_focus_shows_the_scratchpad() {
    let mut layout = check_ops([Op::AddOutput(1), add(1), add(2)]);
    check_ops_on_layout(&mut layout, [to_scratch(None, 1, true)]);
    assert_eq!(in_scratch(&layout, 2), sp(1));
    assert_eq!(shown(&layout), shown_on(1, 1));
    assert_eq!(focus_id(&layout), Some(2));
    assert_eq!(on_workspaces(&layout), [1]);
}

#[test]
fn scratchpads_are_not_workspaces() {
    let mut layout = one_hidden();
    check_ops_on_layout(&mut layout, [Op::ToggleScratchpad(1)]);

    let sp_id = layout.nuri_scratch_workspace("sp1").unwrap().id();
    assert!(layout.workspaces().all(|(_, _, ws)| ws.id() != sp_id));
    assert!(layout.find_workspace_by_id(sp_id).is_none());
    let reference = WorkspaceReference::Id(sp_id.get());
    assert!(layout.find_workspace_by_ref(reference).is_none());

    // The IPC focused workspace stays the normal one underneath.
    assert_ne!(layout.active_workspace().unwrap().id(), sp_id);
    assert_eq!(layout.active_workspace_mut().unwrap().id(), sp_id);
}

#[test]
fn new_window_opens_in_shown_scratchpad() {
    let mut layout = one_hidden();
    check_ops_on_layout(&mut layout, [Op::ToggleScratchpad(1), add(3)]);
    assert_eq!(in_scratch(&layout, 3), sp(1));
    assert_eq!(focus_id(&layout), Some(3));

    // Hidden: new windows go to the workspace again.
    check_ops_on_layout(&mut layout, [Op::ToggleScratchpad(1), add(4)]);
    assert_eq!(in_scratch(&layout, 4), None);
    assert_eq!(on_workspaces(&layout), [1, 4]);
}

#[test]
fn new_window_in_empty_shown_scratchpad() {
    let mut layout = check_ops([Op::AddOutput(1), add(1), Op::ToggleScratchpad(2)]);
    assert_eq!(shown(&layout), shown_on(1, 2));
    assert_eq!(focus_id(&layout), None);

    check_ops_on_layout(&mut layout, [add(2), Op::Refresh { is_active: true }]);
    assert_eq!(in_scratch(&layout, 2), sp(2));
    assert_eq!(shown(&layout), shown_on(1, 2));
}

// Crash rows: each of these unwrapped a window lookup in the workspace list.

#[test]
fn crash_popup_target_rect() {
    let mut layout = one_hidden();
    let rect = layout.popup_target_rect(&2, false);
    assert!(rect.size.w > 0.);

    check_ops_on_layout(&mut layout, [Op::ToggleScratchpad(1)]);
    let rect = layout.popup_target_rect(&2, true);
    assert!(rect.size.w > 0.);
}

#[test]
fn crash_add_window_next_to_hidden_scratch_window() {
    let mut layout = one_hidden();
    let mut params = TestWindowParams::new(3);
    params.parent_id = Some(2);
    check_ops_on_layout(
        &mut layout,
        [Op::AddWindowNextTo {
            params,
            next_to_id: 2,
        }],
    );
    // A dialog opens next to its parent, in the hidden scratchpad, which stays hidden.
    assert_eq!(in_scratch(&layout, 3), sp(1));
    assert_eq!(shown(&layout), []);
    assert_eq!(focus_id(&layout), Some(1));
}

#[test]
fn crash_add_window_default_height_in_scratchpad() {
    let mut layout = one_hidden();
    check_ops_on_layout(&mut layout, [Op::ToggleScratchpad(1)]);

    let win = TestWindow::new(TestWindowParams::new(3));
    let output = layout.add_window(
        win,
        AddWindowTarget::Auto,
        None,
        Some(PresetSize::Fixed(300)),
        false,
        false,
        ActivateWindow::default(),
    );
    assert_eq!(output.map(|o| o.name()), Some(String::from("output1")));
    layout.verify_invariants();
    assert_eq!(in_scratch(&layout, 3), sp(1));
}

#[test]
fn crash_add_window_to_scratch_workspace_id() {
    // AddWindowTarget::Workspace with a scratchpad's id: what the open-in-scratchpad window rule
    // gives the compositor at map.
    let mut layout = one_hidden();
    let sp_id = layout.nuri_scratch_workspace("sp1").unwrap().id();
    let win = TestWindow::new(TestWindowParams::new(3));
    layout.add_window(
        win,
        AddWindowTarget::Workspace(sp_id),
        None,
        None,
        false,
        false,
        ActivateWindow::default(),
    );
    layout.verify_invariants();
    assert_eq!(in_scratch(&layout, 3), sp(1));
}

#[test]
fn crash_move_to_workspace_by_window_id() {
    let mut layout = one_hidden();
    check_ops_on_layout(
        &mut layout,
        [Op::MoveWindowToWorkspace {
            window_id: Some(2),
            workspace_idx: 1,
        }],
    );
    assert_eq!(in_scratch(&layout, 2), None);
    assert_eq!(ws_of(&layout, 2), at(1, 1));
}

#[test]
fn crash_move_to_output_by_window_id() {
    let mut layout = one_hidden();
    check_ops_on_layout(
        &mut layout,
        [
            Op::AddOutput(2),
            Op::MoveWindowToOutput {
                window_id: Some(2),
                output_id: 2,
                target_ws_idx: Some(0),
            },
        ],
    );
    assert_eq!(in_scratch(&layout, 2), None);
    assert_eq!(ws_of(&layout, 2), at(2, 0));
}

#[test]
fn crash_focus_follows_mouse_on_scratch_window() {
    let mut layout = one_hidden();
    assert!(!layout.should_trigger_focus_follows_mouse_on(&2));
    check_ops_on_layout(&mut layout, [Op::ToggleScratchpad(1)]);
    assert!(layout.should_trigger_focus_follows_mouse_on(&2));
}

#[test]
fn crash_starting_interactive_move_into_scratchpad() {
    let mut layout = check_ops([
        Op::AddOutput(1),
        add(1),
        Op::InteractiveMoveBegin {
            window: 1,
            output_idx: 1,
            px: 0.,
            py: 0.,
        },
    ]);
    assert!(matches!(
        layout.interactive_move,
        Some(InteractiveMoveState::Starting { .. })
    ));

    check_ops_on_layout(
        &mut layout,
        [to_scratch(Some(1), 1, false), Op::Refresh { is_active: true }],
    );
    assert!(layout.interactive_move.is_none());
    assert_eq!(in_scratch(&layout, 1), sp(1));
}

// Silent rows: per-window ops that looked only in the workspace list and did nothing.

#[test]
fn window_ops_reach_a_hidden_scratch_window() {
    type Check = fn(&mut Layout<TestWindow>);
    let cases: Vec<(&str, Vec<Op>, Check)> = vec![
        (
            "set_fullscreen",
            vec![Op::SetFullscreenWindow {
                window: 2,
                is_fullscreen: true,
            }],
            |l| assert!(window(l, 2).pending_sizing_mode().is_fullscreen()),
        ),
        (
            "toggle_fullscreen",
            vec![Op::FullscreenWindow(2)],
            |l| assert!(window(l, 2).pending_sizing_mode().is_fullscreen()),
        ),
        (
            "set_maximized",
            vec![Op::MaximizeWindowToEdges { id: Some(2) }],
            |l| assert!(window(l, 2).pending_sizing_mode().is_maximized()),
        ),
        (
            "toggle_windowed_fullscreen",
            vec![Op::ToggleWindowedFullscreen(2)],
            |l| assert!(window(l, 2).is_pending_windowed_fullscreen()),
        ),
        (
            "toggle_window_floating",
            vec![Op::ToggleWindowFloating { id: Some(2) }],
            |l| assert!(l.nuri_scratch_ws(&2).unwrap().is_floating(&2)),
        ),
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
                    change: SizeChange::SetFixed(234),
                },
                Op::Communicate(2),
            ],
            |l| assert_eq!(window(l, 2).size().h, 234),
        ),
        (
            "remove_window",
            vec![Op::CloseWindow(2)],
            |l| {
                assert!(!l.has_window(&2));
                assert!(l.nuri_scratch_workspace("sp1").unwrap().windows().next().is_none());
            },
        ),
        (
            "activate_window shows the scratchpad",
            vec![Op::FocusWindow(2)],
            |l| {
                assert_eq!(shown(l), shown_on(1, 1));
                assert_eq!(focus_id(l), Some(2));
            },
        ),
        (
            "interactive resize",
            // Op::InteractiveResizeBegin drops the return value.
            vec![],
            |l| {
                assert!(l.interactive_resize_begin(2, ResizeEdge::RIGHT));
                check_ops_on_layout(
                    l,
                    [
                        Op::InteractiveResizeUpdate {
                            window: 2,
                            dx: 50.,
                            dy: 0.,
                        },
                        Op::Communicate(2),
                        Op::InteractiveResizeEnd { window: 2 },
                    ],
                );
                assert_eq!(window(l, 2).size().w, 150);
            },
        ),
        (
            "set_parent + descendants_added",
            vec![Op::SetParent {
                id: 2,
                new_parent_id: Some(1),
            }],
            |l| assert_eq!(window(l, 2).0.parent_id.get(), Some(1)),
        ),
    ];

    for (name, ops, check) in cases {
        eprintln!("case: {name}");
        let mut layout = one_hidden();
        // A known starting size: the column width is 100 by TestWindowParams.
        check_ops_on_layout(
            &mut layout,
            [
                Op::SetWindowWidth {
                    id: Some(2),
                    change: SizeChange::SetFixed(100),
                },
                Op::Communicate(2),
            ],
        );
        check_ops_on_layout(&mut layout, ops);
        check(&mut layout);
    }
}

#[test]
fn lookups_report_scratch_windows() {
    let layout = one_hidden();

    // IPC Windows: present, with no workspace.
    let mut seen = vec![];
    layout.with_windows(|win, output, ws_id, layout| {
        seen.push((win.0.id, output.map(|o| o.name()), ws_id.is_some()));
        if win.0.id == 2 {
            assert!(layout.pos_in_scrolling_layout.is_none());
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

    // Frame callbacks and friends go through windows_for_output.
    let output = layout.outputs().next().unwrap().clone();
    let mut ids: Vec<_> = layout.windows_for_output(&output).map(|w| w.0.id).collect();
    ids.sort();
    assert_eq!(ids, [1, 2]);

    assert!(layout.has_window(&2));
    assert!(layout.scroll_amount_to_activate(&2).is_finite());
}

#[test]
fn toggling_moves_between_monitors() {
    let mut layout = one_hidden();
    check_ops_on_layout(
        &mut layout,
        [Op::AddOutput(2), Op::FocusOutput(1), Op::ToggleScratchpad(1)],
    );
    assert_eq!(shown(&layout), shown_on(1, 1));

    // Toggling it from the other monitor moves it there instead of hiding it.
    check_ops_on_layout(&mut layout, [Op::FocusOutput(2), Op::ToggleScratchpad(1)]);
    assert_eq!(shown(&layout), shown_on(2, 1));
    assert_eq!(focus_id(&layout), Some(2));
    assert_eq!(layout.focus_with_output().unwrap().1.name(), "output2");

    // Two scratchpads, one per monitor.
    check_ops_on_layout(&mut layout, [Op::FocusOutput(1), Op::ToggleScratchpad(2)]);
    let mut names = shown(&layout);
    names.sort();
    assert_eq!(
        names,
        [
            (String::from("output1"), String::from("sp2")),
            (String::from("output2"), String::from("sp1")),
        ]
    );
}

#[test]
fn output_removal_hides_and_keeps_scratchpads() {
    let mut layout = one_hidden();
    check_ops_on_layout(
        &mut layout,
        [Op::AddOutput(2), Op::FocusOutput(2), Op::ToggleScratchpad(1)],
    );
    assert_eq!(shown(&layout), shown_on(2, 1));

    check_ops_on_layout(&mut layout, [Op::RemoveOutput(2)]);
    assert_eq!(shown(&layout), []);
    assert_eq!(in_scratch(&layout, 2), sp(1));
    let output = layout.outputs().next().unwrap().clone();
    assert!(layout.windows_for_output(&output).any(|w| w.0.id == 2));

    // No outputs at all: kept in the layout.
    check_ops_on_layout(&mut layout, [Op::RemoveOutput(1)]);
    assert_eq!(in_scratch(&layout, 2), sp(1));
    assert!(layout.has_window(&2));
    check_ops_on_layout(&mut layout, [Op::Communicate(2), Op::CloseWindow(1)]);

    // Back on the next output, hidden, and it can be shown again.
    check_ops_on_layout(&mut layout, [Op::AddOutput(3), Op::ToggleScratchpad(1)]);
    assert_eq!(shown(&layout), shown_on(3, 1));
    assert_eq!(focus_id(&layout), Some(2));
}

#[test]
fn workspace_switching_hides() {
    let ops: [Op; 5] = [
        Op::FocusWorkspace(0),
        Op::FocusWorkspaceDown,
        Op::FocusWorkspaceUp,
        Op::FocusWorkspacePrevious,
        Op::FocusWindowOrWorkspaceDown,
    ];
    for op in ops {
        let mut layout = one_hidden();
        // Gives FocusWorkspacePrevious a previous workspace.
        check_ops_on_layout(&mut layout, [Op::FocusWorkspace(1), Op::FocusWorkspace(0)]);
        check_ops_on_layout(&mut layout, [Op::ToggleScratchpad(1)]);
        assert_eq!(shown(&layout), shown_on(1, 1));
        check_ops_on_layout(&mut layout, [op.clone()]);
        assert_eq!(shown(&layout), [], "{op:?} must hide the scratchpad");
    }
}

#[test]
fn overview_hides() {
    let mut layout = one_hidden();
    check_ops_on_layout(&mut layout, [Op::ToggleScratchpad(1), Op::ToggleOverview]);
    assert_eq!(shown(&layout), []);

    // Showing one closes the overview.
    check_ops_on_layout(&mut layout, [Op::ToggleScratchpad(1)]);
    assert!(!layout.is_overview_open());
    assert_eq!(shown(&layout), shown_on(1, 1));
}

#[test]
fn moving_the_window_back_out() {
    let mut layout = one_hidden();
    check_ops_on_layout(
        &mut layout,
        [
            Op::ToggleScratchpad(1),
            Op::MoveWindowToWorkspace {
                window_id: None,
                workspace_idx: 0,
            },
        ],
    );
    assert_eq!(in_scratch(&layout, 2), None);
    assert_eq!(on_workspaces(&layout), [1, 2]);
    assert_eq!(focus_id(&layout), Some(2));
    // Moving with focus switched to the workspace, which hides the scratchpad.
    assert_eq!(shown(&layout), []);
}

#[test]
fn moving_a_column_back_out_and_auto_hide() {
    let mut layout = one_hidden();
    check_ops_on_layout(
        &mut layout,
        [
            Op::ToggleScratchpad(1),
            Op::Refresh { is_active: true },
            Op::MoveColumnToWorkspace(1, false),
        ],
    );
    assert_eq!(in_scratch(&layout, 2), None);
    assert_eq!(on_workspaces(&layout), [1, 2]);
    // Its last window left: hidden at the next refresh.
    assert_eq!(shown(&layout), shown_on(1, 1));
    check_ops_on_layout(&mut layout, [Op::Refresh { is_active: true }]);
    assert_eq!(shown(&layout), []);
    assert_eq!(focus_id(&layout), Some(1));
}

#[test]
fn moving_out_to_another_output() {
    let mut layout = one_hidden();
    check_ops_on_layout(
        &mut layout,
        [
            Op::AddOutput(2),
            Op::FocusOutput(1),
            Op::ToggleScratchpad(1),
            Op::MoveWindowToOutput {
                window_id: None,
                output_id: 2,
                target_ws_idx: None,
            },
        ],
    );
    assert_eq!(in_scratch(&layout, 2), None);
    let (mon, _, _) = layout
        .workspaces()
        .find(|(_, _, ws)| ws.has_window(&2))
        .unwrap();
    assert_eq!(mon.unwrap().output_name(), "output2");
    // The normal workspace's window stayed where it was.
    let (mon, _, _) = layout
        .workspaces()
        .find(|(_, _, ws)| ws.has_window(&1))
        .unwrap();
    assert_eq!(mon.unwrap().output_name(), "output1");
}

#[test]
fn closing_last_window_hides_at_refresh() {
    let mut layout = one_hidden();
    check_ops_on_layout(
        &mut layout,
        [
            Op::ToggleScratchpad(1),
            Op::Refresh { is_active: true },
            Op::CloseWindow(2),
            Op::Refresh { is_active: true },
        ],
    );
    assert_eq!(shown(&layout), []);
    assert_eq!(focus_id(&layout), Some(1));
}

#[test]
fn naming_names_the_workspace_under_a_shown_scratchpad() {
    // Found by the randomized test: SetWorkspaceName without a reference named the scratchpad.
    let mut layout = check_ops([
        Op::AddOutput(1),
        Op::ToggleScratchpad(1),
        Op::SetWorkspaceName {
            new_ws_name: 1,
            ws_name: None,
        },
    ]);
    assert!(layout.find_workspace_by_name("ws1").is_some());
    assert!(layout.nuri_scratch_workspace("sp1").unwrap().name().is_none());

    check_ops_on_layout(&mut layout, [Op::UnsetWorkspaceName { ws_name: None }]);
    assert!(layout.find_workspace_by_name("ws1").is_none());
}

#[test]
fn moving_between_scratchpads() {
    let mut layout = one_hidden();
    check_ops_on_layout(&mut layout, [to_scratch(Some(2), 2, false)]);
    assert_eq!(in_scratch(&layout, 2), sp(2));
    assert!(layout.nuri_scratch_workspace("sp1").unwrap().windows().next().is_none());
}

#[test]
fn focus_actions_work_inside_shown_scratchpad() {
    let mut layout = one_hidden();
    check_ops_on_layout(
        &mut layout,
        [
            Op::ToggleScratchpad(1),
            add(3),
            Op::FocusColumnLeft,
        ],
    );
    assert_eq!(focus_id(&layout), Some(2));
    check_ops_on_layout(&mut layout, [Op::FocusColumnRight]);
    assert_eq!(focus_id(&layout), Some(3));
    // The normal workspace's focus did not move.
    let ws = layout.active_workspace().unwrap();
    assert_eq!(ws.active_window().map(|w| w.0.id), Some(1));
}

/// Output name and workspace index of a window on a normal workspace.
fn ws_of(layout: &Layout<TestWindow>, id: usize) -> Option<(String, usize)> {
    layout
        .workspaces()
        .find(|(_, _, ws)| ws.has_window(&id))
        .map(|(mon, idx, _)| (mon.unwrap().output_name().clone(), idx))
}

fn at(output: usize, idx: usize) -> Option<(String, usize)> {
    Some((format!("output{output}"), idx))
}

#[test]
fn focused_window_ops_act_on_the_shown_scratchpad() {
    type Check = fn(&Layout<TestWindow>);
    let cases: Vec<(&str, Vec<Op>, Check)> = vec![
        (
            "move_to_workspace_down",
            vec![Op::MoveWindowToWorkspaceDown(true)],
            |l| assert_eq!(ws_of(l, 2), at(1, 1)),
        ),
        (
            "move_to_workspace_up",
            vec![Op::MoveWindowToWorkspaceUp(true)],
            |l| assert_eq!(ws_of(l, 2), at(1, 0)),
        ),
        (
            "move_column_to_workspace_down",
            vec![Op::MoveColumnToWorkspaceDown(true)],
            |l| assert_eq!(ws_of(l, 2), at(1, 1)),
        ),
        (
            "move_down_or_to_workspace_down",
            vec![Op::MoveWindowDownOrToWorkspaceDown],
            |l| assert_eq!(ws_of(l, 2), at(1, 1)),
        ),
        (
            "move_to_new_workspace",
            vec![Op::MoveWindowToNewWorkspace {
                ws_name: None,
                ws_idx: None,
                below: true,
                focus: false,
            }],
            |l| assert_eq!(ws_of(l, 2), at(1, 1)),
        ),
        (
            "move_column_to_new_workspace",
            vec![Op::MoveColumnToNewWorkspace {
                ws_name: None,
                ws_idx: None,
                below: true,
                focus: false,
            }],
            |l| assert_eq!(ws_of(l, 2), at(1, 1)),
        ),
        (
            "move_to_output",
            vec![Op::MoveWindowToOutput {
                window_id: None,
                output_id: 2,
                target_ws_idx: None,
            }],
            |l| assert_eq!(ws_of(l, 2), at(2, 0)),
        ),
        (
            "move_column_to_output",
            vec![Op::MoveColumnToOutput {
                output_id: 2,
                target_ws_idx: None,
                activate: false,
            }],
            |l| assert_eq!(ws_of(l, 2), at(2, 0)),
        ),
        (
            "toggle_window_floating",
            vec![Op::ToggleWindowFloating { id: None }],
            |l| assert!(l.nuri_scratch_ws(&2).unwrap().is_floating(&2)),
        ),
        (
            "set_column_width",
            vec![Op::SetColumnWidth(SizeChange::SetFixed(321)), Op::Communicate(2)],
            |l| assert_eq!(window(l, 2).size().w, 321),
        ),
        (
            "consume_or_expel_left",
            vec![
                add(3),
                Op::ConsumeOrExpelWindowLeft { id: None },
            ],
            |l| {
                assert_eq!(in_scratch(l, 3), sp(1));
                let ws = l.nuri_scratch_workspace("sp1").unwrap();
                assert_eq!(ws.scrolling().columns().count(), 1);
            },
        ),
    ];

    for (name, ops, check) in cases {
        eprintln!("case: {name}");
        let mut layout = one_hidden();
        check_ops_on_layout(
            &mut layout,
            [Op::AddOutput(2), Op::FocusOutput(1), Op::ToggleScratchpad(1)],
        );
        assert_eq!(focus_id(&layout), Some(2));
        check_ops_on_layout(&mut layout, ops);
        check(&layout);
        // The window of the workspace underneath never moves.
        assert_eq!(ws_of(&layout, 1), at(1, 0), "{name}");
    }
}

#[test]
fn workspace_switch_gesture_hides() {
    let mut layout = one_hidden();
    check_ops_on_layout(
        &mut layout,
        [
            Op::ToggleScratchpad(1),
            Op::WorkspaceSwitchGestureBegin {
                output_idx: 1,
                is_touchpad: true,
            },
        ],
    );
    assert_eq!(shown(&layout), []);
    check_ops_on_layout(
        &mut layout,
        [
            Op::WorkspaceSwitchGestureUpdate {
                delta: 0.,
                timestamp: Duration::ZERO,
                is_touchpad: true,
            },
            Op::WorkspaceSwitchGestureEnd {
                is_touchpad: Some(true),
            },
        ],
    );
    assert_eq!(shown(&layout), []);
    assert_eq!(focus_id(&layout), Some(1));
}

#[test]
fn focusing_a_window_underneath_hides() {
    let mut layout = one_hidden();
    check_ops_on_layout(&mut layout, [Op::ToggleScratchpad(1), Op::FocusWindow(1)]);
    assert_eq!(shown(&layout), []);
    assert_eq!(focus_id(&layout), Some(1));
}

// Stage 2: the overlay (animation, hit-testing, drag, gestures).

fn anim(layout: &Layout<TestWindow>, name: usize) -> (bool, bool, f64) {
    layout
        .nuri_scratch_anim_state(&format!("sp{name}"))
        .unwrap()
}

pub(super) fn output(layout: &Layout<TestWindow>, idx: usize) -> Output {
    let name = format!("output{idx}");
    layout.outputs().find(|o| o.name() == name).unwrap().clone()
}

pub(super) fn under(layout: &Layout<TestWindow>, x: f64, y: f64) -> Option<usize> {
    let output = output(layout, 1);
    let (win, _) = layout.window_under(&output, Point::from((x, y)))?;
    Some(win.0.id)
}

pub(super) fn advance(msec_delta: i32) -> Op {
    Op::AdvanceAnimations { msec_delta }
}

/// `one_hidden()` with window 1 full width, so it covers the whole output under the scratchpad,
/// whose window 2 is a half-width column on the left.
fn one_hidden_full_width() -> Layout<TestWindow> {
    let mut layout = one_hidden();
    check_ops_on_layout(
        &mut layout,
        [Op::MaximizeColumn, Op::Communicate(1), Op::CompleteAnimations],
    );
    assert_eq!(under(&layout, 1000., 300.), Some(1));
    layout
}

fn show_sp1(layout: &mut Layout<TestWindow>) {
    check_ops_on_layout(
        layout,
        [
            Op::ToggleScratchpad(1),
            Op::Communicate(2),
            Op::CompleteAnimations,
            // Arms the auto-hide (the scratchpad has seen its windows).
            Op::Refresh { is_active: true },
        ],
    );
    assert_eq!(anim(layout, 1), (true, false, 1.));
}

#[test]
fn hit_testing_goes_to_the_shown_scratchpad_first() {
    let mut layout = one_hidden_full_width();
    assert_eq!(under(&layout, 100., 100.), Some(1));

    show_sp1(&mut layout);
    // The scratchpad's window, then the backdrop over window 1.
    assert_eq!(under(&layout, 100., 100.), Some(2));
    assert_eq!(under(&layout, 1000., 300.), None);
    let output = output(&layout, 1);
    assert!(layout
        .resize_edges_under(&output, Point::from((1000., 300.)))
        .is_none());

    // Hidden: input goes to the workspace at once, while the scratchpad fades out.
    check_ops_on_layout(&mut layout, [Op::ToggleScratchpad(1)]);
    assert_eq!(anim(&layout, 1).0, false);
    assert_eq!(under(&layout, 100., 100.), Some(1));
    assert_eq!(under(&layout, 1000., 300.), Some(1));
}

#[test]
fn the_scratchpad_does_not_move_while_it_fades() {
    let mut layout = one_hidden_full_width();
    let output = output(&layout, 1);
    let geo = |layout: &Layout<TestWindow>| {
        let mon = layout.monitor_for_output(&output).unwrap();
        mon.nuri_scratch_geo()
    };
    let full = geo(&layout);
    assert_eq!(full.loc, Point::from((0., 0.)));

    // From the start of the fade in, input goes to the shown scratchpad's window where it ends up.
    check_ops_on_layout(&mut layout, [Op::ToggleScratchpad(1), Op::Communicate(2)]);
    assert_eq!(anim(&layout, 1), (true, true, 0.));
    assert_eq!(geo(&layout), full);
    assert_eq!(under(&layout, 100., 100.), Some(2));

    check_ops_on_layout(&mut layout, [advance(50)]);
    let (_, animating, progress) = anim(&layout, 1);
    assert!(animating && 0. < progress && progress < 1., "{progress}");
    assert_eq!(geo(&layout), full);
    assert_eq!(under(&layout, 100., 100.), Some(2));

    check_ops_on_layout(&mut layout, [Op::CompleteAnimations]);
    assert_eq!(geo(&layout), full);
    assert_eq!(under(&layout, 100., 650.), Some(2));
}

#[test]
fn show_scale_and_alpha() {
    use approx::assert_abs_diff_eq;

    use crate::layout::scratchpad::{show_alpha, show_scale};

    // Hidden: invisible and a little larger; shown: in place.
    assert_abs_diff_eq!(show_scale(0.), 1.04, epsilon = 1e-9);
    assert_eq!(show_alpha(0.), 0.);
    assert_abs_diff_eq!(show_scale(0.5), 1.02, epsilon = 1e-9);
    assert_eq!(show_alpha(0.5), 0.5);
    assert_eq!(show_scale(1.), 1.);
    assert_eq!(show_alpha(1.), 1.);
    // A spring's overshoot past 1 keeps it opaque, and never smaller than the output (the faded
    // image is cropped to it).
    assert_eq!(show_alpha(1.1), 1.);
    assert_eq!(show_scale(1.1), 1.);
}

#[test]
fn backdrop_click_hides() {
    let mut layout = one_hidden_full_width();
    let output = output(&layout, 1);

    // Nothing shown: no backdrop.
    assert!(!layout.nuri_scratch_press_on_backdrop(&output, Point::from((1000., 300.))));

    show_sp1(&mut layout);
    // A click on the scratchpad's window is not a backdrop click.
    assert!(!layout.nuri_scratch_press_on_backdrop(&output, Point::from((100., 100.))));
    assert_eq!(shown(&layout), shown_on(1, 1));

    assert!(layout.nuri_scratch_press_on_backdrop(&output, Point::from((1000., 300.))));
    layout.verify_invariants();
    assert_eq!(shown(&layout), []);
    assert_eq!(focus_id(&layout), Some(1));
}

#[test]
fn show_and_hide_animations_complete() {
    let mut layout = one_hidden();
    check_ops_on_layout(&mut layout, [Op::ToggleScratchpad(1)]);
    assert_eq!(anim(&layout, 1), (true, true, 0.));
    assert!(layout.are_animations_ongoing(None));
    // Pointer focus is not refreshed during the fade, like during a workspace switch.
    let output = output(&layout, 1);
    assert!(layout.monitor_for_output(&output).unwrap().are_transitions_ongoing());

    check_ops_on_layout(&mut layout, [advance(50)]);
    let (_, animating, progress) = anim(&layout, 1);
    assert!(animating);
    assert!(0. < progress && progress < 1., "{progress}");

    check_ops_on_layout(&mut layout, [advance(10_000), Op::Communicate(2), advance(10_000)]);
    assert_eq!(anim(&layout, 1), (true, false, 1.));
    assert!(!layout.are_animations_ongoing(None));

    check_ops_on_layout(&mut layout, [Op::ToggleScratchpad(1)]);
    assert_eq!(anim(&layout, 1), (false, true, 1.));
    assert!(layout.are_animations_ongoing(None));
    check_ops_on_layout(&mut layout, [advance(10_000)]);
    assert_eq!(anim(&layout, 1), (false, false, 0.));
    assert!(!layout.are_animations_ongoing(None));
}

#[test]
fn toggle_mid_animation_reverses_from_where_it_is() {
    let mut layout = one_hidden();
    check_ops_on_layout(&mut layout, [Op::ToggleScratchpad(1), advance(30)]);
    let (_, _, at) = anim(&layout, 1);
    assert!(0. < at && at < 1., "{at}");

    // Hiding starts from the current position, without a jump.
    check_ops_on_layout(&mut layout, [Op::ToggleScratchpad(1)]);
    assert_eq!(anim(&layout, 1), (false, true, at));
    check_ops_on_layout(&mut layout, [advance(16)]);
    let (_, _, later) = anim(&layout, 1);
    assert!(later < at, "{later} < {at}");

    // And showing again turns back up.
    check_ops_on_layout(&mut layout, [Op::ToggleScratchpad(1)]);
    assert_eq!(anim(&layout, 1), (true, true, later));
    check_ops_on_layout(&mut layout, [advance(10_000)]);
    assert_eq!(anim(&layout, 1), (true, false, 1.));
}

#[test]
fn animations_off_show_at_once() {
    let mut options = Options::default();
    options.animations.scratchpad_open_close.0.off = true;
    let mut layout = check_ops_with_options(
        options,
        [
            Op::AddOutput(1),
            add(1),
            add(2),
            to_scratch(Some(2), 1, false),
            Op::ToggleScratchpad(1),
            advance(0),
        ],
    );
    assert_eq!(anim(&layout, 1), (true, false, 1.));
    assert!(!layout.are_animations_ongoing(None));

    check_ops_on_layout(&mut layout, [Op::ToggleScratchpad(1), advance(0)]);
    assert_eq!(anim(&layout, 1), (false, false, 0.));
}

#[test]
fn overview_hides_without_the_animation() {
    let mut layout = one_hidden();
    show_sp1(&mut layout);
    check_ops_on_layout(&mut layout, [Op::ToggleOverview]);
    assert_eq!(anim(&layout, 1), (false, false, 0.));
}

#[test]
fn output_removal_during_the_show_animation() {
    let mut layout = one_hidden();
    check_ops_on_layout(
        &mut layout,
        [
            Op::AddOutput(2),
            Op::FocusOutput(2),
            Op::ToggleScratchpad(1),
            advance(30),
        ],
    );
    assert_eq!(anim(&layout, 1).1, true);

    check_ops_on_layout(&mut layout, [Op::RemoveOutput(2), Op::Refresh { is_active: true }]);
    assert_eq!(anim(&layout, 1), (false, false, 0.));

    check_ops_on_layout(&mut layout, [Op::ToggleScratchpad(1), Op::CompleteAnimations]);
    assert_eq!(shown(&layout), shown_on(1, 1));

    // And every output gone in the middle of a fade.
    check_ops_on_layout(
        &mut layout,
        [Op::ToggleScratchpad(1), advance(30), Op::RemoveOutput(1)],
    );
    assert_eq!(in_scratch(&layout, 2), sp(1));
}

#[test]
fn new_window_is_configured_for_the_shown_scratchpad() {
    let mut layout = one_hidden();
    let output = output(&layout, 1);
    let ws_id = |layout: &Layout<TestWindow>| {
        let mon = layout.monitor_for_output(&output).unwrap();
        mon.nuri_active_workspace_ref().id()
    };
    let normal_id = layout.active_workspace().unwrap().id();
    assert_eq!(ws_id(&layout), normal_id);

    check_ops_on_layout(&mut layout, [Op::ToggleScratchpad(1)]);
    let sp_id = layout.nuri_scratch_workspace("sp1").unwrap().id();
    assert_eq!(ws_id(&layout), sp_id);

    // The window then opens where it was configured for.
    check_ops_on_layout(&mut layout, [add(3)]);
    assert_eq!(in_scratch(&layout, 3), sp(1));

    check_ops_on_layout(&mut layout, [Op::ToggleScratchpad(1)]);
    assert_eq!(ws_id(&layout), normal_id);
}

fn drag(window: usize, from: (f64, f64), to: (f64, f64)) -> [Op; 3] {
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
            output_idx: 1,
            px: to.0,
            py: to.1,
        },
        Op::Refresh { is_active: true },
    ]
}

#[test]
fn drag_inside_a_shown_scratchpad() {
    let mut layout = one_hidden_full_width();
    show_sp1(&mut layout);
    check_ops_on_layout(&mut layout, [add(3), Op::Communicate(3), Op::CompleteAnimations]);
    let columns = |layout: &Layout<TestWindow>| -> Vec<Vec<usize>> {
        let ws = layout.nuri_scratch_workspace("sp1").unwrap();
        ws.scrolling()
            .columns()
            .map(|col| col.tiles().map(|(tile, _)| tile.window().0.id).collect())
            .collect()
    };
    assert_eq!(columns(&layout), [vec![2], vec![3]]);

    // A press on a window of the shown scratchpad starts a move, and refresh copes with it.
    let window_3 = under(&layout, 1000., 300.);
    assert_eq!(window_3, Some(3));
    check_ops_on_layout(&mut layout, drag(3, (1000., 300.), (300., 600.)));
    assert!(matches!(
        layout.interactive_move,
        Some(InteractiveMoveState::Moving(_))
    ));
    // The insert hint is in the scratchpad (computed with the render elements, whose insert
    // hint code must find the scratchpad's workspace).
    layout.update_render_elements(None);
    let sp_id = layout.nuri_scratch_workspace("sp1").unwrap().id();
    let mon = layout.monitors().next().unwrap();
    assert_eq!(
        mon.insert_hint.as_ref().map(|hint| hint.workspace),
        Some(InsertWorkspace::Existing(sp_id))
    );
    assert!(mon.nuri_scratch_insert_hint_is_placed());

    // Dropped into window 2's column, in the scratchpad.
    check_ops_on_layout(
        &mut layout,
        [
            Op::InteractiveMoveEnd { window: 3 },
            Op::Refresh { is_active: true },
        ],
    );
    assert!(layout.interactive_move.is_none());
    assert_eq!(in_scratch(&layout, 3), sp(1));
    assert_eq!(columns(&layout), [vec![2, 3]]);
    assert_eq!(shown(&layout), shown_on(1, 1));
    assert_eq!(focus_id(&layout), Some(3));
    assert_eq!(on_workspaces(&layout), [1]);
}

#[test]
fn dragging_the_only_window_keeps_the_scratchpad_shown() {
    let mut layout = one_hidden_full_width();
    show_sp1(&mut layout);
    check_ops_on_layout(&mut layout, drag(2, (100., 100.), (900., 400.)));
    assert!(layout.nuri_scratch_workspace("sp1").unwrap().windows().next().is_none());
    // Empty while the window is dragged, but not auto-hidden.
    check_ops_on_layout(&mut layout, [Op::Refresh { is_active: true }]);
    assert_eq!(shown(&layout), shown_on(1, 1));

    check_ops_on_layout(
        &mut layout,
        [
            Op::InteractiveMoveEnd { window: 2 },
            Op::Refresh { is_active: true },
        ],
    );
    assert_eq!(in_scratch(&layout, 2), sp(1));
    assert_eq!(shown(&layout), shown_on(1, 1));
    assert_eq!(on_workspaces(&layout), [1]);
}

#[test]
fn drag_whose_scratchpad_hides_drops_on_the_workspace() {
    let mut layout = one_hidden_full_width();
    show_sp1(&mut layout);
    check_ops_on_layout(&mut layout, drag(2, (100., 100.), (900., 400.)));
    check_ops_on_layout(
        &mut layout,
        [
            Op::ToggleScratchpad(1),
            Op::InteractiveMoveEnd { window: 2 },
            Op::Refresh { is_active: true },
        ],
    );
    assert_eq!(in_scratch(&layout, 2), None);
    assert_eq!(on_workspaces(&layout), [1, 2]);
}

#[test]
fn crash_refresh_and_close_while_a_move_starts_in_a_scratchpad() {
    let mut layout = one_hidden_full_width();
    show_sp1(&mut layout);
    check_ops_on_layout(
        &mut layout,
        [
            Op::InteractiveMoveBegin {
                window: 2,
                output_idx: 1,
                px: 100.,
                py: 100.,
            },
            Op::Refresh { is_active: true },
        ],
    );
    assert!(matches!(
        layout.interactive_move,
        Some(InteractiveMoveState::Starting { .. })
    ));

    check_ops_on_layout(&mut layout, [Op::CloseWindow(2), Op::Refresh { is_active: true }]);
    assert!(layout.interactive_move.is_none());
}

#[test]
fn view_offset_gesture_scrolls_the_shown_scratchpad() {
    let mut layout = one_hidden();
    show_sp1(&mut layout);
    check_ops_on_layout(
        &mut layout,
        [
            add(3),
            add(4),
            Op::Communicate(3),
            Op::Communicate(4),
            Op::CompleteAnimations,
        ],
    );
    let normal_pos = layout.active_workspace().unwrap().scrolling().view_pos();
    let scratch_pos = |layout: &Layout<TestWindow>| {
        let ws = layout.nuri_scratch_workspace("sp1").unwrap();
        ws.scrolling().view_pos()
    };
    let before = scratch_pos(&layout);

    // The touchpad gesture names the active workspace underneath.
    check_ops_on_layout(
        &mut layout,
        [
            Op::ViewOffsetGestureBegin {
                output_idx: 1,
                workspace_idx: Some(0),
                is_touchpad: true,
            },
            Op::ViewOffsetGestureUpdate {
                delta: -300.,
                timestamp: Duration::from_millis(10),
                is_touchpad: true,
            },
            // The gesture survives a refresh.
            Op::Refresh { is_active: true },
            Op::ViewOffsetGestureUpdate {
                delta: -300.,
                timestamp: Duration::from_millis(20),
                is_touchpad: true,
            },
        ],
    );
    assert_ne!(scratch_pos(&layout), before);
    assert_eq!(layout.active_workspace().unwrap().scrolling().view_pos(), normal_pos);

    check_ops_on_layout(
        &mut layout,
        [Op::ViewOffsetGestureEnd {
            is_touchpad: Some(true),
        }],
    );
}

#[test]
fn fullscreen_in_a_scratchpad_goes_above_the_top_layer_when_still() {
    let mut layout = one_hidden();
    let output = output(&layout, 1);
    let above = |layout: &Layout<TestWindow>| {
        let mon = layout.monitor_for_output(&output).unwrap();
        mon.fullscreen_window_above_top_layer().map(|win| win.0.id)
    };

    // A fullscreen window underneath stays below the bar while a scratchpad is shown.
    check_ops_on_layout(
        &mut layout,
        [Op::FullscreenWindow(1), Op::Communicate(1), Op::CompleteAnimations],
    );
    assert_eq!(above(&layout), Some(1));
    show_sp1(&mut layout);
    assert_eq!(above(&layout), None);

    // The scratchpad's own fullscreen window goes above, once the fade is over.
    check_ops_on_layout(
        &mut layout,
        [Op::FullscreenWindow(2), Op::Communicate(2), Op::CompleteAnimations],
    );
    assert_eq!(above(&layout), Some(2));
    check_ops_on_layout(&mut layout, [Op::ToggleScratchpad(1)]);
    assert_eq!(above(&layout), None);
    check_ops_on_layout(&mut layout, [Op::CompleteAnimations]);
    assert_eq!(above(&layout), Some(1));
}

#[test]
fn active_window_rectangle_is_the_scratchpad_window() {
    let mut layout = one_hidden_full_width();
    let output = output(&layout, 1);
    let rect = |layout: &Layout<TestWindow>| {
        let mon = layout.monitor_for_output(&output).unwrap();
        mon.active_window_visual_rectangle().unwrap()
    };
    let full = rect(&layout);
    show_sp1(&mut layout);
    let half = rect(&layout);
    assert!(half.size.w < full.size.w / 2. + 1., "{half:?} {full:?}");
}

#[test]
fn switching_scratchpads_fades_one_out_and_the_other_in() {
    let mut layout = one_hidden();
    check_ops_on_layout(&mut layout, [add(3), to_scratch(Some(3), 2, false)]);
    show_sp1(&mut layout);

    check_ops_on_layout(&mut layout, [Op::ToggleScratchpad(2)]);
    assert_eq!(shown(&layout), shown_on(1, 2));
    assert_eq!(anim(&layout, 1), (false, true, 1.));
    assert_eq!(anim(&layout, 2), (true, true, 0.));
    assert_eq!(focus_id(&layout), Some(3));

    check_ops_on_layout(&mut layout, [Op::CompleteAnimations]);
    assert_eq!(anim(&layout, 1), (false, false, 0.));
    assert_eq!(anim(&layout, 2), (true, false, 1.));
}

// move-window-to-scratchpad is a toggle: a window already in that scratchpad moves back out.

#[test]
fn move_out_with_others_remaining_keeps_the_scratchpad_shown() {
    let mut layout = one_hidden();
    check_ops_on_layout(&mut layout, [Op::ToggleScratchpad(1), add(3)]);
    assert_eq!(in_scratch(&layout, 3), sp(1));
    assert_eq!(focus_id(&layout), Some(3));

    check_ops_on_layout(&mut layout, [to_scratch(None, 1, true)]);
    assert_eq!(in_scratch(&layout, 3), None);
    // Onto the workspace under the overlay.
    assert_eq!(ws_of(&layout, 3), at(1, 0));
    assert_eq!(shown(&layout), shown_on(1, 1));
    assert_eq!(focus_id(&layout), Some(2));
}

#[test]
fn move_out_of_the_last_window_hides_and_focuses_it() {
    let mut layout = one_hidden();
    show_sp1(&mut layout);
    assert_eq!(focus_id(&layout), Some(2));

    check_ops_on_layout(&mut layout, [to_scratch(None, 1, true)]);
    assert_eq!(in_scratch(&layout, 2), None);
    assert_eq!(ws_of(&layout, 2), at(1, 0));
    assert_eq!(shown(&layout), []);
    // Hides with the animation.
    assert_eq!(anim(&layout, 1), (false, true, 1.));
    assert_eq!(focus_id(&layout), Some(2));
}

#[test]
fn move_out_without_focus() {
    let mut layout = one_hidden();
    show_sp1(&mut layout);

    check_ops_on_layout(&mut layout, [to_scratch(None, 1, false)]);
    assert_eq!(ws_of(&layout, 2), at(1, 0));
    // Left empty, it hides; the moved window does not take the focus.
    assert_eq!(shown(&layout), []);
    assert_eq!(focus_id(&layout), Some(1));
}

#[test]
fn move_out_by_id_from_a_hidden_scratchpad() {
    let mut layout = one_hidden();
    check_ops_on_layout(&mut layout, [add(3), to_scratch(Some(3), 1, false)]);
    assert_eq!(focus_id(&layout), Some(1));

    check_ops_on_layout(&mut layout, [to_scratch(Some(2), 1, true)]);
    assert_eq!(in_scratch(&layout, 2), None);
    assert_eq!(ws_of(&layout, 2), at(1, 0));
    assert_eq!(in_scratch(&layout, 3), sp(1));
    // It was not focused: nothing else changes.
    assert_eq!(shown(&layout), []);
    assert_eq!(focus_id(&layout), Some(1));
}

#[test]
fn move_to_another_scratchpad_is_not_a_toggle() {
    let mut layout = one_hidden();
    check_ops_on_layout(&mut layout, [to_scratch(Some(2), 2, false)]);
    assert_eq!(in_scratch(&layout, 2), sp(2));
    check_ops_on_layout(&mut layout, [to_scratch(Some(1), 2, false)]);
    assert_eq!(in_scratch(&layout, 1), sp(2));
}

#[test]
fn move_out_while_the_scratchpad_fades_in() {
    let mut layout = one_hidden();
    check_ops_on_layout(&mut layout, [Op::ToggleScratchpad(1), advance(50)]);
    let (shown_now, animating, _) = anim(&layout, 1);
    assert!(shown_now && animating);

    check_ops_on_layout(&mut layout, [to_scratch(None, 1, true)]);
    assert_eq!(ws_of(&layout, 2), at(1, 0));
    assert_eq!(shown(&layout), []);
    assert_eq!(focus_id(&layout), Some(2));

    check_ops_on_layout(&mut layout, [Op::CompleteAnimations]);
    assert_eq!(anim(&layout, 1), (false, false, 0.));
}

#[test]
fn move_out_without_outputs_does_nothing() {
    let mut layout = one_hidden();
    check_ops_on_layout(&mut layout, [Op::RemoveOutput(1)]);
    assert_eq!(in_scratch(&layout, 2), sp(1));

    check_ops_on_layout(&mut layout, [to_scratch(Some(2), 1, true)]);
    assert_eq!(in_scratch(&layout, 2), sp(1));
}

// Review fixes of 2026-12-11: the active workspace for callers outside the layout, the backdrop,
// input during the hide animation, the offscreen crop.

#[test]
fn active_workspace_accessors_with_a_shown_scratchpad() {
    let mut layout = one_hidden();
    let output = output(&layout, 1);
    let normal_id = layout.active_workspace().unwrap().id();
    assert_eq!(layout.nuri_focus_workspace().unwrap().id(), normal_id);
    assert!(!layout
        .monitor_for_output(&output)
        .unwrap()
        .nuri_scratch_is_shown());

    check_ops_on_layout(&mut layout, [Op::ToggleScratchpad(1)]);
    let sp_id = layout.nuri_scratch_workspace("sp1").unwrap().id();
    // IPC and accessibility keep the workspace underneath...
    assert_eq!(layout.active_workspace().unwrap().id(), normal_id);
    // ...while "the workspace of the focused window" is the scratchpad: focus-window-previous
    // with the workspace scope, set-dynamic-cast-window, and the Alt-Tab workspace scope.
    let ws = layout.nuri_focus_workspace().unwrap();
    assert_eq!(ws.id(), sp_id);
    assert!(ws.has_window(&2));
    assert!(!ws.has_window(&1));
    assert_eq!(ws.active_window().map(|win| win.0.id), Some(2));
    assert!(layout
        .monitor_for_output(&output)
        .unwrap()
        .nuri_scratch_is_shown());
}

#[test]
fn a_press_during_the_hide_animation_reaches_the_workspace_below() {
    let mut layout = one_hidden_full_width();
    show_sp1(&mut layout);
    assert_eq!(under(&layout, 100., 100.), Some(2));

    check_ops_on_layout(&mut layout, [Op::ToggleScratchpad(1), advance(50)]);
    // Still on screen, fading out...
    let (is_shown, animating, progress) = anim(&layout, 1);
    assert!(!is_shown && animating && progress > 0., "{progress}");
    // ...but no position hits its window any more, nor its backdrop.
    assert_eq!(under(&layout, 100., 100.), Some(1));
    let output = output(&layout, 1);
    assert!(!layout.nuri_scratch_press_on_backdrop(&output, Point::from((1000., 300.))));
    let mon = layout.monitor_for_output(&output).unwrap();
    assert!(!mon.nuri_scratch_is_backdrop_under(Point::from((1000., 300.))));
}

#[test]
fn the_backdrop_blocks_the_workspace_below_everywhere() {
    // Hover, scroll and clicks all hit-test through Monitor::window_under(): over the backdrop
    // none of them finds a window of the workspace below (they can still reach a bottom or
    // background layer surface, which the layout does not know about).
    let mut layout = one_hidden_full_width();
    show_sp1(&mut layout);
    let output = output(&layout, 1);
    for (x, y) in [(700., 10.), (1000., 300.), (1279., 719.), (700., 700.)] {
        assert_eq!(under(&layout, x, y), None, "{x} {y}");
        let mon = layout.monitor_for_output(&output).unwrap();
        assert!(mon.nuri_scratch_is_backdrop_under(Point::from((x, y))));
    }
}

#[test]
fn the_backdrop_and_the_offscreen_crop_cover_the_monitor() {
    let mut layout = one_hidden();
    reload_with(&mut layout, 1, band(1., 0.5, ScratchpadPosition::Top));
    check_ops_on_layout(&mut layout, [Op::ToggleScratchpad(1)]);
    layout.update_render_elements(None);

    let output = output(&layout, 1);
    let mon = layout.monitor_for_output(&output).unwrap();
    let backdrop = mon.nuri_scratchpads.backdrop();
    assert_eq!(backdrop.size(), Size::from((1280., 720.)));
    // The faded pass is cropped to the output in physical pixels, whatever is scrolled away.
    let crop = mon.nuri_scratch_offscreen_crop();
    assert_eq!(crop, Rectangle::from_size(Size::from((1280, 720))));

    check_ops_on_layout(&mut layout, [Op::SetOutputScale { id: 1, scale: 2. }]);
    layout.update_render_elements(None);
    let mon = layout.monitor_for_output(&output).unwrap();
    assert_eq!(
        mon.nuri_scratchpads.backdrop().size(),
        Size::from((640., 360.))
    );
    assert_eq!(
        mon.nuri_scratch_offscreen_crop(),
        Rectangle::from_size(Size::from((1280, 720)))
    );
}

#[test]
fn the_backdrop_alpha_is_per_scratchpad() {
    let mut layout = one_hidden();
    reload_with(&mut layout, 1, |config| {
        config.backdrop_color = Some(niri_config::Color::from_array_unpremul([0., 0., 0., 0.8]));
    });
    let output = output(&layout, 1);
    let alpha = |layout: &Layout<TestWindow>| {
        let mon = layout.monitor_for_output(&output).unwrap();
        mon.nuri_scratchpads.backdrop_alpha()
    };
    assert_eq!(alpha(&layout), 0.);

    check_ops_on_layout(
        &mut layout,
        [Op::ToggleScratchpad(1), Op::CompleteAnimations],
    );
    assert_eq!(alpha(&layout), 0.8);

    // The default for a scratchpad with no section.
    check_ops_on_layout(
        &mut layout,
        [add(3), to_scratch(Some(3), 2, true), Op::CompleteAnimations],
    );
    assert_eq!(shown(&layout), shown_on(1, 2));
    assert_eq!(alpha(&layout), 0.4);
}

// Per-scratchpad config: the reduced height (a Quake-style console), the layout override,
// pre-creation.

fn sp_ws<'a>(layout: &'a Layout<TestWindow>, name: &str) -> &'a Workspace<TestWindow> {
    layout.nuri_scratch_workspace(name).unwrap()
}

fn area(x: f64, y: f64, w: f64, h: f64) -> Rectangle<f64, Logical> {
    Rectangle::new(Point::from((x, y)), Size::from((w, h)))
}

/// `one_hidden_full_width()` with sp1 a console over the top half of the output.
fn console() -> Layout<TestWindow> {
    let mut layout = one_hidden_full_width();
    reload_with(&mut layout, 1, band(1., 0.5, ScratchpadPosition::Top));
    layout
}

#[test]
fn a_reduced_height_shrinks_only_the_working_area() {
    let mut layout = one_hidden();
    check_ops_on_layout(&mut layout, [Op::Communicate(2)]);
    let ws = sp_ws(&layout, "sp1");
    assert_eq!(ws.working_area(), area(0., 0., 1280., 720.));
    assert_eq!(window(&layout, 2).requested_size().unwrap().h, 688);

    reload_with(&mut layout, 1, band(1., 0.5, ScratchpadPosition::Top));
    check_ops_on_layout(&mut layout, [Op::Communicate(2)]);
    let ws = sp_ws(&layout, "sp1");
    // The view is still the output, drawn at its origin.
    assert_eq!(ws.view_size(), Size::from((1280., 720.)));
    assert_eq!(ws.working_area(), area(0., 0., 1280., 360.));
    // Its window is laid out in the band (16 px gaps).
    assert_eq!(window(&layout, 2).requested_size().unwrap().h, 328);
    // The workspace underneath keeps the whole output.
    let normal = layout.active_workspace().unwrap();
    assert_eq!(normal.working_area(), area(0., 0., 1280., 720.));
    assert_eq!(window(&layout, 1).requested_size().unwrap().h, 688);

    let output = output(&layout, 1);
    let geo = layout
        .monitor_for_output(&output)
        .unwrap()
        .nuri_scratch_geo();
    assert_eq!(geo, area(0., 0., 1280., 720.));
}

#[test]
fn a_reduced_height_survives_an_output_resize() {
    let mut layout = console();
    check_ops_on_layout(&mut layout, [Op::SetOutputScale { id: 1, scale: 2. }]);
    let ws = sp_ws(&layout, "sp1");
    assert_eq!(ws.view_size(), Size::from((640., 360.)));
    assert_eq!(ws.working_area(), area(0., 0., 640., 180.));

    // A scale where the share is not a whole number of logical pixels: the cut is rounded to
    // physical pixels (720 / 1.25 = 576 logical; 0.3 of it is 172.8 logical, 216 physical).
    reload_with(&mut layout, 1, band(1., 0.3, ScratchpadPosition::Top));
    check_ops_on_layout(&mut layout, [Op::SetOutputScale { id: 1, scale: 1.25 }]);
    let ws = sp_ws(&layout, "sp1");
    assert_eq!(ws.working_area(), area(0., 0., 1024., 216. / 1.25));
}

#[test]
fn a_reduced_height_follows_the_scratchpad_to_another_monitor() {
    let mut layout = console();
    check_ops_on_layout(
        &mut layout,
        [
            Op::AddOutput(2),
            Op::SetOutputScale { id: 2, scale: 2. },
            Op::FocusOutput(2),
            Op::ToggleScratchpad(1),
        ],
    );
    assert_eq!(shown(&layout), shown_on(2, 1));
    let ws = sp_ws(&layout, "sp1");
    assert_eq!(ws.view_size(), Size::from((640., 360.)));
    assert_eq!(ws.working_area(), area(0., 0., 640., 180.));

    // And through an output removal, back to the first monitor.
    check_ops_on_layout(&mut layout, [Op::RemoveOutput(2)]);
    let ws = sp_ws(&layout, "sp1");
    assert_eq!(ws.working_area(), area(0., 0., 1280., 360.));

    // Without outputs it waits; a new output gives it its band again.
    check_ops_on_layout(&mut layout, [Op::RemoveOutput(1), Op::AddOutput(3)]);
    let ws = sp_ws(&layout, "sp1");
    assert_eq!(ws.working_area(), area(0., 0., 1280., 360.));
}

#[test]
fn a_config_reload_changes_the_height_live_and_a_removed_section_keeps_the_windows() {
    let mut layout = console();
    reload_with(&mut layout, 1, band(1., 0.3, ScratchpadPosition::Top));
    check_ops_on_layout(&mut layout, [Op::Communicate(2)]);
    assert_eq!(
        sp_ws(&layout, "sp1").working_area(),
        area(0., 0., 1280., 216.)
    );
    assert_eq!(window(&layout, 2).requested_size().unwrap().h, 216 - 32);

    // The section is gone: the scratchpad stays, with its windows and the defaults.
    reload_scratchpads(&mut layout, Vec::new());
    layout.verify_invariants();
    check_ops_on_layout(&mut layout, [Op::Communicate(2)]);
    assert_eq!(in_scratch(&layout, 2), sp(1));
    assert_eq!(
        sp_ws(&layout, "sp1").working_area(),
        area(0., 0., 1280., 720.)
    );
    assert_eq!(window(&layout, 2).requested_size().unwrap().h, 688);
}

#[test]
fn a_new_window_in_a_console_gets_the_band_as_its_first_size() {
    let layout = console();
    let rules = ResolvedWindowRules::default();
    let limits = (Size::from((0, 0)), Size::from((0, 0)));
    let first_size = |ws: &Workspace<TestWindow>| {
        let width = ws.resolve_default_width(None, false);
        ws.new_window_size(width, None, false, &rules, limits)
    };
    let normal = first_size(layout.active_workspace().unwrap());
    let console = first_size(sp_ws(&layout, "sp1"));
    assert_eq!(normal.h, 688);
    assert_eq!(console.h, 328);
    assert_eq!(console.w, normal.w);
}

#[test]
fn a_click_below_the_band_of_a_console_dismisses_it() {
    let mut layout = console();
    check_ops_on_layout(
        &mut layout,
        [
            Op::ToggleScratchpad(1),
            Op::Communicate(2),
            Op::CompleteAnimations,
            Op::Refresh { is_active: true },
        ],
    );
    let output = output(&layout, 1);
    // Window 2 is in the top band; under the band there is only backdrop, over window 1.
    assert_eq!(under(&layout, 100., 100.), Some(2));
    assert_eq!(under(&layout, 100., 500.), None);
    assert!(!layout.nuri_scratch_press_on_backdrop(&output, Point::from((100., 100.))));
    assert!(layout.nuri_scratch_press_on_backdrop(&output, Point::from((100., 500.))));
    assert_eq!(shown(&layout), []);
    assert_eq!(under(&layout, 100., 500.), Some(1));
}

#[test]
fn fullscreen_in_a_console_fills_the_screen_and_maximize_the_band() {
    let mut layout = console();
    check_ops_on_layout(
        &mut layout,
        [
            Op::ToggleScratchpad(1),
            Op::MaximizeWindowToEdges { id: None },
            Op::Communicate(2),
        ],
    );
    let size = window(&layout, 2).requested_size().unwrap();
    assert_eq!((size.w, size.h), (1280, 360));

    check_ops_on_layout(&mut layout, [Op::FullscreenWindow(2), Op::Communicate(2)]);
    let size = window(&layout, 2).requested_size().unwrap();
    assert_eq!((size.w, size.h), (1280, 720));
}

fn parse(text: &str) -> niri_config::Config {
    niri_config::Config::parse_mem(text).unwrap()
}

const CONSOLE_CONFIG: &str = r#"
scratchpad "console" {
    height 0.5
    position "top"
    layout {
        always-center-single-column
        default-column-width { proportion 1.0; }
    }
}
"#;

#[test]
fn scratchpads_in_the_config_exist_hidden_from_the_start() {
    let config = parse(CONSOLE_CONFIG);
    let mut layout = Layout::<TestWindow>::new(Clock::with_time(Duration::ZERO), &config);
    layout.verify_invariants();
    // Before any output and any toggle.
    let state = |layout: &Layout<TestWindow>| layout.nuri_scratch_anim_state("console");
    assert_eq!(state(&layout), Some((false, false, 0.)));
    assert!(layout.nuri_scratch_workspace("other").is_none());

    check_ops_on_layout(&mut layout, [Op::AddOutput(1), add(1)]);
    assert_eq!(shown(&layout), []);
    assert_eq!(state(&layout), Some((false, false, 0.)));
    let ws = sp_ws(&layout, "console");
    assert!(!ws.has_windows());
    assert_eq!(ws.working_area(), area(0., 0., 1280., 360.));
    // The layout override, like a named workspace's.
    assert!(ws.options.layout.always_center_single_column);
    assert!(
        !layout
            .active_workspace()
            .unwrap()
            .options
            .layout
            .always_center_single_column
    );
    assert_eq!(
        ws.resolve_default_width(None, false),
        Some(niri_config::PresetSize::Proportion(1.))
    );
    // Not a workspace.
    assert_eq!(layout.workspaces().count(), 2);
}

#[test]
fn a_config_reload_creates_new_sections_and_updates_the_layout_override() {
    let mut layout = one_hidden();
    assert!(layout.nuri_scratch_workspace("console").is_none());

    let config = parse(CONSOLE_CONFIG);
    layout.update_config(&config);
    layout.verify_invariants();
    assert_eq!(shown(&layout), []);
    let ws = sp_ws(&layout, "console");
    assert_eq!(ws.working_area(), area(0., 0., 1280., 360.));
    assert!(ws.options.layout.always_center_single_column);
    // sp1 has no section: untouched, with its window.
    assert_eq!(in_scratch(&layout, 2), sp(1));
    assert_eq!(
        sp_ws(&layout, "sp1").working_area(),
        area(0., 0., 1280., 720.)
    );

    // Reload without the layout block and with another height.
    let config = parse(r#"scratchpad "console" { height 0.25; position "top"; }"#);
    layout.update_config(&config);
    layout.verify_invariants();
    let ws = sp_ws(&layout, "console");
    assert_eq!(ws.working_area(), area(0., 0., 1280., 180.));
    assert!(!ws.options.layout.always_center_single_column);
}

// The open-in-scratchpad window rule.

fn rule(name: &str) -> ResolvedWindowRules {
    ResolvedWindowRules {
        open_in_scratchpad: Some(name.to_owned()),
        ..Default::default()
    }
}

/// Maps window `id` as the compositor does for a window with the open-in-scratchpad rule.
fn open_by_rule(layout: &mut Layout<TestWindow>, id: usize, name: &str, activate: ActivateWindow) {
    let ws_id = layout.nuri_scratch_rule_target(&rule(name)).unwrap();
    let win = TestWindow::new(TestWindowParams::new(id));
    layout.add_window(
        win,
        AddWindowTarget::Workspace(ws_id),
        None,
        None,
        false,
        false,
        activate,
    );
    layout.verify_invariants();
}

#[test]
fn the_rule_opens_into_a_hidden_scratchpad_without_showing_it() {
    // Even a window that asks for focus (an activation token, open-focused true).
    for activate in [
        ActivateWindow::Yes,
        ActivateWindow::Smart,
        ActivateWindow::No,
    ] {
        let mut layout = one_hidden();
        open_by_rule(&mut layout, 3, "sp1", activate);
        assert_eq!(in_scratch(&layout, 3), sp(1));
        assert_eq!(shown(&layout), [], "{activate:?}");
        assert_eq!(focus_id(&layout), Some(1));
        assert_eq!(on_workspaces(&layout), [1]);
    }
}

#[test]
fn the_rule_opens_into_a_shown_scratchpad_which_stays_shown() {
    let mut layout = one_hidden();
    check_ops_on_layout(&mut layout, [Op::ToggleScratchpad(1)]);
    open_by_rule(&mut layout, 3, "sp1", ActivateWindow::Yes);
    assert_eq!(in_scratch(&layout, 3), sp(1));
    assert_eq!(shown(&layout), shown_on(1, 1));
    assert_eq!(focus_id(&layout), Some(3));

    // Another scratchpad is shown: the window goes into its own, hidden, one.
    open_by_rule(&mut layout, 4, "sp2", ActivateWindow::Yes);
    assert_eq!(in_scratch(&layout, 4), sp(2));
    assert_eq!(shown(&layout), shown_on(1, 1));
    assert_eq!(focus_id(&layout), Some(3));
}

#[test]
fn the_rule_with_a_scratchpad_that_was_never_toggled() {
    // Named only by a window rule: created with the config, so the first configure finds it.
    let config = parse(
        r#"
        scratchpad "console" { height 0.5; position "top"; }
        window-rule {
            match app-id="a"
            open-in-scratchpad "console"
        }
        window-rule {
            match app-id="b"
            open-in-scratchpad "notes"
        }
        "#,
    );
    let mut layout = Layout::<TestWindow>::new(Clock::with_time(Duration::ZERO), &config);
    check_ops_on_layout(&mut layout, [Op::AddOutput(1), add(1)]);
    assert_eq!(shown(&layout), []);

    let console = layout
        .nuri_scratch_rule_workspace(&rule("console"))
        .unwrap();
    assert_eq!(console.working_area(), area(0., 0., 1280., 360.));
    let notes = layout.nuri_scratch_rule_workspace(&rule("notes")).unwrap();
    assert_eq!(notes.working_area(), area(0., 0., 1280., 720.));
    // No rule, no scratchpad.
    assert!(layout
        .nuri_scratch_rule_workspace(&ResolvedWindowRules::default())
        .is_none());
    assert!(layout
        .nuri_scratch_rule_target(&ResolvedWindowRules::default())
        .is_none());

    open_by_rule(&mut layout, 2, "console", ActivateWindow::Yes);
    assert_eq!(
        layout.nuri_scratch_name_of_window(&2).as_deref(),
        Some("console")
    );
    assert_eq!(shown(&layout), []);
    check_ops_on_layout(&mut layout, [Op::Communicate(2)]);
    assert_eq!(window(&layout, 2).requested_size().unwrap().h, 328);

    // A rule added by a reload creates its scratchpad too; one mapped before the reload reaches
    // the layout creates it at map time.
    assert!(layout.nuri_scratch_rule_workspace(&rule("late")).is_none());
    open_by_rule(&mut layout, 3, "late", ActivateWindow::Yes);
    assert_eq!(
        layout.nuri_scratch_name_of_window(&3).as_deref(),
        Some("late")
    );
    let config = parse(r#"window-rule { open-in-scratchpad "later"; }"#);
    layout.update_config(&config);
    layout.verify_invariants();
    assert!(layout.nuri_scratch_rule_workspace(&rule("later")).is_some());
    assert_eq!(shown(&layout), []);
}

#[test]
fn a_dialog_of_a_scratchpad_window_opens_next_to_its_parent() {
    // The compositor targets the parent before any rule (AddWindowTarget::NextTo).
    let mut layout = one_hidden();
    check_ops_on_layout(
        &mut layout,
        [Op::AddWindowNextTo {
            params: TestWindowParams {
                parent_id: Some(2),
                ..TestWindowParams::new(3)
            },
            next_to_id: 2,
        }],
    );
    assert_eq!(in_scratch(&layout, 3), sp(1));
}

#[test]
fn crash_dnd_hold_over_a_scratch_window() {
    let mut layout = one_hidden_full_width();
    show_sp1(&mut layout);
    assert_eq!(under(&layout, 100., 300.), Some(2));

    // A drag-and-drop held still over a window of the shown scratchpad: upstream activates the
    // window under a hold by looking it up in the workspace list.
    check_ops_on_layout(
        &mut layout,
        [
            Op::DndUpdate {
                output_idx: 1,
                px: 300.,
                py: 300.,
            },
            advance(1000),
            advance(1000),
            advance(1000),
            Op::DndEnd,
        ],
    );
    assert_eq!(shown(&layout), shown_on(1, 1));
    assert_eq!(focus_id(&layout), Some(2));
}

#[test]
fn a_drag_at_the_edge_scrolls_the_shown_scratchpad() {
    // Two more columns on the workspace and in the scratchpad, so that both can scroll.
    let mut layout = one_hidden();
    check_ops_on_layout(
        &mut layout,
        [add(3), add(4), Op::FocusColumnFirst, Op::CompleteAnimations],
    );
    show_sp1(&mut layout);
    check_ops_on_layout(
        &mut layout,
        [add(5), add(6), Op::FocusColumnFirst, Op::CompleteAnimations],
    );
    let under_pos = |layout: &Layout<TestWindow>| {
        let mon = layout.monitors().next().unwrap();
        mon.active_workspace_ref().scrolling().view_pos()
    };
    let scratch_pos = |layout: &Layout<TestWindow>| {
        let ws = layout.nuri_scratch_workspace("sp1").unwrap();
        ws.scrolling().view_pos()
    };
    let (under_before, scratch_before) = (under_pos(&layout), scratch_pos(&layout));

    // Drag a window of the scratchpad to the right edge and keep it there.
    let id = under(&layout, 100., 300.).unwrap();
    check_ops_on_layout(&mut layout, drag(id, (100., 300.), (1275., 300.)));
    for _ in 0..5 {
        check_ops_on_layout(&mut layout, [advance(500), Op::Refresh { is_active: true }]);
    }

    assert_eq!(under_pos(&layout), under_before);
    assert!(scratch_pos(&layout) > scratch_before);
}

#[test]
fn the_move_grab_lookup_finds_a_window_of_the_shown_scratchpad() {
    // What `MoveGrab` (`src/input/move_grab.rs`) asks about the window it drags: whether it
    // floats, and the workspace index to give `view_offset_gesture_begin()`.
    let find = |layout: &Layout<TestWindow>| {
        layout.nuri_workspaces().find_map(|(mon, ws_idx, ws)| {
            let is_active_idx = mon.is_some_and(|mon| mon.active_workspace_idx() == ws_idx);
            ws.has_window(&2)
                .then(|| (is_active_idx, ws.is_floating(&2)))
        })
    };

    let mut layout = one_hidden();
    assert_eq!(find(&layout), None);
    assert!(layout.workspaces().all(|(_, _, ws)| !ws.has_window(&2)));

    show_sp1(&mut layout);
    assert_eq!(find(&layout), Some((true, false)));

    check_ops_on_layout(
        &mut layout,
        [Op::ToggleWindowFloating { id: Some(2) }, Op::Communicate(2)],
    );
    assert_eq!(find(&layout), Some((true, true)));
}

#[test]
fn a_dnd_hold_over_the_backdrop_hides() {
    let mut layout = one_hidden_full_width();
    show_sp1(&mut layout);
    assert_eq!(under(&layout, 1000., 300.), None);

    // Held over the backdrop, the hold's target is the workspace underneath, and upstream
    // activating that workspace hides the scratchpad.
    check_ops_on_layout(
        &mut layout,
        [
            Op::DndUpdate {
                output_idx: 1,
                px: 1000.,
                py: 300.,
            },
            advance(1000),
            advance(1000),
            advance(1000),
        ],
    );
    assert_eq!(shown(&layout), []);
    assert_eq!(under(&layout, 1000., 300.), Some(1));
    check_ops_on_layout(&mut layout, [Op::DndEnd]);
}

#[test]
fn a_drop_into_a_scratchpad_asks_the_ipc_for_the_whole_window_list() {
    let mut layout = one_hidden_full_width();
    show_sp1(&mut layout);
    assert!(!layout.nuri_scratch_take_ipc_resync());

    // Window 1 of the workspace is dragged (as from another monitor) and dropped on the monitor
    // showing the scratchpad. It had no workspace in IPC during the drag and has none now, so no
    // window event tells that it left its workspace: the layout says so, once.
    check_ops_on_layout(&mut layout, drag(1, (1000., 300.), (300., 600.)));
    assert!(!layout.nuri_scratch_take_ipc_resync());
    check_ops_on_layout(&mut layout, [Op::InteractiveMoveEnd { window: 1 }]);
    assert_eq!(in_scratch(&layout, 1), sp(1));
    assert!(layout.nuri_scratch_take_ipc_resync());
    assert!(!layout.nuri_scratch_take_ipc_resync());
}

// The second review round (2026-12-12).

/// `one_hidden()` with a second workspace (window 3) above the active one (window 1) and the
/// empty one below, so that the workspaces could scroll both ways.
fn one_hidden_three_workspaces() -> Layout<TestWindow> {
    let mut layout = one_hidden();
    check_ops_on_layout(
        &mut layout,
        [
            add(3),
            Op::MoveWindowToWorkspaceDown(false),
            Op::MoveWorkspaceDown,
            Op::CompleteAnimations,
        ],
    );
    let mon = layout.monitors().next().unwrap();
    assert_eq!(mon.workspaces.len(), 3);
    assert_eq!(mon.active_workspace_idx(), 1);
    assert_eq!(focus_id(&layout), Some(1));
    layout
}

fn workspace_idx(layout: &Layout<TestWindow>) -> (usize, f64) {
    let mon = layout.monitors().next().unwrap();
    (mon.active_workspace_idx(), mon.workspace_render_idx())
}

#[test]
fn a_window_drag_at_the_top_or_bottom_does_not_scroll_the_workspaces_under_a_scratchpad() {
    let mut layout = one_hidden_three_workspaces();
    show_sp1(&mut layout);
    let before = workspace_idx(&layout);

    check_ops_on_layout(&mut layout, drag(2, (100., 300.), (640., 10.)));
    for _ in 0..5 {
        check_ops_on_layout(&mut layout, [advance(200), Op::Refresh { is_active: true }]);
    }
    assert_eq!(workspace_idx(&layout), before);

    check_ops_on_layout(
        &mut layout,
        [Op::InteractiveMoveUpdate {
            window: 2,
            dx: 0.,
            dy: 700.,
            output_idx: 1,
            px: 640.,
            py: 710.,
        }],
    );
    for _ in 0..5 {
        check_ops_on_layout(&mut layout, [advance(200), Op::Refresh { is_active: true }]);
    }
    assert_eq!(workspace_idx(&layout), before);
    assert_eq!(shown(&layout), shown_on(1, 1));
    check_ops_on_layout(&mut layout, [Op::InteractiveMoveEnd { window: 2 }]);
}

#[test]
fn a_dnd_scroll_begun_in_the_overview_stops_when_a_scratchpad_is_shown() {
    // The vertical workspace scroll of a drag exists only in the overview, and showing a
    // scratchpad closes the overview; the scroll must not go on under the scratchpad until the
    // next refresh ends it.
    for py in [10., 710.] {
        let mut layout = one_hidden_three_workspaces();
        check_ops_on_layout(
            &mut layout,
            [
                Op::ToggleOverview,
                Op::CompleteAnimations,
                Op::DndUpdate {
                    output_idx: 1,
                    px: 640.,
                    py: 360.,
                },
                Op::Refresh { is_active: true },
                Op::ToggleScratchpad(1),
                Op::CompleteAnimations,
            ],
        );
        assert_eq!(shown(&layout), shown_on(1, 1));
        let before = workspace_idx(&layout);

        // Under the 750 ms of a drag-and-drop hold, which over the backdrop hides on purpose.
        check_ops_on_layout(
            &mut layout,
            [
                Op::DndUpdate {
                    output_idx: 1,
                    px: 640.,
                    py,
                },
                advance(100),
                advance(100),
                advance(100),
                advance(100),
                advance(100),
            ],
        );
        assert_eq!(workspace_idx(&layout), before, "{py}");
        check_ops_on_layout(&mut layout, [Op::Refresh { is_active: true }, advance(100)]);
        assert_eq!(workspace_idx(&layout), before, "{py}");
        assert_eq!(shown(&layout), shown_on(1, 1));
        check_ops_on_layout(&mut layout, [Op::DndEnd]);
    }
}

#[test]
fn a_dialog_of_a_window_in_a_hidden_scratchpad_never_shows_it() {
    // Even one that asks for focus (an activation token, open-focused true).
    for activate in [
        ActivateWindow::Yes,
        ActivateWindow::Smart,
        ActivateWindow::No,
    ] {
        let mut layout = one_hidden();
        let win = TestWindow::new(TestWindowParams {
            parent_id: Some(2),
            ..TestWindowParams::new(3)
        });
        layout.add_window(
            win,
            AddWindowTarget::NextTo(&2),
            None,
            None,
            false,
            false,
            activate,
        );
        layout.verify_invariants();
        assert_eq!(in_scratch(&layout, 3), sp(1));
        assert_eq!(shown(&layout), [], "{activate:?}");
        assert_eq!(focus_id(&layout), Some(1));
    }

    // Next to a parent in a shown scratchpad it opens there, focused.
    let mut layout = one_hidden();
    check_ops_on_layout(&mut layout, [Op::ToggleScratchpad(1)]);
    let win = TestWindow::new(TestWindowParams::new(3));
    layout.add_window(
        win,
        AddWindowTarget::NextTo(&2),
        None,
        None,
        false,
        false,
        ActivateWindow::Yes,
    );
    layout.verify_invariants();
    assert_eq!(shown(&layout), shown_on(1, 1));
    assert_eq!(focus_id(&layout), Some(3));
}

#[test]
fn auto_back_and_forth_to_the_current_workspace_only_hides() {
    // With a previous workspace: upstream would jump back to it.
    let mut layout = one_hidden_three_workspaces();
    check_ops_on_layout(
        &mut layout,
        [
            Op::FocusWorkspace(0),
            Op::FocusWorkspace(1),
            Op::CompleteAnimations,
        ],
    );
    show_sp1(&mut layout);
    check_ops_on_layout(&mut layout, [Op::FocusWorkspaceAutoBackAndForth(1)]);
    assert_eq!(shown(&layout), []);
    assert_eq!(workspace_idx(&layout).0, 1);
    assert_eq!(focus_id(&layout), Some(1));
    // Without a scratchpad it goes back and forth as upstream does.
    check_ops_on_layout(&mut layout, [Op::FocusWorkspaceAutoBackAndForth(1)]);
    assert_eq!(workspace_idx(&layout).0, 0);

    // Without a previous workspace: upstream would do nothing.
    let mut layout = one_hidden();
    show_sp1(&mut layout);
    check_ops_on_layout(&mut layout, [Op::FocusWorkspaceAutoBackAndForth(0)]);
    assert_eq!(shown(&layout), []);
    assert_eq!(workspace_idx(&layout).0, 0);
    assert_eq!(focus_id(&layout), Some(1));

    // Another workspace: a switch, which hides.
    let mut layout = one_hidden_three_workspaces();
    show_sp1(&mut layout);
    check_ops_on_layout(&mut layout, [Op::FocusWorkspaceAutoBackAndForth(0)]);
    assert_eq!(shown(&layout), []);
    assert_eq!(workspace_idx(&layout).0, 0);
}

#[test]
fn a_drag_inside_a_scratchpad_keeps_its_layout_override() {
    let mut layout = one_hidden_full_width();
    let part = niri_config::LayoutPart {
        gaps: Some(niri_config::FloatOrInt(40.)),
        ..Default::default()
    };
    reload_with(&mut layout, 1, |section| {
        section.layout = Some(niri_config::WorkspaceLayoutPart(part));
    });
    show_sp1(&mut layout);

    let override_of_the_move = |layout: &Layout<TestWindow>| {
        let Some(InteractiveMoveState::Moving(move_)) = &layout.interactive_move else {
            panic!("no window is being moved");
        };
        move_.workspace_config.as_ref().map(|(id, _)| *id)
    };
    let sp_id = layout.nuri_scratch_workspace("sp1").unwrap().id();

    check_ops_on_layout(&mut layout, drag(2, (100., 300.), (500., 500.)));
    assert_eq!(override_of_the_move(&layout), Some(sp_id));
    // The next motion, still over the scratchpad.
    check_ops_on_layout(
        &mut layout,
        [Op::InteractiveMoveUpdate {
            window: 2,
            dx: 10.,
            dy: 10.,
            output_idx: 1,
            px: 510.,
            py: 510.,
        }],
    );
    assert_eq!(override_of_the_move(&layout), Some(sp_id));
    check_ops_on_layout(&mut layout, [Op::InteractiveMoveEnd { window: 2 }]);
}

#[test]
fn a_scratchpad_emptied_while_hidden_stays_shown_when_toggled() {
    let mut layout = one_hidden();
    show_sp1(&mut layout);
    check_ops_on_layout(
        &mut layout,
        [
            // Hidden, having seen its window at a refresh.
            Op::ToggleScratchpad(1),
            Op::Refresh { is_active: true },
            // Its last window closes and it is shown before the next refresh.
            Op::CloseWindow(2),
            Op::ToggleScratchpad(1),
            Op::Refresh { is_active: true },
            Op::Refresh { is_active: true },
        ],
    );
    assert_eq!(shown(&layout), shown_on(1, 1));

    // The auto-hide still works for a window that leaves while it is shown.
    check_ops_on_layout(
        &mut layout,
        [
            add(4),
            Op::Refresh { is_active: true },
            Op::CloseWindow(4),
            Op::Refresh { is_active: true },
        ],
    );
    assert_eq!(shown(&layout), []);
}

#[test]
fn moving_out_of_a_scratchpad_stops_the_move_animation_of_the_tile() {
    let render_pos = |layout: &Layout<TestWindow>, id: usize| {
        let (_, _, ws) = (layout.workspaces())
            .find(|(_, _, ws)| ws.has_window(&id))
            .unwrap();
        let (_, pos, _) = (ws.tiles_with_render_positions())
            .find(|(tile, _, _)| tile.window().0.id == id)
            .unwrap();
        pos
    };
    let moves: [(&str, Op); 2] = [
        ("toggle", to_scratch(None, 1, true)),
        (
            "workspace",
            Op::MoveWindowToWorkspace {
                window_id: None,
                workspace_idx: 0,
            },
        ),
    ];

    for (name, op) in moves {
        // Two columns in the shown scratchpad; window 3 slides into the column of window 2.
        let mut layout = one_hidden();
        show_sp1(&mut layout);
        check_ops_on_layout(
            &mut layout,
            [
                add(3),
                Op::Communicate(3),
                Op::CompleteAnimations,
                Op::ConsumeOrExpelWindowLeft { id: None },
                advance(10),
            ],
        );
        assert_eq!(focus_id(&layout), Some(3));

        // Window 3 leaves for the workspace in the middle of that animation: it is placed as a
        // new window there and must not carry the slide of the scratchpad's columns along.
        check_ops_on_layout(&mut layout, [op]);
        assert_eq!(in_scratch(&layout, 3), None, "{name}");
        let pos = render_pos(&layout, 3);
        check_ops_on_layout(&mut layout, [Op::CompleteAnimations]);
        assert_eq!(pos, render_pos(&layout, 3), "{name}");
    }
}

// slide-from-top: a scratchpad (a drop-down console) that slides from above the screen instead
// of fading.

use crate::layout::scratchpad::ShowTransform;

/// How the scratchpads on screen on output 1 are drawn, topmost first.
fn transforms(layout: &Layout<TestWindow>) -> Vec<ShowTransform> {
    let output = output(layout, 1);
    let mon = layout.monitor_for_output(&output).unwrap();
    mon.nuri_scratchpads
        .visible()
        .map(|sp| mon.nuri_scratch_show_transform(&sp))
        .collect()
}

fn transform(layout: &Layout<TestWindow>) -> ShowTransform {
    let [transform] = transforms(layout)[..] else {
        panic!("{:?}", transforms(layout));
    };
    transform
}

/// A scratchpad drawn in place: shown and still.
const IN_PLACE: ShowTransform = ShowTransform {
    offset_y: 0.,
    alpha: 1.,
    scale: 1.,
};

fn slid(offset_y: f64) -> ShowTransform {
    ShowTransform {
        offset_y,
        ..IN_PLACE
    }
}

/// Whether the one scratchpad on screen on output 1 is drawn through its offscreen buffer (the
/// fade); otherwise it is drawn directly (still, or sliding).
fn fades(layout: &Layout<TestWindow>) -> bool {
    use crate::layout::scratchpad::ShowStyle;

    let output = output(layout, 1);
    let mon = layout.monitor_for_output(&output).unwrap();
    let styles: Vec<_> = mon.nuri_scratchpads.visible().map(|sp| sp.style).collect();
    let [style] = styles[..] else {
        panic!("{styles:?}");
    };
    matches!(style, ShowStyle::Fade(_))
}

#[test]
fn show_slide_offset_values() {
    use crate::layout::scratchpad::show_slide_offset;

    for distance in [360., 720.] {
        // Hidden: its whole distance above its place; shown: in place.
        assert_eq!(show_slide_offset(0., distance), -distance);
        assert_eq!(show_slide_offset(0.5, distance), -distance / 2.);
        assert_eq!(show_slide_offset(0.25, distance), -distance * 0.75);
        assert_eq!(show_slide_offset(1., distance), 0.);
        // A spring's overshoot never takes it below its place (a gap above it), nor further up
        // than hidden.
        assert_eq!(show_slide_offset(1.1, distance), 0.);
        assert_eq!(show_slide_offset(-0.1, distance), -distance);
    }
}

/// Runs the show and the hide of sp1, which slides over `distance`, and checks how it is drawn
/// at the start, in the middle and at the end of both.
fn check_slide(layout: &mut Layout<TestWindow>, distance: f64) {
    assert_eq!(transforms(layout), []);

    // Showing: from fully above the screen, opaque, at zoom 1, without the offscreen buffer.
    check_ops_on_layout(layout, [Op::ToggleScratchpad(1), Op::Communicate(2)]);
    assert_eq!(anim(layout, 1), (true, true, 0.));
    assert_eq!(transform(layout), slid(-distance));

    check_ops_on_layout(layout, [advance(50)]);
    let (_, animating, progress) = anim(layout, 1);
    assert!(animating && 0. < progress && progress < 1., "{progress}");
    let offset = (-distance * (1. - progress)).round();
    assert!(-distance < offset && offset < 0., "{offset}");
    assert_eq!(transform(layout), slid(offset));

    check_ops_on_layout(layout, [advance(10_000)]);
    assert_eq!(anim(layout, 1), (true, false, 1.));
    assert_eq!(transform(layout), IN_PLACE);
    assert!(!layout.are_animations_ongoing(None));

    // Hiding: the reverse.
    check_ops_on_layout(layout, [Op::ToggleScratchpad(1)]);
    assert_eq!(anim(layout, 1), (false, true, 1.));
    assert_eq!(transform(layout), IN_PLACE);

    check_ops_on_layout(layout, [advance(50)]);
    let (_, animating, progress) = anim(layout, 1);
    assert!(animating && 0. < progress && progress < 1., "{progress}");
    let offset = (-distance * (1. - progress)).round();
    assert!(-distance < offset && offset < 0., "{offset}");
    assert_eq!(transform(layout), slid(offset));

    // The last frame before it is gone.
    check_ops_on_layout(layout, [Op::ToggleScratchpad(1), Op::ToggleScratchpad(1)]);
    check_ops_on_layout(layout, [advance(10_000)]);
    assert_eq!(anim(layout, 1), (false, false, 0.));
    assert_eq!(transforms(layout), []);
    assert!(!layout.are_animations_ongoing(None));
}

#[test]
fn a_console_slides_from_the_top_over_its_band() {
    let mut layout = one_hidden_full_width();
    reload_with(&mut layout, 1, sliding(0.5, true));
    // The band is the top 360 px: that hides it fully.
    check_slide(&mut layout, 360.);
}

#[test]
fn a_full_height_scratchpad_slides_over_the_whole_output() {
    let mut layout = one_hidden_full_width();
    reload_with(&mut layout, 1, sliding(1., true));
    check_slide(&mut layout, 720.);
}

#[test]
fn the_slide_offset_is_rounded_to_physical_pixels() {
    let mut layout = one_hidden_full_width();
    reload_with(&mut layout, 1, sliding(0.3, true));
    check_ops_on_layout(
        &mut layout,
        [
            Op::SetOutputScale { id: 1, scale: 1.25 },
            Op::Communicate(2),
            Op::ToggleScratchpad(1),
        ],
    );
    // 720 / 1.25 = 576 logical; 0.3 of it is 216 physical pixels (172.8 logical).
    assert_eq!(transform(&layout), slid(-216. / 1.25));

    check_ops_on_layout(&mut layout, [advance(50)]);
    let offset_px = transform(&layout).offset_y * 1.25;
    assert!(-216. < offset_px && offset_px < 0., "{offset_px}");
    approx::assert_abs_diff_eq!(offset_px, offset_px.round(), epsilon = 1e-9);
}

#[test]
fn without_the_flag_a_scratchpad_fades_and_does_not_move() {
    // No section, a console without the flag, and the flag set to false.
    for setup in 0..3 {
        let mut layout = one_hidden_full_width();
        match setup {
            0 => (),
            1 => reload_with(&mut layout, 1, band(1., 0.5, ScratchpadPosition::Top)),
            _ => reload_with(&mut layout, 1, sliding(0.5, false)),
        }

        check_ops_on_layout(&mut layout, [Op::ToggleScratchpad(1), Op::Communicate(2)]);
        let faded = |alpha: f32, scale: f64| ShowTransform {
            offset_y: 0.,
            alpha,
            scale,
        };
        assert_eq!(transform(&layout), faded(0., 1.04), "{setup}");
        assert!(fades(&layout), "{setup}");

        check_ops_on_layout(&mut layout, [advance(50)]);
        let (_, _, progress) = anim(&layout, 1);
        assert!(0. < progress && progress < 1., "{progress}");
        let expected = faded(progress as f32, 1. + 0.04 * (1. - progress));
        let actual = transform(&layout);
        assert_eq!(actual.offset_y, 0.);
        assert!(fades(&layout));
        assert_eq!(actual.alpha, expected.alpha);
        approx::assert_abs_diff_eq!(actual.scale, expected.scale, epsilon = 1e-9);

        check_ops_on_layout(&mut layout, [advance(10_000)]);
        assert_eq!(transform(&layout), IN_PLACE, "{setup}");
        assert!(!fades(&layout), "{setup}");

        check_ops_on_layout(&mut layout, [Op::ToggleScratchpad(1), advance(50)]);
        let actual = transform(&layout);
        assert!(fades(&layout) && actual.offset_y == 0. && actual.alpha < 1.);
    }
}

#[test]
fn the_backdrop_fades_while_the_console_slides() {
    let mut layout = one_hidden_full_width();
    reload_with(&mut layout, 1, sliding(0.5, true));
    let output = output(&layout, 1);
    let alpha = |layout: &Layout<TestWindow>| {
        let mon = layout.monitor_for_output(&output).unwrap();
        mon.nuri_scratchpads.backdrop_alpha()
    };

    check_ops_on_layout(&mut layout, [Op::ToggleScratchpad(1)]);
    assert_eq!(alpha(&layout), 0.);
    check_ops_on_layout(&mut layout, [advance(50)]);
    let (_, _, progress) = anim(&layout, 1);
    assert_eq!(alpha(&layout), progress as f32 * 0.4);
    check_ops_on_layout(&mut layout, [advance(10_000)]);
    assert_eq!(alpha(&layout), 0.4);
}

#[test]
fn a_reload_turns_the_slide_on_and_off_and_a_removed_section_turns_it_off() {
    let mut layout = one_hidden_full_width();
    reload_with(&mut layout, 1, sliding(0.5, true));

    // Off in the middle of the show animation: it goes on as a fade from the same progress.
    check_ops_on_layout(&mut layout, [Op::ToggleScratchpad(1), advance(50)]);
    let state = anim(&layout, 1);
    assert!(transform(&layout).offset_y < 0.);
    reload_with(&mut layout, 1, sliding(0.5, false));
    assert_eq!(anim(&layout, 1), state);
    let actual = transform(&layout);
    assert!(fades(&layout) && actual.offset_y == 0. && actual.alpha == state.2 as f32);

    // And on again.
    reload_with(&mut layout, 1, sliding(0.5, true));
    assert_eq!(anim(&layout, 1), state);
    let actual = transform(&layout);
    assert!(!fades(&layout) && actual.offset_y < 0. && actual.alpha == 1.);
    assert_eq!(actual.scale, 1.);

    // Shown and still, the flag changes nothing.
    check_ops_on_layout(&mut layout, [advance(10_000)]);
    assert_eq!(transform(&layout), IN_PLACE);
    reload_with(&mut layout, 1, sliding(0.5, false));
    assert_eq!(transform(&layout), IN_PLACE);
    reload_with(&mut layout, 1, sliding(0.5, true));

    // The section is removed: back to the fade, at full height.
    reload_scratchpads(&mut layout, Vec::new());
    layout.verify_invariants();
    check_ops_on_layout(&mut layout, [Op::ToggleScratchpad(1)]);
    let actual = transform(&layout);
    assert!(fades(&layout) && actual.offset_y == 0.);
    assert_eq!(anim(&layout, 1).0, false);
}

#[test]
fn the_flag_comes_from_the_config_text_at_startup_and_on_reload() {
    let text = r#"scratchpad "sp1" { height 0.5; position "top"; slide-from-top; }"#;
    let mut layout = Layout::<TestWindow>::new(Clock::with_time(Duration::ZERO), &parse(text));
    check_ops_on_layout(
        &mut layout,
        [Op::AddOutput(1), add(1), Op::ToggleScratchpad(1)],
    );
    assert_eq!(transform(&layout), slid(-360.));

    // Reloaded without the flag, in the middle of the slide.
    layout.update_config(&parse(r#"scratchpad "sp1" { height 0.5; position "top"; }"#));
    assert!(fades(&layout));
    layout.update_config(&parse(text));
    assert_eq!(transform(&layout), slid(-360.));
}

#[test]
fn hit_testing_follows_the_console_while_it_slides_in() {
    let mut layout = one_hidden_full_width();
    reload_with(&mut layout, 1, sliding(0.5, true));
    let output = output(&layout, 1);
    let geo = |layout: &Layout<TestWindow>| {
        let mon = layout.monitor_for_output(&output).unwrap();
        mon.nuri_scratch_geo()
    };
    let backdrop = |layout: &Layout<TestWindow>, y: f64| {
        let mon = layout.monitor_for_output(&output).unwrap();
        mon.nuri_scratch_is_backdrop_under(Point::from((100., y)))
    };
    let edges = |layout: &Layout<TestWindow>, y: f64| {
        layout.resize_edges_under(&output, Point::from((100., y)))
    };
    let full = geo(&layout);

    // At the start it is all above the screen: everything is backdrop, and the workspace below
    // gets nothing.
    check_ops_on_layout(&mut layout, [Op::ToggleScratchpad(1), Op::Communicate(2)]);
    assert_eq!(transform(&layout), slid(-360.));
    assert_eq!(geo(&layout), full);
    for y in [1., 100., 300., 500.] {
        assert_eq!(under(&layout, 100., y), None);
        assert!(backdrop(&layout, y));
        assert!(edges(&layout, y).is_none());
    }

    // In the middle: window 2 (16 to 344 in the band) is hit where it is drawn.
    check_ops_on_layout(&mut layout, [advance(50)]);
    let offset = transform(&layout).offset_y;
    assert!(-340. < offset && offset < -20., "{offset}");
    let bottom = 344. + offset;
    assert_eq!(under(&layout, 100., bottom - 2.), Some(2));
    assert!(!backdrop(&layout, bottom - 2.));
    assert!(edges(&layout, bottom - 2.).is_some());
    assert_eq!(under(&layout, 100., bottom + 2.), None);
    assert!(backdrop(&layout, bottom + 2.));
    assert!(edges(&layout, bottom + 2.).is_none());
    // The geometry for the insert hint and drops is still its place.
    assert_eq!(geo(&layout), full);

    // In place.
    check_ops_on_layout(&mut layout, [advance(10_000)]);
    assert_eq!(under(&layout, 100., 342.), Some(2));
    assert_eq!(under(&layout, 100., 346.), None);
}

#[test]
fn a_click_while_the_console_slides_out_goes_to_the_workspace_below() {
    let mut layout = one_hidden_full_width();
    reload_with(&mut layout, 1, sliding(0.5, true));
    show_sp1(&mut layout);
    assert_eq!(under(&layout, 100., 100.), Some(2));

    // From the first frame of the hide, and while it is still mostly on screen.
    check_ops_on_layout(&mut layout, [Op::ToggleScratchpad(1)]);
    assert_eq!(transform(&layout), IN_PLACE);
    assert_eq!(under(&layout, 100., 100.), Some(1));
    check_ops_on_layout(&mut layout, [advance(30)]);
    let offset = transform(&layout).offset_y;
    assert!(-360. < offset && offset < 0., "{offset}");
    for y in [20., 100., 300., 500.] {
        assert_eq!(under(&layout, 100., y), Some(1));
    }
    let output = output(&layout, 1);
    let mon = layout.monitor_for_output(&output).unwrap();
    assert!(!mon.nuri_scratch_is_backdrop_under(Point::from((100., 100.))));
}

#[test]
fn the_slide_covers_a_window_that_reaches_below_the_band() {
    // An ordinary console travels its band.
    let mut layout = one_hidden_full_width();
    reload_with(&mut layout, 1, sliding(0.5, true));
    check_ops_on_layout(&mut layout, [Op::ToggleScratchpad(1)]);
    assert_eq!(transform(&layout), slid(-360.));

    // A fullscreen window in it covers the output: the whole height.
    check_ops_on_layout(
        &mut layout,
        [
            Op::CompleteAnimations,
            Op::FullscreenWindow(2),
            Op::Communicate(2),
            Op::CompleteAnimations,
            Op::ToggleScratchpad(1),
        ],
    );
    assert_eq!(transform(&layout), IN_PLACE);
    check_ops_on_layout(&mut layout, [Op::CompleteAnimations, Op::ToggleScratchpad(1)]);
    assert_eq!(transform(&layout), slid(-720.));
    // The hide travels the same.
    check_ops_on_layout(
        &mut layout,
        [Op::CompleteAnimations, Op::ToggleScratchpad(1), advance(10)],
    );
    let (_, _, progress) = anim(&layout, 1);
    assert_eq!(transform(&layout), slid((-720. * (1. - progress)).round()));
    check_ops_on_layout(
        &mut layout,
        [
            Op::CompleteAnimations,
            Op::FullscreenWindow(2),
            Op::Communicate(2),
            Op::CompleteAnimations,
        ],
    );

    // A floating window taller than the band: down to its bottom edge.
    check_ops_on_layout(
        &mut layout,
        [
            Op::ToggleWindowFloating { id: Some(2) },
            Op::SetWindowHeight {
                id: Some(2),
                change: SizeChange::SetFixed(500),
            },
            Op::Communicate(2),
            Op::CompleteAnimations,
        ],
    );
    let ws = sp_ws(&layout, "sp1");
    let (tile, pos, _) = ws.tiles_with_render_positions().next().unwrap();
    let bottom = pos.y + tile.tile_size().h;
    assert!(360. < bottom && bottom < 720., "{bottom}");
    check_ops_on_layout(&mut layout, [Op::ToggleScratchpad(1)]);
    // With the focus ring under it (4 px by default).
    assert_eq!(transform(&layout), slid(-(bottom + 4.)));

    // One that reaches below the screen: no further than the output's height.
    check_ops_on_layout(
        &mut layout,
        [
            Op::CompleteAnimations,
            Op::ToggleScratchpad(1),
            Op::CompleteAnimations,
            Op::SetWindowHeight {
                id: Some(2),
                change: SizeChange::SetFixed(2000),
            },
            Op::Communicate(2),
            Op::CompleteAnimations,
            Op::ToggleScratchpad(1),
        ],
    );
    assert_eq!(transform(&layout), slid(-720.));
}

#[test]
fn the_slide_distance_is_fixed_for_the_animation_and_a_reversal_keeps_it() {
    let mut layout = one_hidden_full_width();
    reload_with(&mut layout, 1, sliding(0.5, true));
    check_ops_on_layout(&mut layout, [Op::ToggleScratchpad(1), advance(30)]);
    let (_, _, progress) = anim(&layout, 1);
    let at = transform(&layout).offset_y;
    assert_eq!(at, (-360. * (1. - progress)).round());

    // A window that grows below the band during the slide does not move the console, and the
    // second toggle turns back from where it is on screen.
    check_ops_on_layout(&mut layout, [Op::FullscreenWindow(2), Op::Communicate(2)]);
    assert_eq!(transform(&layout).offset_y, at);
    check_ops_on_layout(&mut layout, [Op::ToggleScratchpad(1)]);
    assert_eq!(anim(&layout, 1), (false, true, progress));
    assert_eq!(transform(&layout).offset_y, at);
    check_ops_on_layout(&mut layout, [advance(16)]);
    let later = transform(&layout).offset_y;
    assert!(-360. <= later && later < at, "{later} < {at}");
}

#[test]
fn a_bouncy_spring_does_not_bring_the_console_back() {
    let mut options = Options::default();
    options.animations.scratchpad_open_close.0.kind =
        niri_config::animations::Kind::Spring(niri_config::animations::SpringParams {
            damping_ratio: 0.2,
            stiffness: 400,
            epsilon: 0.0001,
        });
    let mut layout = check_ops_with_options(
        options,
        [
            Op::AddOutput(1),
            add(1),
            add(2),
            to_scratch(Some(2), 1, false),
            Op::CompleteAnimations,
        ],
    );
    reload_with(&mut layout, 1, sliding(0.5, true));
    let output = output(&layout, 1);
    let alpha = |layout: &Layout<TestWindow>| {
        let mon = layout.monitor_for_output(&output).unwrap();
        mon.nuri_scratchpads.backdrop_alpha()
    };

    // Showing: it comes down without ever turning back, and the animation ends when it arrives,
    // long before the spring settles.
    check_ops_on_layout(&mut layout, [Op::ToggleScratchpad(1)]);
    let mut last = -360.;
    let mut last_alpha = 0.;
    let mut frames = 0;
    while anim(&layout, 1).1 {
        let offset = transform(&layout).offset_y;
        assert!(last <= offset && offset <= 0., "{last} <= {offset}");
        assert!(last_alpha <= alpha(&layout));
        last = offset;
        last_alpha = alpha(&layout);
        check_ops_on_layout(&mut layout, [advance(4)]);
        frames += 1;
        assert!(frames < 100, "the slide must end when it first arrives");
    }
    assert!(frames > 5, "{frames}");
    assert_eq!(anim(&layout, 1), (true, false, 1.));
    assert_eq!(transform(&layout), IN_PLACE);
    assert_eq!(alpha(&layout), 0.4);

    // Hiding: it goes up and is gone for good, with its backdrop.
    check_ops_on_layout(&mut layout, [Op::ToggleScratchpad(1)]);
    let mut last = 0.;
    let mut frames = 0;
    while anim(&layout, 1).1 {
        let offset = transform(&layout).offset_y;
        assert!(-360. <= offset && offset <= last, "{offset} <= {last}");
        last = offset;
        check_ops_on_layout(&mut layout, [advance(4)]);
        frames += 1;
        assert!(frames < 100, "the slide must end when it first arrives");
    }
    assert!(frames > 5, "{frames}");
    for _ in 0..200 {
        assert_eq!(transforms(&layout), []);
        assert_eq!(alpha(&layout), 0.);
        assert_eq!(anim(&layout, 1), (false, false, 0.));
        check_ops_on_layout(&mut layout, [advance(4)]);
    }
    // Nothing keeps the compositor redrawing once it is hidden.
    assert!(!layout.are_animations_ongoing(None));
}

#[test]
fn a_bouncy_spring_does_not_bring_a_faded_scratchpad_back_either() {
    let mut options = Options::default();
    options.animations.scratchpad_open_close.0.kind =
        niri_config::animations::Kind::Spring(niri_config::animations::SpringParams {
            damping_ratio: 0.2,
            stiffness: 400,
            epsilon: 0.0001,
        });
    let mut layout = check_ops_with_options(
        options,
        [
            Op::AddOutput(1),
            add(1),
            add(2),
            to_scratch(Some(2), 1, false),
            Op::CompleteAnimations,
        ],
    );

    // The fade ends when it first arrives too, in both directions: the progress never passes
    // its target and never turns back.
    for (shown, target) in [(true, 1.), (false, 0.)] {
        check_ops_on_layout(&mut layout, [Op::ToggleScratchpad(1)]);
        let mut last = 1. - target;
        let mut frames = 0;
        while anim(&layout, 1).1 {
            let (_, _, progress) = anim(&layout, 1);
            let (low, high) = if shown { (last, target) } else { (target, last) };
            assert!(low <= progress && progress <= high, "{low} <= {progress} <= {high}");
            assert!(fades(&layout));
            last = progress;
            check_ops_on_layout(&mut layout, [advance(4)]);
            frames += 1;
            assert!(frames < 100, "the fade must end when it first arrives");
        }
        assert!(frames > 5, "{frames}");
        assert_eq!(anim(&layout, 1), (shown, false, target));
    }
    assert_eq!(transforms(&layout), []);
    assert!(!layout.are_animations_ongoing(None));
}

// The reduced width: the band is narrowed and centred, like the height cuts it at the bottom.

/// `one_hidden_full_width()` with sp1 over the middle half of the output's width.
fn narrow() -> Layout<TestWindow> {
    let mut layout = one_hidden_full_width();
    reload_with(&mut layout, 1, band(0.5, 1., ScratchpadPosition::Top));
    layout
}

/// Where the tiles of sp1 are drawn, relative to the output, with their sizes.
fn sp1_tiles(layout: &Layout<TestWindow>) -> Vec<(usize, Rectangle<f64, Logical>)> {
    sp_ws(layout, "sp1")
        .tiles_with_render_positions()
        .map(|(tile, pos, _)| (tile.window().0.id, Rectangle::new(pos, tile.tile_size())))
        .collect()
}

#[test]
fn a_reduced_width_narrows_and_centres_only_the_working_area() {
    let mut layout = one_hidden();
    check_ops_on_layout(&mut layout, [Op::Communicate(2)]);
    assert_eq!(sp_ws(&layout, "sp1").working_area(), area(0., 0., 1280., 720.));
    let full = window(&layout, 2).requested_size().unwrap();

    reload_with(&mut layout, 1, band(0.5, 1., ScratchpadPosition::Top));
    check_ops_on_layout(&mut layout, [Op::Communicate(2), Op::CompleteAnimations]);
    let ws = sp_ws(&layout, "sp1");
    // The view is still the output, drawn at its origin.
    assert_eq!(ws.view_size(), Size::from((1280., 720.)));
    assert_eq!(ws.working_area(), area(320., 0., 640., 720.));
    // Its window is laid out in the band: a column of half the band (16 px gaps), at the
    // band's left edge.
    let size = window(&layout, 2).requested_size().unwrap();
    assert_eq!((size.w, size.h), ((640 - 16) / 2 - 16, 688));
    assert!(size.w < full.w);
    assert_eq!(sp1_tiles(&layout), [(2, area(336., 16., 296., 688.))]);
    // The workspace underneath keeps the whole output.
    let normal = layout.active_workspace().unwrap();
    assert_eq!(normal.working_area(), area(0., 0., 1280., 720.));

    let output = output(&layout, 1);
    let geo = layout
        .monitor_for_output(&output)
        .unwrap()
        .nuri_scratch_geo();
    assert_eq!(geo, area(0., 0., 1280., 720.));

    // With a height as well: the band is the top middle.
    reload_with(&mut layout, 1, band(0.5, 0.5, ScratchpadPosition::Top));
    assert_eq!(sp_ws(&layout, "sp1").working_area(), area(320., 0., 640., 360.));
}

#[test]
fn a_reduced_width_is_rounded_to_physical_pixels_and_survives_an_output_resize() {
    let mut layout = narrow();
    check_ops_on_layout(&mut layout, [Op::SetOutputScale { id: 1, scale: 2. }]);
    let ws = sp_ws(&layout, "sp1");
    assert_eq!(ws.view_size(), Size::from((640., 360.)));
    assert_eq!(ws.working_area(), area(160., 0., 320., 360.));

    // 1280 / 1.25 = 1024 logical; 0.33 of it is 337.92 logical, 422.4 physical: 422 pixels,
    // which leaves 858 pixels, 429 on each side.
    reload_with(&mut layout, 1, band(0.33, 1., ScratchpadPosition::Top));
    check_ops_on_layout(&mut layout, [Op::SetOutputScale { id: 1, scale: 1.25 }]);
    let ws = sp_ws(&layout, "sp1");
    assert_eq!(ws.working_area(), area(429. / 1.25, 0., 422. / 1.25, 576.));

    // An odd number of pixels left over: the left edge is still on a pixel.
    reload_with(&mut layout, 1, band(0.33, 1., ScratchpadPosition::Top));
    check_ops_on_layout(&mut layout, [Op::SetOutputScale { id: 1, scale: 1. }]);
    let ws = sp_ws(&layout, "sp1");
    // 0.33 of 1280 is 422.4: 422 pixels, 858 left over.
    assert_eq!(ws.working_area(), area(429., 0., 422., 720.));
    reload_with(&mut layout, 1, band(0.333, 1., ScratchpadPosition::Top));
    let ws = sp_ws(&layout, "sp1");
    // 426.24: 426 pixels, 854 left over.
    assert_eq!(ws.working_area(), area(427., 0., 426., 720.));
    reload_with(&mut layout, 1, band(0.3336, 1., ScratchpadPosition::Top));
    let ws = sp_ws(&layout, "sp1");
    // 427.008: 427 pixels, 853 left over, 426.5 on the left: rounded to a pixel.
    let area = ws.working_area();
    assert_eq!(area.size.w, 427.);
    assert_eq!(area.loc.x, area.loc.x.round());
    assert!((area.loc.x - 426.5).abs() <= 0.5);
}

#[test]
fn a_reduced_width_follows_the_scratchpad_to_another_monitor() {
    let mut layout = narrow();
    check_ops_on_layout(
        &mut layout,
        [
            Op::AddOutput(2),
            Op::SetOutputScale { id: 2, scale: 2. },
            Op::FocusOutput(2),
            Op::ToggleScratchpad(1),
        ],
    );
    assert_eq!(shown(&layout), shown_on(2, 1));
    assert_eq!(sp_ws(&layout, "sp1").working_area(), area(160., 0., 320., 360.));

    check_ops_on_layout(&mut layout, [Op::RemoveOutput(2)]);
    assert_eq!(sp_ws(&layout, "sp1").working_area(), area(320., 0., 640., 720.));

    // Without outputs it waits; a new output gives it its band again.
    check_ops_on_layout(&mut layout, [Op::RemoveOutput(1), Op::AddOutput(3)]);
    assert_eq!(sp_ws(&layout, "sp1").working_area(), area(320., 0., 640., 720.));
}

#[test]
fn a_config_reload_changes_the_width_live_and_a_removed_section_resets_it() {
    let mut layout = narrow();
    check_ops_on_layout(&mut layout, [Op::Communicate(2)]);
    assert_eq!(window(&layout, 2).requested_size().unwrap().w, 296);

    layout.update_config(&parse(r#"scratchpad "sp1" { width 0.25; height 0.5; position "top"; }"#));
    layout.verify_invariants();
    check_ops_on_layout(&mut layout, [Op::Communicate(2)]);
    assert_eq!(sp_ws(&layout, "sp1").working_area(), area(480., 0., 320., 360.));
    assert_eq!(window(&layout, 2).requested_size().unwrap().w, (320 - 16) / 2 - 16);

    // Only the height stays in the section: the width is back to the whole.
    layout.update_config(&parse(r#"scratchpad "sp1" { height 0.5; position "top"; }"#));
    layout.verify_invariants();
    assert_eq!(sp_ws(&layout, "sp1").working_area(), area(0., 0., 1280., 360.));

    layout.update_config(&parse(r#"scratchpad "sp1" { width 0.5; }"#));
    assert_eq!(sp_ws(&layout, "sp1").working_area(), area(320., 0., 640., 720.));

    // The section is gone: the scratchpad stays, with its windows and the defaults.
    reload_scratchpads(&mut layout, Vec::new());
    layout.verify_invariants();
    check_ops_on_layout(&mut layout, [Op::Communicate(2)]);
    assert_eq!(in_scratch(&layout, 2), sp(1));
    assert_eq!(sp_ws(&layout, "sp1").working_area(), area(0., 0., 1280., 720.));
    assert_eq!(window(&layout, 2).requested_size().unwrap().w, 616);
}

#[test]
fn a_new_window_in_a_narrow_scratchpad_gets_the_band_as_its_first_size() {
    let layout = narrow();
    let rules = ResolvedWindowRules::default();
    let limits = (Size::from((0, 0)), Size::from((0, 0)));
    let first_size = |ws: &Workspace<TestWindow>| {
        let width = ws.resolve_default_width(None, false);
        ws.new_window_size(width, None, false, &rules, limits)
    };
    let normal = first_size(layout.active_workspace().unwrap());
    let narrow = first_size(sp_ws(&layout, "sp1"));
    assert_eq!((normal.w, normal.h), (616, 688));
    assert_eq!((narrow.w, narrow.h), (296, 688));
}

#[test]
fn a_click_beside_the_band_of_a_narrow_scratchpad_dismisses_it() {
    let mut layout = narrow();
    check_ops_on_layout(
        &mut layout,
        [
            Op::ToggleScratchpad(1),
            Op::MaximizeColumn,
            Op::Communicate(2),
            Op::CompleteAnimations,
            Op::Refresh { is_active: true },
        ],
    );
    // Window 2 fills the band (320 to 960); left and right of it there is only backdrop, over
    // window 1.
    assert_eq!(sp1_tiles(&layout), [(2, area(336., 16., 608., 688.))]);
    assert_eq!(under(&layout, 640., 300.), Some(2));
    assert_eq!(under(&layout, 100., 300.), None);
    assert_eq!(under(&layout, 1200., 300.), None);

    let output = output(&layout, 1);
    assert!(!layout.nuri_scratch_press_on_backdrop(&output, Point::from((640., 300.))));
    assert_eq!(shown(&layout), shown_on(1, 1));
    assert!(layout.nuri_scratch_press_on_backdrop(&output, Point::from((1200., 300.))));
    assert_eq!(shown(&layout), []);
    assert_eq!(under(&layout, 1200., 300.), Some(1));

    check_ops_on_layout(&mut layout, [Op::ToggleScratchpad(1), Op::CompleteAnimations]);
    assert!(layout.nuri_scratch_press_on_backdrop(&output, Point::from((100., 300.))));
    assert_eq!(shown(&layout), []);
}

#[test]
fn the_band_is_not_a_paint_boundary_for_more_columns() {
    // The band is where columns are laid out and what scrolling keeps the focused column in;
    // a neighbouring column is still drawn, and hit, beside it (like beside niri's struts).
    let mut layout = narrow();
    check_ops_on_layout(
        &mut layout,
        [
            Op::ToggleScratchpad(1),
            Op::MaximizeColumn,
            add(3),
            Op::MaximizeColumn,
            Op::Communicate(2),
            Op::Communicate(3),
            Op::CompleteAnimations,
        ],
    );
    assert_eq!(in_scratch(&layout, 3), sp(1));
    assert_eq!(
        sp1_tiles(&layout),
        [
            (3, area(336., 16., 608., 688.)),
            (2, area(336. - 624., 16., 608., 688.)),
        ]
    );
    assert_eq!(under(&layout, 640., 300.), Some(3));
    assert_eq!(under(&layout, 100., 300.), Some(2));
    assert_eq!(under(&layout, 1200., 300.), None);
}

#[test]
fn fullscreen_in_a_narrow_scratchpad_fills_the_screen_and_maximize_the_band() {
    let mut layout = narrow();
    reload_with(&mut layout, 1, band(0.5, 0.5, ScratchpadPosition::Top));
    check_ops_on_layout(
        &mut layout,
        [
            Op::ToggleScratchpad(1),
            Op::MaximizeWindowToEdges { id: None },
            Op::Communicate(2),
            Op::CompleteAnimations,
        ],
    );
    let size = window(&layout, 2).requested_size().unwrap();
    assert_eq!((size.w, size.h), (640, 360));
    assert_eq!(sp1_tiles(&layout), [(2, area(320., 0., 640., 360.))]);

    check_ops_on_layout(
        &mut layout,
        [
            Op::FullscreenWindow(2),
            Op::Communicate(2),
            Op::CompleteAnimations,
        ],
    );
    let size = window(&layout, 2).requested_size().unwrap();
    assert_eq!((size.w, size.h), (1280, 720));
    assert_eq!(sp1_tiles(&layout), [(2, area(0., 0., 1280., 720.))]);
}

#[test]
fn a_single_column_is_centred_in_the_band() {
    let config = parse(
        r#"
        scratchpad "sp1" {
            width 0.5
            layout {
                always-center-single-column
                default-column-width { proportion 0.5; }
            }
        }
        "#,
    );
    let mut layout = one_hidden();
    layout.update_config(&config);
    layout.verify_invariants();
    check_ops_on_layout(
        &mut layout,
        [
            Op::ToggleScratchpad(1),
            Op::Communicate(2),
            Op::CompleteAnimations,
        ],
    );
    // Half of the band (minus the gaps), in the middle of the band, which is the middle of the
    // output.
    let [(2, tile)] = sp1_tiles(&layout)[..] else {
        panic!("{:?}", sp1_tiles(&layout));
    };
    assert_eq!(tile.size.w, 296.);
    assert_eq!(tile.loc.x + tile.size.w / 2., 640.);
}

#[test]
fn a_narrow_console_slides_over_its_band_height() {
    let mut layout = one_hidden_full_width();
    layout.update_config(&parse(
        r#"scratchpad "sp1" { width 0.5; height 0.5; position "top"; slide-from-top; }"#,
    ));
    layout.verify_invariants();
    check_slide(&mut layout, 360.);
}

// hide-on-backdrop-click.

#[test]
fn a_backdrop_click_with_the_flag_off_is_consumed_and_hides_nothing() {
    let mut layout = one_hidden_full_width();
    layout.update_config(&parse(
        r#"scratchpad "sp1" { hide-on-backdrop-click false; }"#,
    ));
    layout.verify_invariants();
    show_sp1(&mut layout);
    let output = output(&layout, 1);
    let backdrop = Point::from((1000., 300.));

    // On a window: not a backdrop click, as before.
    assert!(!layout.nuri_scratch_press_on_backdrop(&output, Point::from((100., 100.))));
    // On the backdrop: the click is taken (the caller consumes it) and the scratchpad stays.
    assert!(layout.nuri_scratch_press_on_backdrop(&output, backdrop));
    layout.verify_invariants();
    assert_eq!(shown(&layout), shown_on(1, 1));
    assert_eq!(anim(&layout, 1), (true, false, 1.));
    assert_eq!(focus_id(&layout), Some(2));
    // Window 1 of the workspace underneath is still not under the pointer.
    assert_eq!(under(&layout, 1000., 300.), None);

    // The toggle still hides it.
    check_ops_on_layout(&mut layout, [Op::ToggleScratchpad(1), Op::CompleteAnimations]);
    assert_eq!(shown(&layout), []);

    // A reload that turns the flag on, and one that removes the section: clicks hide again.
    for text in [r#"scratchpad "sp1" { hide-on-backdrop-click true; }"#, ""] {
        layout.update_config(&parse(
            r#"scratchpad "sp1" { hide-on-backdrop-click false; }"#,
        ));
        check_ops_on_layout(&mut layout, [Op::ToggleScratchpad(1), Op::CompleteAnimations]);
        assert!(layout.nuri_scratch_press_on_backdrop(&output, backdrop));
        assert_eq!(shown(&layout), shown_on(1, 1));

        layout.update_config(&parse(text));
        layout.verify_invariants();
        assert!(layout.nuri_scratch_press_on_backdrop(&output, backdrop));
        assert_eq!(shown(&layout), [], "{text}");
        check_ops_on_layout(&mut layout, [Op::CompleteAnimations]);
    }
}

#[test]
fn the_flag_of_the_shown_scratchpad_decides() {
    // sp1 keeps its backdrop clicks, sp2 hides on them.
    let mut layout = one_hidden_full_width();
    check_ops_on_layout(&mut layout, [add(3), to_scratch(Some(3), 2, false)]);
    layout.update_config(&parse(
        r#"scratchpad "sp1" { hide-on-backdrop-click false; }"#,
    ));
    let output = output(&layout, 1);
    let backdrop = Point::from((1000., 600.));

    check_ops_on_layout(&mut layout, [Op::ToggleScratchpad(2), Op::CompleteAnimations]);
    assert_eq!(shown(&layout), shown_on(1, 2));
    assert!(layout.nuri_scratch_press_on_backdrop(&output, backdrop));
    assert_eq!(shown(&layout), []);

    // sp2 is still fading out when sp1 is shown: sp1's flag counts.
    check_ops_on_layout(&mut layout, [Op::ToggleScratchpad(1)]);
    assert!(layout.nuri_scratch_press_on_backdrop(&output, backdrop));
    assert_eq!(shown(&layout), shown_on(1, 1));
}

// A scratchpad sliding from the top is drawn in front of the top layer (the bar).

/// For each scratchpad on screen, topmost first, whether it is drawn above the top layer.
fn above_top_layer(layout: &Layout<TestWindow>) -> Vec<bool> {
    let output = output(layout, 1);
    let mon = layout.monitor_for_output(&output).unwrap();
    mon.nuri_scratchpads
        .visible()
        .map(|sp| mon.nuri_scratch_is_above_top_layer(&sp))
        .collect()
}

#[test]
fn a_sliding_console_is_drawn_above_the_top_layer_while_it_slides() {
    let mut layout = one_hidden_full_width();
    reload_with(&mut layout, 1, sliding(0.5, true));
    assert!(above_top_layer(&layout).is_empty());

    // Sliding in: from the first frame, with the console still fully above the screen.
    check_ops_on_layout(&mut layout, [Op::ToggleScratchpad(1), Op::Communicate(2)]);
    assert_eq!(above_top_layer(&layout), [true]);
    check_ops_on_layout(&mut layout, [advance(50)]);
    assert_eq!(above_top_layer(&layout), [true]);

    // In place: with the workspaces again, under the top layer, as input is routed.
    check_ops_on_layout(&mut layout, [advance(10_000)]);
    assert_eq!(anim(&layout, 1), (true, false, 1.));
    assert_eq!(above_top_layer(&layout), [false]);

    // Sliding out.
    check_ops_on_layout(&mut layout, [Op::ToggleScratchpad(1)]);
    assert_eq!(above_top_layer(&layout), [true]);
    check_ops_on_layout(&mut layout, [advance(50)]);
    assert_eq!(above_top_layer(&layout), [true]);
    check_ops_on_layout(&mut layout, [advance(10_000)]);
    assert!(above_top_layer(&layout).is_empty());
}

#[test]
fn a_fading_scratchpad_stays_under_the_top_layer() {
    let mut layout = one_hidden_full_width();
    reload_with(&mut layout, 1, sliding(0.5, false));
    check_ops_on_layout(&mut layout, [Op::ToggleScratchpad(1), Op::Communicate(2)]);
    assert_eq!(above_top_layer(&layout), [false]);
    check_ops_on_layout(&mut layout, [advance(50)]);
    assert_eq!(above_top_layer(&layout), [false]);
    check_ops_on_layout(&mut layout, [advance(10_000)]);
    assert_eq!(above_top_layer(&layout), [false]);
    check_ops_on_layout(&mut layout, [Op::ToggleScratchpad(1), advance(50)]);
    assert_eq!(above_top_layer(&layout), [false]);
}

#[test]
fn only_the_sliding_one_of_two_scratchpads_is_above_the_top_layer() {
    // sp1 slides, sp2 fades.
    let mut layout = one_hidden_full_width();
    check_ops_on_layout(&mut layout, [add(3), to_scratch(Some(3), 2, false)]);
    layout.update_config(&parse(r#"scratchpad "sp1" { height 0.5; position "top"; slide-from-top; }"#));
    check_ops_on_layout(&mut layout, [Op::ToggleScratchpad(1), advance(10_000)]);
    assert_eq!(above_top_layer(&layout), [false]);

    // sp2 replaces it: sp2 (shown, first) fades in under the bar, and sp1 slides out under
    // the bar too, or it would cover the one coming in.
    check_ops_on_layout(&mut layout, [Op::ToggleScratchpad(2), advance(50)]);
    assert_eq!(shown(&layout), shown_on(1, 2));
    assert_eq!(above_top_layer(&layout), [false, false]);
    check_ops_on_layout(&mut layout, [advance(10_000)]);
    assert_eq!(above_top_layer(&layout), [false]);

    // And back: sp1 slides in over the bar while sp2 fades out under it.
    check_ops_on_layout(&mut layout, [Op::ToggleScratchpad(1), advance(50)]);
    assert_eq!(above_top_layer(&layout), [true, false]);
}

#[test]
fn a_fullscreen_window_in_a_console_goes_above_the_top_layer_the_upstream_way() {
    let mut layout = one_hidden_full_width();
    reload_with(&mut layout, 1, sliding(0.5, true));
    check_ops_on_layout(
        &mut layout,
        [
            Op::ToggleScratchpad(1),
            Op::FullscreenWindow(2),
            Op::Communicate(2),
        ],
    );
    let output = output(&layout, 1);
    // While it slides the workspaces are not above the top layer, so the hook draws the console.
    assert!(!layout.monitor_for_output(&output).unwrap().render_above_top_layer());
    assert_eq!(above_top_layer(&layout), [true]);

    // In place: upstream's fullscreen path draws the workspaces, with the console, above the
    // top layer; that path does not call the hook, so the console must not wait for it.
    check_ops_on_layout(&mut layout, [advance(10_000), Op::CompleteAnimations]);
    assert!(layout.monitor_for_output(&output).unwrap().render_above_top_layer());
    assert_eq!(above_top_layer(&layout), [false]);
}

#[test]
fn hit_testing_of_a_console_at_rest_is_as_before() {
    let mut layout = one_hidden_full_width();
    reload_with(&mut layout, 1, sliding(0.5, true));
    show_sp1(&mut layout);
    assert_eq!(above_top_layer(&layout), [false]);
    assert_eq!(under(&layout, 100., 100.), Some(2));
    assert_eq!(under(&layout, 100., 500.), None);
    assert_eq!(under(&layout, 1000., 100.), None);
}

// `position`: where a band with a reduced height sits.

#[test]
fn the_position_places_the_band_vertically() {
    use ScratchpadPosition::{Bottom, Center, Top};

    let mut layout = one_hidden();
    for (width, x, w) in [(1., 0., 1280.), (0.5, 320., 640.)] {
        for (position, y) in [(Center, 180.), (Top, 0.), (Bottom, 360.)] {
            reload_with(&mut layout, 1, band(width, 0.5, position));
            let ws = sp_ws(&layout, "sp1");
            assert_eq!(ws.working_area(), area(x, y, w, 360.), "{position:?}");
            // The view never moves.
            assert_eq!(ws.view_size(), Size::from((1280., 720.)));
        }
        // At full height the three are the same.
        for position in [Center, Top, Bottom] {
            reload_with(&mut layout, 1, band(width, 1., position));
            assert_eq!(sp_ws(&layout, "sp1").working_area(), area(x, 0., w, 720.));
        }
    }

    // The window follows the band (16 px gaps).
    reload_with(&mut layout, 1, band(0.5, 0.5, Bottom));
    check_ops_on_layout(&mut layout, [Op::Communicate(2), Op::CompleteAnimations]);
    assert_eq!(sp1_tiles(&layout), [(2, area(336., 376., 296., 328.))]);
}

#[test]
fn the_default_position_is_the_centre_and_a_reload_moves_the_band() {
    let mut layout = one_hidden();
    layout.update_config(&parse(r#"scratchpad "sp1" { height 0.5; width 0.5; }"#));
    layout.verify_invariants();
    assert_eq!(sp_ws(&layout, "sp1").working_area(), area(320., 180., 640., 360.));

    layout.update_config(&parse(
        r#"scratchpad "sp1" { height 0.5; width 0.5; position "bottom"; }"#,
    ));
    layout.verify_invariants();
    assert_eq!(sp_ws(&layout, "sp1").working_area(), area(320., 360., 640., 360.));

    // A modal at 0.85 by 0.85, as in the docs: 1088 by 612, 96 and 54 from the edges.
    layout.update_config(&parse(r#"scratchpad "sp1" { width 0.85; height 0.85; }"#));
    assert_eq!(sp_ws(&layout, "sp1").working_area(), area(96., 54., 1088., 612.));

    reload_scratchpads(&mut layout, Vec::new());
    assert_eq!(sp_ws(&layout, "sp1").working_area(), area(0., 0., 1280., 720.));
}

#[test]
fn the_position_offset_is_rounded_to_physical_pixels() {
    let mut layout = one_hidden();
    // 720 / 1.25 = 576 logical; 0.33 of it is 190.08 logical, 237.6 physical: 238 pixels,
    // which leaves 482, 241 above a centred band.
    reload_with(&mut layout, 1, band(1., 0.33, ScratchpadPosition::Center));
    check_ops_on_layout(&mut layout, [Op::SetOutputScale { id: 1, scale: 1.25 }]);
    assert_eq!(
        sp_ws(&layout, "sp1").working_area(),
        area(0., 241. / 1.25, 1024., 238. / 1.25)
    );
    reload_with(&mut layout, 1, band(1., 0.33, ScratchpadPosition::Bottom));
    assert_eq!(
        sp_ws(&layout, "sp1").working_area(),
        area(0., 482. / 1.25, 1024., 238. / 1.25)
    );
}

#[test]
fn a_click_above_and_below_a_centred_band_dismisses_it() {
    let mut layout = one_hidden_full_width();
    reload_with(&mut layout, 1, band(1., 0.5, ScratchpadPosition::Center));
    show_sp1(&mut layout);
    // The band is 180 to 540.
    assert_eq!(under(&layout, 100., 300.), Some(2));
    assert_eq!(under(&layout, 100., 100.), None);
    assert_eq!(under(&layout, 100., 650.), None);
    let output = output(&layout, 1);
    assert!(layout.nuri_scratch_press_on_backdrop(&output, Point::from((100., 100.))));
    assert_eq!(shown(&layout), []);
}

#[test]
fn the_slide_distance_follows_the_position() {
    // From the top of the screen to the band's bottom edge, wherever the band is.
    for (position, distance) in [("top", 360.), ("center", 540.), ("bottom", 720.)] {
        let mut layout = one_hidden_full_width();
        let text = format!(
            r#"scratchpad "sp1" {{ height 0.5; position "{position}"; slide-from-top; }}"#
        );
        layout.update_config(&parse(&text));
        layout.verify_invariants();
        check_slide(&mut layout, distance);
    }
}

// `backdrop-color`.

#[test]
fn the_backdrop_takes_the_color_and_its_alpha_is_the_dimming() {
    use niri_config::Color;

    let mut layout = one_hidden_full_width();
    check_ops_on_layout(&mut layout, [add(3), to_scratch(Some(3), 2, false)]);
    layout.update_config(&parse(
        r##"
        scratchpad "sp1" { backdrop-color "#20406080"; }
        scratchpad "sp2" { backdrop-color "#ff000040"; }
        "##,
    ));
    let output = output(&layout, 1);
    let backdrop = |layout: &Layout<TestWindow>| {
        let mon = layout.monitor_for_output(&output).unwrap();
        let color = Color::from_color32f(mon.nuri_scratchpads.backdrop().color());
        (color, mon.nuri_scratchpads.backdrop_alpha())
    };
    let opaque = |r, g, b| Color::from_rgba8_unpremul(r, g, b, 0xff);

    assert_eq!(backdrop(&layout).1, 0.);

    // Shown: the buffer has the color at full opacity, drawn with the color's alpha.
    check_ops_on_layout(&mut layout, [Op::ToggleScratchpad(1), Op::CompleteAnimations]);
    layout.update_render_elements(Some(&output));
    let (color, alpha) = backdrop(&layout);
    assert_eq!(color, opaque(0x20, 0x40, 0x60));
    assert_eq!(alpha, Color::from_rgba8_unpremul(0, 0, 0, 0x80).a);

    // Halfway through the animation the alpha is the color's times the progress.
    check_ops_on_layout(&mut layout, [Op::ToggleScratchpad(1), advance(50)]);
    let (_, _, progress) = anim(&layout, 1);
    assert!(0. < progress && progress < 1.);
    let (_, alpha) = backdrop(&layout);
    let expected = progress as f32 * Color::from_rgba8_unpremul(0, 0, 0, 0x80).a;
    assert!((alpha - expected).abs() < 1e-6, "{alpha} {expected}");
    check_ops_on_layout(&mut layout, [advance(10_000)]);
    assert_eq!(backdrop(&layout).1, 0.);

    // The other scratchpad has its own.
    check_ops_on_layout(&mut layout, [Op::ToggleScratchpad(2), Op::CompleteAnimations]);
    layout.update_render_elements(Some(&output));
    let (color, alpha) = backdrop(&layout);
    assert_eq!(color, opaque(0xff, 0, 0));
    assert_eq!(alpha, Color::from_rgba8_unpremul(0, 0, 0, 0x40).a);

    // While one replaces the other, the stronger of the two is drawn, color and alpha.
    check_ops_on_layout(&mut layout, [Op::ToggleScratchpad(1), advance(1)]);
    layout.update_render_elements(Some(&output));
    let (color, alpha) = backdrop(&layout);
    assert_eq!(color, opaque(0xff, 0, 0));
    assert!(alpha > 0.2, "{alpha}");
    check_ops_on_layout(&mut layout, [advance(10_000)]);
    layout.update_render_elements(Some(&output));
    assert_eq!(backdrop(&layout).0, opaque(0x20, 0x40, 0x60));

    // A removed section: black at the default alpha.
    reload_scratchpads(&mut layout, Vec::new());
    layout.update_render_elements(Some(&output));
    let (color, alpha) = backdrop(&layout);
    assert_eq!(color, opaque(0, 0, 0));
    assert_eq!(alpha, 0.4);
}

#[test]
fn a_transparent_backdrop_color_still_takes_the_clicks() {
    let mut layout = one_hidden_full_width();
    layout.update_config(&parse(r#"scratchpad "sp1" { backdrop-color "transparent"; }"#));
    show_sp1(&mut layout);
    let output = output(&layout, 1);
    let mon = layout.monitor_for_output(&output).unwrap();
    assert_eq!(mon.nuri_scratchpads.backdrop_alpha(), 0.);
    assert_eq!(under(&layout, 1000., 300.), None);
    assert!(layout.nuri_scratch_press_on_backdrop(&output, Point::from((1000., 300.))));
}

// `animations { scratchpad-open-close }`.

#[test]
fn the_show_animation_uses_scratchpad_open_close_not_workspace_switch() {
    // workspace-switch off: the scratchpad still animates.
    let mut options = Options::default();
    options.animations.workspace_switch.0.off = true;
    let mut layout = check_ops_with_options(
        options,
        [
            Op::AddOutput(1),
            add(1),
            add(2),
            to_scratch(Some(2), 1, false),
            Op::ToggleScratchpad(1),
        ],
    );
    assert_eq!(anim(&layout, 1), (true, true, 0.));
    check_ops_on_layout(&mut layout, [advance(50)]);
    let (_, animating, progress) = anim(&layout, 1);
    assert!(animating && 0. < progress && progress < 1., "{progress}");

    // Its own entry, from the config, live on reload: 200 ms, linear.
    let mut layout = one_hidden_full_width();
    layout.update_config(&parse(
        r#"
        animations { scratchpad-open-close { duration-ms 200; curve "linear"; }; }
        scratchpad "sp1" { height 0.5; position "top"; slide-from-top; }
        "#,
    ));
    check_ops_on_layout(&mut layout, [Op::ToggleScratchpad(1), advance(50)]);
    assert_eq!(anim(&layout, 1), (true, true, 0.25));
    assert_eq!(transform(&layout), slid(-270.));
    check_ops_on_layout(&mut layout, [advance(100)]);
    let (_, animating, progress) = anim(&layout, 1);
    assert!(animating && (progress - 0.75).abs() < 1e-9, "{progress}");
    check_ops_on_layout(&mut layout, [advance(60)]);
    assert_eq!(anim(&layout, 1), (true, false, 1.));

    // The fade uses it too.
    layout.update_config(&parse(
        r#"animations { scratchpad-open-close { duration-ms 200; curve "linear"; }; }"#,
    ));
    check_ops_on_layout(&mut layout, [Op::ToggleScratchpad(1), advance(100)]);
    assert_eq!(anim(&layout, 1), (false, true, 0.5));

    // Off: at once.
    layout.update_config(&parse("animations { scratchpad-open-close { off; }; }"));
    check_ops_on_layout(&mut layout, [advance(10_000), Op::ToggleScratchpad(1), advance(1)]);
    assert_eq!(anim(&layout, 1), (true, false, 1.));
}

// `spawn-when-empty`.

#[test]
fn a_spawn_is_pending_for_two_seconds() {
    use crate::layout::scratchpad::{spawn_is_pending, SPAWN_PENDING};

    let ms = Duration::from_millis;
    let now = ms(10_000);
    assert_eq!(SPAWN_PENDING, ms(2000));
    // Never run, or its window arrived.
    assert!(!spawn_is_pending(None, now));
    // On its way: not again for two seconds.
    assert!(spawn_is_pending(Some(now), now));
    assert!(spawn_is_pending(Some(ms(8_001)), now));
    assert!(!spawn_is_pending(Some(ms(8_000)), now));
    assert!(!spawn_is_pending(Some(ms(1)), now));
    // A clock that went backwards does not spawn early.
    assert!(spawn_is_pending(Some(ms(11_000)), now));
}

#[test]
fn a_toggle_says_what_it_did() {
    use crate::layout::scratchpad::Toggled;

    let mut layout = Layout::<TestWindow>::default();
    assert_eq!(layout.toggle_scratchpad("sp1"), Toggled::Nothing);
    check_ops_on_layout(&mut layout, [Op::AddOutput(1), Op::AddOutput(2), Op::FocusOutput(1)]);
    assert_eq!(layout.toggle_scratchpad("sp1"), Toggled::Shown);
    assert_eq!(layout.toggle_scratchpad("sp1"), Toggled::Hidden);
    // From hidden on another monitor: shown, not moved.
    check_ops_on_layout(&mut layout, [Op::FocusOutput(2)]);
    assert_eq!(layout.toggle_scratchpad("sp1"), Toggled::Shown);
    assert_eq!(shown(&layout), shown_on(2, 1));
    check_ops_on_layout(&mut layout, [Op::FocusOutput(1)]);
    assert_eq!(layout.toggle_scratchpad("sp1"), Toggled::MovedHere);
    assert_eq!(shown(&layout), shown_on(1, 1));
    layout.verify_invariants();
}

#[test]
fn toggling_an_empty_scratchpad_returns_its_command_once() {
    let config = parse(r#"scratchpad "sp1" { spawn-when-empty "foot" "--app-id" "console"; }"#);
    let mut layout = Layout::<TestWindow>::new(Clock::with_time(Duration::ZERO), &config);
    let command = Some(["foot", "--app-id", "console"].map(String::from).to_vec());

    // Without an output nothing is shown: no spawn.
    assert_eq!(layout.nuri_scratch_toggle("sp1"), None);

    check_ops_on_layout(&mut layout, [Op::AddOutput(1), add(1)]);
    // Shown empty: the command.
    assert_eq!(layout.nuri_scratch_toggle("sp1"), command);
    assert_eq!(shown(&layout), shown_on(1, 1));
    // Hidden again, and shown again before the window arrived: not a second time.
    assert_eq!(layout.nuri_scratch_toggle("sp1"), None);
    assert_eq!(shown(&layout), []);
    check_ops_on_layout(&mut layout, [advance(500)]);
    assert_eq!(layout.nuri_scratch_toggle("sp1"), None);
    assert_eq!(shown(&layout), shown_on(1, 1));
    // The command never produced a window: after two seconds the next show tries again.
    assert_eq!(layout.nuri_scratch_toggle("sp1"), None);
    check_ops_on_layout(&mut layout, [advance(1500)]);
    assert_eq!(layout.nuri_scratch_toggle("sp1"), command);

    // Its window arrives, in the shown scratchpad.
    check_ops_on_layout(&mut layout, [add(2), Op::Refresh { is_active: true }]);
    assert_eq!(in_scratch(&layout, 2), sp(1));
    // With a window: toggles spawn nothing.
    assert_eq!(layout.nuri_scratch_toggle("sp1"), None);
    assert_eq!(layout.nuri_scratch_toggle("sp1"), None);
    assert_eq!(shown(&layout), shown_on(1, 1));

    // The window is closed (the scratchpad hides): the next show spawns at once, though the
    // last spawn was less than two seconds ago, because its window did arrive.
    check_ops_on_layout(&mut layout, [Op::CloseWindow(2), Op::Refresh { is_active: true }]);
    assert_eq!(shown(&layout), []);
    assert_eq!(layout.nuri_scratch_toggle("sp1"), command);
    layout.verify_invariants();

    // A scratchpad without the option, and one whose section lost it on reload.
    assert_eq!(layout.nuri_scratch_toggle("sp2"), None);
    assert_eq!(layout.nuri_scratch_toggle("sp2"), None);
    layout.update_config(&parse(r#"scratchpad "sp1" { }"#));
    check_ops_on_layout(&mut layout, [advance(10_000)]);
    assert_eq!(layout.nuri_scratch_toggle("sp1"), None);
    assert_eq!(layout.nuri_scratch_toggle("sp1"), None);
}

#[test]
fn moving_a_shown_empty_scratchpad_to_another_monitor_does_not_spawn() {
    let config = parse(r#"scratchpad "sp1" { spawn-when-empty "foot"; }"#);
    let mut layout = Layout::<TestWindow>::new(Clock::with_time(Duration::ZERO), &config);
    check_ops_on_layout(&mut layout, [Op::AddOutput(1), Op::AddOutput(2), Op::FocusOutput(1)]);
    assert!(layout.nuri_scratch_toggle("sp1").is_some());
    check_ops_on_layout(&mut layout, [advance(10_000), Op::FocusOutput(2)]);
    // Shown on output 1, toggled on output 2: it moves here, it was not hidden.
    assert_eq!(layout.nuri_scratch_toggle("sp1"), None);
    assert_eq!(shown(&layout), shown_on(2, 1));
}

#[test]
fn toggling_while_the_only_window_is_dragged_does_not_spawn() {
    let config = parse(r#"scratchpad "sp1" { spawn-when-empty "foot"; }"#);
    let mut layout = Layout::<TestWindow>::new(Clock::with_time(Duration::ZERO), &config);
    check_ops_on_layout(
        &mut layout,
        [Op::AddOutput(1), add(1), add(2), to_scratch(Some(2), 1, false)],
    );
    show_sp1(&mut layout);
    check_ops_on_layout(&mut layout, drag(2, (100., 100.), (900., 400.)));
    // The dragged window is in no workspace: its scratchpad only looks empty.
    assert!(layout.nuri_scratch_workspace("sp1").unwrap().windows().next().is_none());

    // Hidden and shown again during the drag: no command, the window comes back with the drop.
    assert_eq!(layout.nuri_scratch_toggle("sp1"), None);
    assert_eq!(shown(&layout), []);
    assert_eq!(layout.nuri_scratch_toggle("sp1"), None);
    assert_eq!(shown(&layout), shown_on(1, 1));
    check_ops_on_layout(
        &mut layout,
        [
            Op::InteractiveMoveEnd { window: 2 },
            Op::Refresh { is_active: true },
        ],
    );
    assert_eq!(in_scratch(&layout, 2), sp(1));

    // Empty for good: the next show runs the command.
    check_ops_on_layout(&mut layout, [Op::CloseWindow(2), Op::Refresh { is_active: true }]);
    assert_eq!(shown(&layout), []);
    assert!(layout.nuri_scratch_toggle("sp1").is_some());
    layout.verify_invariants();
}

#[test]
fn a_window_moved_into_a_hidden_console_slides_in_from_off_the_screen() {
    let mut layout = check_ops([
        Op::AddOutput(1),
        add(1),
        add(2),
        Op::Communicate(1),
        Op::Communicate(2),
        Op::CompleteAnimations,
    ]);
    reload_with(&mut layout, 1, sliding(0.5, true));

    // Moved in with the focus, the console is shown before the window is in it, and the window
    // still has the size it had on its workspace, taller than the band.
    assert_eq!(focus_id(&layout), Some(2));
    check_ops_on_layout(&mut layout, [to_scratch(None, 1, true)]);
    assert_eq!(shown(&layout), shown_on(1, 1));
    let ws = sp_ws(&layout, "sp1");
    let (tile, pos, _) = ws.tiles_with_render_positions().next().unwrap();
    let bottom = pos.y + tile.tile_size().h;
    assert!(360. < bottom && bottom <= 716., "{bottom}");
    // The slide starts with that window off the screen too, with the focus ring under it.
    assert_eq!(transform(&layout), slid(-(bottom + 4.)));

    // A window moved into a console that is still on screen (on its way out here) turns it back
    // from where it is: what is on screen does not jump.
    check_ops_on_layout(
        &mut layout,
        [
            Op::Communicate(2),
            Op::CompleteAnimations,
            Op::Refresh { is_active: true },
            Op::ToggleScratchpad(1),
            advance(30),
        ],
    );
    let at = transform(&layout).offset_y;
    assert!(-360. < at && at < 0., "{at}");
    assert_eq!(focus_id(&layout), Some(1));
    check_ops_on_layout(&mut layout, [to_scratch(None, 1, true)]);
    assert_eq!(shown(&layout), shown_on(1, 1));
    assert_eq!(in_scratch(&layout, 1), sp(1));
    assert_eq!(transform(&layout).offset_y, at);
}

// The third review round (2026-12-12).

#[test]
fn show_scale_is_clamped_at_both_ends() {
    use approx::assert_abs_diff_eq;

    use crate::layout::scratchpad::show_scale;

    // A progress below 0 never zooms further out than the start of the animation.
    assert_abs_diff_eq!(show_scale(-0.1), 1.04, epsilon = 1e-9);
    assert_abs_diff_eq!(show_scale(-5.), 1.04, epsilon = 1e-9);
    assert_eq!(show_scale(1.1), 1.);
}

#[test]
fn two_toggles_in_the_same_tick_leave_no_animation() {
    // An easing animation from 0 to 0 would otherwise last its whole duration doing nothing.
    let mut options = Options::default();
    options.animations.scratchpad_open_close.0.kind =
        niri_config::animations::Kind::Easing(niri_config::animations::EasingParams {
            duration_ms: 1000,
            curve: niri_config::animations::Curve::EaseOutCubic,
        });
    for slide in [false, true] {
        let mut layout = check_ops_with_options(
            options.clone(),
            [
                Op::AddOutput(1),
                add(1),
                add(2),
                to_scratch(Some(2), 1, false),
                Op::CompleteAnimations,
            ],
        );
        reload_with(&mut layout, 1, sliding(0.5, slide));
        check_ops_on_layout(&mut layout, [Op::Communicate(2), Op::CompleteAnimations]);
        let animating = |layout: &Layout<TestWindow>| {
            let mon = layout.monitors().next().unwrap();
            mon.nuri_scratchpads.are_animations_ongoing()
                || mon.nuri_scratchpads.are_transitions_ongoing()
        };
        assert!(!animating(&layout));

        // Shown and hidden again before any time passed: it never left progress 0.
        check_ops_on_layout(&mut layout, [Op::ToggleScratchpad(1), Op::ToggleScratchpad(1)]);
        assert_eq!(anim(&layout, 1), (false, false, 0.));
        assert_eq!(transforms(&layout), []);
        assert!(above_top_layer(&layout).is_empty());
        assert!(!animating(&layout));

        // The same at the other end: hidden and shown again while it is in place.
        check_ops_on_layout(&mut layout, [Op::ToggleScratchpad(1), advance(10_000)]);
        assert_eq!(anim(&layout, 1), (true, false, 1.));
        check_ops_on_layout(&mut layout, [Op::ToggleScratchpad(1), Op::ToggleScratchpad(1)]);
        assert_eq!(anim(&layout, 1), (true, false, 1.));
        assert_eq!(transform(&layout), IN_PLACE);
        assert_eq!(above_top_layer(&layout), [false]);
        assert!(!animating(&layout));

        // A real reversal in the middle still animates.
        check_ops_on_layout(&mut layout, [Op::ToggleScratchpad(1), advance(100)]);
        let (_, _, progress) = anim(&layout, 1);
        assert!(0. < progress && progress < 1., "{progress}");
        check_ops_on_layout(&mut layout, [Op::ToggleScratchpad(1)]);
        assert_eq!(anim(&layout, 1), (true, true, progress));
    }
}

#[test]
fn the_band_never_leaves_the_area_at_a_fractional_scale() {
    use ScratchpadPosition::{Bottom, Center, Top};

    let mut layout = one_hidden();
    // Areas whose sizes are not whole physical pixels at these scales, as an output of an odd
    // size gives them, at an offset as beside a bar.
    let areas = [
        area(0., 0., 1707., 1123.),
        area(0., 30., 1365., 737.),
        area(40., 0., 1023., 767.),
        area(0., 0., 1280., 720.),
        area(0., 0., 1920., 1080.),
        area(0., 40., 2560., 1400.),
        area(0., 0., 1500., 1000.),
    ];
    // Float noise only: a millionth of a pixel is not a pixel.
    let eps = 1e-9;
    let is_whole = |px: f64| (px - px.round()).abs() < 1e-6;
    for share in [0.5, 0.33, 0.7, 0.999, 0.001, 0.25, 0.6, 0.9] {
        for position in [Top, Center, Bottom] {
            reload_with(&mut layout, 1, band(share, share, position));
            let ws = sp_ws(&layout, "sp1");
            for scale in [1., 1.1, 1.2, 1.25, 1.5, 1.75, 2.] {
                for parent in areas {
                    let band = ws.nuri_working_area(parent, scale);
                    let what = format!("{share} {position:?} {scale} {parent:?}: {band:?}");
                    assert!(band.loc.x >= parent.loc.x, "{what}");
                    assert!(band.loc.y >= parent.loc.y, "{what}");
                    let right = band.loc.x + band.size.w;
                    let bottom = band.loc.y + band.size.h;
                    let parent_bottom = parent.loc.y + parent.size.h;
                    assert!(right <= parent.loc.x + parent.size.w + eps, "{what}");
                    assert!(bottom <= parent_bottom + eps, "{what}");
                    assert!(band.size.w > 0. && band.size.h > 0., "{what}");
                    // Offsets within the area are whole physical pixels.
                    for offset in [band.loc.x - parent.loc.x, band.loc.y - parent.loc.y] {
                        assert!(is_whole(offset * scale), "{what}");
                    }
                    // Rounding down must not open a gap: on an area of whole physical pixels,
                    // a band at the bottom ends at the area's bottom edge, and a centred one
                    // has the odd pixel below it or beside it, never two.
                    if position == Bottom && is_whole(parent.size.h * scale) {
                        assert!((bottom - parent_bottom).abs() < eps, "{what}");
                    }
                    if is_whole(parent.size.w * scale) {
                        let left = (band.loc.x - parent.loc.x) * scale;
                        let right = (parent.loc.x + parent.size.w - right) * scale;
                        assert!((-1e-6..1.5).contains(&(right - left)), "{what}");
                    }
                }
            }
        }
    }

    // The case from the review: scale 1.25, 1123 high, the bottom half.
    reload_with(&mut layout, 1, band(1., 0.5, Bottom));
    let ws = sp_ws(&layout, "sp1");
    let band = ws.nuri_working_area(area(0., 0., 1707., 1123.), 1.25);
    // 1403.75 physical pixels: 702 for the band, which starts at 701, not at 702.
    assert_eq!(band, area(0., 701. / 1.25, 1707., 702. / 1.25));
}

#[test]
fn a_window_that_comes_and_goes_between_two_refreshes_hides_the_empty_scratchpad() {
    let config = parse(r#"scratchpad "sp1" { spawn-when-empty "foot"; }"#);
    let mut layout = Layout::<TestWindow>::new(Clock::with_time(Duration::ZERO), &config);
    check_ops_on_layout(&mut layout, [Op::AddOutput(1), add(1)]);

    // Shown empty, with its command on its way.
    assert!(layout.nuri_scratch_toggle("sp1").is_some());
    check_ops_on_layout(&mut layout, [Op::Refresh { is_active: true }]);
    assert_eq!(shown(&layout), shown_on(1, 1));

    // The window opens in it and is closed before the next refresh.
    check_ops_on_layout(&mut layout, [add(2)]);
    assert_eq!(in_scratch(&layout, 2), sp(1));
    check_ops_on_layout(&mut layout, [Op::CloseWindow(2), Op::Refresh { is_active: true }]);
    // The scratchpad saw it arrive: left empty, it hides like any other.
    assert_eq!(shown(&layout), []);
    // And its command is no longer on its way: the next show runs it again at once.
    assert!(layout.nuri_scratch_toggle("sp1").is_some());

    // The same for a window moved in and out again, by id, without a refresh in between.
    check_ops_on_layout(&mut layout, [Op::Refresh { is_active: true }]);
    assert_eq!(shown(&layout), shown_on(1, 1));
    check_ops_on_layout(
        &mut layout,
        [
            to_scratch(Some(1), 1, false),
            to_scratch(Some(1), 1, false),
            Op::Refresh { is_active: true },
        ],
    );
    assert_eq!(on_workspaces(&layout), [1]);
    assert_eq!(shown(&layout), []);
    layout.verify_invariants();
}

#[test]
fn a_dropped_window_counts_as_arrived() {
    // A window of the workspace is being dragged when an empty scratchpad is shown; the drop
    // puts it into the scratchpad, and it is closed before the next refresh.
    let mut layout = check_ops([Op::AddOutput(1), add(1), Op::Communicate(1)]);
    check_ops_on_layout(&mut layout, drag(1, (100., 100.), (900., 400.)));
    assert!(matches!(
        layout.interactive_move,
        Some(InteractiveMoveState::Moving(_))
    ));
    check_ops_on_layout(
        &mut layout,
        [Op::ToggleScratchpad(1), Op::Refresh { is_active: true }],
    );
    assert_eq!(shown(&layout), shown_on(1, 1));
    assert!(sp_ws(&layout, "sp1").windows().next().is_none());

    check_ops_on_layout(&mut layout, [Op::InteractiveMoveEnd { window: 1 }]);
    assert_eq!(in_scratch(&layout, 1), sp(1));
    check_ops_on_layout(&mut layout, [Op::CloseWindow(1), Op::Refresh { is_active: true }]);
    assert_eq!(shown(&layout), []);
}

/// sp1 over the middle half of the width (320 to 960), shown, with or without
/// `hide-on-backdrop-click`.
fn narrow_shown(hide_on_backdrop_click: bool) -> Layout<TestWindow> {
    let mut layout = one_hidden_full_width();
    reload_with(&mut layout, 1, |config| {
        band(0.5, 1., ScratchpadPosition::Top)(config);
        config.hide_on_backdrop_click = Some(hide_on_backdrop_click);
    });
    show_sp1(&mut layout);
    layout
}

#[test]
fn a_dnd_hold_in_the_margins_of_a_narrow_scratchpad_hides() {
    for hide_on_backdrop_click in [true, false] {
        // Left and right of the band, and far from the screen's edges.
        for x in [100., 250., 1030., 1180.] {
            let mut layout = narrow_shown(hide_on_backdrop_click);
            assert_eq!(under(&layout, x, 300.), None);

            // The refresh starts the edge-scroll gesture of the drag, as in the compositor.
            check_ops_on_layout(
                &mut layout,
                [
                    Op::DndUpdate {
                        output_idx: 1,
                        px: x,
                        py: 300.,
                    },
                    Op::Refresh { is_active: true },
                    advance(300),
                    Op::Refresh { is_active: true },
                    advance(300),
                    Op::Refresh { is_active: true },
                ],
            );
            // Not yet: the hold takes three quarters of a second from the first frame.
            assert_eq!(shown(&layout), shown_on(1, 1), "{x}");
            check_ops_on_layout(
                &mut layout,
                [
                    advance(300),
                    Op::Refresh { is_active: true },
                    advance(300),
                    Op::Refresh { is_active: true },
                ],
            );
            assert_eq!(shown(&layout), [], "{x} {hide_on_backdrop_click}");
            assert_eq!(under(&layout, x, 300.), Some(1));
            check_ops_on_layout(&mut layout, [Op::DndEnd]);
        }
    }
}

#[test]
fn only_the_edges_of_the_screen_scroll_a_narrow_scratchpad() {
    let scratch_pos = |layout: &Layout<TestWindow>| sp_ws(layout, "sp1").scrolling().view_pos();
    let under_pos = |layout: &Layout<TestWindow>| {
        let mon = layout.monitors().next().unwrap();
        mon.active_workspace_ref().scrolling().view_pos()
    };
    let setup = || {
        // More columns than fit, on the workspace and in the band, so that both can scroll.
        let mut layout = one_hidden();
        check_ops_on_layout(
            &mut layout,
            [add(3), add(4), Op::FocusColumnFirst, Op::CompleteAnimations],
        );
        reload_with(&mut layout, 1, band(0.5, 1., ScratchpadPosition::Top));
        show_sp1(&mut layout);
        check_ops_on_layout(
            &mut layout,
            [add(5), add(6), add(7), Op::FocusColumnFirst, Op::CompleteAnimations],
        );
        layout
    };
    let hold = |layout: &mut Layout<TestWindow>| {
        for _ in 0..5 {
            check_ops_on_layout(layout, [advance(500), Op::Refresh { is_active: true }]);
        }
    };

    // A window dragged into the margin beside the band, away from the screen's edge: no scroll.
    for x in [1100., 200.] {
        let mut layout = setup();
        let (under_before, before) = (under_pos(&layout), scratch_pos(&layout));
        let id = under(&layout, 400., 300.).unwrap();
        check_ops_on_layout(&mut layout, drag(id, (400., 300.), (x, 300.)));
        hold(&mut layout);
        assert_eq!(scratch_pos(&layout), before, "{x}");
        assert_eq!(under_pos(&layout), under_before);
    }

    // At the screen's right edge it scrolls the scratchpad, and only it.
    let mut layout = setup();
    let (under_before, before) = (under_pos(&layout), scratch_pos(&layout));
    let id = under(&layout, 400., 300.).unwrap();
    check_ops_on_layout(&mut layout, drag(id, (400., 300.), (1275., 300.)));
    hold(&mut layout);
    assert!(scratch_pos(&layout) > before);
    assert_eq!(under_pos(&layout), under_before);

    // And at the left edge, back.
    let scrolled = scratch_pos(&layout);
    check_ops_on_layout(
        &mut layout,
        [
            Op::InteractiveMoveUpdate {
                window: id,
                dx: -1270.,
                dy: 0.,
                output_idx: 1,
                px: 5.,
                py: 300.,
            },
            Op::Refresh { is_active: true },
        ],
    );
    hold(&mut layout);
    assert!(scratch_pos(&layout) < scrolled);
    assert_eq!(under_pos(&layout), under_before);
}

/// A console over the top half that slides, with window 2 floating in it, 2000 px high: taller
/// than the output. Hidden.
fn console_with_a_tall_window() -> Layout<TestWindow> {
    let mut layout = one_hidden_full_width();
    reload_with(&mut layout, 1, sliding(0.5, true));
    check_ops_on_layout(
        &mut layout,
        [
            Op::ToggleScratchpad(1),
            Op::ToggleWindowFloating { id: Some(2) },
            Op::SetWindowHeight {
                id: Some(2),
                change: SizeChange::SetFixed(2000),
            },
            Op::Communicate(2),
            Op::CompleteAnimations,
            Op::Refresh { is_active: true },
            Op::ToggleScratchpad(1),
            Op::CompleteAnimations,
        ],
    );
    assert_eq!(shown(&layout), []);
    layout
}

#[test]
fn a_window_taller_than_the_output_is_not_hit_below_the_screen_while_it_slides() {
    let mut layout = console_with_a_tall_window();
    let [(2, tile)] = sp1_tiles(&layout)[..] else {
        panic!("{:?}", sp1_tiles(&layout));
    };
    assert!(tile.loc.y < 360. && tile.loc.y + tile.size.h > 720., "{tile:?}");
    let x = tile.loc.x + tile.size.w / 2.;
    let output = output(&layout, 1);
    let backdrop = |layout: &Layout<TestWindow>, y: f64| {
        let mon = layout.monitor_for_output(&output).unwrap();
        mon.nuri_scratch_is_backdrop_under(Point::from((x, y)))
    };

    // At the first frame it is a whole screen above its place, and what was below the screen
    // must not be on it: nothing of the window is hit.
    check_ops_on_layout(&mut layout, [Op::ToggleScratchpad(1)]);
    assert_eq!(transform(&layout), slid(-720.));
    for y in [0., 1., 100., 360., 500., 719.] {
        assert_eq!(under(&layout, x, y), None, "{y}");
        assert!(backdrop(&layout, y), "{y}");
        assert!(layout.resize_edges_under(&output, Point::from((x, y))).is_none());
    }

    // In the middle: the window ends where the output's bottom edge has come down to.
    check_ops_on_layout(&mut layout, [advance(50)]);
    let offset = transform(&layout).offset_y;
    assert!(-700. < offset && offset < -20., "{offset}");
    let edge = 720. + offset;
    assert_eq!(under(&layout, x, edge - 2.), Some(2));
    assert!(!backdrop(&layout, edge - 2.));
    assert_eq!(under(&layout, x, edge + 2.), None);
    assert!(backdrop(&layout, edge + 2.));

    // In place: down to the bottom of the screen.
    check_ops_on_layout(&mut layout, [advance(10_000)]);
    assert_eq!(under(&layout, x, 719.), Some(2));
}

#[test]
fn the_slide_never_draws_what_is_below_the_output_in_place() {
    // The rows of the scratchpad that are drawn (top, bottom), relative to its geometry.
    let rows = |layout: &Layout<TestWindow>| {
        let mon = layout.monitors().next().unwrap();
        let crops: Vec<_> = mon
            .nuri_scratchpads
            .visible()
            .map(|sp| mon.nuri_scratch_slide_crop(&sp))
            .collect();
        let [crop] = crops[..] else {
            panic!("{crops:?}");
        };
        // Never cut sideways.
        assert!(crop.loc.x < -100_000 && crop.loc.x + crop.size.w > 100_000);
        (f64::from(crop.loc.y), f64::from(crop.loc.y + crop.size.h))
    };

    let mut layout = console_with_a_tall_window();

    // Showing. First frame: a whole screen up, so nothing of it is on the output, and the part
    // of the window below row 720 is not drawn in its place.
    check_ops_on_layout(&mut layout, [Op::ToggleScratchpad(1)]);
    assert_eq!(transform(&layout), slid(-720.));
    assert_eq!(rows(&layout), (720., 720.));

    // In the middle: from the row at the top of the screen to row 720, which is on screen at
    // 720 + offset; below it the backdrop shows.
    check_ops_on_layout(&mut layout, [advance(50)]);
    let offset = transform(&layout).offset_y;
    assert!(-700. < offset && offset < -20., "{offset}");
    assert_eq!(rows(&layout), (-offset, 720.));

    // In place: drawn like a workspace, not cropped.
    check_ops_on_layout(&mut layout, [advance(10_000)]);
    assert_eq!(transform(&layout), IN_PLACE);
    let (top, bottom) = rows(&layout);
    assert!(top < -100_000. && bottom > 100_000.);

    // Hiding: the same bounds on the way out, down to nothing at the last frame.
    check_ops_on_layout(&mut layout, [Op::ToggleScratchpad(1)]);
    assert_eq!(rows(&layout), (0., 720.));
    check_ops_on_layout(&mut layout, [advance(50)]);
    let offset = transform(&layout).offset_y;
    assert!(-700. < offset && offset < -20., "{offset}");
    assert_eq!(rows(&layout), (-offset, 720.));
    // Turned back at the very end of the hide: the frame at progress 0.
    check_ops_on_layout(&mut layout, [advance(10_000)]);
    assert_eq!(transforms(&layout), []);

    // An ordinary console travels its band: the rows on screen at the first frame are those
    // under the band (360 to 720, where it has nothing), never rows below the output.
    let mut layout = one_hidden_full_width();
    reload_with(&mut layout, 1, sliding(0.5, true));
    check_ops_on_layout(&mut layout, [Op::ToggleScratchpad(1), Op::Communicate(2)]);
    assert_eq!(transform(&layout), slid(-360.));
    assert_eq!(rows(&layout), (360., 720.));
}

#[test]
fn a_hiding_slide_is_not_lifted_over_a_scratchpad_shown_under_the_top_layer() {
    // sp1 and sp2 slide, sp3 fades.
    let mut layout = one_hidden_full_width();
    check_ops_on_layout(
        &mut layout,
        [
            add(3),
            to_scratch(Some(3), 2, false),
            add(4),
            to_scratch(Some(4), 3, false),
        ],
    );
    layout.update_config(&parse(
        r#"
        scratchpad "sp1" { height 0.5; position "top"; slide-from-top; }
        scratchpad "sp2" { height 0.5; position "top"; slide-from-top; }
        "#,
    ));

    // One slide replaces another: both are in front of the bar, the incoming one on top.
    check_ops_on_layout(&mut layout, [Op::ToggleScratchpad(1), advance(10_000)]);
    check_ops_on_layout(&mut layout, [Op::ToggleScratchpad(2), advance(50)]);
    assert_eq!(shown(&layout), shown_on(1, 2));
    assert_eq!(above_top_layer(&layout), [true, true]);

    // The incoming one arrives first (here: its animation is replaced by a still state while
    // the other is still on its way out): the outgoing one goes under the bar with it.
    check_ops_on_layout(&mut layout, [advance(10_000)]);
    check_ops_on_layout(&mut layout, [Op::ToggleScratchpad(3), advance(50)]);
    // sp3 fades in under the bar; sp2, sliding out, must not cover it from above the bar.
    assert_eq!(shown(&layout), shown_on(1, 3));
    assert_eq!(above_top_layer(&layout), [false, false]);

    // With nothing shown, a hiding slide passes in front of the bar.
    check_ops_on_layout(&mut layout, [advance(10_000), Op::ToggleScratchpad(1), advance(10_000)]);
    check_ops_on_layout(&mut layout, [Op::ToggleScratchpad(1), advance(50)]);
    assert_eq!(shown(&layout), []);
    assert_eq!(above_top_layer(&layout), [true]);
}

#[test]
fn a_sliding_console_is_not_lifted_while_a_window_is_dragged_over_it() {
    let mut layout = one_hidden_full_width();
    reload_with(&mut layout, 1, sliding(0.5, true));
    check_ops_on_layout(
        &mut layout,
        [Op::ToggleScratchpad(1), Op::Communicate(2), advance(50)],
    );
    assert_eq!(above_top_layer(&layout), [true]);
    let offset = transform(&layout).offset_y;
    let y = 344. + offset - 5.;
    assert_eq!(under(&layout, 100., y), Some(2));

    // The dragged window and the insert hint are drawn with the workspaces, under the top
    // layer: the console must not be lifted above them.
    check_ops_on_layout(&mut layout, drag(2, (100., y), (900., 400.)));
    assert!(matches!(
        layout.interactive_move,
        Some(InteractiveMoveState::Moving(_))
    ));
    // The hint is computed with the render elements, before each frame is drawn.
    layout.update_render_elements(None);
    let mon = layout.monitors().next().unwrap();
    assert!(mon.insert_hint.is_some());
    assert_eq!(above_top_layer(&layout), [false]);

    check_ops_on_layout(&mut layout, [Op::InteractiveMoveEnd { window: 2 }]);
    layout.update_render_elements(None);
    let mon = layout.monitors().next().unwrap();
    assert!(mon.insert_hint.is_none());
    assert_eq!(above_top_layer(&layout), [true]);
}

#[test]
fn the_slide_distance_includes_the_shadow_below_the_windows() {
    let mut options = Options::default();
    options.layout.shadow.on = true;
    let mut layout = check_ops_with_options(
        options,
        [
            Op::AddOutput(1),
            add(1),
            add(2),
            to_scratch(Some(2), 1, false),
            Op::CompleteAnimations,
        ],
    );
    reload_with(&mut layout, 1, sliding(0.5, true));
    check_ops_on_layout(&mut layout, [Op::ToggleScratchpad(1), Op::Communicate(2)]);
    let [(2, tile)] = sp1_tiles(&layout)[..] else {
        panic!("{:?}", sp1_tiles(&layout));
    };
    assert_eq!(tile.loc.y + tile.size.h, 344.);
    // The default shadow reaches 5 (offset) + 5 (spread) + 45 (three sigma of softness 30) below
    // the window: 399, below the band's 360.
    check_ops_on_layout(
        &mut layout,
        [
            Op::CompleteAnimations,
            Op::ToggleScratchpad(1),
            Op::CompleteAnimations,
            Op::ToggleScratchpad(1),
        ],
    );
    assert_eq!(transform(&layout), slid(-399.));
}

#[test]
fn the_slide_distance_ignores_windows_scrolled_out_of_view() {
    let mut layout = one_hidden_full_width();
    reload_with(&mut layout, 1, sliding(0.5, true));
    show_sp1(&mut layout);
    // Window 2 fills the band; window 3, fullscreen in the next column, is off the screen.
    check_ops_on_layout(
        &mut layout,
        [
            add(3),
            Op::FullscreenWindow(3),
            Op::Communicate(3),
            Op::FocusColumnFirst,
            Op::MaximizeColumn,
            Op::Communicate(2),
            Op::CompleteAnimations,
            Op::Refresh { is_active: true },
        ],
    );
    let tiles = sp1_tiles(&layout);
    let (_, off_screen) = tiles.iter().find(|(id, _)| *id == 3).unwrap();
    assert!(off_screen.loc.x >= 1280., "{tiles:?}");
    assert_eq!(off_screen.size.h, 720., "{tiles:?}");

    check_ops_on_layout(
        &mut layout,
        [Op::ToggleScratchpad(1), Op::CompleteAnimations, Op::ToggleScratchpad(1)],
    );
    // The band, not the fullscreen window nobody sees.
    assert_eq!(transform(&layout), slid(-360.));
}

#[test]
fn only_the_workspace_with_the_keyboard_focus_draws_as_active() {
    // What `Monitor::update_render_elements()` passes on: (to its workspaces, to its
    // scratchpads, of which only the shown one takes it). The focus ring's state itself is not
    // readable from here.
    let split = |layout: &Layout<TestWindow>, is_active: bool| {
        let mon = layout.monitors().next().unwrap();
        let (workspaces, off_list) = mon.nuri_split_active(is_active);
        (workspaces, off_list.scratchpad)
    };
    let mut layout = one_hidden_full_width();
    assert_eq!(split(&layout, true), (true, true));
    assert_eq!(split(&layout, false), (false, false));

    // Shown, from the first frame of the show: the workspace underneath is inactive.
    check_ops_on_layout(&mut layout, [Op::ToggleScratchpad(1)]);
    assert_eq!(split(&layout, true), (false, true));
    assert_eq!(split(&layout, false), (false, false));
    layout.update_render_elements(None);

    // On its way out: the workspace is active again at once.
    check_ops_on_layout(&mut layout, [Op::CompleteAnimations, Op::ToggleScratchpad(1)]);
    assert_eq!(anim(&layout, 1), (false, true, 1.));
    assert_eq!(split(&layout, true), (true, true));
    layout.update_render_elements(None);
}
