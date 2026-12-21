//! A list with one highlighted row: what moves the highlight, what keeps it through a reload,
//! how a row looks, and asking twice before something is removed or replaced.

use std::ops::Deref;
use std::path::PathBuf;

use super::*;

/// Rows with a highlight on one of them. Reads like a slice of its rows.
pub(super) struct List<T> {
    rows: Vec<T>,
    at: usize,
}

impl<T> Default for List<T> {
    fn default() -> List<T> {
        List { rows: Vec::new(), at: 0 }
    }
}

impl<T> Deref for List<T> {
    type Target = [T];
    fn deref(&self) -> &[T] {
        &self.rows
    }
}

impl<T> List<T> {
    pub(super) fn new(rows: Vec<T>) -> List<T> {
        List { rows, at: 0 }
    }

    /// Where the highlight is. Meaningless while the list is empty.
    pub(super) fn at(&self) -> usize {
        self.at
    }

    pub(super) fn selected(&self) -> Option<&T> {
        self.rows.get(self.at)
    }

    pub(super) fn select(&mut self, i: usize) {
        self.at = i.min(self.rows.len().saturating_sub(1));
    }

    /// Puts the highlight on the first row that `is` the one wanted, if there is one.
    pub(super) fn select_where(&mut self, is: impl Fn(&T) -> bool) {
        if let Some(i) = self.rows.iter().position(is) {
            self.at = i;
        }
    }

    /// Moves the highlight `by` rows, stopping at either end.
    pub(super) fn step(&mut self, by: isize) {
        self.select(self.at.saturating_add_signed(by));
    }

    /// Takes new rows, keeping the highlight on the same one by `id`, or else where it was.
    pub(super) fn load<K: PartialEq>(&mut self, rows: Vec<T>, id: impl Fn(&T) -> K) {
        let on = self.selected().map(&id);
        self.rows = rows;
        self.select(self.at);
        if let Some(on) = on {
            self.select_where(|r| id(r) == on);
        }
    }
}

/// What a key pressed twice acts on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Target {
    /// Delete an account's balance on a day.
    Balance(i64, NaiveDate),
    /// Undo the import of this statement.
    Statement(i64),
    /// Undo this, the last change to the balances.
    Action(i64),
    /// Restore this backup.
    Backup(PathBuf),
}

impl State {
    /// Whether `target` was already asked about. If not, it is now: the same key again confirms,
    /// and any other (or a click) calls it off.
    pub(super) fn confirm(&mut self, target: Target) -> bool {
        if self.armed.as_ref() == Some(&target) {
            self.armed = None;
            return true;
        }
        self.armed = Some(target);
        false
    }
}

/// A row to put cells in. `armed`: the next press of a key acts on it.
pub(super) fn list_row(
    k: &Kit,
    key: String,
    selected: bool,
    armed: bool,
    press: impl Fn(&mut State, &mut Tx) + 'static,
) -> El {
    plain_row()
        .key(key)
        .role("row")
        .radius(k.radius.md)
        .fill(match (selected, armed) {
            (_, true) => k.c.danger.bg,
            (true, _) => k.c.layer_02,
            _ => k.c.bg_base,
        })
        .hover_fill(k.c.hover)
        .on_press(move |s: &mut State, tx: &mut Tx| {
            s.armed = None;
            s.said = None;
            press(s, tx);
        })
}

/// The same row for something that can't be picked.
pub(super) fn plain_row() -> El {
    row().w_full().h(36.0).px(8.0).gap(12.0).center_y()
}
