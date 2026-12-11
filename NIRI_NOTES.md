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

## Config loading

- `NIRI_CONFIG` or `-c` makes the path explicit: never created when missing. Without it the path
  is `~/.config/niri/config.kdl` (falling back to `/etc/niri/config.kdl`), created from the default
  config when missing.
- An invalid config at startup makes niri run with the built-in default config plus an error
  notification (`src/main.rs`). On live reload an invalid config keeps the previous one.
- niri sets `XDG_CURRENT_DESKTOP=niri` itself and removes `NIRI_CONFIG` from its environment after
  reading it, so spawned programs do not inherit it.
