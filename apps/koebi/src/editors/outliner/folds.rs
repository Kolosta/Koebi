//! The folds of an Outliner's lists that outlive a frame: the objects folded when first met
//! ([`Met`]), and the folds saved with the workspace ([`Folds`]), read back on the document
//! they are of (#370).
//!
//! - **Saved as they differ from the start:** each list (Collections, without collections,
//!   Layers) saves the rows folded that start open and the objects' rows open that start
//!   folded, by their keys. A row's key mixes the ids of what it and the rows above it show,
//!   which the `.koebi` file keeps, through a fixed function ([`super::rows`]): it names the
//!   same row once the document is opened again.
//! - **Of one document,** told apart by when it was made (its file's `created`): one never
//!   saved has no such time, and saves no folds. That time is kept by a copy of the file, and
//!   counts seconds: two documents made in the same second, or a copy and its original, share
//!   their folds, which then fold rows of the same keys, at worst others than they were of.
//! - **Read back** the first time the list is built for that document: rows gone are passed
//!   over, and objects met for the first time still start folded. Until then they wait while a
//!   document never saved shows (the new one the application starts with), and are saved again
//!   as they were read; another document saved, built in that list, drops them. A list made
//!   anew for another generation of the document (opened again) waits the same way, with the
//!   folds it had.

use std::collections::HashSet;

#[cfg(test)]
use koebi_doc::Document;
use koebi_ui::ListState;

use super::View;
#[cfg(test)]
use super::mode::Mode;
use super::rows::{Layout, Rows, Target};
#[cfg(test)]
use super::{Built, filter, refresh};

/// What one list saves of its folds, for one document ([`Met::saved`]).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Folds {
    /// When the document was made, in seconds since the Unix epoch: the document they are of.
    pub(crate) created: u64,
    /// The keys of the rows folded that start open, sorted.
    pub(crate) folded: Vec<u64>,
    /// The keys of the objects' rows met open, sorted: those holding others, which start
    /// folded, and those holding nothing yet, which stay open once they hold rows.
    pub(crate) open: Vec<u64>,
}

impl Folds {
    /// Whether they keep nothing the list does not start with.
    pub(crate) fn is_empty(&self) -> bool {
        self.folded.is_empty() && self.open.is_empty()
    }
}

/// The rows of objects a list has met: those holding others start folded, as Blender's
/// objects do, then keep the folds asked of them. One met holding nothing stays open as it
/// comes to hold rows: what is put under it shows.
#[derive(Clone, Debug, Default)]
pub(super) struct Met {
    keys: HashSet<u64>,
    /// Advanced whenever the rows met change.
    revision: u64,
}

impl Met {
    /// Folds in `list` the rows of `rows` of objects holding others that it meets for the
    /// first time, and forgets the rows gone. Once the rows are built: they hold their keys.
    pub(super) fn fold_new(&mut self, list: &mut ListState, rows: &Rows) {
        let met = self.keys.len();
        self.keys.retain(|&key| rows.of(key).is_some());
        let mut changed = self.keys.len() != met;
        let all = rows.rows();
        for (index, row) in all.iter().enumerate() {
            if !matches!(row.target, Target::Object(_)) || !self.keys.insert(row.key) {
                continue;
            }
            changed = true;
            if all
                .get(index + 1)
                .is_some_and(|next| next.depth > row.depth)
            {
                list.set_folded(row.key, true);
            }
        }
        if changed {
            self.revision += 1;
        }
    }

    /// Takes `folds` back in `list` for `rows`, built for their document for the first time:
    /// every object's row is met, folded when it holds others and was not saved open; the
    /// other rows saved folded fold. Keys of rows gone are passed over.
    pub(super) fn restore(&mut self, list: &mut ListState, rows: &Rows, folds: &Folds) {
        self.keys.clear();
        let all = rows.rows();
        for (index, row) in all.iter().enumerate() {
            let holds = all
                .get(index + 1)
                .is_some_and(|next| next.depth > row.depth);
            if matches!(row.target, Target::Object(_)) {
                self.keys.insert(row.key);
                let open = folds.open.binary_search(&row.key).is_ok();
                list.set_folded(row.key, holds && !open);
            } else if holds && folds.folded.binary_search(&row.key).is_ok() {
                list.set_folded(row.key, true);
            }
        }
        self.revision += 1;
    }

    /// What `list` saves of its folds for the document made at `created`: `None` for a
    /// document never saved (`0`), or a list never built for it (no row met, none folded).
    pub(super) fn saved(&self, list: &ListState, created: u64) -> Option<Folds> {
        if created == 0 {
            return None;
        }
        let mut folded: Vec<u64> = list
            .folded()
            .filter(|key| !self.keys.contains(key))
            .collect();
        if self.keys.is_empty() && folded.is_empty() {
            return None;
        }
        let mut open: Vec<u64> = self
            .keys
            .iter()
            .copied()
            .filter(|&key| !list.is_folded(key))
            .collect();
        folded.sort_unstable();
        open.sort_unstable();
        Some(Folds {
            created,
            folded,
            open,
        })
    }

    /// The revision of the rows met: it changes whenever they do.
    pub(super) const fn revision(&self) -> u64 {
        self.revision
    }
}

impl View {
    /// What the workspace saves of the folds of the list of `layout`: those of the document
    /// shown, once the list was built for it, else those read back still waiting for theirs
    /// (this module).
    pub(crate) fn folds(&self, layout: Layout) -> Option<Folds> {
        let index = layout.index();
        let list = match layout {
            Layout::Collections => &self.list,
            Layout::Objects => &self.flat,
            Layout::Layers => &self.layers,
        };
        self.met[index]
            .saved(list, self.created)
            .or_else(|| self.restored[index].clone())
    }

    /// Takes back the folds the workspace saved of the list of `layout`: they apply the first
    /// time that list is built for their document.
    pub(crate) fn restore_folds(&mut self, layout: Layout, folds: Folds) {
        self.restored[layout.index()] = Some(folds);
        self.restorations += 1;
    }

    /// Builds the rows of `document`, of generation `generation` and made at `created`, in
    /// `layout`, as a frame does: for tests of what is saved of them.
    #[cfg(test)]
    pub(crate) fn build_for_tests(
        &mut self,
        document: &Document,
        generation: u64,
        created: u64,
        layout: Layout,
    ) {
        self.mode = if layout == Layout::Layers {
            Mode::Layers
        } else {
            Mode::Collections
        };
        let collections = layout != Layout::Objects;
        self.filter.kinds = self
            .filter
            .kinds
            .with(filter::Kinds::COLLECTIONS, collections);
        refresh(
            self,
            document,
            Built {
                generation,
                created,
            },
            None,
        );
    }

    /// The list in use and its rows, as last built: for tests of what is saved of them.
    #[cfg(test)]
    pub(crate) fn list_for_tests(&mut self) -> (&mut ListState, &Rows) {
        let (list, rows, _) = self.parts();
        (list, rows)
    }

    /// What the workspace compares of the folds it saves: revisions that move whenever those
    /// may change, the lists made anew (their revisions start again) and the document shown.
    /// Allocates nothing.
    pub(crate) fn fold_state(&self) -> [u64; 9] {
        [
            self.list.fold_revision(),
            self.flat.fold_revision(),
            self.layers.fold_revision(),
            self.met[0].revision(),
            self.met[1].revision(),
            self.met[2].revision(),
            self.created,
            self.restorations,
            self.resets,
        ]
    }
}
