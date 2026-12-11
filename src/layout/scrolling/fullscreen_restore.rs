//! nuri(fullscreen-restore): put a window back into its column after fullscreen or maximize.
//!
//! Fullscreening or maximizing a window that shares a column with others moves it into a column of
//! its own (intended upstream: a fullscreen column is a regular column you can switch away from).
//! Upstream never moves it back, so a stacked layout breaks every time
//! (https://github.com/niri-wm/niri/issues/426).
//!
//! Here, the expelled window's new column remembers the column and row it came from, and the
//! heights of that column's windows. When the window returns to normal (neither fullscreen nor
//! maximized), it goes back to that column, between the neighbours it had there, provided the
//! column still exists and is normal itself; the saved heights come back too unless the column's
//! heights were changed meanwhile. Otherwise niri's behaviour is unchanged.
//!
//! The record lives on the expelled column and is valid only for one continuous fullscreen or
//! maximized episode: a column can also become normal without `set_fullscreen(false)` or
//! `set_maximized(false)` (adding a tile, a width action), so every new episode that starts from
//! normal clears it. Whether the window is expelled is left to upstream: the record is kept only if
//! the window ended up in another column.

use std::iter::zip;

use smithay::utils::Point;

use super::{Column, ColumnId, ScrollingSpace, WindowHeight};
use crate::layout::LayoutElement;
use crate::utils::transaction::Transaction;

/// Where an expelled fullscreen or maximized window came from.
#[derive(Debug, Clone)]
pub(super) struct ReturnTo<Id> {
    /// The expelled window. A tabbed column can stay fullscreen while it takes other windows and
    /// loses this one, so the record is used only while this window is the column's only one.
    window: Id,
    /// The column the window was expelled from.
    column: ColumnId,
    /// The window's row in that column, the fallback when none of `order` is there any more.
    tile_idx: usize,
    /// All the windows in that column at the time, the expelled one included, in order, with
    /// their heights.
    tiles: Vec<(Id, WindowHeight)>,
    /// The windows of that column in their original order: `tiles`, plus the windows expelled
    /// from it earlier that are still away. The window returns between its neighbours here.
    order: Vec<Id>,
    /// The heights the column was left with right after the expel. The saved heights come back
    /// only if they are still these, so a height changed while the window was away is kept.
    left_behind: Vec<(Id, WindowHeight)>,
}

impl<W: LayoutElement> ScrollingSpace<W> {
    /// Call before a `set_fullscreen()` / `set_maximized()` changes anything.
    ///
    /// Returns where the window is now if this call starts a fullscreen or maximized episode.
    pub(super) fn nuri_return_to_before(
        &mut self,
        col_idx: usize,
        window: &W::Id,
        turning_on: bool,
    ) -> Option<ReturnTo<W::Id>> {
        let col = &mut self.columns[col_idx];

        // Fullscreen on top of maximized or the reverse is the same episode: keep the record.
        if !turning_on || col.is_pending_fullscreen || col.is_pending_maximized {
            return None;
        }

        // A new episode: any record left over from an earlier one is stale.
        col.nuri_return_to = None;

        let tiles = nuri_heights(col);
        let mut order: Vec<_> = tiles.iter().map(|(id, _)| id.clone()).collect();
        let col_id = col.id;
        let tile_idx = col.position(window)?;

        // Windows expelled from this column earlier and still away belong in the order too, or
        // this window would not know where it stood relative to them.
        for away in self.columns.iter().filter_map(|col| col.nuri_return_to.as_ref()) {
            if away.column == col_id && !order.contains(&away.window) {
                let idx = nuri_anchor(&away.order, &away.window, &order).unwrap_or(order.len());
                order.insert(idx, away.window.clone());
            }
        }

        Some(ReturnTo {
            window: window.clone(),
            column: col_id,
            tile_idx,
            tiles,
            order,
            left_behind: Vec::new(),
        })
    }

    /// Forgets where the window came from, so it is not moved back when it returns to normal.
    ///
    /// For an interactive move, which unfullscreens the window only to take it out of the layout.
    pub(in crate::layout) fn nuri_forget_return_to(&mut self, window: &W::Id) {
        if let Some(col) = self.columns.iter_mut().find(|col| col.contains(window)) {
            col.nuri_return_to = None;
        }
    }

    /// Call after `Column::set_fullscreen()` / `Column::set_maximized()` was applied to the
    /// window's (possibly new) column at `col_idx`.
    ///
    /// Returns `true` if the window was moved back into its original column. The column at
    /// `col_idx` is then gone, and the caller must not touch it.
    pub(super) fn nuri_return_to_after(
        &mut self,
        col_idx: usize,
        record: Option<ReturnTo<W::Id>>,
    ) -> bool {
        if let Some(mut record) = record {
            // Keep it only if upstream expelled the window into a new column.
            if self.columns[col_idx].id != record.column {
                if let Some(source) = self.columns.iter().find(|col| col.id == record.column) {
                    record.left_behind = nuri_heights(source);
                }
                self.columns[col_idx].nuri_return_to = Some(record);
            }
            return false;
        }

        let col = &mut self.columns[col_idx];
        if col.is_pending_fullscreen || col.is_pending_maximized {
            return false;
        }

        // The episode is over whatever happens next.
        let Some(record) = col.nuri_return_to.take() else {
            return false;
        };

        if col.tiles.len() != 1 || col.tiles[0].window().id() != &record.window {
            // The column's window is not (only) the one that was expelled.
            return false;
        }

        let Some(target_idx) = self.columns.iter().position(|col| col.id == record.column)
        else {
            // The original column is gone.
            return false;
        };

        let target = &self.columns[target_idx];
        if target.is_pending_fullscreen || target.is_pending_maximized {
            return false;
        }

        self.nuri_move_back(col_idx, target_idx, &record);
        true
    }

    fn nuri_move_back(
        &mut self,
        col_idx: usize,
        mut target_idx: usize,
        record: &ReturnTo<W::Id>,
    ) {
        let was_active = self.active_column_idx == col_idx;

        // Screen position of the window before the move, to animate it from there. Relative to the
        // view: removing the column can change which column the view is measured from.
        let source = &self.columns[col_idx];
        let prev_pos = Point::from((self.column_x(col_idx) - self.view_pos(), 0.))
            + source.render_offset()
            + source.tile_offset(0);

        let removed = self.remove_tile_by_idx(
            col_idx,
            0,
            Transaction::new(),
            Some(self.options.animations.window_movement.0),
        );

        if target_idx > col_idx {
            target_idx -= 1;
        }

        let target = &mut self.columns[target_idx];
        super::cancel_resize_for_column(&mut self.interactive_resize, target);

        let ids: Vec<_> = target.tiles.iter().map(|tile| tile.window().id().clone()).collect();
        let tile_idx = nuri_anchor(&record.order, &record.window, &ids)
            .unwrap_or(record.tile_idx.min(ids.len()));
        let untouched = nuri_heights(target) == record.left_behind;
        self.add_tile_to_column(target_idx, Some(tile_idx), removed.tile, was_active);

        let target = &mut self.columns[target_idx];
        if untouched {
            nuri_restore_heights(target, &record.tiles);
        }
        self.data[target_idx].update(target);

        let target_x = self.column_x(target_idx) - self.view_pos();
        let target = &mut self.columns[target_idx];
        let new_pos =
            Point::from((target_x, 0.)) + target.render_offset() + target.tile_offset(tile_idx);
        target.tiles[tile_idx].animate_move_from(prev_pos - new_pos);
    }
}

/// The column's windows, top to bottom, with their heights.
fn nuri_heights<W: LayoutElement>(col: &Column<W>) -> Vec<(W::Id, WindowHeight)> {
    zip(&col.tiles, &col.data)
        .map(|(tile, data)| (tile.window().id().clone(), data.height))
        .collect()
}

/// Where `window` goes in `ids` to keep its place in `order`: right before the nearest window that
/// followed it and is still in `ids`, else right after the nearest one that preceded it.
fn nuri_anchor<Id: PartialEq>(order: &[Id], window: &Id, ids: &[Id]) -> Option<usize> {
    let me = order.iter().position(|id| id == window)?;
    let idx_in_ids = |id: &Id| ids.iter().position(|x| x == id);
    order[me + 1..]
        .iter()
        .find_map(idx_in_ids)
        .or_else(|| order[..me].iter().rev().find_map(|id| idx_in_ids(id).map(|i| i + 1)))
}

/// Put back the heights the column had before the window left, if it holds the same windows in
/// the same order again.
///
/// Restoring only the returning window's height is not enough: when a column drops to one window,
/// that window's weight resets to 1, so the ratios between the remaining windows are lost too.
fn nuri_restore_heights<W: LayoutElement>(col: &mut Column<W>, tiles: &[(W::Id, WindowHeight)]) {
    let same_windows = col.tiles.len() == tiles.len()
        && zip(&col.tiles, tiles).all(|(tile, (id, _))| tile.window().id() == id);
    if !same_windows {
        return;
    }
    let heights = tiles.iter().map(|(_, height)| height);

    let presets = col.options.layout.preset_window_heights.len();
    let valid = heights.clone().all(|height| match height {
        WindowHeight::Preset(idx) => *idx < presets,
        _ => true,
    });
    if !valid {
        return;
    }

    for (data, height) in zip(&mut col.data, heights) {
        data.height = *height;
    }
    col.update_tile_sizes(true);
}
