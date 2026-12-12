# niri internals: notes from working on nuri

What we learned about niri's code while building nuri features, so the next change starts from
knowledge instead of rereading 5,000-line files. Facts only, each checked in the code (paths are
relative to the repo root, line numbers drift with upstream). Add to it whenever a feature teaches
something; correct it when upstream changes. Fork rules and workflow are in [CLAUDE.md](CLAUDE.md).

## Layout structure

- `Layout` (`src/layout/mod.rs`) → monitors → `Workspace` (`src/layout/workspace.rs`) → a
  `ScrollingSpace` (`src/layout/scrolling.rs`, the columns) and a `FloatingSpace`
  (`src/layout/floating.rs`).
- `ScrollingSpace` holds `columns: Vec<Column<W>>` and a parallel `data: Vec<ColumnData>` cache,
  which must be refreshed with `self.data[idx].update(col)` after changing a column.
- `Column` holds `tiles: Vec<Tile<W>>` and a parallel `data: Vec<TileData>`: the requested height
  (`WindowHeight`) and a cached size per tile. Columns have a stable `ColumnId`; indices shift.
- The `Workspace` wrappers (`set_fullscreen`, `set_maximized`, …) run first: they deal with
  floating windows (`restore_to_floating`) and then call the `ScrollingSpace` method.

## Pending vs actual sizing mode

- `Column::is_pending_fullscreen` / `is_pending_maximized` change **immediately** when a request
  arrives. `Column::sizing_mode()` reads the tiles' **actual** state, which lags until the client
  commits the new size (it reports fullscreen if *any* tile is).
- Decide on the pending flags. `sizing_mode()` is for rendering and view-offset bookkeeping.
- A column can leave fullscreen or maximized **without** `set_fullscreen(false)` /
  `set_maximized(false)`: `Column::add_tile_at` clears both pending flags on a non-tabbed column,
  and the width actions (preset width, set width, toggle full width) clear `is_pending_maximized`.
  State tied to "while this column is fullscreen" must cope with that.
- `view_offset_to_restore` (the view position to go back to after fullscreen) is set in
  `ScrollingSpace::update_window` when the active column goes from normal to non-normal by
  *actual* sizing mode, and taken on the way back. Removing the active column clears it.
  `verify_invariants` asserts that it is only set while the active column is non-normal.

## Fullscreen and maximize in a shared column

- Fullscreening or maximizing a window that shares a non-tabbed column expels it into a new column
  just right of the source (`consume_or_expel_window_right`) before the column goes fullscreen. The
  maintainer calls this intended (a fullscreen column is a regular column you can switch away from)
  and calls restoring it afterwards the real fix (issue #426). In a tabbed column the window stays.
- `Column::set_fullscreen` / `set_maximized` assert that the column has one tile, unless it is
  tabbed (and `verify_invariants` checks it).
- A fullscreen **tabbed** column fullscreens every tab, hidden ones included (every tile's window
  must follow the column's pending sizing mode, an invariant), and focusing another tab shows that
  one fullscreen. Switching `display_mode` to `Tabbed` before `set_fullscreen` therefore avoids the
  expel (the rejected in-place variant of fullscreen-restore, ROADMAP.md).
- `update_tile_sizes()` is the funnel every sizing change goes through (set_fullscreen,
  set_maximized, width actions, tile removal): a hook at its start sees a column return to normal
  however it happened.
- **The tab indicator can take room** (`place-within-column`): `extra_size()`, `width()` and
  `tiles_origin()` add it whenever the column is tabbed (width only while actual sizing is normal).
  Changing `display_mode` outside `ScrollingSpace::set_column_display` changes the column width
  without updating `ScrollingSpace::data` and fails "column data must be up to date". The
  randomized tests found this in 200k cases; the unit tests did not.
- The tab indicator is drawn only when the *actual* sizing mode is normal, so between a fullscreen
  request and the client's commit a tabbed column shows it.

## Heights

- `WindowHeight` is `Auto { weight }`, `Fixed(h)` or `Preset(idx)`. A column may hold **at most one
  `Fixed`**. Setting a height on a second window turns the earlier `Fixed` into an `Auto` weight.
- `remove_tile_by_idx` resets the weight of the last remaining tile to 1 (an invariant). So moving a
  window out of a two-window column and back loses the ratio unless the heights are saved for the
  whole column, not just for the window that moves.
- `remove_tile_by_idx` on the last tile removes the whole column (`remove_column_by_idx`).
- `add_tile_to_column(col_idx, Some(row), tile, activate)` inserts with `WindowHeight::auto_1()` and
  activates the column only when `activate` is true.

## Tests

- Layout tests drive an `Op` enum (`src/layout/tests.rs`); `check_ops` / `check_ops_on_layout` apply
  each op and call `verify_invariants()` after every one. New layout operations go into `Op`, which
  enrols them in the randomized (proptest) tests too (`RUN_SLOW_TESTS=1`, `make test-slow`).
- Useful ops: `FullscreenWindow(id)` and `MaximizeWindowToEdges { id }` **toggle**;
  `SetFullscreenWindow { window, is_fullscreen }` sets; `Communicate(id)` makes the test window
  commit its requested size (moves actual state to pending); `CompleteAnimations`;
  `CloseWindow(id)` removes the window.
- Inspect results with `layout.active_workspace().unwrap().scrolling().columns()` and
  `col.tiles()` (each yields `(tile, offset)`); `tile.tile_size()` for sizes after `Communicate`.
- Run one module fast: `cargo test -p niri --lib <name>`.
- **Prove each test by breaking the feature**: disable the code under test and check that the test
  fails. On fullscreen-restore, the first heights test passed without the height-restore code (a
  single fixed height survives on its own); only the weights case exercises it.
- `verify_invariants` (`Column` and `ScrollingSpace`) is the best map of what must hold: one tile
  per non-normal non-tabbed column, a lone tile's weight is 1, one fixed height, caches up to date,
  every tile's pending sizing mode equal to its column's.
- **Always run the long randomized run before a layout change lands**
  (`PROPTEST_CASES=200000`, see CLAUDE.md): it explores configs the unit tests never set
  (place-within-column tab indicators, 1×1 windows, several outputs). A failure prints a "minimal
  failing input" op list; turn it into a unit test (`Op::UpdateConfig` takes a `LayoutPart`) to
  reproduce in a fraction of a second. proptest also writes `proptest-regressions/`: delete it, it
  is not part of the fork.
- Column internals such as `display_mode` are private to `scrolling`; a test can tell tabbed from
  normal by the tile offsets from `Column::tiles()` (equal y when tabbed).

## Where to put fork code

- A **child module** of a layout file can reach its private fields: Rust privacy is per module,
  and descendants see private items. nuri features therefore live in
  `src/layout/scrolling/<feature>.rs`, declared with one `mod <feature>;` line in
  `src/layout/scrolling.rs` and holding `impl<W: LayoutElement> ScrollingSpace<W> { … }` blocks.
  The upstream file then carries only small hooks marked `// nuri(<feature>): …`.
- Tests: `src/layout/tests/nuri_<feature>.rs`, one `mod` line in `src/layout/tests.rs`.

## Rendering

- The tty (DRM) backend **skips software EGL renderers** (llvmpipe): `failed to initialize renderer,
  falling back to primary gpu: software EGL renderers are skipped`. With no hardware renderer niri
  still starts and `niri msg` answers, but nothing is drawn: the screen stays black, there is no
  output (`niri msg outputs` empty) and layer-shell clients such as noctalia's bar are closed with
  `no output for new layer surface, closing`. Hyprland, in contrast, runs on software rendering.
- In a libvirt VM that means a `virtio-vga-gl` device with `<acceleration accel3d='yes'/>` and Spice
  with `<listen type='none'/>` and `<gl enable='yes' rendernode='/dev/dri/renderD128'/>`. A healthy
  start logs `initializing the primary renderer` and `niri msg outputs` lists `Virtual-1`.
- **Fading a group of elements needs an offscreen pass.** Giving each element the alpha makes the
  overlaps show through (a window over its shadow, a popup over its window). niri renders the group
  into an `OffscreenBuffer` (`src/render_helpers/offscreen.rs`) and draws the one texture with
  `with_alpha()`, as a tile does for its open and alpha animations. Scaling needs no offscreen:
  wrapping every element in a `RescaleRenderElement` with the same origin scales the group about
  that point (the overview zoom, `MonitorRenderElement`).
- Windows drawn only inside an offscreen need `LayoutElement::set_offscreen_data()` with the
  offscreen's id and element states, or `Niri::update_primary_scanout_output()` finds their
  surfaces not presented (frame callbacks, the primary scanout output). It nests: an inner
  offscreen's states are kept and the id replaced.
- An offscreen element can reach a monitor's element list through the variants it already has
  (`TileRenderElement::Offscreen` → `ScrollingSpaceRenderElement` → `WorkspaceRenderElement` →
  `CropRenderElement` → `MonitorInnerRenderElement::Workspace`), so fork code needs no new
  variant in an upstream `niri_render_elements!` enum (the scratchpad fade, 2026-12-11).
- **`ScrollingSpace::render()` does not cull**: it pushes every column, including those scrolled
  far out of view, and relies on the output's damage tracking to skip them. `OffscreenBuffer`
  sizes its texture to the bounding box of the elements it is given (`encompassing_geo`), so
  rendering a whole workspace offscreen can ask for a texture many outputs wide, beyond the GL
  texture size limit (the render then fails). Crop first: `CropRenderElement::from_element()`
  with the output's rectangle returns `None` for an element entirely outside, which is the
  culling, and clips the rest (`Monitor::nuri_scratch_offscreen_crop()`). The crop is only for
  the offscreen pass; direct rendering keeps upstream's "crop nothing" bounds.
- `Tile::render()` starts with `set_offscreen_data(None)`, so offscreen data set by an outer
  offscreen pass does not go stale: the first direct render after the pass clears it.
- **Moving a group of elements needs no offscreen pass.** An offscreen is needed only to blend
  the group as one image (alpha). A translation is the same for every element, so relocating
  each one by the same offset (`RelocateRenderElement`) is exact, as the workspaces do during a
  switch. The scratchpad's `slide-from-top` (2026-12-12) is drawn this way, so none of the
  offscreen notes above apply to it: the windows are ordinary elements, with their own frame
  callbacks and scanout state, and no texture is allocated. What must go along with the offset:
  **one** offset, rounded to physical pixels once, used for both the relocation and the
  position given to `XrayPos` (or xray backgrounds are sampled for a place the window is not
  at, or drift by a pixel against it); and the crop to the output's height, given in the
  coordinates *before* the relocation, so the crop bounds move the other way (by minus the
  offset), infinite horizontally like upstream's crop during a workspace switch (the HACK
  comment in `Monitor::render_workspaces()`: a real horizontal bound cuts pixel shaders).

## Render order and input routing

- **The first element pushed is the topmost.** `Niri::render()` (`src/niri.rs`) pushes, in order:
  overlay layer (pop-ups, then surfaces), then either the top layer, the interactively moved
  window, the insert hint between workspaces, bottom and background layer *pop-ups*,
  `Monitor::render_workspaces()`, bottom and background layer surfaces and each workspace's
  background; or, when `Monitor::render_above_top_layer()`, the workspaces first and only the
  background layer under them (no top or bottom layer). Then workspace shadows and the backdrop.
  So anything `render_workspaces()` pushes first sits above the normal workspaces but below the
  bar, and below bottom/background layer pop-ups; whatever it pushes last dims everything after
  it, the wallpaper included. Inside, `render_workspaces()` draws four passes per workspace:
  floating windows moving between workspaces, floating windows (then the insert hint), scrolling
  windows moving between workspaces, scrolling windows.
- **Putting something between the layers costs one line**, because `render_inner()` is a flat
  list of pushes: nuri's `mon.nuri_render_sliding(…)` sits between
  `push_popups_from_layer!(Layer::Top)` and `push_normal_from_layer!(Layer::Top)` in the branch
  without a fullscreen window, and draws the scratchpads that slide from the top, while they
  slide, in front of the bar and behind its pop-ups. What that position gives for free: the lock
  screen and the screenshot UI `return` earlier in the function, so neither ever reaches it;
  the pointer, the screen transition, the exit dialog, the config error, the hotkey overlay,
  Alt-Tab and the overlay layer are pushed before it. The other branch
  (`render_above_top_layer()`) has no top layer and no hook, so whatever decides "drawn by the
  hook" must be false there, or that thing is drawn by nobody
  (`Monitor::nuri_scratch_is_above_top_layer()` has that guard). The guard is defensive and
  **has no test that fails without it** (a mutation run on 2026-12-12 passed): the hook
  `nuri_scratch_fullscreen_window_above_top_layer()` answers "no fullscreen above the top
  layer" while the *shown* scratchpad animates, so the two coincide only when a slide
  scratchpad is still sliding out while another, already still, one holds a fullscreen window
  (for example after a reload that turns the animation off in the middle of the hide). `niri-visual-tests` calls `render_workspaces()`
  without the hook, which only matters if it ever shows a scratchpad.
- **Frame callbacks and the primary scanout output do not depend on where an element is in the
  list** (read 2026-12-12). `update_primary_scanout_output()` walks
  `Layout::windows_for_output_mut()` (hooked: it includes the scratchpads' windows) and looks
  each surface up in the frame's `RenderElementStates` by its element id
  (`Id::from_wayland_resource(surface)`, or the offscreen's id when the window has offscreen
  data); `send_frame_callbacks()` walks the same iterator and only compares the surface's stored
  primary scanout output with the output. Neither knows the order of the elements, so elements
  moved to another place in the order (but not into an offscreen) need nothing.
- **Input order is separate from render order** (`contents_under()`, `window_under()` and the
  `is_sticky_obscured_under` check each encode it again). Drawing something above the top layer
  without also changing those leaves the top layer winning the clicks: fine for a quarter-second
  animation, wrong for a resting state (a covered surface would be invisible and still
  clickable). That is why the sliding scratchpad goes back under the top layer when it arrives.
- `render_above_top_layer()` is `fullscreen_window_above_top_layer().is_some()`, and that function
  is the one funnel for "is a fullscreen window over the bar": rendering, `contents_under`,
  `is_sticky_obscured_under`, keyboard focus of layer surfaces, layer pop-up constraints in
  `xdg_shell.rs` and on-demand VRR all go through it. It returns `None` while the monitor is
  switching workspaces or in the overview (only a stationary view goes above the bar).
- **Input mirrors the render order** in `Niri::contents_under()`: overlay layer, hot corner, top
  layer, the moved window, bottom/background pop-ups, `Layout::window_under()`, bottom/background
  surfaces. `Niri::window_under()` (activation, focus-follows-mouse, clicks) checks
  `is_sticky_obscured_under` (overlay/top layer and hot corner) and `is_layout_obscured_under`
  (bottom/background pop-ups) before asking the layout, and returns `None` when the lock screen,
  screenshot UI, Alt-Tab or exit dialog is open. `Monitor::window_under()` is the single layout
  hit-test (`resize_edges_under()` beside it), and it works in render coordinates: a workspace
  mid-switch is hit where it is drawn.
- **Clicks** (`State::on_pointer_button`, `src/input/mod.rs`): release binds, then the Alt-Tab UI,
  then mouse binds (`mods_with_mouse_binds`), overview right-click, `Mod`+middle-click, then
  `window_under_cursor()` (move with `Mod`+left, resize with `Mod`+right, activate), then the
  overview workspace click, then "focus the output". A branch that consumes the click inserts the
  button into `suppressed_buttons` (its release is then dropped too) and returns before
  `pointer.button()`, so the client under the pointer never sees it. Check `pointer.is_grabbed()`
  first: a pop-up grab needs the click to dismiss itself.
- Horizontal gestures name a workspace: touchpad three-finger swipes and `SpatialMovementGrab` pass
  the active workspace's index (`mon.active_workspace_ref()`), the overview passes the one under
  the pointer. `Layout::view_offset_gesture_begin()` cancels the gesture everywhere else;
  `Layout::refresh()` cancels it on inactive workspaces every refresh.
- A drag (`InteractiveMoveState`): `Starting` keeps the window in its workspace (and
  `Layout::refresh()` unwraps a lookup of it in the workspace list), `Moving` takes the tile out
  of the layout entirely (`IPC workspace_id: None`) and draws it with
  `render_interactive_move_for_output()`, right under the top layer (pushed just after it; the
  first bullet of this section has the order). The insert hint is computed in
  `Layout::update_render_elements()` → `update_insert_hint()`, from `Monitor::insert_position()`,
  whose result both `update_insert_hint()` and `interactive_move_end()` look up with
  `idx_of_ws(id).unwrap()`.
- New windows' first size: `send_initial_configure()` (`src/handlers/xdg_shell.rs`) configures
  for `mon.active_workspace_ref()` unless a window rule names a workspace; the maximize and
  fullscreen requests of an unmapped window redo it the same way (four more sites).
- Animations: `Animation::new(clock, from, to, velocity, config)`; with `config.off` the value is
  `from` until the clock moves and `is_done()` at once, so the next `advance_animations()` drops
  it. `value()` can overshoot with an underdamped spring, `clamped_value()` cannot. Restarting from
  `anim.value()` is how niri reverses an animation without a jump.

## Config loading

- `NIRI_CONFIG` or `-c` makes the path explicit: never created when missing. Without it the path
  is `~/.config/niri/config.kdl` (falling back to `/etc/niri/config.kdl`), created from the default
  config when missing.
- An invalid config at startup makes niri run with the built-in default config plus an error
  notification (`src/main.rs`). On live reload an invalid config keeps the previous one.
- niri sets `XDG_CURRENT_DESKTOP=niri` itself and removes `NIRI_CONFIG` from its environment after
  reading it, so spawned programs do not inherit it.

## Built-in UI

- **The hotkey overlay lists a fixed set of actions**, plus any bind that carries a
  `hotkey-overlay-title` (`src/ui/hotkey_overlay.rs`). A bind of a fork action without a title is
  never listed, so the "FIXME: Unknown" name of an unhandled action cannot show for it; a fork
  action needs no arm there, only a title in the config (checked 2026-12-12, after a reviewer
  reported the opposite).

## Scratchpad hook map

nuri(scratchpad) keeps scratchpads outside every workspace list: each `Monitor` holds its own in
`Monitor::nuri_scratchpads`, and `Layout::nuri_scratchpads` holds them while there are no outputs
(`src/layout/scratchpad.rs`, tests in `src/layout/tests/nuri_scratchpad.rs`). niri has no single
place to look up windows: about twenty `Layout` functions loop over `mon.workspaces` themselves,
and any window they cannot find is a silent no-op at best and an `unwrap()` crash at worst. Each
of those functions therefore carries a `// nuri(scratchpad)` prologue that delegates to the module.

What each hook is for (classes: **crash** = upstream unwraps the lookup, **per-window** = silently
misses scratch windows otherwise, **per-frame** = animations, config, refresh, **routing** = a
shown scratchpad acts as the active workspace, **list** = keeps scratchpads out of lists):

| Function (`src/layout/mod.rs` unless noted) | Class |
|---|---|
| `popup_target_rect`, `should_trigger_focus_follows_mouse_on`, `move_to_output` (by id, or the focused window of a shown scratchpad), `add_window` (NextTo, Workspace(id), the default height; also Auto/Output into a shown scratchpad); `monitor.rs`: `windows` (with the scratchpads' windows, so `Layout::move_to_workspace` by id finds the monitor through `Monitor::has_window`, its only user, and `Monitor::move_to_workspace` takes it out) | crash |
| `remove_window`, `update_window`, `find_window_and_output` and `_mut`, `scroll_amount_to_activate`, `activate_window` and `_without_raising` (they also show the scratchpad), `windows_for_output` and `_mut`, `with_windows` (IPC: `workspace_id` None, no position) and `_mut`, `windows`, `interactive_resize_begin/update/end`, `store_unmap_snapshot`, `clear_unmap_snapshot`, `start_close_animation_for_window` | per-window |
| `workspaces_mut` (one changed line: monitors chain `Monitor::nuri_workspaces_mut()`, plus the no-outputs list). It covers the ~22 per-window functions that already go through it (fullscreen, maximize, floating, widths and heights by id, `descendants_added`, `center_window`, `consume_or_expel_*`, interactive move and DnD loops, `start_open_animation_for_window`) and the callers outside the layout (`src/input/mod.rs` urgency, opacity and under-mouse focus, `src/niri.rs` MRU), all per-window or per-id | per-window |
| `find_workspace_by_ref` (a scratch workspace id is never a reference target); `set_workspace_name` and `unset_workspace_name` (without a reference they went through `active_workspace_mut()` and named the shown scratchpad, found by the randomized test) | list |
| `src/ui/mru.rs` `WindowMru::new` (Alt-Tab lists scratchpad windows; picking one goes through `activate_window`) | per-window |
| `active_workspace_mut` (one changed line: `Some(mon.active_workspace())`); `monitor.rs`: `active_workspace`, `active_window` (one changed line: `nuri_active_workspace_ref()` for `active_workspace_ref()`), `move_to_workspace` and `move_column_to_workspace` (move out of a shown scratchpad) | routing |
| `monitor.rs`: `activate_workspace_with_anim_config` (every index switch hides), `workspace_switch_gesture_begin`; `set_monitors_overview_state` (overview open hides); `remove_output` (at the start the output's scratchpads wait in the no-outputs list; at the end, after the upstream `match` that gained a `;`, `nuri_scratch_attach_waiting()` puts them, hidden, on the new primary monitor, or leaves them there without outputs); `add_output` (the same end call, after the same `;`) | routing |
| `refresh` (a shown scratchpad takes `is_focused` from the normal workspace; at the end the scratchpads' own refresh, given upstream's `ongoing_scrolling_dnd`, which also hides one whose last window left), `advance_animations`, `update_shaders`, `update_options`, `verify_invariants`; `monitor.rs`: `new`, `advance_animations`, `are_animations_ongoing`, `update_render_elements`, `update_config`, `update_shaders`, `update_output_size` | per-frame |
| `src/layout/tests.rs`: `Op::apply` (the test ops that search windows by hand), the two `Op` variants and the `every_op` entries | tests |

Deliberately **not** hooked: `Layout::workspaces()` (ext-workspace, IPC `Workspaces` and
`touch_overview_grab.rs` build lists from it; two of the three lookups in `move_grab.rs` ask
`Layout::nuri_workspaces()` instead, see the review fixes below), `Layout::active_workspace()`
and `Monitor::active_workspace_ref()`. Both keep returning the normal workspace under a shown
scratchpad; a caller that means "the workspace the focused window is in" uses
`Layout::nuri_focus_workspace()` (was `nuri_active_workspace()`; it may answer the pinned layer)
or `Monitor::nuri_active_workspace_ref()` (never the pinned layer) instead. Every caller,
audited on 2026-12-11 (`grep -rn 'active_workspace()\|active_workspace_ref()' src`):

| Caller | Gets | Why |
|---|---|---|
| `src/ipc/server.rs` `ipc_refresh_workspaces` (`focused_ws_id`) | the workspace underneath | IPC `Workspaces` has no scratchpads; the focused workspace must be one in the list (noctalia) |
| `src/a11y.rs` `refresh_a11y` | the workspace underneath | it looks the id up in `Layout::workspaces()` and unwraps, to announce "Workspace N" |
| `src/input/mod.rs`, the two horizontal-gesture sites (`mon.active_workspace_ref()`, the three-finger touchpad swipe and the Mod+middle-button drag) | the workspace underneath | they turn the id into a workspace index; `Layout::view_offset_gesture_begin()` then routes that index to the shown scratchpad |
| `src/handlers/xdg_shell.rs`, the `.or_else(\|\| layout.active_workspace())` fallbacks | the workspace underneath | only reached without a monitor, when nothing can be shown |
| `src/handlers/xdg_shell.rs`, the five configure sites | **the scratchpad** (`nuri_active_workspace_ref()`) | the window opens there |
| `src/input/mod.rs` `focus-window-previous` with `scope=workspace` | **the scratchpad** (`nuri_current_workspace()`, which under no scratchpad is the active workspace plus the monitor's pinned windows) | "the current workspace's windows" are the scratchpad's while it is shown (fixed 2026-12-11) |
| `src/input/mod.rs` `Action::SetDynamicCastWindow` | **the scratchpad** (`nuri_focus_workspace()`) | it casts the focused window (fixed 2026-12-11; before, it cast a window under the overlay) |
| `src/ui/mru.rs` `WindowMru::new` | **the scratchpad** | `on_current_workspace` (the Alt-Tab workspace scope) is true for the shown scratchpad's windows and false for the workspace under it (`Monitor::nuri_scratch_is_shown()`, fixed 2026-12-11; before, both were "current") |
| `Monitor::active_workspace()` (mutable) and its users, such as `Layout::move_column_to_output` and `Monitor::move_down/up`, `focus_down/up` | **the scratchpad** | focused-window actions |

Stage 2 (the overlay, 2026-12-11) added the hooks below. Rendering, hit-testing, the insert hint
and the drop live in `src/layout/monitor/scratchpad_overlay.rs`, a child module of `monitor` so it
can read the monitor's private fields; input that is not the layout's in
`src/input/nuri_scratchpad.rs`; the IPC decision in `src/ipc/server/nuri_scratchpad.rs`.

| Function | Hook | Class |
|---|---|---|
| `monitor.rs`: `render_workspaces` | draws the visible scratchpads (shown first, then those fading out) and the dim backdrop before the workspaces | overlay |
| `monitor.rs`: `window_under`, `resize_edges_under` | a shown scratchpad covers the output: its window, or nothing on the backdrop | overlay |
| `monitor.rs`: `fullscreen_window_above_top_layer` | while a scratchpad is visible, only its own fullscreen window, and only when shown and still | overlay |
| `monitor.rs`: `are_transitions_ongoing` | the fade counts as a transition, so pointer focus is not refreshed during it (`niri.rs`, like a workspace switch) | overlay |
| `monitor.rs`: `active_window_visual_rectangle` (one changed line: `nuri_active_workspace_ref()`) | warp-mouse-to-focus, tablet mapping and pointer clamping use the scratchpad's window | routing |
| `monitor.rs`: `update_render_elements` | an insert hint in the shown scratchpad gets its render location (upstream looks the id up in the list and logs an error) | overlay |
| `mod.rs`: `interactive_move_begin`; `interactive_move_update` (`tile_pos` of a `Starting` move); `interactive_move_end` (drop); `update_insert_hint` | a drag starts, animates and drops inside the shown scratchpad; a drop on a monitor showing one goes into it | drag |
| `mod.rs`: `refresh` (start) | the `Starting` lookup that unwraps (a press on a scratchpad window) | crash |
| `mod.rs`: `view_offset_gesture_begin`, `_update`, `_end` | a horizontal gesture on the active workspace of a monitor showing a scratchpad scrolls the scratchpad | routing |
| `src/input/mod.rs`: `on_pointer_button` (an `else if` arm after the window branch), plus the `mod nuri_scratchpad;` line | a click on the backdrop hides the scratchpad and is consumed | input |
| `src/input/mod.rs`: `do_action` (one arm for the three scratchpad actions) | `State::nuri_scratchpad_action()` in `src/input/nuri_scratchpad.rs` | input |
| `src/handlers/xdg_shell.rs`: the five `mon.active_workspace_ref()` that configure an unmapped window | `mon.nuri_active_workspace_ref()`: the shown scratchpad, where the window will open | routing |
| `src/ipc/server.rs`: `ipc_refresh_windows` (one call before sending, which compares the events with the state from before them), plus the `mod` line | a refresh where a window enters a scratchpad sends one full `WindowsChanged`. A window dragged from a workspace and dropped into a scratchpad has no event to compare (no workspace during the drag, none after), so the layout flags that drop (`Layout::nuri_scratch_take_ipc_resync()`) and the next refresh sends the full list as well | IPC |

The review fixes, the `scratchpad` config section and the `open-in-scratchpad` window rule
(2026-12-11) added these:

| Function | Hook | Class |
|---|---|---|
| `src/layout/workspace.rs`: the `nuri_band` field (3 lines: the struct and both constructors; `nuri_height` until `width` and `position` were added on 2026-12-12) and `update_output_size` | the working area of a workspace that uses a band of it (`Workspace::nuri_working_area()`), see "Working area and view size" below | sizing |
| `niri-config/src/animations.rs`: four places, each marked (the `Animations` field, its default, the `AnimationsPart` field with its `#[knuffel(child)]`, the `merge_clone!` list); the `parse` snapshot in `lib.rs` gained the entry | the `scratchpad-open-close` animation; the type and its decoder are in `niri-config/src/scratchpad.rs` | config |
| `src/niri.rs`: `render_inner` (one call between the top layer's pop-ups and its surfaces) | a scratchpad sliding from the top is drawn in front of the top layer, see "Render order and input routing" | overlay |
| `mod.rs`: `with_options_and_workspaces` (a `let` before the struct literal, whose `nuri_scratchpads` line it feeds) | `Scratchpads::from_config()`: the scratchpads the config names exist from the start | config |
| `mod.rs`: `update_config` (first line) | `nuri_scratch_update_config()`: a reload creates the newly named ones and gives every scratchpad its settings | config |
| `monitor.rs`: `update_render_elements` (the existing hook now passes `self.view_size`) | the backdrop is sized from the monitor, not from a scratchpad | overlay |
| `niri-config/src/lib.rs`: the `mod` line, the `Config::nuri_scratchpads` field, `"scratchpad"` in the multipart list and its `match` arm; the `parse` snapshot gained `open_in_scratchpad: None` and `nuri_scratchpads: []` | the `scratchpad "name" { }` section (`niri-config/src/scratchpad.rs`) | config |
| `niri-config/src/window_rule.rs`: one field; `src/window/mod.rs`: one field of `ResolvedWindowRules` and one `if let` in `compute` | the `open-in-scratchpad` rule | rule |
| `src/handlers/xdg_shell.rs`: one `let ws = …` statement after each of the five places that pick the workspace an unmapped window is configured for (since 2026-12-12 it calls `nuri_ws_configure()`, see the next table) | a window with the rule is sized for its scratchpad | rule |
| `src/handlers/compositor.rs`: two lines after the `Configured` state is unpacked at map | `nuri_scratch_rule_target()` replaces `workspace_id`, so the target is `AddWindowTarget::Workspace(<scratch id>)`, below `NextTo(parent)` | rule |
| `src/input/mod.rs`: `focus-window-previous` (one changed line: `nuri_current_workspace()`) and `SetDynamicCastWindow` (one changed line: `nuri_focus_workspace()`) | see the caller table above | routing |
| `src/input/mod.rs`: `on_pointer_button` (the existing hook now passes `button`), `on_touch_down` and `on_tablet_tool_tip` (one statement each right after `contents_under()`, which must stay before it: the contents are those from before the hide) | left and right clicks, touch taps and pen taps on the backdrop hide the scratchpad | input |
| `src/ui/mru.rs`: `WindowMru::new` (one line after `on_current_workspace`) | see the caller table above | routing |
| `src/tests/mod.rs`: the `mod` line | client-server tests of the rule and the console size (`src/tests/nuri_scratchpad.rs`) | tests |
| `src/layout/tests.rs`: `Op::NuriScratchpadConfig`, its `apply` arm and `every_op` entries | scratchpad settings changing at any time, in the randomized tests | tests |
| `mod.rs`: `advance_animations`, the drag-and-drop block (one line after the hold `target` is computed) | `Monitor::nuri_scratch_dnd_hold_target()`: a window of a scratchpad is no hold target. Upstream activates the window a drag-and-drop was held over for 750 ms with `mon.workspaces.iter_mut().position(…).unwrap()`, and `Monitor::window_under()` (hooked) hands it scratchpad windows | crash |
| `mod.rs`: `advance_animations`, the same block (one changed line: `if is_scrolling && !mon.nuri_scratch_dnd_scroll(…)`) | a drag at the left or right edge scrolls the shown scratchpad; upstream scrolls `mon.workspace_under()`, the workspace underneath | routing |
| `src/input/move_grab.rs`: `begin_view_offset` and the `is_floating` lookup in `on_frame` (one changed line each: `nuri_workspaces()` for `workspaces()`) | a titlebar or touch drag of a window in the shown scratchpad: a floating one moves, a tiled one dragged sideways scrolls the scratchpad (`Layout::nuri_workspaces()` lists the shown scratchpads under their monitor's active workspace index, which `view_offset_gesture_begin()` routes to the scratchpad) | routing |

The second review round (2026-12-12, Codex and Antigravity on the whole branch) added these:

| Function | Hook | Class |
|---|---|---|
| `src/handlers/xdg_shell.rs`: the same five places (the rule hook, replaced: still one statement each, now three lines) | `Layout::nuri_ws_configure(&toplevel, output, rules, ws, normal)` (was `nuri_scratch_configure_ws`), directly or through `nuri_ws_initial` / `nuri_ws_unmaximize`: the workspace the window will really open on, in the order the map follows: next to its parent (a parent in a scratchpad, shown or hidden: that scratchpad; a parent on a workspace: upstream's choice, and the rule does not apply), then the rule, then upstream's choice | rule |
| `monitor.rs`: `switch_workspace_auto_back_and_forth` (a prologue after the clamp) | `Monitor::nuri_scratch_hide_on_current_workspace()`: with `workspace-auto-back-and-forth`, `focus-workspace <the current one>` under a shown scratchpad hides it and stays (upstream jumped to the previous workspace, or did nothing without one). Also, since the pinned review of 2026-12-12: without a previous workspace it takes the keyboard focus from the pinned layer (upstream does nothing there, while `switch_workspace()` to the same index, without the option, goes through `activate_workspace` and drops it) | routing |
| `mod.rs`: `interactive_move_update`, the `Moving` branch (one line after `ws_id` is computed) | `Layout::nuri_scratch_insert_ws_id()`: over a shown scratchpad the drop target is the scratchpad, so a tile dragged inside a scratchpad with a `layout { }` override keeps it (`Monitor::insert_position()`, not hooked, names the workspace underneath) | drag |
| `src/niri.rs`: `contents_under`, the `layer_surface_under` closure (one line where it handles the background and bottom layers) | `Monitor::nuri_scratch_layer_under_backdrop(popup)?`: no background or bottom layer surface under a shown scratchpad (their pop-ups stay) | input |
| `src/input/mod.rs`: `on_touch_down` and `on_tablet_tool_tip` (the existing hooks, now one line each: the contents are only read) | `Niri::nuri_scratch_backdrop_tap(&under, …)` | input |

The third review round (2026-12-12, two outside reviewers on the slide, the bar and the second
set of options) added these:

| Function | Hook | Class |
|---|---|---|
| `src/niri.rs`: `update_keyboard_focus` (one line before the on-demand lookups of the bottom and background layers, in the branch without a fullscreen window) | `Niri::nuri_scratch_keyboard_focus(mon, &layout_focus)` (`src/input/nuri_scratchpad.rs`): with a scratchpad shown on the focused monitor, the keyboard goes to the layout's focus or to nothing, and never on to the bottom and background layers | input |
| `monitor.rs`: `update_render_elements` (one line at the top, which shadows `is_active`; the existing hook now passes `nuri_is_active`) | `Scratchpads::split_active()`: the workspaces under a shown scratchpad do not draw as active, and of the scratchpads only the shown one does | overlay |

Fixed in that round in fork code only: the edge scroll of a drag over a narrow scratchpad, the
slide's crop and hit-test bound, its distance, what is lifted above the top layer, `had_windows`
at arrival, a toggle back in the same tick, the band's offset at a fractional scale.

Fixed in fork code only, with no new hook: the vertical edge scroll of a drag (below), the dialog
of a window in a hidden scratchpad, `had_windows`, the move animations of a tile that leaves a
scratchpad, the fade pass of an empty scratchpad, the pointer click's output focus, and what
`move-window-to-scratchpad` does to the keyboard and the pointer.

A window never shows a hidden scratchpad by opening in it (Oriol, 2026-12-12): not by the
`open-in-scratchpad` rule (`AddWindowTarget::Workspace(id)` with a scratchpad's id, which only the
rule produces) and not as the dialog of a window in it (`AddWindowTarget::NextTo`), even with
`ActivateWindow::Yes` (an xdg-activation token, `open-focused true`).
`nuri_scratch_add_window()` reads the scratchpad's state instead of the target's variant: in a
shown scratchpad an activated window takes the focus and its monitor, as upstream; in a hidden one
it only becomes the scratchpad's active window. What shows a scratchpad: `toggle-scratchpad`,
`move-window-to-scratchpad`, and activating one of its windows (`Layout::activate_window()`:
Alt-Tab, `focus-window`, and also **a window already mapped in it that asks for activation with a
valid xdg-activation token**, `request_activation` in `src/handlers/mod.rs`; that one is not the
user's own action, and it is what upstream does for a window on another workspace). Until
2026-12-12 only the `Workspace` target was quiet, so a dialog matching the rule, with its parent in
the hidden scratchpad and `open-focused true`, showed it.

The vertical edge scroll of a drag (`Monitor::dnd_scroll_gesture_scroll()`, called for every drag
in `Layout::advance_animations()`) scrolls and switches the workspaces, but only inside a gesture
that `Monitor::dnd_scroll_gesture_begin()` starts **only while the overview is open**, and that
`Layout::refresh()` ends once it is closed. A shown scratchpad and the overview exclude each
other, so the one way to have that gesture under a scratchpad was to show the scratchpad during a
drag in the overview: the overview closes, the gesture lives until the next refresh, and
`advance_animations()` before it kept scrolling. `nuri_scratch_show()` now ends the gesture
(`dnd_scroll_gesture_end()`, what the refresh would do a moment later; the workspaces settle on
the one the scroll had reached), and the invariants assert that no monitor showing a scratchpad
has one, so the randomized test covers it. No hook in `advance_animations()` was needed. Without
the overview a drag at the top or bottom edge never scrolled the workspaces, scratchpad or not.

Input on and around the overlay, as built:

- **The keyboard, with a scratchpad shown on the focused monitor**: the layout's focus (the
  scratchpad's focused window), or nothing while the scratchpad is empty
  (`KeyboardFocus::Layout { surface: None }`), and never the bottom or background layer
  (`Niri::nuri_scratch_keyboard_focus()`, 2026-12-12). `State::update_keyboard_focus()` goes
  down a list: lock screen and built-in UIs, pop-up grabs (overlay, top, bottom, background),
  exclusive or on-demand focus on the overlay and top layers, on-demand focus on the bottom and
  background layers, the layout, and last a surface with *exclusive* interactivity on the bottom
  or background layer ("only when there are no layout windows"). `Layout::focus()` is `None`
  for an empty shown scratchpad, so before the fix a desktop widget behind the dim got what was
  typed for a console whose `spawn-when-empty` terminal had not mapped yet. The hook sits before
  the two lower-layer steps and ends the list there. The other branch (a fullscreen window above
  the top layer) needs none: with a scratchpad on screen it is taken only for a fullscreen
  window of the shown scratchpad, which then has the focus.
- `toggle-scratchpad` clears `Niri::layer_shell_on_demand_focus`, as upstream's focus actions and
  `focus-workspace` do (39 places in `src/input/mod.rs`): a layer-shell surface with on-demand
  keyboard interactivity that was clicked keeps the keyboard ahead of the layout in
  `State::update_keyboard_focus()` until that field is cleared. `move-window-to-scratchpad`
  clears it too when it shows the scratchpad (the focused window moved with `focus=true`;
  `Layout::move_window_to_scratchpad()` returns that), and not on a quiet move (`focus=false`,
  or another window by id) or a move back out, like upstream's `move-window-to-workspace`. It
  warps the pointer (`warp-mouse-to-focus`) when the focused window is the one it moved, and by
  id only if the focus changed or the moved window has it, as upstream's
  `MoveWindowToWorkspaceById` does (fixed 2026-12-12; before, every move warped).
- A press on the backdrop: the left and right buttons, a touch tap and a tablet pen tap hide the
  scratchpad. The click is consumed through `suppressed_buttons`, and since the hook returns
  before upstream's code for a click that hits no window, `nuri_scratch_backdrop_click()` does
  what that code does: it focuses the clicked output (the backdrop on another monitor) and clears
  the on-demand layer-shell focus (fixed 2026-12-12). The touch and pen hooks only hide; upstream's
  code after them does both.
- Nothing is under the backdrop for `Niri::contents_under()`, which every input path asks
  (pointer motion, buttons, scroll, touch, tablet motion and tip, focus-follows-mouse): no window
  of the workspace below (`Monitor::window_under()`), and since 2026-12-12 no background or
  bottom layer-shell surface either (`Monitor::nuri_scratch_layer_under_backdrop()`; before, a
  desktop widget behind the dim got hover, scroll, focus-follows-mouse keyboard focus and pen
  tips). So the touch point is delivered with no focus, and a tablet tool, whose focus is set by
  its *motion*, has none over the backdrop: its tip goes nowhere, with a matching `up`. The
  pop-ups of those layers are drawn above the overlay and stay reachable; a press on one does
  not hide the scratchpad (`is_layout_obscured_under`).
- Other mouse buttons are neither consumed nor dismissing. That is safe because
  `on_pointer_button()` calls `update_pointer_contents()` before `pointer.button()`, so the
  button goes to what is under the pointer *now*, and over the backdrop that is nothing.
- The gate follows the logical state, like the windows: once the scratchpad hides, even while it
  still fades out, the layers under it are reachable again.
- During the fade-in (the `scratchpad-open-close` timing) the scratchpad is drawn up to 4 % larger
  than its final size (`SHOW_ZOOM_FROM`), about the centre of its working area, while hit-testing
  uses the final geometry from the first frame: a click in that time can land up to 4 % of the
  distance from that centre away from what is drawn. Known limit, accepted (2026-12-12);
  hit-testing the zoomed image would need the animation's progress in every input lookup.
- While the scratchpad fades out, hit-testing already ignores it (`shown` is the logical state,
  and `nuri_scratch_window_under()` only looks at the shown one), and the pointer focus is
  refreshed before each button event as above, so a click during the hide lands on the workspace
  below, never on a scratchpad window. Pointer *motion* focus is frozen during the fade
  (`are_transitions_ongoing`), like during a workspace switch.

Not hooked, accepted: `Monitor::workspace_under()` (layer positions, overview targets) and
`Monitor::insert_position()` keep returning normal workspaces (the edge scroll of a drag, a
caller of `workspace_under()`, and the layout override of a dragged tile, a caller of
`insert_position()`, are hooked, see the tables above); bottom and background layer
pop-ups are drawn above the overlay (they are pushed before `render_workspaces()`).

**One active focus ring** (2026-12-12; an accepted limit before): `is_active` in
`Monitor::update_render_elements()` only picks colors (focus ring, border, shadow), and upstream
passes the monitor's to every workspace. With a scratchpad shown, the workspace underneath and
the scratchpad both drew their focused window as active, and so did a scratchpad on its way out.
`Scratchpads::split_active()` now gives it to the workspaces only when no scratchpad is shown,
and `Scratchpads::update_render_elements()` only to the shown scratchpad. Which window is
*activated* for its client is `Workspace::refresh(is_active, is_focused)`, untouched: the
workspace under a shown scratchpad was already refreshed as not focused. The ring's state is not
readable in the layout tests (private to `focus_ring.rs`); only `split_active()` is tested.

**Arrival is recorded at insertion** (2026-12-12): `Scratchpad::window_arrived()` sets
`had_windows` and clears the pending spawn in the three places a window enters a scratchpad
(`nuri_scratch_add_window()`, `move_window_to_scratchpad()`, the drop in
`nuri_scratch_interactive_move_end()`). The refresh alone sampled the occupancy, so a window
that was added to an empty shown scratchpad and removed before the next refresh left it shown
and empty, with the spawn still marked as on its way. The refresh still skips the check while a
window is dragged.

**The edge scroll of a drag uses the output's edges** (2026-12-12).
`Workspace::dnd_scroll_gesture_scroll()` clamps the position to the workspace's working area and
measures the trigger strips from its edges; upstream passes it the output position because a
workspace spans the monitor. For the band of a narrow scratchpad that made the whole backdrop
beside the band "at the edge": full-speed scroll, `scrolled` true on every frame, and upstream
starts no drag-and-drop hold while it scrolls, so the 750 ms hold over the margin never hid the
scratchpad. `dnd_scroll_x()` (fork) maps the pointer: within `trigger-width` of the output's
left or right edge, to the same share of the workspace's own strip (it shortens the strip to
half the area's width); anywhere else, to the middle of the area, which requests no scroll and
resets the gesture's delay. The hook still returns true, so the workspace underneath never
scrolls. One difference from a workspace: with a side bar that has an exclusive zone, a
workspace's strip starts at the bar's inner edge (its working area), a scratchpad's at the
screen's edge, under the bar.

Drag-and-drop over a shown scratchpad (`Layout::advance_animations()`, fixed 2026-12-11 after a
review found the crash): a drag held still over a scratchpad window does nothing (no
hold-to-activate inside a scratchpad; the window is on screen already). Held for 750 ms over the
backdrop, the hold's target is the workspace underneath, and activating it hides the scratchpad
(`activate_workspace_with_anim_config`); the drag then goes on over the workspace's windows.
It is what upstream's hold does with the hooks as they are, and it is intentional (Oriol,
2026-12-12): it is how a drag reaches a window under the scratchpad (test
`a_dnd_hold_over_the_backdrop_hides`).

`MoveGrab` (`src/input/move_grab.rs`) looks the dragged window up in a workspace list three
times: to tell whether it floats, to find the workspace a sideways drag scrolls, and in the
overview on release (`on_ungrab`, left on `Layout::workspaces()`: a scratchpad is never shown in
the overview). The paths that pass `enable_view_offset = true` are xdg move requests (titlebar
drags) and touch. Until 2026-12-11 it used `Layout::workspaces()` for all three, so a scratchpad
window read as tiled and was never found: a floating window of a scratchpad could not be dragged
sideways by its titlebar, and a tiled one did not scroll the view. The first two now ask
`Layout::nuri_workspaces()`. Only the lookup has a test
(`the_move_grab_lookup_finds_a_window_of_the_shown_scratchpad`); the grab itself has none, so
check a titlebar drag by hand.

### Working area and view size

Learned building the reduced-height scratchpad (the console), 2026-12-11:

- A `Workspace` has two sizes. `view_size` is the output's logical size: what the workspace is
  drawn into, the size of a fullscreen window, the size of its background buffer and shadow, and
  what the monitor's geometry code assumes every workspace has (`Monitor::workspace_size()`).
  `working_area` is where windows are laid out: the output minus layer-shell exclusive zones
  (`compute_working_area(output)` = the layer map's `non_exclusive_zone()`, whole logical
  pixels). The `ScrollingSpace` calls it `parent_area` and subtracts struts and gaps itself; the
  `FloatingSpace` clamps and places windows within it; maximize-to-edges fills it; a new
  window's first size (`new_window_size`) and its bounds come from it.
- Both are stored on the workspace and pushed to the two spaces by `set_view_size()`, which has
  **one** caller: `Workspace::update_output_size()`. That is called by `set_output()`, by
  `Monitor::update_output_size()` (`Layout::update_output_size()`, from `Niri::output_resized()`:
  output mode, scale and transform changes, and layer-shell exclusive zone changes) and by
  nobody else. The
  constructors compute the same two values inline. `update_config()` and the fractional-scale
  branch of `set_view_size()` reuse the stored `self.working_area`.
- So one hook in `update_output_size()` is enough to give a workspace a different working area
  for good: `Workspace::nuri_working_area()` cuts the height to the workspace's share
  (`nuri_band`: width, height and position; the whole area for every normal workspace, where it
  returns the area untouched), rounded to physical pixels, and since 2026-12-12 places it by the
  position (centre, top, bottom: `loc.y` moves) and narrows the width the same way, centred
  (`loc.x` moves); sizes and offsets are whole physical pixels. **Offsets are rounded down**
  (2026-12-12): the output's working area is whole *logical* pixels, so at a fractional scale
  it need not be whole physical ones (1123 logical at 1.25 is 1403.75), and a rounded size plus
  a rounded offset could reach past it (702 + 702 for the bottom half). The floor takes a
  millionth of a pixel of float noise as the pixel (`1544. / 2.` pixels came out as 771.99…
  at scale 1.2, which gave margins of 771 and 773), and never returns more than its input.
  Setting the band calls
  `update_output_size()` itself, once. The constructors are not hooked:
  a scratchpad is created at full height and resized when its config is applied.
- `Workspace::verify_invariants()` compares `working_area` with the spaces' areas, **not** with
  the output's, so a reduced area passes it. Our own invariant
  (`nuri_scratch_verify_invariants`) asserts that every scratchpad on a monitor has
  `view_size == output_size` and `working_area == nuri_working_area(compute_working_area(output))`,
  which is what lets the randomized test catch a sizing path that skips the hook.
- Without an output a workspace has a placeholder 1280×720 view and working area and
  `update_output_size()` would unwrap `None`; the share is stored and applied by the
  `set_output()` that follows.
- Shrinking the *view* instead (the rejected alternative) would have needed the monitor to
  render, hit-test and position a workspace smaller than the output, which every geometry helper
  assumes cannot happen; shrinking only the working area changes no geometry code at all: the
  exposed lower part is simply empty workspace, which the overlay already treats as backdrop.
- **A working area narrower than the view is something upstream already handles** (a side bar's
  exclusive zone gives one), so `width` needed no geometry code: columns are sized as shares of
  the area and the focused one is kept inside it, `always-center-single-column` centres in it,
  maximize-to-edges fills it, fullscreen fills the view, floating windows are clamped to it.
  And, as with a side bar or struts, **nothing clips to it**: `ScrollingSpace::render()` pushes
  every column, so the neighbours of the focused column are drawn in the margins left and right
  of the band and `window_under()` finds them there. A click in the margin is a backdrop click
  only where no column reaches (tests `a_click_beside_the_band_…` and
  `the_band_is_not_a_paint_boundary_for_more_columns`).
- Side effects of a smaller working area, all from upstream code reading it: pop-ups are
  constrained vertically to it (`ScrollingSpace::popup_target_rect`), so a menu of a console
  window stays in the band; floating windows are clamped to it; the insert hint and
  `scrolling_insert_position()` work within it.
- Upstream configures a dialog for the workspace that is active on its *parent's monitor*
  (`send_initial_configure` follows the parent's output, not its workspace), and maps it next to
  its parent. `Layout::nuri_ws_configure()` (2026-12-12) makes the configure follow the
  map where a scratchpad is involved: the dialog of a window in a scratchpad, hidden or shown, is
  sized for that scratchpad (its band, its layout override), and the dialog of a window on a
  workspace is not sized for the scratchpad shown over it nor for the one an `open-in-scratchpad`
  rule names. It uses the same parent filter as the map (`src/handlers/compositor.rs`: the
  parent counts when the window was configured for no output, or for the parent's). Upstream's
  own mismatch stays: a parent on an *inactive* workspace with a different layout override.
- A named workspace's `layout { }` override is `Workspace::layout_config`
  (`update_layout_config()`), merged over the monitor's options in `update_config()`; the
  invariant recomputes that merge. A scratchpad uses the same field, so it must be created with
  `Workspace::new()` (no name) and given the override afterwards, never with `new_with_config()`.

### The show animation: fade or slide

- One animation value per scratchpad, the show progress (0 hidden, 1 shown, the
  `scratchpad-open-close` config), drives everything; the style only decides how it is drawn.
  The style has one owner, `ShowStyle` (`Still`, `Fade(buffer)`, `Slide(distance)`), built by
  `Scratchpad::style()` for each `VisibleScratchpad`; the render path matches on it.
  `Monitor::nuri_scratch_show_transform()` turns a scratchpad on screen into a `ShowTransform`
  (offset, alpha, zoom), which the render path uses and the tests read, since
  the test harness has no renderer.
- Fade (the default): alpha and a zoom from 1.04, through the offscreen buffer. Slide
  (`slide-from-top` in the scratchpad's section): offset from `-distance` to 0, drawn directly,
  alpha and zoom 1. The backdrop fades with the progress in both.
- The slide's distance is what hides the scratchpad above the screen
  (`Scratchpad::slide_distance()`): the output's height at full height; with a reduced `height`
  the bottom edge of the working area, or the lowest window bottom when a window reaches below
  it (fullscreen, a tall floating window or dialog), at most the output's height. A window's
  bottom includes what its tile draws under its rectangle (`tile_overhang_below()`, 2026-12-12):
  the focus ring's width, or the shadow's reach as `Shadow::update_render_elements()` sizes it
  (offset.y + spread + three sigma of the softness: 55 px with the default shadow), whichever is
  more; before, a strip of shadow hung over the bar at the first frame and popped. It is an
  upper bound from the settings (the workspace's shadow merged with the window's rule; a
  fullscreen tile draws neither). Tiles with no part inside the output's width do not count: a
  fullscreen window in a column scrolled out of view made the console travel the whole
  screen. **The band is
  a layout constraint, not a paint boundary**: nothing clips the scratchpad to it, so the
  distance must come from what is drawn. It is measured when the animation starts and kept in
  `ShowAnim` (a window resizing under the slide would otherwise move the whole console), and a
  reversed animation keeps it, so a second toggle turns back from where it is on screen. It
  reads the tiles' current sizes: a window not yet resized after a config or scale change
  counts with its old size for that one animation. One exception: `move_window_to_scratchpad()`
  shows the scratchpad before the window is in it (`add_tile()` comes after), so it measures
  again right after, but only while nothing of the scratchpad is on screen yet (progress 0,
  `Scratchpad::measure_unseen_slide()`); the window still has its workspace size, usually
  taller than the band, and would otherwise be on screen at the first frame.
- **The show progress is the clamped spring, for both styles** (`Animation::clamped_value()`
  and `is_clamped_done()`, as upstream does for a tile's alpha and resize progress and a
  window's open): it stops when it first reaches its target and the animation is dropped then
  (`Scratchpad::progress()`, `Scratchpads::advance_animations()`). Clamping each sample of
  `value()` is not enough: an underdamped spring that undershoots on the hide comes back above
  0 and the hidden console peeks out again, and on the show it would sit still at the end while
  the spring settles, with input still treated as mid-transition. Overshooting is wrong for a
  slide in any case: past its place it opens a gap of backdrop between the top of the screen
  (or the bar) and the windows. `show_slide_offset()` keeps a hard clamp as well, since
  `clamped_value()` is "best effort". The backdrop reads the same progress, so it stops with
  the scratchpad. The fade is clamped too since 2026-12-12 (it used `value()` and `is_done()`
  before, so an underdamped spring made the alpha and the backdrop bounce); with the default,
  critically damped spring nothing changes.
- **The slide never shows what is below the output when the scratchpad is in place**
  (2026-12-12). The distance is capped at the output's height, so a window taller than the
  output (a floating window 2000 px high) would have its lower part on screen at progress 0 and
  lose it abruptly at the end of the hide. `Monitor::nuri_scratch_slide_crop()` bounds the rows
  drawn to those on the output now (from `-offset`) and in place (up to the output's height),
  which is nothing at an offset of the whole height (the pass is skipped), and
  `nuri_scratch_hit()` rejects a position that falls on a row below the output's height, so
  the render and the hit-test agree. Both are pure functions of the offset; the tests read them
  (`the_slide_never_draws_what_is_below_the_output_in_place`).
- **Hit-testing follows the slide while it comes in**, the rest does not.
  `Monitor::nuri_scratch_hit()` moves the geometry by the same rounded offset as the
  render for `window_under`, the resize edges and the backdrop test (one function, so the three
  agree): a click lands on what is under the pointer, and above or below the sliding console
  it is a backdrop click. `nuri_scratch_geo()` stays the final place for the insert hint, a
  drop, the start of an interactive move (`nuri_scratch_tile_render_pos`) and pop-up
  placement: those run through upstream's grab and move code, which has one position per
  workspace. So a drag started in the quarter second of the slide picks the right window but
  computes its start from the final place (the window jumps by the remaining offset). From the
  start of the hide, input goes to the workspace below, as with the fade (the scratchpad is no
  longer "shown").
- **While it slides, a slide scratchpad is drawn above the top layer** (2026-12-12; see "Render
  order and input routing"). `nuri_render_scratchpads_pass()` is the one loop, run twice per
  frame with the same predicate: by `nuri_render_sliding()` (the hook in `render_inner()`) for
  those above the top layer, and by `nuri_render_scratchpads()` (the hook in
  `render_workspaces()`) for the rest, followed by the backdrop, which therefore stays under the
  bar. Each scratchpad on screen is drawn by exactly one of the two. The predicate
  (`nuri_scratch_is_above_top_layer()`) starts from `ShowStyle::Slide`, the same "is sliding"
  that selects the offset and the crop, so the order changes on the frame the animation is
  dropped, when the console is in its band and no longer overlaps the bar. Since the third
  review (2026-12-12) it has two more conditions. **A scratchpad on its way out is lifted only
  with the shown one** (when the shown one slides too, or none is shown): a console sliding out
  in front of the bar covered the fading scratchpad that replaced it, which is drawn under the
  bar and is the topmost of the two. **Nothing is lifted while the monitor has an insert hint**
  (`Monitor::insert_hint`, set by `Layout::update_insert_hint()` at every
  `update_render_elements()` while a window is dragged over that monitor, so it is current at
  render time): the dragged window is drawn right under the top layer, and the scratchpad's
  render pass draws the insert hint, which in the lifted pass landed above the dragged window
  and the bar.
- **Known limits of the order, accepted**: the console changes from above the bar to below it on
  the frame the slide ends, so a top-layer surface that overlaps the band (a notification)
  swaps order with it at that moment; while one scratchpad replaces another, input goes to the
  incoming one at once (the logical state), even where the outgoing one is still drawn; the
  scratchpad drops under the bar on the frame a drag starts over a sliding console.
- **Decided against** (2026-12-12): sliding out from *under* the bar instead of over it (Oriol
  asked for over); and keeping a tile's own offscreen presentation data when a window opens
  during the fade (the fade's offscreen pass sets `OffscreenData` on every window of the
  scratchpad, replacing what the tile's own open animation set for that frame; keeping both
  needs a change to that upstream type, which holds one offscreen per window).
- **At each upstream sync, compare the layer order in `Niri::render_inner()`** around the hook
  (the top layer's pop-ups, then its surfaces, in the branch without a fullscreen window; the
  early returns of the lock screen and the screenshot UI above it). If upstream puts something
  new between those two lines, or draws new built-in UI after them, decide on which side of
  the sliding console it belongs.
- **At each upstream sync, compare `Monitor::render_workspaces()`** with
  `nuri_render_scratchpads()` and `nuri_render_scratchpad_contents()`: the order of the passes
  (floating, insert hint, scrolling; the moving-between-workspaces layer first) and the crop
  bounds upstream uses during a workspace switch (the HACK comment). The slide's crop copies
  that shape, and a fix of the Crop element upstream should be taken over here.
- The style is read from the scratchpad at every frame, not stored in the animation, so a
  reload that flips the flag in the middle of an animation switches style at the same progress
  (a visible jump, once). It is read from the scratchpad's section (`Scratchpad::config`), which
  `apply_config()` replaces whole, so a removed section resets it.
- **No animation from a value to itself** (2026-12-12): `set_shown()` drops the animation when
  the progress is already at the new target (a second toggle in the same tick). A spring from
  x to x is done at once, but an easing `scratchpad-open-close` lasts its whole duration: the
  scratchpad kept redraws going, pointer focus frozen (`are_transitions_ongoing()`) and a still
  console lifted in front of the bar.
- `show_scale()` clamps the progress at both ends, like the alpha and the slide's offset.
- The timing is `animations.scratchpad_open_close` (2026-12-12; `workspace-switch` before, and
  the same default values). **A new animation entry does not need upstream's private
  `Animation::decode_node`**: the fork's type decodes by calling the public
  `knuffel::Decode` impl of an upstream entry with the same defaults (`WorkspaceSwitchAnim`)
  and re-wrapping the result. If upstream changes `workspace-switch`'s default, ours follows.
  Global `off` and `slowdown` need nothing: they live in the clock, not in the entry.
- `hide-on-backdrop-click` (2026-12-12) is read from the section the same way, in
  `Layout::nuri_scratch_press_on_backdrop()`, which returns whether the press was on the
  backdrop (consumed by the caller) and hides only when it is true.
- **Config conventions taken from upstream** (2026-12-12, after an outside review): an option
  that is on by default is an `Option<bool>` with an explicit argument (`open-focused false`),
  never a `Flag` (every upstream flag is off by default, and a bare node would read as "on");
  colors are a `Color` with the alpha inside (`backdrop-color`), not a separate opacity;
  enum-valued options are quoted strings decoded with `knuffel::DecodeScalar` (`position "top"`).
- `spawn-when-empty`: the layout only decides. `Layout::toggle_scratchpad()` returns what it
  did (`Toggled`: nothing without outputs, hidden, shown, moved here from another monitor) and
  never spawns; `Layout::nuri_scratch_toggle()`, which the action calls, returns the command
  when the toggle took the scratchpad from hidden to shown, it is empty and no spawn is on its
  way (`spawn_is_pending()`); `State` spawns it with upstream's `Spawner::spawn(command, None)`.
  The pending mark uses `Clock::now_unadjusted()`, so the animation slowdown does not stretch
  the two seconds, and tests drive it with the test clock.
- A scratchpad holds its section whole (`Scratchpad::config`, the defaults from
  `ScratchpadConfig::with_defaults()` without one) and reads it through the section's
  accessors, the one place the defaults live; `Band::default()` uses the same constants.
- **The randomized tests run every option but through one number.** `Op::NuriScratchpadConfig`
  has only a height (more fields would add lines to an upstream file, `src/layout/tests.rs`);
  its handler in the fork's test file maps each of the three heights to a whole section by a
  table: 0.3 a narrow centred band with `spawn-when-empty`, 0.5 a bottom band with
  `slide-from-top`, 1 a narrow band of full height. `Op::ToggleScratchpad` calls
  `nuri_scratch_toggle()` (through `nuri_scratchpad::toggle()`, the command is dropped), so the
  slide (its distance, the clamped progress) and the spawn decision run there too. The moved
  hit-test is covered by the hand-written tests.

### Mirrored upstream code

Some fork functions copy upstream logic instead of calling it, because upstream's version looks
its workspace up in the workspace list. Upstream can change the original without touching any line
our hooks are on, so no conflict shows the copy is stale. Each copy is marked in the code with
`// nuri(scratchpad): mirrors <upstream fn>` (`git grep -n 'nuri(scratchpad): mirrors'`).

| Fork function | Copies (upstream) |
|---|---|
| `Scratchpads::refresh` (`src/layout/scratchpad.rs`) | the per-workspace loop of `Layout::refresh` (`ws.refresh`, the DnD scroll lock, the view offset gesture end) |
| `Workspace::nuri_add_new_window` (`src/layout/scratchpad.rs`; the one copy, for a scratchpad and for the pinned layer) | `Layout::add_window` (scrolling width, `make_tile`, `add_tile`) |
| `Layout::nuri_scratch_add_window` | `Layout::add_window` (the default height of scrolling windows, activation) |
| `Layout::nuri_scratch_interactive_move_begin` | `Layout::interactive_move_begin`, at zoom 1 |
| `Layout::nuri_scratch_move_to_output` | `Layout::move_to_output` (the smart activation, `stop_move_animations`) |
| `Monitor::nuri_render_scratchpad_contents` (`src/layout/monitor/scratchpad_overlay.rs`; also draws the pinned layer) | the render passes and their order in `Monitor::render_workspaces` |
| `Monitor::nuri_render_scratchpad_faded` (same file) | the alpha animation path of `Tile::render` (offscreen render, offscreen data, `with_alpha`/`with_offset`) |
| `Monitor::nuri_scratch_update_insert_hint_render_loc` (same file) | the insert hint block of `Monitor::update_render_elements` |
| `Monitor::nuri_scratch_drop` (same file) | the drop in `Layout::interactive_move_end` (insert position, the move animation) |
| `nuri_drop_floating` (same file; the one copy, for a scratchpad and for the pinned layer) | the floating branch of that drop (floating position, the resized window's size, the move animation) |
| `Niri::nuri_scratch_backdrop_press` (`src/input/nuri_scratchpad.rs`) | the guards of `Niri::window_under` (dialogs, lock, layers above the layout) |
| `Niri::nuri_scratch_backdrop_click` (same file) | what `State::on_pointer_button` does for a press that hits no window (`focus_output`, the on-demand layer-shell focus) |
| `dnd_scroll_x` (`src/layout/scratchpad.rs`) | the strip arithmetic of `Workspace::dnd_scroll_gesture_scroll` (the position relative to the working area, clamped; the trigger width shortened to half the area) |
| `Scratchpad::tile_overhang_below` (same file) | the shadow's extent in `Shadow::update_render_elements` (`src/layout/shadow.rs`) and the focus ring around the tile in `Tile::update_render_elements` |
| `Niri::nuri_scratch_keyboard_focus` (`src/input/nuri_scratchpad.rs`) | no copy, but it depends on the order of the fallbacks in `State::update_keyboard_focus` (`src/niri.rs`): compare the lines around the hook |
| `Layout::nuri_ws_configure` (`src/layout/scratchpad.rs`) | the target choice at map in `src/handlers/compositor.rs` (the parent filter on the configured output, and the parent before a rule's workspace) |
| `apply_in_scratchpad` (`src/layout/tests/nuri_scratchpad.rs`) | the window searches of `Op::apply` for `AddWindowNextTo`, `AddWindowToNamedWorkspace`, `SetParent`, `Communicate` |

### At every upstream sync

1. Re-diff each upstream function in the table above against the previous base
   (`git diff prev-master master -- src/layout/mod.rs` and the other files, read for those
   functions) and carry any change into its copy.
2. List the functions that loop over workspaces and compare with the previous base; every name
   that appears is a lookup to classify against the hook map:

   ```sh
   scan() { git show "$1:src/layout/mod.rs" "$1:src/layout/monitor.rs" | awk '/^    (pub(\([a-z]+\))? )?fn /{match($0,/fn [a-z_0-9]+/); f=substr($0,RSTART+3,RLENGTH-3)} /\.workspaces([^_a-z(]|$)|[( ]workspaces\.iter|in workspaces|workspaces_with_render_geo|monitors\(\)/{print f}' | sort -u; }
   diff <(scan prev-master) <(scan master)
   ```

3. Check that `Monitor::windows()` (hooked to include scratchpad windows) still has no caller
   that must not see them: rename it for a moment and run `cargo check --all --all-targets`. On
   2026-12-11 its only caller was `Monitor::has_window`, used only by
   `Layout::move_to_workspace`.

Two kinds of miss the randomized test cannot see, because nothing panics and the invariants hold:
a focused-window action that reaches the workspace underneath instead of the shown scratchpad (it
must go through `Monitor::active_workspace()`, `Monitor::active_window()` or
`Layout::active_workspace_mut()`, never `mon.workspaces[mon.active_workspace_idx]` directly; the
table test `focused_window_ops_act_on_the_shown_scratchpad` covers the existing ones), and the
mirror case, a workspace-level action that wrongly reaches the scratchpad through
`active_workspace_mut()` (`set_workspace_name` was one). At a sync, also check
`grep -n 'active_workspace_idx\]\|active_workspace_mut()' src/layout/mod.rs src/layout/monitor.rs`
for new callers.

`git diff upstream/main -- src/layout/mod.rs | grep -c '^+.*nuri(scratchpad)'` counts the marked
hooks (40 in `mod.rs` and 13 in `monitor.rs`, 43 and 14 diff hunks, when phase 1 was built on
2026-12-11; see ROADMAP.md for the counts after stage 2 and after the config section and the
window rule). After the second review round (2026-12-12): 53 in `src/layout/mod.rs`, 23 in
`monitor.rs`, 4 in `workspace.rs`, 6 in `src/layout/tests.rs`, 10 in `src/handlers/xdg_shell.rs`
(5 places), 1 in `src/handlers/compositor.rs`, 7 in `src/input/mod.rs`, 2 in
`src/input/move_grab.rs`, 1 in `src/niri.rs` (its first), 2 each in `src/ui/mru.rs`,
`src/ipc/server.rs` and `src/window/mod.rs`. The slide in front of the bar (2026-12-12) made it
2 in `src/niri.rs`; the `scratchpad-open-close` animation added 4 in
`niri-config/src/animations.rs`; `width`, `position`, `backdrop-color`, `hide-on-backdrop-click`
and `spawn-when-empty` added none. The third review round (2026-12-12) made it 3 in
`src/niri.rs` and 24 in `monitor.rs`; the others are unchanged.

The config section and the window rule added nothing to the mirrored-code table: the reduced
height is a hook where upstream computes the working area, the layout override reuses
`Workspace::update_layout_config()`, and the rule reuses `AddWindowTarget::Workspace`.

## Pinned layer hook map

nuri(pinned), stages 1 and 2 (2026-12-12): one floating-only `Workspace` per monitor that is drawn above
the workspaces at zoom 1 (`src/layout/pinned.rs`, drawing and hit-testing in
`src/layout/monitor/pinned_layer.rs`, the action in `src/input/nuri_pinned.rs`; tests in
`src/layout/tests/nuri_pinned.rs` and `src/tests/nuri_pinned.rs`). It is created at the first pin,
or at once on every monitor when the config has an `open-pinned true` rule, and then stays, empty or not, until its monitor goes.

**Where it is stored decides the hook count.** The layer is a field of the scratchpad holder
(`Scratchpads::pinned`, so `Monitor::nuri_scratchpads.pinned` and, without outputs,
`Layout::nuri_scratchpads.pinned`), although it is never in `Scratchpads.list` and has no `shown`
state. Many upstream hook lines of the scratchpad call a method on that holder directly
(`self.nuri_scratchpads.advance_animations()`, `.update_config(…)`, `.windows()`, …) or a
`Layout::nuri_scratch_*` function, so broadening those fork functions reaches the pinned layer
without a single new line in an upstream file. Had the layer been a separate `Monitor` field,
every per-frame hook would have needed a second line.

Reached through existing `// nuri(scratchpad)` hooks, by broadening the callee only:

| Fork function broadened | What it gives the pinned layer |
|---|---|
| `Scratchpads::workspaces()` / `workspaces_mut()` (behind `Monitor::nuri_workspaces_mut()`, so `Layout::workspaces_mut()`) | every by-id path that goes through `workspaces_mut()` (sizes, fullscreen, floating, urgency, opacity, `descendants_added`, open animations) |
| `Scratchpads::advance_animations`, `are_animations_ongoing`, `are_transitions_ongoing`, `update_render_elements`, `update_config`, `update_shaders`, `update_output_size`, `refresh`, `windows` | the per-frame work, config reload, shaders, output size and scale; the layer counts as always on screen, like the active workspace |
| `Layout::nuri_scratch_find_window` (now returns `OffList::{Scratchpad(loc), Pinned}`), `nuri_scratch_ws` / `_ws_mut` | `remove_window`, `update_window`, unmap snapshots, close animations, interactive resize, `popup_target_rect`, `scroll_amount_to_activate` |
| `nuri_scratch_find_wl_surface`, `nuri_scratch_with_windows`, `nuri_scratch_windows`, `nuri_scratch_windows_for_output` | `find_window_and_output`, IPC (`workspace_id: None`, with a position, unlike a scratchpad's window), frame callbacks, the primary scanout output, the IPC resync when a window enters off-list storage |
| `nuri_scratch_is_ref` | a pinned layer's workspace id is never a workspace reference |
| `nuri_scratch_window_is_shown` | `should_trigger_focus_follows_mouse_on` answers for a pinned window: yes unless a scratchpad is shown over it (upstream unwraps its lookup) |
| `nuri_scratch_activate_window` | activating a pinned window gives it the keyboard focus (stage 2; in the overview it is only raised); activating a window of a workspace takes the focus from the layer of its monitor |
| `Scratchpads::focus_mut()` (was `shown_mut()`), `hide_for_switch()` (was `hide()`), `Monitor::nuri_focus_workspace_ref()`, `nuri_split_active()`, `Layout::nuri_current_workspace()`, `nuri_scratch_underlying_ref`, `nuri_scratch_windows_for_mru`, `nuri_scratch_hide_for_overview` | stage 2: the focus routing, see below |
| `nuri_scratch_dnd_hold_target` | the 750 ms drag-and-drop hold has no pinned target (upstream unwraps the lookup in `mon.workspaces`) |
| `nuri_scratch_resolve_target`, `nuri_scratch_add_window`, `nuri_ws_configure` (the hook of the five configure sites, three directly and two through `nuri_ws_initial` and `nuri_ws_unmaximize`) | a child of a pinned window (`AddWindowTarget::NextTo` a pinned parent makes upstream unwrap otherwise); configure and map use the same test |
| `nuri_rule_target` (was `nuri_scratch_rule_target`), `nuri_scratch_update_config`, `Scratchpads::from_config`, `nuri_scratch_attach_waiting` | the `open-pinned` rule, see below |
| `nuri_scratch_interactive_move_begin`, `nuri_scratch_tile_render_pos`, `nuri_scratch_interactive_move_end` | a drag of a pinned window, the `Starting` move in `refresh`, the drop back into a pinned layer |
| `nuri_scratch_move_to_output`, `Monitor::nuri_scratch_move_to_workspace` | `move-window-to-monitor` (stays pinned), `move-window-to-workspace` (unpins), by id or for the focused pinned window. One path for a scratchpad's window and a pinned one: `Monitor::nuri_off_list_window()` resolves "no id" (the focused window of the shown scratchpad, else of the focused pinned layer) and `nuri_off_list_take_window()` takes it out with "was it the focused window"; only "stays pinned on the other monitor" (`Monitor::nuri_pinned_put_tile()`) is the pinned layer's own |
| `Layout::nuri_workspaces()` | `src/input/move_grab.rs` finds a pinned window as floating, so a titlebar or touch drag does not take it for a tiled window |
| `nuri_scratch_remove_output`, `nuri_scratch_attach_waiting`, `nuri_scratch_verify_invariants` | output removal (merge into the primary monitor's layer), the wait without outputs, the invariants |
| `Monitor::nuri_render_scratchpads`, `nuri_scratch_window_under`, `nuri_scratch_resize_edges_under` (`scratchpad_overlay.rs`) | drawing right after the scratchpads and their dim; hit-testing when no scratchpad is shown |

New lines in upstream files, all marked `// nuri(pinned)` (2026-12-12): `src/layout/mod.rs` 11
marks, 22 lines (`mod pinned;`, six two-line hooks of stage 1, below, and four of stage 2: the
focus trio and `add_window`); `src/layout/monitor.rs` 2 marks, 4 lines (the `mod pinned_layer;`
and the hook in `workspace_switch_gesture_end`); `src/input/mod.rs` 2 (`mod nuri_pinned;` and one `do_action` arm);
`niri-config/src/binds.rs` 2 (the two `Action` variants and the IPC conversion);
`niri-config/src/window_rule.rs` 1 (the `open_pinned` field; plus one line in the snapshot of
`niri-config/src/lib.rs`); `src/window/mod.rs` 3 (the resolved field, its resolution, and
`nuri_pinned_implies_floating()` after the loop);
`niri-ipc/src/lib.rs` 1 (`Action::ToggleWindowPinned`, additive); `src/layout/tests.rs` 5 marked
blocks (the module, the two `Op`s, their `apply` arms, the entries in both `every_op` arrays); `src/tests/mod.rs` 1.

The six hooks in `src/layout/mod.rs` are one call, `self.nuri_pinned_before_tiling(window,
would_tile)`, at the top of `toggle_window_floating`, `set_window_floating`, `set_fullscreen`,
`toggle_fullscreen`, `set_maximized` and `toggle_maximized`: a pinned window is unpinned onto
the active workspace first and upstream then finds it there. Without them those requests reach
the layer through `workspaces_mut()` and give it a scrolling column (the invariant test catches
that at once). They could not ride on a scratchpad hook: those functions had none.

Mirrored code (`git grep -n 'nuri(pinned): mirrors'`), to re-diff at every sync with the
table in § Mirrored upstream code. Since the review of 2026-12-12 the layer has two copies of
its own; the rest is shared with the scratchpads, one copy each:

| Fork function | Copies (upstream) |
|---|---|
| `Pinned::refresh` (`src/layout/pinned.rs`) | the per-workspace loop of `Layout::refresh`, with `is_active` and `is_focused` true only while the layer has the keyboard focus on the active monitor |
| `Layout::nuri_ws_initial` (`src/layout/scratchpad.rs`) | the fullscreen and maximized conditions of `send_initial_configure()` |
| `Monitor::nuri_render_pinned` (`pinned_layer.rs`) | no copy of its own: it calls `nuri_render_scratchpad_contents` at the output's origin without a crop (the layer has no scrolling column and the insert hint never names it, so only the two floating passes draw) |
| `Monitor::nuri_pinned_drop` (`pinned_layer.rs`) | no copy of its own: `nuri_drop_floating`, at `tile_render_location(1.)` since the layer is drawn at zoom 1 (upstream's drop uses the overview zoom, which put a window dropped after the overview opened mid-drag at the corner of its zoomed-out image). Returns whether the layer took the focus, and `nuri_pinned_move_end()` then makes the monitor the active one, as the scratchpad drop does: upstream's `interactive_move_update()` only calls `focus_output` when the output changes during the drag, not when the first motion is already on another output |
| `Monitor::nuri_focus_rings` (`pinned_layer.rs`) | no copy: the two `focus_ring` booleans of a monitor, one for the pinned layer and one for the workspaces. `Monitor::nuri_render_scratchpads()` returns the workspaces' one and the hook line in `render_workspaces()` shadows `focus_ring` with it (`let focus_ring = self.nuri_render_scratchpads(…)`), so upstream's passes below draw no ring under a focused pinned window. Needed because `Workspace::render_floating()` draws the ring of the floating space's active window whenever `floating_is_active()`, which is always true for a floating-only workspace: an unfocused pinned window had a ring in the inactive colour for good. `update_render_elements()` only picks colours; whether a ring is drawn at all is decided at render |
| `Layout::nuri_pinned_add_window`, `nuri_pinned_add_by_rule` (`src/layout/pinned.rs`) | no copy of their own: `Workspace::nuri_add_new_window` |
| `Layout::nuri_pinned_move_begin` | no copy of its own: it feeds `nuri_scratch_interactive_move_begin`, which holds the copy of `Layout::interactive_move_begin` |

What it taught:

- **`FloatingSpace` positions are a share of the working area** (`tile.floating_pos`, a
  `Point<f64, SizeFrac>`; `Workspace::floating_logical_to_size_frac()` converts). A tile moved
  between two floating spaces with the same working area keeps its exact place with no extra
  code, and one moved to a different monitor keeps its relative place and is clamped on screen by
  `add_tile`. Stacking order is the order of `FloatingSpace::tiles` (first is topmost);
  `add_tile` puts a window on top, so a merge that keeps the order adds bottom-first.
- **`FloatingSpace::add_tile` never puts a child below its parent**, which is what places a
  pinned dialog right above its pinned parent for free.
- **A workspace is only as non-empty as its windows**: with its only window pinned, a workspace
  is cleaned up exactly as if the window had closed (the test compares the two step by step), so
  the "empty last workspace" bookkeeping needed nothing.
- **Input in the overview is safe for a window in no workspace list** (read 2026-12-12; a pinned
  window is the first off-list window that can be hit there, since scratchpads hide when the
  overview opens). A click goes through `MoveGrab`: on release without a drag it looks the
  window up in `Layout::workspaces()` with `find_map` (not found: no workspace switch, the
  overview stays open) and calls `activate_window`; a drag calls `interactive_move_begin`, which
  the fork refuses, and the grab ends as a click. A touch or pen tap goes through
  `TouchOverviewGrab` the same way (`workspaces().find`, then `activate_window`); a swipe that
  starts on the pinned window falls through to the workspace gestures. No unwrap on either path.
- **The overview needs nothing for a layer drawn by `render_workspaces()` at the output's
  origin**: the zoom is applied per workspace inside that function, not to its whole output.
  What the layer must do itself in the overview: turn a hit into `HitType::Activate`
  (`hit.to_activate()`, as the workspaces do there) and refuse a drag (`interactive_move_begin`
  would start it from zoomed coordinates). `Monitor::resize_edges_under()` returns before the
  hook in the overview.
- **Fullscreen stacking is free too**: `Monitor::render_workspaces()` is called in both branches
  of `Niri::render()`, and `fullscreen_window_above_top_layer()` reads
  `workspaces[active_workspace_idx]` directly, so a pinned window is above a fullscreen window
  and never decides whether the bar is hidden. (Read, not tested: the tests have no renderer.)
  The same reading for the rest of the frame: the lock screen and the screenshot UI return from
  `Niri::render()` before the layout, and `contents_under()` / `window_under()` return before
  it too; the render target travels in `RenderCtx` (`ctx.r()` keeps it), so `block-out-from`
  reaches a pinned window through `Workspace::render_floating` as on a workspace.
- **The active ring and the Activated state come from two calls**: `Workspace::refresh(is_active,
  is_focused)` (the client's Activated state) and `Workspace::update_render_elements(is_active,
  …)` (the ring). A workspace that gets `false` in both is a workspace whose windows are never
  active, whatever `active_window_id` its floating space keeps. Mind what upstream does when
  writing such a test: `Layout::refresh()` passes `is_active` to every workspace of the active
  monitor, not only to its active one, so the active window of each of its other workspaces
  stays Activated (the test `one_active_ring_and_one_activated_client` found window 1 still
  Activated after a switch to an empty workspace). "No second Activated client" has to be
  asserted per workspace or against that baseline, never as "none anywhere".
- **`Layout::focus()` cannot return a window the layout is not routed to**: it is
  `Monitor::active_window()`, the active window of the active workspace (or shown scratchpad).
  That is why stage 1 had no keyboard focus for pinned windows; stage 2 routes it (below).
- **Test windows have no input region**, so `Layout::window_under()` in the layout tests always
  returns `HitType::Activate`; the difference between input and activate hits needs a client
  test (`a_pinned_window_takes_the_pointer_and_the_keyboard`). `TestWindow::is_wl_surface()`
  is always false, so `find_window_and_output` for a pinned window is covered by the client
  tests only.
- **A drag puts the tile where it is drawn**: `tile_render_location()` includes the tile's
  running move animation, so a test that drops right after the first pointer update lands short;
  complete the animations before the drop.

At every upstream sync, on top of the scratchpad's list: check that the six functions with a
`nuri_pinned_before_tiling` hook are still all the `Layout` functions that can tile or resize a
window to fullscreen by id (`grep -n 'workspaces_mut()' src/layout/mod.rs` and read the new
ones), and that `Monitor::render_workspaces()` still draws floating windows with
`render_floating` in two passes.

### The open-pinned rule: configure and map

Built 2026-12-12. No new line in `src/handlers/`: the existing `// nuri(scratchpad)` lines
call broader fork functions.

- **Map** (`src/handlers/compositor.rs`): the hook is now
  `let workspace_id = (self.niri.layout).nuri_rule_target(&rules, toplevel, output.as_ref(), workspace_id);`.
  It answers the scratchpad of `open-in-scratchpad`, else the id of the pinned layer of
  `output` (else of the active monitor, else the one that waits without outputs) for an
  `open-pinned` window whose pending state is neither fullscreen nor maximized, else upstream's
  `workspace_id`. Upstream then builds `AddWindowTarget::Workspace(id)` unless the window has a
  parent, `nuri_scratch_resolve_target()` recognises a pinned layer's id, and
  `Layout::nuri_pinned_add_window()` adds the window (`nuri_pinned_add_by_rule()`).
- **Configure** (`src/handlers/xdg_shell.rs`, five sites): each calls
  `Layout::nuri_ws_configure(&toplevel, output, rules, ws, normal)`, where `normal` says
  whether the window will be neither fullscreen nor maximized after what the site does next.
  The site has to say it because **the hook runs before the site sets the pending state**, so
  the toplevel cannot be asked: `maximize_request()` and `fullscreen_request()` pass `false`,
  `unfullscreen_request()` passes `!*is_pending_maximized` (which is not in the pending state
  while the window is pending fullscreen), and two sites go through a wrapper that works it
  out: `nuri_ws_initial(toplevel, &output, &rules, ws, wants_fullscreen, wants_maximized)`
  mirrors the two conditions of `send_initial_configure()` (marked `nuri(pinned): mirrors`),
  and `nuri_ws_unmaximize` reads the pending Fullscreen state (that request leaves it alone).
  **At every sync: re-read those five sites against what each passes.** Whether a pinned
  parent's child opens floating is asked of upstream's own
  `ResolvedWindowRules::compute_open_floating(toplevel)`, not of a copy.
- **Upstream sends a floating window that opens fullscreen or maximized two kinds of bounds**:
  the initial configure and the two "un" requests pass `is_floating` to
  `configure_new_window()` (bounds of the working area), the fullscreen and maximize requests
  pass `false` (bounds of a column), and after the map the window is in the scrolling space.
  A test of "configure and map agree" must therefore compare the size for such a window and
  the bounds only for one that stays floating.
- **A default single-output test cannot tell the pinned layer from the workspace**: both size
  a floating window against the same working area. The client test shows a scratchpad of half
  the height, where new windows open, so every wrong choice shows as 540 against 1080.
- **The layer must exist at the first configure** (the hook has `&self`): `Pinned::by_rule` on
  the layout's holder, set from the config (`config_opens_pinned()`), and
  `Layout::nuri_pinned_ensure_for_rule()` at `update_config` and after `add_output` /
  `remove_output` (inside `nuri_scratch_attach_waiting`).
- **`open-on-workspace` beside `open-pinned`** (review of 2026-12-12, no new hook). Upstream
  picks the monitor of the named workspace first, before `open-on-output`, and saves the
  workspace's name from the workspace the window is sized for. Both are wrong for a window
  that opens pinned, and the saved output cannot be trusted either way: a window that was
  normal at its first configure has the named workspace's monitor as `output` and no
  `workspace_name` (the pinned layer has none); one that was fullscreen then and no longer is
  has both. So the fork side works both out again, in the same two functions at every
  configure and at the map: `Layout::nuri_pinned_rule_output()` (for a rule with
  `open-on-workspace`: `open-on-output`, else the active monitor, as upstream without that
  rule; otherwise the saved output) feeds `nuri_pinned_rule_workspace()` and
  `nuri_pinned_rule_target()`, and `nuri_pinned_rule_named_workspace()` answers the named
  workspace for an `open-pinned` window that will be fullscreen or maximized
  (`nuri_ws_configure()` prefers it to upstream's `ws`, `nuri_rule_target()` uses it when
  upstream has no `workspace_id`). The price: the monitor is picked when the window shows, so
  a focus change between the first configure and the map sizes it for the other monitor's
  layer. **A test of this needs the named workspace not to be the active one of its output**,
  or a window that merely lands on that output gets there by accident.
- **Upstream's focus rule for a new window** is `Workspace::add_tile`:
  `activate.map_smart(|| !self.is_active_pending_fullscreen())`, and only `Yes` switches the
  monitor (`activate.map_smart(|| false)` in `Layout::add_window`). `nuri_pinned_add_by_rule()`
  mirrors both and adds "no scratchpad shown" to the smart case.

### Stage 2 as built: the focus routing

Built 2026-12-12 as approach X of the analysis in the next section.

- **State**: `Pinned::focus: Option<WorkspaceId>`, the workspace over which the layer took the
  keyboard focus. The predicate is `Scratchpads::pinned_focused(active_workspace_id)`: no
  scratchpad shown, the stored id is the monitor's active workspace, the layer has a window.
  An id and not a bit, because upstream changes `active_workspace_idx` in places without a hook
  (the randomized test found one within 900 cases: a named workspace that goes to its own
  output when that connects, `AddNamedWorkspace` then `AddOutput`); a stale id counts for
  nothing and `nuri_scratch_refresh` drops it.
- **Routing** (existing nuri lines in `src/layout/monitor.rs`, one identifier changed each):
  `Monitor::active_workspace()` → `nuri_scratchpads.focus_mut(active id)` (the shown scratchpad,
  else the focused layer); `active_window()` and `active_window_visual_rectangle()` →
  `nuri_focus_workspace_ref()`. `nuri_active_workspace_ref()` is unchanged and means "where a
  new window opens" (the five configure sites in `src/handlers/xdg_shell.rs`).
- **One active window**: the `Layout::refresh` hook is now
  `let (is_active, is_focused) = (mon.nuri_scratchpads).refresh_flags(is_active, is_focused, ws.id());`
  (`(false, false)` for the workspace the layer took the focus over, which is the active one;
  the other workspaces of the monitor keep upstream's flags, and are not focused anyway), and
  `Monitor::update_render_elements` gets `(workspaces, OffListActive { scratchpad, pinned })`
  from `nuri_split_active(is_active)`.
- **Cleared by** (hook → fork function): `activate_workspace_with_anim_config` →
  `Scratchpads::hide_for_switch()` (the gesture begin keeps the plain `hide()`: a swipe that
  settles back keeps the focus); `workspace_switch_gesture_end` →
  `pinned_drop_stale_focus(new active id)`, new hook (by field and id: the gesture is
  borrowed there, so no `Monitor` method can be called); `Layout::activate_window*` →
  `nuri_pinned_unfocus_for(window)` in the existing callee; `Layout::add_window` →
  `Monitor::nuri_pinned_window_added(&id, target, activate)`, new hook after `mon.add_window`, which
  clears if the new window became the active window of the active workspace (not for a "smart"
  dialog, `NextTo`: upstream compares its parent with the workspace's own selection, which does
  not have the keyboard while the layer does); `Scratchpads::show()`;
  `nuri_scratch_hide_for_overview`; `Pinned::window_left()` when the layer empties;
  `focus_tiling` and `switch_focus_floating_tiling`, new hooks.
- **Set by**: `Layout::nuri_pinned_pin` (if the window was `Layout::focus()` of its monitor),
  `nuri_pinned_activate_window`, `Monitor::nuri_pinned_drop`, `nuri_scratch_move_to_output` for
  a window that stays pinned, with activation (`Monitor::nuri_pinned_put_tile()`),
  `focus_floating` / `switch_focus_floating_tiling` (new hooks). All through
  `Monitor::nuri_pinned_take_focus()`, which refuses in the overview and with an empty layer. (The
  dialog of a focused pinned window needs no call: it becomes the active window of a layer that
  already has the focus. One with `ActivateWindow::Yes` does: `nuri_pinned_add_window()` activates it.)

What it taught:

- **A redirect of `active_workspace()` is not enough to stay out of the columns under it**: the
  focus trio (`focus_floating`, `focus_tiling`, `switch_focus_floating_tiling`) is a no-op on a
  floating-only workspace, so without a hook the keyboard could neither enter nor leave.
- **`Layout::move_workspace_up/down` re-activates the workspace it moves** through
  `activate_workspace`, so the hook there cannot tell it from a switch: the focus leaves the
  layer (a known limit, tested as such).
- **Workspaces that are off screen are not re-rendered**, so the ring state of their tiles is
  stale; a ring assertion can only look at the active workspace, the shown scratchpad and the
  pinned layer.
- **The ring state is observable without a renderer or an upstream change**: `FocusRing` derives
  `Debug`, and its buffers print their color, so
  `format!("{:?}", tile.focus_ring()).contains(&format!("{:?}", Color32F::from(config.active_color)))`
  tells an active ring from an inactive one (`active_rings()` in the layout tests).
- **A swipe away and back inside one event batch** (no refresh between) revived a stale focus
  until the gesture end got its own hook: a refresh-time cleanup alone is not enough for state
  keyed to "the active workspace".
- **That hook cannot move to the gesture begin** (tried in the review of 2026-12-12, to save
  the upstream line; a test stopped it). The old workspace can be active again inside one
  batch without another gesture: `Monitor::remove_workspace_by_idx()` makes the previous
  workspace the active one when the active one leaves (`move-workspace-to-monitor` right after
  the swipe), with no hook, and the stale id is then no longer stale, so the next refresh
  keeps it. Test: `a_swipe_away_ends_the_focus_even_if_the_old_workspace_is_active_again_before_a_refresh`.
  The rule: drop the focus at the write of `active_workspace_idx` that makes it stale, not at
  the next reader.
- **Precedence in one place for those who only ask**: `Monitor::nuri_off_list_focus()` (a shown
  scratchpad, then the focused pinned layer) is behind `nuri_focus_workspace_ref()`,
  `nuri_off_list_window()` and `nuri_scratch_underlying_ref()`; `Scratchpads::focus_mut()` is
  its mutable twin. `refresh_flags()` and `nuri_split_active()` need to know which of the three
  it is and keep their own two lines. `Monitor::nuri_pinned_uncovered()` is the other shared
  rule: pinned windows are reachable (a drag, focus-follows-mouse, `focus-window-previous`,
  Alt-Tab) unless a scratchpad covers them.
- **The record of a dragged pinned window belongs where the drag takes the tile**
  (`Layout::nuri_pinned_remove_window()`, reached from `interactive_move_update()`), not where
  the move begins: between the press and the first pointer motion the window is still in its
  layer, and `move-window-to-workspace` took it out without clearing a record made at the
  press, so the drop pinned it again. The record is overwritten by any removal from a pinned
  layer unless a window is being dragged (the drag's own removal runs with the move state
  cleared), and reset when a move begins.

At every sync, for stage 2: `grep -n 'active_workspace_idx = ' src/layout/monitor.rs src/layout/mod.rs`
and check that each write is either behind `activate_workspace_with_anim_config`, the gesture
end, or harmless with a stale focus id (insertion and removal of workspaces, and
`clean_up_workspaces()`, keep the same workspace active, with one exception: with
`empty-workspace-above-first` and every workspace empty, the cleanup removes workspace 1 and
makes workspace 0 the active one, so a pinned focus taken over workspace 1 is dropped at the
next refresh; a known limit in the feature page); and re-read the callers table below for new users of
`active_workspace()` that act on the workspace and not on the focused window.

### Stage 2 analysis: keyboard focus for pinned windows

The analysis that preceded the build. The question (2026-12-12): with a per-monitor "the pinned layer has the keyboard" bit,
either (X) redirect `Monitor::active_workspace()` and `Monitor::active_window()` to the pinned
workspace while the bit is set, or (Y) never redirect and send each focused-window action to the
pinned window explicitly.

Every caller, from `grep -rn 'active_workspace()\|active_workspace_mut()\|active_workspace_ref()\|active_window()' src`
(fork files and tests left out), classed as acting on the focused **window** (or moving the focus
relative to it) or on the **workspace**:

| Callers | Count | Acts on | Gets the pinned layer under X? |
|---|---|---|---|
| `Layout::active_workspace_mut()` in `src/layout/mod.rs`: window and column actions (`move_left/right/up/down`, `move_column_to_first/last/index`, `move_column_left/right_or_to_output`, `consume_or_expel_window_left/right`, `consume_into_column`, `expel_from_column`, `swap_window_in_direction`, `toggle_column_tabbed_display`, `set_column_display`, `center_column`, `center_window`, `center_visible_columns`, `toggle_width`, `toggle_full_width`, `toggle_window_width/height`, `set_column_width`, `set_window_width/height`, `reset_window_height`, `expand_column_to_available_width`, `toggle_window_floating`, `set_window_floating`, `move_floating_window`) | 31 | window | yes, and right: `Workspace` sends each to its floating space while that has the focus, or does nothing for a column-only action. Wrong for 2: `toggle_window_floating` and `set_window_floating` without an id would tile inside the layer (their stage 1 hook is already there; the callee learns the focused case) |
| the same, focus moves (`focus_left/right/up/down` and their `_or_*` forms, `focus_column*`, `focus_window_*`, 22 in all) | 22 | window (relative to it) | yes, and right: the focus moves among the pinned windows, the `_or_output` forms fall through to the next monitor, `focus_window_or_workspace_down/up` to a workspace switch |
| `focus_floating`, `focus_tiling`, `switch_focus_floating_tiling` | 3 | window | yes, and wrong: they are no-ops on a floating-only workspace, and they are meant to be the way in and out. One hook each, under X and under Y alike |
| `set_workspace_name`, `unset_workspace_name` | 2 | **workspace** | yes, wrong: already guarded for the scratchpad in the fork callee, which learns the pinned case |
| `Monitor::active_workspace()` in `monitor.rs`: `move_down/up_or_to_workspace_down/up`, `focus_window_or_workspace_down/up` | 4 | window | yes, right |
| `Layout::move_column_to_output` (`current.active_workspace()`) | 1 | window | yes, right: with the floating space focused it calls `move_to_output(None, …)`, which is hooked |
| `Monitor::active_window()`: `Layout::focus_with_output` (the keyboard focus, and every `layout.focus()` user in `src/input/mod.rs`: close, fullscreen, screenshot, …), `add_workspace_for_move`, the focused-window test in `Layout::move_to_output` and `Monitor::move_to_workspace` (both hooked), `Monitor::active_window_visual_rectangle` | 5 | window | yes, right (the two hooked moves decide in the fork callee: stay pinned across monitors, unpin to a workspace) |
| `src/input/mod.rs` `ToggleWindowRuleOpacity` (`active_workspace_mut()`), `SetDynamicCastWindow` (`nuri_focus_workspace()`) | 2 | window | yes, right |
| `src/handlers/xdg_shell.rs`, five configure sites (`mon.nuri_active_workspace_ref()`) | 5 | **workspace** (where a new window opens) | yes, wrong: a new window never opens pinned. The fork function splits in two (focus routing vs where windows open) |
| `src/input/mod.rs` `focus-window-previous` with the workspace scope, `src/ui/mru.rs` `on_current_workspace` | 2 | **workspace** | yes, wrong or a choice: the scope should stay the real workspace |
| `Layout::active_workspace()` (`src/ipc/server.rs` focused workspace, `src/a11y.rs`, the five `.or_else` fallbacks in `xdg_shell.rs`), `Monitor::active_workspace_ref()` (the two horizontal gesture sites in `src/input/mod.rs`), `Monitor::fullscreen_window_above_top_layer`, `remove_output`, `activate_workspace_with_anim_config`, `workspace_switch_gesture_end` (direct index) | 13 | **workspace** | no: none of them goes through the redirected functions (the scratchpad left them alone on purpose), so they stay right |
| `ws.active_window()` on a concrete workspace (`src/ipc/server.rs` twice, `interactive_move_end`, the fallbacks in `move_to_output` and `Monitor::move_to_workspace`) | 5 | workspace | no |

Counts:

- **X leaks** (a caller that gets the pinned layer and must not, or where the layer's own
  behaviour is wrong): 2 (workspace name) + 5 (configure) + 2 (workspace scope) + 2 (floating
  toggle without id) + 3 (focus trio) = **14 sites**, of which 11 are fixed inside fork functions
  that upstream lines already call, and **3 need new two-line hooks** (the focus trio). Two
  existing nuri lines in `monitor.rs` (`active_window`, `active_window_visual_rectangle`) change
  one identifier if the configure sites keep `nuri_active_workspace_ref()`.
- **Y leaks** (a focused-window caller that would act on the workspace's window while the
  keyboard is on a pinned one): 31 + 22 + 3 + 4 + 1 + 3 of the `active_window()` users + 1
  (opacity) = **65 sites**, 61 of them without a hook today, 56 in `src/layout/mod.rs`, the file
  upstream changes most. The only way to shrink that is to hook `Layout::active_workspace_mut()`
  and `Monitor::active_window()` themselves, which is X.
- Needed by both, so not counted: where the bit is set and cleared. Set: pin of the focused
  window, `activate_window` of a pinned window (click, focus-follows-mouse, Alt-Tab,
  `focus-window`; all in the fork callee already), the focus trio. Cleared: activation of a
  workspace window (the same callee), a scratchpad shown (fork), the last pinned window leaving
  (fork), a new window that takes the focus (the `add_window` prologue hook exists, but the
  smart-activation answer is computed after it: one new hook after `add_window`'s activation or
  a check in `Layout::refresh`), a committed workspace switch (`activate_workspace_with_anim_config`
  calls `nuri_scratchpads.hide()`, which the gesture begin calls too, and a swipe that settles
  back must keep the focus: one new hook in `workspace_switch_gesture_end`, or a refresh-time
  comparison of the active workspace id). And the single active ring: `Scratchpads::split_active`
  and the `refresh` hook already decide who is active under a scratchpad; they learn the bit.
  Alt-Tab must list pinned windows (`nuri_scratch_windows_for_mru`, fork).

**Recommendation: X**, as an extension of what the scratchpad already does (`Monitor::active_workspace()`
and `nuri_active_workspace_ref()` are redirected to a shown scratchpad today, and the workspace-acting
callers were audited for that). 14 guard sites against 65, 3 new hooks against 61, and its failure
mode is the cheaper one: a missed X guard lets a rare workspace-level action touch an empty
floating-only layer (the invariants catch a column, a name or a layout config in the randomized
test), while a missed Y hook makes a common key act on a window the user is not looking at, and
nothing fails. Upstream adds focused-window actions far more often than workspace-level ones, and
under X a new one works on a pinned window without a line from us.

What X needs care with: the order of precedence (a shown scratchpad wins and clears the bit); the
split of `nuri_active_workspace_ref()` into "focus routing" and "where a new window opens"; that
`set_fullscreen` and friends, reached from `layout.focus()` by id, unpin and must then activate
the window on the workspace so the request is carried out on the focused window; a table test
like `focused_window_ops_act_on_the_shown_scratchpad` for the pinned layer; and that the stage 1
tests which assert "a pinned window is never activated" become "exactly one activated".
