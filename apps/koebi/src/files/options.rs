//! What file commands remember between sessions: whether saving keeps a backup, whether Koebi
//! opens `.koebi` documents for the system, whether the splash screen shows at launch, and the
//! recent documents, all kept in the data directory (`files.txt`).

use std::path::Path;

use super::recent::{Recent, RecentDocuments};
use crate::saved::SavedFile;

/// What file commands remember between sessions.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct FileOptions {
    /// Saving keeps the previous version as `<file>.bak`.
    pub(crate) backup: bool,
    /// Koebi opens `.koebi` documents for the system (Windows: their type is registered).
    pub(crate) associate: bool,
    /// The splash screen shows at launch.
    pub(crate) is_splash_at_launch: bool,
    /// Whether this session tells the system of `associate`, and has.
    association: Association,
    /// The documents opened or saved last, pinned first.
    recent: RecentDocuments,
    /// How many times they changed this session.
    revision: u64,
    /// Where they are kept; `None` keeps them for the session only.
    file: Option<SavedFile>,
}

/// Whether a session tells the system that Koebi opens `.koebi` documents.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Association {
    /// Not this session: another system, a scratch profile or an automated run.
    NotOffered,
    /// The system knows the current choice.
    Told,
    /// The system has not been told of the current choice yet.
    Due,
}

impl FileOptions {
    /// The options kept in `dir`, or the defaults; `None` keeps them for the session only.
    pub(crate) fn load(dir: Option<&Path>) -> Self {
        let file = dir.map(|dir| SavedFile::new(dir, "files.txt"));
        let mut options = Self {
            backup: true,
            associate: true,
            is_splash_at_launch: true,
            association: Association::NotOffered,
            recent: RecentDocuments::default(),
            revision: 0,
            file,
        };
        let text = options
            .file
            .as_ref()
            .and_then(|file| file.read().ok())
            .and_then(|texts| texts.into_iter().next());
        if let Some(text) = text {
            options.parse(&text);
        }
        options
    }

    fn parse(&mut self, text: &str) {
        for line in text.lines() {
            let Some((key, value)) = line.split_once('=') else {
                continue;
            };
            match key.trim() {
                "backup" => self.backup = value.trim() != "false",
                "associate" => self.associate = value.trim() != "false",
                "splash" => self.is_splash_at_launch = value.trim() != "false",
                key => self.recent.read(key, value),
            }
        }
    }

    fn text(&self) -> String {
        let mut text = format!(
            "backup = {}\nassociate = {}\nsplash = {}\n",
            self.backup, self.associate, self.is_splash_at_launch
        );
        self.recent.write(&mut text);
        text
    }

    fn store(&self) {
        if let Some(file) = &self.file
            && let Err(error) = file.write(&self.text())
        {
            koebi_core::warn!("the file options are not saved: {error}");
        }
    }

    /// The documents opened or saved last, pinned first.
    pub(crate) fn recent(&self) -> &[Recent] {
        self.recent.entries()
    }

    /// Counts the changes of the recent documents: what shows them reads them again when it
    /// moved.
    pub(crate) fn recent_revision(&self) -> u64 {
        self.revision
    }

    /// The folder of the document last opened or saved: where the file dialogs start.
    pub(crate) fn last_folder(&self) -> Option<&Path> {
        self.recent.folder()
    }

    /// The recent documents changed: kept when `is_stored`, counted always.
    fn recent_changed(&mut self, is_stored: bool) {
        self.revision += 1;
        if is_stored {
            self.store();
        }
    }

    /// `path` was opened or saved: first of the recent documents not pinned, its folder where
    /// the file dialogs start.
    pub(crate) fn used(&mut self, path: &Path) {
        self.recent.used(path);
        self.recent_changed(true);
    }

    /// Pins the recent document `path`, or unpins it.
    pub(crate) fn pin_recent(&mut self, path: &Path, is_pinned: bool) {
        if self.recent.pin(path, is_pinned) {
            self.recent_changed(true);
        }
    }

    /// Takes `path` out of the recent documents.
    pub(crate) fn remove_recent(&mut self, path: &Path) {
        if self.recent.remove(path) {
            self.recent_changed(true);
        }
    }

    /// The recent document of `old` was found at `new`.
    pub(crate) fn relocate_recent(&mut self, old: &Path, new: &Path) {
        if self.recent.relocate(old, new) {
            self.recent_changed(true);
        }
    }

    /// The file of the recent document `path` was not found: it shows missing.
    pub(crate) fn mark_recent_missing(&mut self, path: &Path) {
        if self.recent.mark_missing(path) {
            self.recent_changed(false);
        }
    }

    /// Looks for the files of the recent documents again, with `exists`: those not found show
    /// missing, those found again show found.
    pub(crate) fn look_for_recent(&mut self, exists: impl Fn(&Path) -> bool) {
        if self.recent.look_again(exists) {
            self.recent_changed(false);
        }
    }

    /// Forgets the recent documents not pinned.
    pub(crate) fn clear_recent(&mut self) {
        if self.recent.clear() {
            self.recent_changed(true);
        }
    }

    /// Whether any recent document is not pinned: what clearing would forget.
    pub(crate) fn has_unpinned_recent(&self) -> bool {
        self.recent.has_unpinned()
    }

    /// Turns the backup on or off.
    pub(crate) fn set_backup(&mut self, backup: bool) {
        if self.backup != backup {
            self.backup = backup;
            self.store();
        }
    }

    /// Shows the splash screen at launch, or not.
    pub(crate) fn set_splash_at_launch(&mut self, is_shown: bool) {
        if self.is_splash_at_launch != is_shown {
            self.is_splash_at_launch = is_shown;
            self.store();
        }
    }

    /// Makes this session tell the system whether Koebi opens `.koebi` documents, once now and
    /// after each change, and the General page offer the choice. Where the system learns the
    /// type otherwise (from a package), or for a scratch profile, nothing is offered.
    pub(crate) fn offer_association(&mut self, offered: bool) {
        self.association = if offered {
            Association::Due
        } else {
            Association::NotOffered
        };
    }

    /// Whether the General page offers the choice of opening `.koebi` documents.
    pub(crate) fn offers_association(&self) -> bool {
        self.association != Association::NotOffered
    }

    /// Turns the opening of `.koebi` documents on or off.
    pub(crate) fn set_associate(&mut self, associate: bool) {
        if self.associate != associate {
            self.associate = associate;
            if self.offers_association() {
                self.association = Association::Due;
            }
            self.store();
        }
    }

    /// What the system must be told, once: whether Koebi opens `.koebi` documents.
    pub(crate) fn take_association(&mut self) -> Option<bool> {
        (self.association == Association::Due).then(|| {
            self.association = Association::Told;
            self.associate
        })
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;
    use crate::files::recent;

    #[test]
    fn options_keep_the_backup_and_the_recent_documents() {
        let dir = std::env::temp_dir().join(format!("koebi-files-{}", std::process::id()));
        std::fs::remove_dir_all(&dir).ok();
        let mut options = FileOptions::load(Some(&dir));
        assert!(options.backup);
        assert_eq!(options.recent(), []);
        for index in 0..12 {
            options.used(Path::new(&format!("doc{index}.koebi")));
        }
        options.used(Path::new("doc5.koebi"));
        options.pin_recent(Path::new("doc2.koebi"), true);
        options.set_backup(false);
        assert!(options.is_splash_at_launch);
        options.set_splash_at_launch(false);
        let again = FileOptions::load(Some(&dir));
        assert!(!again.backup);
        assert!(!again.is_splash_at_launch);
        assert_eq!(again.recent().len(), recent::RECENT);
        assert_eq!(again.recent()[0].path, PathBuf::from("doc2.koebi"));
        assert!(again.recent()[0].is_pinned);
        assert_eq!(again.recent()[1].path, PathBuf::from("doc5.koebi"));
        assert_eq!(again.recent()[1].name, "doc5");
        assert_eq!(again.recent()[2].path, PathBuf::from("doc11.koebi"));
        let mut again = again;
        again.remove_recent(Path::new("doc11.koebi"));
        again.relocate_recent(Path::new("doc5.koebi"), Path::new("moved/doc5.koebi"));
        let mut kept = FileOptions::load(Some(&dir));
        assert_eq!(kept.recent().len(), recent::RECENT - 1);
        assert_eq!(kept.recent()[1].path, PathBuf::from("moved/doc5.koebi"));
        // Neither file exists: both show missing, and are kept. A change counts; looking again
        // finding the same does not.
        let before = kept.recent_revision();
        kept.look_for_recent(Path::exists);
        assert!(kept.recent().iter().all(|entry| entry.is_missing));
        assert!(kept.recent_revision() > before);
        let seen = kept.recent_revision();
        kept.look_for_recent(Path::exists);
        assert_eq!(kept.recent_revision(), seen);
        // Cleared: the pinned one stays.
        kept.clear_recent();
        let cleared = FileOptions::load(Some(&dir));
        assert_eq!(cleared.recent().len(), 1);
        assert_eq!(cleared.recent()[0].path, PathBuf::from("doc2.koebi"));
        assert!(!cleared.has_unpinned_recent());
        // The folder of the last one used is kept: the file dialogs start there.
        let mut cleared = cleared;
        cleared.used(Path::new("maps/plan.koebi"));
        let last = FileOptions::load(Some(&dir));
        assert_eq!(last.last_folder(), Some(Path::new("maps")));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn the_system_is_told_of_the_association_once_and_after_each_change() {
        let dir = std::env::temp_dir().join(format!("koebi-association-{}", std::process::id()));
        std::fs::remove_dir_all(&dir).ok();
        let mut options = FileOptions::load(Some(&dir));
        assert!(options.associate);
        // Not offered (another system, a scratch profile): the system is never told.
        assert!(!options.offers_association());
        options.set_associate(false);
        assert_eq!(options.take_association(), None);
        options.set_associate(true);
        // Offered: told at once, then after each change only.
        options.offer_association(true);
        assert!(options.offers_association());
        assert_eq!(options.take_association(), Some(true));
        assert_eq!(options.take_association(), None);
        options.set_associate(true);
        assert_eq!(options.take_association(), None);
        options.set_associate(false);
        assert_eq!(options.take_association(), Some(false));
        assert_eq!(options.take_association(), None);
        // The choice is kept.
        let mut again = FileOptions::load(Some(&dir));
        assert!(!again.associate);
        again.offer_association(true);
        assert_eq!(again.take_association(), Some(false));
        std::fs::remove_dir_all(&dir).ok();
    }
}
