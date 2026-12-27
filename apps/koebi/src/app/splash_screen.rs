//! The splash screen's work in the application: showing it with the recent documents and
//! keeping them up to date, then what it asks for (a new document, a recent one opened or
//! looked for, its list's edits, a link opened).

use std::path::PathBuf;

use koebi_i18n::{fill, tr};
use koebi_platform::{
    AppContext, AppControl, DialogId, FileDialogAnswer, FileDialogKind, FileFilter,
};

use super::KoebiApp;
use crate::files::{FileOptions, Intent, NewDocument};
use crate::interface::SplashShown;
use crate::modules::Start;
use crate::splash::{self, Link, RecentFile, Splash, SplashChoice};

/// The dialog asking where a recent document's file is now: one at a time.
#[derive(Debug, Default)]
pub(super) struct Locating {
    asked: Option<(DialogId, PathBuf)>,
}

impl Locating {
    /// Whether a dialog is asking.
    pub(super) fn is_asking(&self) -> bool {
        self.asked.is_some()
    }

    /// The `dialog` asks where the recent document `path` is now.
    pub(super) fn ask(&mut self, dialog: DialogId, path: PathBuf) {
        self.asked = Some((dialog, path));
    }

    /// The document `dialog` asked about, when it is the one asking: it asks no more. Another
    /// dialog's answer is not this one's.
    pub(super) fn answered(&mut self, dialog: DialogId) -> Option<PathBuf> {
        self.asked
            .take_if(|(asked, _)| *asked == dialog)
            .map(|(_, path)| path)
    }
}

/// The recent documents of `files` as the splash screen shows them, each file looked at once:
/// what was found or not found goes back to the list.
fn read_recent(files: &mut FileOptions) -> Vec<RecentFile> {
    let shown = splash::read_recent(files.recent());
    files.look_for_recent(|path| {
        shown
            .iter()
            .any(|file| file.path == path && !file.is_missing)
    });
    shown
}

impl KoebiApp {
    /// Shows the splash screen over the main window of the window at `index`, as it starts;
    /// raises that window when `is_raised` (asked from a menu, not at launch, where the window
    /// asked on the command line stays in front). The recent documents' files are looked at
    /// again.
    pub(super) fn show_splash(&mut self, index: usize, is_raised: bool) {
        let host = self.main_index(index).unwrap_or(index);
        if let Some(window) = self.windows.get_mut(host) {
            let files = &mut self.interface.files;
            let recent = read_recent(files);
            self.interface.splash = Some(SplashShown {
                window: window.id(),
                splash: Splash::new(recent),
                revision: files.recent_revision(),
            });
            window.needs_redraw = true;
            if is_raised {
                window.window.raise();
            }
        }
    }

    /// The splash screen, if it shows, reads the recent documents again when they changed
    /// since it last did, wherever they were changed (its buttons, a menu, the settings, a
    /// document opened or saved in another window), and takes the previews read since the last
    /// iteration. A comparison of two numbers and a look at a channel otherwise.
    pub(super) fn sync_splash(&mut self) {
        // A preview read: the window's GPU uploads it in its next frame.
        let read = (self.interface.splash.as_mut())
            .and_then(|shown| shown.splash.previews_mut().poll().then_some(shown.window));
        if let Some(index) = read.and_then(|window| self.window_index(window)) {
            self.windows[index].needs_redraw = true;
        }
        let files = &mut self.interface.files;
        let Some(shown) = self
            .interface
            .splash
            .as_mut()
            .filter(|shown| shown.revision != files.recent_revision())
        else {
            return;
        };
        shown.splash.set_recent(read_recent(files));
        shown.revision = files.recent_revision();
        let window = shown.window;
        if let Some(index) = self.window_index(window) {
            self.windows[index].needs_redraw = true;
        }
    }

    /// Does what the splash screen asked for in the window at `index`; it closes unless its
    /// list was edited. Returns what the application does next when it quits.
    pub(super) fn splash_chose(
        &mut self,
        context: &mut AppContext,
        index: usize,
        choice: SplashChoice,
    ) -> Option<AppControl> {
        // The document of a choice of its list, as the splash screen showed it.
        let path = choice.recent().and_then(|at| {
            let shown = self.interface.splash.as_ref()?;
            Some(shown.splash.recent_file(at)?.path.clone())
        });
        if choice.closes() {
            self.interface.splash = None;
        }
        let files = &mut self.interface.files;
        match (choice, path) {
            (SplashChoice::New(preset, page), _) => {
                let new = NewDocument {
                    start: Start {
                        page,
                        ..Start::CORE
                    },
                    ..NewDocument::PLAIN
                };
                return self.new_in(context, index, new, preset.layout());
            }
            (SplashChoice::Module(module), _) => {
                return self.new_in_module(context, index, module);
            }
            (SplashChoice::OpenRecent(_), Some(path)) => {
                return self.request(context, index, Intent::OpenPath(path));
            }
            (SplashChoice::Locate(_), Some(path)) => self.locate(context, index, path),
            (SplashChoice::Pin(_, is_pinned), Some(path)) => files.pin_recent(&path, is_pinned),
            (SplashChoice::Remove(_), Some(path)) => files.remove_recent(&path),
            (SplashChoice::ClearRecent, _) => files.clear_recent(),
            (SplashChoice::Open(link), _) => self.open_link(context, link),
            _ => {}
        }
        None
    }

    /// Opens `link` in the system's browser; tells when the system refuses.
    pub(super) fn open_link(&mut self, context: &mut AppContext, link: Link) {
        if let Err(error) = context.open_url(link.url()) {
            koebi_core::warn!("cannot open {}: {error}", link.url());
            self.report(&fill(
                tr("\u{201c}{link}\u{201d} could not be opened: {reason}"),
                &[("link", &link.url()), ("reason", &error)],
            ));
        }
    }

    /// Asks where the recent document `path` is now, its file not found: the system's dialog
    /// over the main window of the window at `index`, from its folder when it is still there.
    /// Nothing while another asks already.
    fn locate(&mut self, context: &mut AppContext, index: usize, path: PathBuf) {
        let host = self.main_index(index).unwrap_or(index);
        let Some(window) = self.windows.get(host) else {
            return;
        };
        if self.locating.is_asking() {
            return;
        }
        let start = path.parent().filter(|folder| folder.is_dir());
        let filter = FileFilter {
            name: tr("Koebi documents"),
            extension: koebi_doc::file::EXTENSION,
        };
        match context.show_file_dialog(&window.window, FileDialogKind::Open, filter, start) {
            Ok(dialog) => self.locating.ask(dialog, path),
            Err(error) => koebi_core::warn!("cannot show a file dialog: {error}"),
        }
    }

    /// Takes the `answer` of `dialog` when it is the one locating a recent document: the
    /// document is then the file chosen, in its place in the list. Returns whether it was.
    pub(super) fn located(&mut self, dialog: DialogId, answer: &FileDialogAnswer) -> bool {
        let Some(old) = self.locating.answered(dialog) else {
            return false;
        };
        if let FileDialogAnswer::Chosen(new) = answer {
            self.interface.files.relocate_recent(&old, new);
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_locating_dialog_takes_its_own_answer_only() {
        let mut locating = Locating::default();
        assert!(!locating.is_asking());
        let path = PathBuf::from("maps/Lake.koebi");
        locating.ask(DialogId::from_raw(4), path.clone());
        assert!(locating.is_asking());
        // The answer of another dialog (Open, Save As) is not this one's.
        assert_eq!(locating.answered(DialogId::from_raw(5)), None);
        assert!(locating.is_asking());
        assert_eq!(locating.answered(DialogId::from_raw(4)), Some(path));
        assert!(!locating.is_asking());
        assert_eq!(locating.answered(DialogId::from_raw(4)), None);
    }

    #[test]
    fn what_the_splash_screen_finds_goes_back_to_the_list() {
        let mut files = FileOptions::load(None);
        let here = std::env::current_exe().expect("the test's own file");
        files.used(&here);
        files.used(std::path::Path::new("gone/Lake.koebi"));
        let before = files.recent_revision();
        let shown = read_recent(&mut files);
        assert_eq!(shown.len(), 2);
        assert!(shown[0].is_missing && !shown[1].is_missing);
        assert!(files.recent()[0].is_missing && !files.recent()[1].is_missing);
        assert!(files.recent_revision() > before);
        // Nothing new: nothing changes.
        let seen = files.recent_revision();
        read_recent(&mut files);
        assert_eq!(files.recent_revision(), seen);
    }
}
