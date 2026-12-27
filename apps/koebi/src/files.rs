//! The document's file commands: New, Open, Save, Save As, recent documents, and the question
//! asked before a document with changes goes (ADR 0031).
//!
//! - [`FileOptions`]: whether saving keeps the previous version as a backup, whether Koebi
//!   opens `.koebi` documents for the system, and the documents opened or saved last, kept in
//!   the data directory (`files.txt`).
//! - [`Flow`]: what a file command waits for, as a state machine without effects. Each call
//!   says what the application does next ([`Step`]): ask whether to save, show the system's
//!   open or save dialog, write, open, or go on with what was asked. A command asked while
//!   another waits is ignored: one question at a time.

use std::path::{Path, PathBuf};

use koebi_geom::Vector;
use koebi_platform::{DialogId, FileDialogAnswer, WindowId};

use crate::document::NEW_PAGE;
use crate::editors::presets::Preset;
use crate::saved::SavedFile;

/// The most recent documents kept.
pub(crate) const RECENT: usize = 10;

/// What a new document starts with.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct NewDocument {
    /// Its page's size, in document units.
    pub(crate) page: Vector,
    /// When it starts from a preset: the main window whose workspace becomes the preset's.
    pub(crate) workspace: Option<(WindowId, Preset)>,
}

impl NewDocument {
    /// A new document's own: an A4 landscape page, in the workspace as it is.
    pub(crate) const PLAIN: Self = Self {
        page: NEW_PAGE,
        workspace: None,
    };
}

/// What happens to the open document, asked by a command or the system.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Intent {
    /// A new document takes its place.
    New(NewDocument),
    /// The person chooses a document to open in its place.
    Open,
    /// The document of this file takes its place.
    OpenPath(PathBuf),
    /// The application quits, with the document: asked, or its last main window closed.
    Quit,
}

/// What the application does next for a file command.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Step {
    /// Nothing more.
    Nothing,
    /// Asks whether to save the changes before going on.
    Ask,
    /// Shows the system's dialog to choose a document to open.
    ChooseOpen,
    /// Shows the system's dialog to choose where to save.
    ChooseSave,
    /// Writes the document to this file, then goes on with what waited for it, if anything.
    Write(PathBuf, Option<Intent>),
    /// Does what was asked: the document may go.
    Proceed(Intent),
}

/// What a file command waits for.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) enum Flow {
    /// Nothing.
    #[default]
    Idle,
    /// The person's answer to "save the changes?", before `Intent`.
    Asking(Intent),
    /// The system's open dialog is to show, then its answer.
    ChoosingOpen(Option<DialogId>),
    /// The system's save dialog is to show, then its answer; then what waits for the save.
    ChoosingSave(Option<DialogId>, Option<Intent>),
}

/// The buttons of the question asked before a document with changes goes, from the left.
pub(crate) const DONT_SAVE: usize = 0;
/// See [`DONT_SAVE`].
pub(crate) const CANCEL: usize = 1;
/// See [`DONT_SAVE`].
pub(crate) const SAVE: usize = 2;

impl Flow {
    /// Whether nothing waits.
    pub(crate) fn is_idle(&self) -> bool {
        *self == Self::Idle
    }

    /// `intent` asked, for a document that `changed` or not.
    pub(crate) fn request(&mut self, intent: Intent, changed: bool) -> Step {
        if !self.is_idle() {
            return Step::Nothing;
        }
        if changed {
            *self = Self::Asking(intent);
            return Step::Ask;
        }
        self.go(intent)
    }

    /// Goes on with `intent`, its document free to go.
    fn go(&mut self, intent: Intent) -> Step {
        if intent == Intent::Open {
            *self = Self::ChoosingOpen(None);
            return Step::ChooseOpen;
        }
        *self = Self::Idle;
        Step::Proceed(intent)
    }

    /// Saves, to `path` when the document has a file, else where the person chooses.
    pub(crate) fn save(&mut self, path: Option<&Path>) -> Step {
        if !self.is_idle() {
            return Step::Nothing;
        }
        self.save_then(path, None)
    }

    /// Asks where to save, whatever the document's file.
    pub(crate) fn save_as(&mut self) -> Step {
        if !self.is_idle() {
            return Step::Nothing;
        }
        self.save_then(None, None)
    }

    fn save_then(&mut self, path: Option<&Path>, then: Option<Intent>) -> Step {
        if let Some(path) = path {
            *self = Self::Idle;
            Step::Write(path.to_owned(), then)
        } else {
            *self = Self::ChoosingSave(None, then);
            Step::ChooseSave
        }
    }

    /// The system's dialog for the step just asked shows as `dialog`.
    pub(crate) fn shown(&mut self, dialog: DialogId) {
        match self {
            Self::ChoosingOpen(waiting) | Self::ChoosingSave(waiting, _) => *waiting = Some(dialog),
            _ => {}
        }
    }

    /// The system's dialog could not show: nothing waits any more.
    pub(crate) fn not_shown(&mut self) {
        *self = Self::Idle;
    }

    /// The person answered the question with `button` ([`DONT_SAVE`], [`CANCEL`], [`SAVE`]);
    /// `path` is the document's file, if it has one.
    pub(crate) fn answer(&mut self, button: usize, path: Option<&Path>) -> Step {
        let Self::Asking(intent) = std::mem::take(self) else {
            return Step::Nothing;
        };
        match button {
            DONT_SAVE => self.go(intent),
            SAVE => self.save_then(path, Some(intent)),
            _ => Step::Nothing,
        }
    }

    /// The system's dialog `dialog` answered `answer`.
    pub(crate) fn chosen(&mut self, dialog: DialogId, answer: FileDialogAnswer) -> Step {
        let waiting = match self {
            Self::ChoosingOpen(Some(id)) | Self::ChoosingSave(Some(id), _) => *id,
            _ => return Step::Nothing,
        };
        if waiting != dialog {
            return Step::Nothing;
        }
        let FileDialogAnswer::Chosen(path) = answer else {
            *self = Self::Idle;
            return Step::Nothing;
        };
        match std::mem::take(self) {
            Self::ChoosingOpen(_) => Step::Proceed(Intent::OpenPath(path)),
            Self::ChoosingSave(_, then) => Step::Write(with_extension(path), then),
            _ => Step::Nothing,
        }
    }

    /// The write asked failed: what waited for it does not go on.
    pub(crate) fn write_failed(&mut self) {
        *self = Self::Idle;
    }
}

/// `path` ending in `.koebi`, as a save dialog may give it without.
pub(crate) fn with_extension(path: PathBuf) -> PathBuf {
    let has = path
        .extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case(koebi_doc::file::EXTENSION));
    if has {
        path
    } else {
        crate::saved::with_suffix(&path, ".koebi")
    }
}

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
    /// The documents opened or saved last, the latest first.
    recent: Vec<PathBuf>,
    /// Their names, as the File menu shows them.
    names: Vec<String>,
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

/// The name a menu shows for the document `path`: its file's name without the extension.
fn name_of(path: &Path) -> String {
    path.file_stem()
        .map_or_else(|| path.to_string_lossy(), |stem| stem.to_string_lossy())
        .into_owned()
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
            recent: Vec::new(),
            names: Vec::new(),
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
        options.name();
        options
    }

    /// Names the recent documents again.
    fn name(&mut self) {
        self.names = self.recent.iter().map(|path| name_of(path)).collect();
    }

    /// The names of the recent documents, the latest first.
    pub(crate) fn names(&self) -> &[String] {
        &self.names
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
                "recent" if self.recent.len() < RECENT => {
                    self.recent.push(PathBuf::from(value.trim()));
                }
                _ => {}
            }
        }
    }

    fn text(&self) -> String {
        let mut text = format!(
            "backup = {}\nassociate = {}\nsplash = {}\n",
            self.backup, self.associate, self.is_splash_at_launch
        );
        for path in &self.recent {
            text.push_str("recent = ");
            text.push_str(&path.to_string_lossy());
            text.push('\n');
        }
        text
    }

    fn store(&self) {
        if let Some(file) = &self.file
            && let Err(error) = file.write(&self.text())
        {
            koebi_core::warn!("the file options are not saved: {error}");
        }
    }

    /// The documents opened or saved last, the latest first.
    pub(crate) fn recent(&self) -> &[PathBuf] {
        &self.recent
    }

    /// `path` was opened or saved: first of the recent documents.
    pub(crate) fn used(&mut self, path: &Path) {
        self.recent.retain(|known| known != path);
        self.recent.insert(0, path.to_owned());
        self.recent.truncate(RECENT);
        self.name();
        self.store();
    }

    /// `path` could not be opened: out of the recent documents.
    pub(crate) fn forget(&mut self, path: &Path) {
        let before = self.recent.len();
        self.recent.retain(|known| known != path);
        if self.recent.len() != before {
            self.name();
            self.store();
        }
    }

    /// Forgets every recent document.
    pub(crate) fn clear_recent(&mut self) {
        self.recent.clear();
        self.names.clear();
        self.store();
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
    use super::*;

    const NEW: Intent = Intent::New(NewDocument::PLAIN);

    fn dialog(id: u32) -> DialogId {
        DialogId::from_raw(id)
    }

    #[test]
    fn a_document_without_changes_goes_at_once() {
        let mut flow = Flow::default();
        assert_eq!(flow.request(NEW, false), Step::Proceed(NEW));
        assert_eq!(
            flow.request(Intent::Quit, false),
            Step::Proceed(Intent::Quit)
        );
        assert!(flow.is_idle());
        // Open first chooses the file.
        assert_eq!(flow.request(Intent::Open, false), Step::ChooseOpen);
        flow.shown(dialog(1));
        let path = PathBuf::from("plan.koebi");
        assert_eq!(
            flow.chosen(dialog(1), FileDialogAnswer::Chosen(path.clone())),
            Step::Proceed(Intent::OpenPath(path))
        );
        assert!(flow.is_idle());
    }

    #[test]
    fn changes_are_saved_or_dropped_as_the_person_answers() {
        let mut flow = Flow::default();
        let path = PathBuf::from("plan.koebi");
        // Don't save: the document goes.
        assert_eq!(flow.request(Intent::Quit, true), Step::Ask);
        assert!(matches!(flow, Flow::Asking(Intent::Quit)));
        // Asked again meanwhile: one question at a time.
        assert_eq!(flow.request(NEW, true), Step::Nothing);
        assert_eq!(flow.answer(DONT_SAVE, None), Step::Proceed(Intent::Quit));
        // Cancel: nothing happens.
        assert_eq!(flow.request(NEW, true), Step::Ask);
        assert_eq!(flow.answer(CANCEL, None), Step::Nothing);
        assert!(flow.is_idle());
        // Save, with a file: write, then go on.
        assert_eq!(flow.request(NEW, true), Step::Ask);
        assert_eq!(
            flow.answer(SAVE, Some(&path)),
            Step::Write(path.clone(), Some(NEW))
        );
        // Save, without a file: choose where, then write and go on.
        assert_eq!(flow.request(Intent::Open, true), Step::Ask);
        assert_eq!(flow.answer(SAVE, None), Step::ChooseSave);
        flow.shown(dialog(2));
        assert_eq!(
            flow.chosen(dialog(2), FileDialogAnswer::Chosen(PathBuf::from("Plan"))),
            Step::Write(PathBuf::from("Plan.koebi"), Some(Intent::Open))
        );
        // And after the write, Open chooses its file.
        assert_eq!(flow.request(Intent::Open, false), Step::ChooseOpen);
    }

    #[test]
    fn a_preset_keeps_its_window_through_the_save_asked_first() {
        let mut flow = Flow::default();
        let new = Intent::New(NewDocument {
            workspace: Some((WindowId(4), Preset::Data)),
            ..NewDocument::PLAIN
        });
        assert_eq!(flow.request(new.clone(), true), Step::Ask);
        assert_eq!(flow.answer(SAVE, None), Step::ChooseSave);
        flow.shown(dialog(5));
        // The answer comes back on whatever window: the intent still names the one that asked.
        assert_eq!(
            flow.chosen(dialog(5), FileDialogAnswer::Chosen(PathBuf::from("Plan"))),
            Step::Write(PathBuf::from("Plan.koebi"), Some(new.clone()))
        );
        // After the write, it goes on as asked.
        assert_eq!(flow.request(new.clone(), false), Step::Proceed(new));
    }

    #[test]
    fn dialogs_closed_or_failed_change_nothing() {
        let mut flow = Flow::default();
        assert_eq!(flow.save(None), Step::ChooseSave);
        flow.shown(dialog(3));
        // Another dialog's answer is not this one's.
        assert_eq!(
            flow.chosen(dialog(9), FileDialogAnswer::Canceled),
            Step::Nothing
        );
        assert!(!flow.is_idle());
        assert_eq!(
            flow.chosen(dialog(3), FileDialogAnswer::Canceled),
            Step::Nothing
        );
        assert!(flow.is_idle());
        assert_eq!(flow.save_as(), Step::ChooseSave);
        flow.not_shown();
        assert!(flow.is_idle());
        assert_eq!(
            flow.save(Some(Path::new("a.koebi"))),
            Step::Write(PathBuf::from("a.koebi"), None)
        );
    }

    #[test]
    fn saved_names_end_with_the_extension() {
        assert_eq!(
            with_extension(PathBuf::from("dir/Plan")),
            PathBuf::from("dir/Plan.koebi")
        );
        assert_eq!(
            with_extension(PathBuf::from("Plan.KOEBI")),
            PathBuf::from("Plan.KOEBI")
        );
        assert_eq!(
            with_extension(PathBuf::from("Plan.v2")),
            PathBuf::from("Plan.v2.koebi")
        );
    }

    #[test]
    fn options_keep_the_backup_and_the_recent_documents() {
        let dir = std::env::temp_dir().join(format!("koebi-files-{}", std::process::id()));
        std::fs::remove_dir_all(&dir).ok();
        let mut options = FileOptions::load(Some(&dir));
        assert!(options.backup);
        assert_eq!(options.recent(), &[] as &[PathBuf]);
        for index in 0..12 {
            options.used(Path::new(&format!("doc{index}.koebi")));
        }
        options.used(Path::new("doc5.koebi"));
        options.set_backup(false);
        assert!(options.is_splash_at_launch);
        options.set_splash_at_launch(false);
        let again = FileOptions::load(Some(&dir));
        assert!(!again.backup);
        assert!(!again.is_splash_at_launch);
        assert_eq!(again.recent().len(), RECENT);
        assert_eq!(again.recent()[0], PathBuf::from("doc5.koebi"));
        assert_eq!(again.recent()[1], PathBuf::from("doc11.koebi"));
        assert_eq!(again.names()[0], "doc5");
        let mut again = again;
        again.forget(Path::new("doc11.koebi"));
        assert_eq!(again.recent().len(), RECENT - 1);
        again.clear_recent();
        assert_eq!(FileOptions::load(Some(&dir)).recent(), &[] as &[PathBuf]);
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
