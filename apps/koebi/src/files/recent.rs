//! The recent documents: the pinned ones first, in the order they were pinned (opening one
//! does not move it), then the others, the latest opened or saved first. A document whose file
//! was not found stays in the list, marked missing, until it is located again or removed.
//! Clearing the list forgets the documents not pinned. Besides the list, the folder of the
//! document last opened or saved: where the file dialogs start.

use std::path::{Path, PathBuf};

/// The most recent documents kept, besides the pinned ones.
pub(crate) const RECENT: usize = 10;

/// The most documents pinned.
pub(crate) const PINNED: usize = 10;

/// The most documents the list holds.
pub(crate) const KEPT: usize = RECENT + PINNED;

/// A recent document.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Recent {
    /// Its file.
    pub(crate) path: PathBuf,
    /// Its name, as menus show it: the file's name without the extension.
    pub(crate) name: String,
    /// It stays first, whatever is opened after it.
    pub(crate) is_pinned: bool,
    /// Its file was not found when last looked for.
    pub(crate) is_missing: bool,
}

impl Recent {
    fn new(path: PathBuf, is_pinned: bool) -> Self {
        let name = path
            .file_stem()
            .map_or_else(|| path.to_string_lossy(), |stem| stem.to_string_lossy())
            .into_owned();
        Self {
            path,
            name,
            is_pinned,
            is_missing: false,
        }
    }
}

/// The recent documents, pinned first.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct RecentDocuments {
    entries: Vec<Recent>,
    /// The folder of the document last opened or saved.
    folder: Option<PathBuf>,
}

impl RecentDocuments {
    /// The documents, pinned first.
    pub(crate) fn entries(&self) -> &[Recent] {
        &self.entries
    }

    /// The folder of the document last opened or saved, whether it is listed or not.
    pub(crate) fn folder(&self) -> Option<&Path> {
        self.folder.as_deref()
    }

    /// How many are pinned: the first ones.
    fn pinned(&self) -> usize {
        self.entries
            .iter()
            .take_while(|entry| entry.is_pinned)
            .count()
    }

    fn position(&self, path: &Path) -> Option<usize> {
        self.entries.iter().position(|entry| entry.path == path)
    }

    /// Reads a line of `files.txt`: `recent = <path>`, `pinned = <path>` or `folder = <path>`;
    /// other keys and empty paths are left. Pinned lines come first in the file.
    pub(crate) fn read(&mut self, key: &str, value: &str) {
        let value = value.trim();
        if value.is_empty() {
            return;
        }
        let path = PathBuf::from(value);
        let is_pinned = match key {
            "pinned" => true,
            "recent" => false,
            "folder" => {
                self.folder = Some(path);
                return;
            }
            _ => return,
        };
        let count = self.pinned();
        let is_room = if is_pinned {
            count < PINNED
        } else {
            self.entries.len() - count < RECENT
        };
        if is_room && self.position(&path).is_none() {
            let at = if is_pinned { count } else { self.entries.len() };
            self.entries.insert(at, Recent::new(path, is_pinned));
        }
    }

    /// Writes the lines [`Self::read`] reads, pinned first.
    pub(crate) fn write(&self, text: &mut String) {
        for entry in &self.entries {
            text.push_str(if entry.is_pinned {
                "pinned = "
            } else {
                "recent = "
            });
            text.push_str(&entry.path.to_string_lossy());
            text.push('\n');
        }
        if let Some(folder) = &self.folder {
            text.push_str("folder = ");
            text.push_str(&folder.to_string_lossy());
            text.push('\n');
        }
    }

    /// `path` was opened or saved, so its file is there: a pinned one keeps its place, another
    /// becomes the first of the others. Its folder is where file dialogs start from now on.
    pub(crate) fn used(&mut self, path: &Path) {
        self.folder = path
            .parent()
            .filter(|folder| !folder.as_os_str().is_empty())
            .map(Path::to_owned);
        if let Some(at) = self.position(path)
            && self.entries[at].is_pinned
        {
            self.entries[at].is_missing = false;
            return;
        }
        let entry = match self.position(path) {
            Some(at) => self.entries.remove(at),
            None => Recent::new(path.to_owned(), false),
        };
        let at = self.pinned();
        self.entries.insert(
            at,
            Recent {
                is_missing: false,
                ..entry
            },
        );
        let count = self.pinned();
        self.entries.truncate(count + RECENT);
    }

    /// Pins `path` (last of the pinned ones) or unpins it (first of the others); returns
    /// whether anything changed. Nothing changes when as many are pinned as can be.
    pub(crate) fn pin(&mut self, path: &Path, is_pinned: bool) -> bool {
        let Some(at) = self.position(path) else {
            return false;
        };
        if self.entries[at].is_pinned == is_pinned || is_pinned && self.pinned() >= PINNED {
            return false;
        }
        let mut entry = self.entries.remove(at);
        entry.is_pinned = is_pinned;
        let to = self.pinned();
        self.entries.insert(to, entry);
        let count = self.pinned();
        self.entries.truncate(count + RECENT);
        true
    }

    /// Takes `path` out of the list; returns whether it was there.
    pub(crate) fn remove(&mut self, path: &Path) -> bool {
        let before = self.entries.len();
        self.entries.retain(|entry| entry.path != path);
        self.entries.len() != before
    }

    /// The document of `old` was found at `new`: it takes its place and its pin; returns whether
    /// `old` was there. When `new` is listed already, the two become one, pinned if either was,
    /// in the place of the pinned one.
    pub(crate) fn relocate(&mut self, old: &Path, new: &Path) -> bool {
        let Some(at) = self.position(old) else {
            return false;
        };
        let other = self.position(new).filter(|&index| index != at);
        let is_other_pinned = other.is_some_and(|index| self.entries[index].is_pinned);
        let is_pinned = self.entries[at].is_pinned || is_other_pinned;
        // Pinned first still: a pinned place is kept over another.
        let (kept, gone) = match other {
            Some(index) if is_other_pinned && !self.entries[at].is_pinned => (index, Some(at)),
            other => (at, other),
        };
        self.entries[kept] = Recent::new(new.to_owned(), is_pinned);
        if let Some(gone) = gone {
            self.entries.remove(gone);
        }
        true
    }

    /// The file of `path` was not found; returns whether that is news.
    pub(crate) fn mark_missing(&mut self, path: &Path) -> bool {
        self.position(path).is_some_and(|at| {
            let entry = &mut self.entries[at];
            !std::mem::replace(&mut entry.is_missing, true)
        })
    }

    /// Looks for every file again, with `exists`; returns whether any was found or lost.
    pub(crate) fn look_again(&mut self, exists: impl Fn(&Path) -> bool) -> bool {
        let mut is_changed = false;
        for entry in &mut self.entries {
            let is_missing = !exists(&entry.path);
            is_changed |= entry.is_missing != is_missing;
            entry.is_missing = is_missing;
        }
        is_changed
    }

    /// Forgets the documents not pinned; returns whether there were any. The pinned ones stay
    /// until unpinned or removed: they were chosen.
    pub(crate) fn clear(&mut self) -> bool {
        let before = self.entries.len();
        self.entries.retain(|entry| entry.is_pinned);
        self.entries.len() != before
    }

    /// Whether any document is not pinned: what clearing would forget.
    pub(crate) fn has_unpinned(&self) -> bool {
        self.entries.iter().any(|entry| !entry.is_pinned)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn list(paths: &[&str]) -> RecentDocuments {
        let mut recent = RecentDocuments::default();
        for path in paths.iter().rev() {
            recent.used(Path::new(path));
        }
        recent
    }

    fn paths(recent: &RecentDocuments) -> Vec<(&str, bool)> {
        recent
            .entries()
            .iter()
            .map(|entry| (entry.path.to_str().unwrap(), entry.is_pinned))
            .collect()
    }

    #[test]
    fn pinned_documents_stay_first_whatever_is_opened_after_them() {
        let mut recent = list(&["a", "b", "c"]);
        assert!(recent.pin(Path::new("c"), true));
        assert!(recent.pin(Path::new("b"), true));
        assert_eq!(paths(&recent), [("c", true), ("b", true), ("a", false)]);
        recent.used(Path::new("d"));
        // Opening a pinned one does not move it.
        recent.used(Path::new("b"));
        assert_eq!(
            paths(&recent),
            [("c", true), ("b", true), ("d", false), ("a", false)]
        );
        // Unpinned, first of the others.
        assert!(recent.pin(Path::new("c"), false));
        assert!(!recent.pin(Path::new("c"), false));
        assert_eq!(
            paths(&recent),
            [("b", true), ("c", false), ("d", false), ("a", false)]
        );
    }

    #[test]
    fn the_others_are_as_many_as_kept_besides_the_pinned_ones() {
        let mut recent = RecentDocuments::default();
        for index in 0..PINNED + 2 {
            let path = format!("pinned{index}");
            recent.used(Path::new(&path));
            recent.pin(Path::new(&path), true);
        }
        for index in 0..RECENT + 3 {
            recent.used(Path::new(&format!("doc{index}")));
        }
        assert_eq!(recent.pinned(), PINNED);
        assert_eq!(recent.entries().len(), KEPT);
        assert_eq!(recent.entries()[PINNED].name, format!("doc{}", RECENT + 2));
    }

    #[test]
    fn a_missing_document_stays_until_located_or_removed() {
        let mut recent = list(&["a", "b", "c"]);
        recent.pin(Path::new("b"), true);
        assert!(recent.mark_missing(Path::new("b")));
        assert!(!recent.mark_missing(Path::new("b")));
        assert!(recent.entries()[0].is_missing);
        // Located: in its place, still pinned, found.
        assert!(recent.relocate(Path::new("b"), Path::new("moved/b2")));
        assert_eq!(recent.entries()[0].path, PathBuf::from("moved/b2"));
        assert_eq!(recent.entries()[0].name, "b2");
        assert!(recent.entries()[0].is_pinned && !recent.entries()[0].is_missing);
        // Located onto another of the list: one entry left, where the located one was.
        assert!(recent.relocate(Path::new("moved/b2"), Path::new("c")));
        assert_eq!(paths(&recent), [("c", true), ("a", false)]);
        // Onto a pinned one: one entry, pinned, in the pinned one's place.
        recent.used(Path::new("e"));
        assert!(recent.relocate(Path::new("e"), Path::new("c")));
        assert_eq!(paths(&recent), [("c", true), ("a", false)]);
        assert!(recent.remove(Path::new("a")));
        assert!(!recent.remove(Path::new("a")));
        // Clearing forgets those not pinned only.
        recent.used(Path::new("d"));
        assert!(recent.has_unpinned());
        assert!(recent.clear());
        assert_eq!(paths(&recent), [("c", true)]);
        assert!(!recent.has_unpinned() && !recent.clear());
        assert!(recent.remove(Path::new("c")));
        assert_eq!(recent.entries(), []);
    }

    #[test]
    fn files_are_looked_for_again_on_demand() {
        let mut recent = list(&["here", "gone"]);
        assert!(recent.look_again(|path| path == Path::new("here")));
        assert!(!recent.entries()[0].is_missing && recent.entries()[1].is_missing);
        assert!(!recent.look_again(|path| path == Path::new("here")));
        // Opened again: found.
        recent.used(Path::new("gone"));
        assert!(!recent.entries()[0].is_missing);
    }

    #[test]
    fn the_list_reads_back_what_it_writes() {
        let mut recent = list(&["a", "b", "maps/c"]);
        recent.pin(Path::new("maps/c"), true);
        recent.used(Path::new("maps/c"));
        let mut text = String::new();
        recent.write(&mut text);
        assert_eq!(
            text,
            "pinned = maps/c\nrecent = a\nrecent = b\nfolder = maps\n"
        );
        let mut again = RecentDocuments::default();
        for line in text
            .lines()
            .chain(["backup = true", "recent = ", "folder ="])
        {
            let (key, value) = line.split_once('=').unwrap();
            again.read(key.trim(), value);
        }
        assert_eq!(again, recent);
        assert_eq!(again.folder(), Some(Path::new("maps")));
    }
}
