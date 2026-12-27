//! The document's file commands: New, Open, Save, Save As, recent documents, and the question
//! asked before a document with changes goes (ADR 0031).
//!
//! - [`FileOptions`]: whether saving keeps the previous version as a backup, whether Koebi
//!   opens `.koebi` documents for the system, whether the splash screen shows at launch, and
//!   the documents opened or saved last ([`recent`]: pinned first, missing ones kept), all kept
//!   in the data directory (`files.txt`).
//! - [`Flow`]: what a file command waits for, as a state machine without effects. Each call
//!   says what the application does next ([`Step`]): ask whether to save, show the system's
//!   open or save dialog, write, open, or go on with what was asked. A command asked while
//!   another waits is ignored: one question at a time.

use std::path::{Path, PathBuf};

use koebi_platform::{DialogId, FileDialogAnswer, WindowId};

use crate::editors::presets::WorkspaceLayout;
use crate::modules::{Module, Start};

mod options;
pub(crate) mod recent;

pub(crate) use options::FileOptions;
pub(crate) use recent::{KEPT, Recent};

/// What a new document starts with.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct NewDocument {
    /// Its page, its units and its color mode.
    pub(crate) start: Start,
    /// The id of the module it is made in: empty for the Classic mode.
    pub(crate) module: &'static str,
    /// When it starts in a layout (a preset's or its module's): the main window whose workspace
    /// becomes it.
    pub(crate) workspace: Option<(WindowId, WorkspaceLayout)>,
}

impl NewDocument {
    /// A new document of the Classic mode: an A4 landscape page in millimetres, for screens, in
    /// the workspace as it is.
    pub(crate) const PLAIN: Self = Self {
        start: Start::CORE,
        module: "",
        workspace: None,
    };

    /// A new document of `module` (the Classic mode for `None`), as it starts them, in the
    /// workspace as it is.
    pub(crate) fn of(module: Option<&dyn Module>) -> Self {
        module.map_or(Self::PLAIN, |module| Self {
            start: module.new_document(),
            module: module.info().id,
            workspace: None,
        })
    }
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::editors::presets::Preset;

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
    fn a_new_document_of_a_module_starts_as_it_says_in_the_workspace_as_it_is() {
        assert_eq!(NewDocument::of(None), NewDocument::PLAIN);
        for module in crate::modules::ALL {
            let new = NewDocument::of(Some(module));
            assert_eq!(new.start, module.new_document());
            assert_eq!(new.module, module.info().id);
            assert_eq!(new.workspace, None);
        }
    }

    #[test]
    fn a_preset_keeps_its_window_through_the_save_asked_first() {
        let mut flow = Flow::default();
        let new = Intent::New(NewDocument {
            workspace: Some((WindowId(4), Preset::Data.layout())),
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
}
