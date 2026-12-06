//! The system's file dialogs: choosing a document to open, or where to save one.
//!
//! SDL shows them without waiting and answers through a callback, which may run on another
//! thread. The callback files the answer and pushes an event of Koebi's own type, which the
//! event callback turns into [`crate::Event::FileDialog`]; the application then takes the answer
//! ([`crate::AppContext::take_file_dialog_answer`]). Events stay plain copyable data.

use std::ffi::{CStr, CString, c_char, c_int, c_void};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

use sdl3_sys::dialog::{SDL_DialogFileFilter, SDL_ShowOpenFileDialog, SDL_ShowSaveFileDialog};
use sdl3_sys::events::{SDL_Event, SDL_PushEvent, SDL_RegisterEvents};

use crate::error::PlatformError;
use crate::window::Window;

/// A file dialog shown, which its answer names.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct DialogId(pub(crate) u32);

impl DialogId {
    /// The dialog numbered `id`: what tests stand in for a dialog shown with.
    pub const fn from_raw(id: u32) -> Self {
        Self(id)
    }
}

/// What a file dialog asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileDialogKind {
    /// A file to open.
    Open,
    /// Where to save a file.
    Save,
}

/// The files a dialog shows: a name for them and their extension, without its dot.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FileFilter<'a> {
    /// What the files are, as the dialog shows it.
    pub name: &'a str,
    /// Their extension.
    pub extension: &'a str,
}

/// How a file dialog was answered.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FileDialogAnswer {
    /// The person chose this file.
    Chosen(PathBuf),
    /// The person closed the dialog without choosing.
    Canceled,
    /// The dialog could not be shown, or failed.
    Failed(String),
}

/// The answers waiting for the application, filed by the callbacks.
type Answers = Arc<Mutex<Vec<(DialogId, FileDialogAnswer)>>>;

/// The file dialogs of the application: the event type their answers come with, and the
/// answers not taken yet.
#[derive(Debug, Default)]
pub(crate) struct Dialogs {
    next: u32,
    answers: Answers,
    /// The event type registered for answers; 0 until registered.
    event: u32,
}

/// What a dialog's callback needs, given to SDL as its user data and taken back once.
struct Pending {
    id: DialogId,
    answers: Answers,
    event: u32,
    /// The filter's strings and the filter SDL reads, alive until the callback.
    _strings: [CString; 2],
    filter: SDL_DialogFileFilter,
}

impl Dialogs {
    /// The event type of answers, registered with SDL the first time.
    pub(crate) fn event_type(&mut self) -> u32 {
        if self.event == 0 {
            // SAFETY: SDL is initialized and this is the main thread (the context proves both).
            let first = unsafe { SDL_RegisterEvents(1) };
            self.event = first;
        }
        self.event
    }

    /// The dialog named by an event of [`Self::event_type`].
    pub(crate) fn dialog_of(&self, event: &SDL_Event) -> Option<DialogId> {
        // SAFETY: every event starts with its type; user events carry their code.
        let kind = unsafe { event.r#type };
        if self.event == 0 || kind != self.event {
            return None;
        }
        // SAFETY: an event of our registered type is a user event.
        let code = unsafe { event.user.code };
        u32::try_from(code).ok().map(DialogId)
    }

    /// The answer to `dialog`, once it came.
    pub(crate) fn take(&mut self, dialog: DialogId) -> Option<FileDialogAnswer> {
        let mut answers = self.answers.lock().unwrap_or_else(PoisonError::into_inner);
        let at = answers.iter().position(|(id, _)| *id == dialog)?;
        Some(answers.remove(at).1)
    }

    /// Shows the dialog `kind` over `window`, starting at `start`, showing the files of
    /// `filter`.
    pub(crate) fn show(
        &mut self,
        window: &Window,
        kind: FileDialogKind,
        filter: FileFilter<'_>,
        start: Option<&Path>,
    ) -> Result<DialogId, PlatformError> {
        let event = self.event_type();
        if event == 0 {
            return Err(PlatformError::new(
                "file dialog",
                "no event type left for answers",
            ));
        }
        self.next += 1;
        let id = DialogId(self.next);
        let to_c = |text: &str| {
            CString::new(text)
                .map_err(|_| PlatformError::new("file dialog", "a NUL byte in a filter"))
        };
        let strings = [to_c(filter.name)?, to_c(filter.extension)?];
        let filter = SDL_DialogFileFilter {
            name: strings[0].as_ptr(),
            pattern: strings[1].as_ptr(),
        };
        let start = start
            .and_then(Path::to_str)
            .and_then(|path| CString::new(path).ok());
        let pending = Box::new(Pending {
            id,
            answers: Arc::clone(&self.answers),
            event,
            _strings: strings,
            filter,
        });
        let filter_ptr: *const SDL_DialogFileFilter = &raw const pending.filter;
        let userdata = Box::into_raw(pending).cast::<c_void>();
        let start_ptr = start
            .as_ref()
            .map_or(core::ptr::null(), |path| path.as_ptr());
        // SAFETY: main thread (the context proves it); `window.raw()` is a live window;
        // `userdata` is a box SDL hands back to `answered` exactly once, and the filter it
        // points into lives in that box until then; `start_ptr` is copied by SDL before it
        // returns.
        unsafe {
            match kind {
                FileDialogKind::Open => SDL_ShowOpenFileDialog(
                    Some(answered),
                    userdata,
                    window.raw(),
                    filter_ptr,
                    1,
                    start_ptr,
                    false,
                ),
                FileDialogKind::Save => SDL_ShowSaveFileDialog(
                    Some(answered),
                    userdata,
                    window.raw(),
                    filter_ptr,
                    1,
                    start_ptr,
                ),
            }
        }
        Ok(id)
    }
}

/// The answer of a list of chosen files: the first one, none when canceled, an error for no
/// list at all.
///
/// # Safety
///
/// `files` is null or points to a list of UTF-8 C strings ending with a null pointer, all valid
/// for the call.
unsafe fn answer_of(
    files: *const *const c_char,
    error: impl FnOnce() -> String,
) -> FileDialogAnswer {
    if files.is_null() {
        return FileDialogAnswer::Failed(error());
    }
    // SAFETY: a non-null list holds at least its terminating null pointer (the caller's
    // contract).
    let first = unsafe { *files };
    if first.is_null() {
        return FileDialogAnswer::Canceled;
    }
    // SAFETY: a non-null entry is a valid C string (the caller's contract).
    let path = unsafe { CStr::from_ptr(first) };
    match path.to_str() {
        Ok(path) => FileDialogAnswer::Chosen(PathBuf::from(path)),
        Err(_) => FileDialogAnswer::Failed("a path that is not UTF-8".to_owned()),
    }
}

/// The callback SDL calls once per dialog, on any thread.
unsafe extern "C" fn answered(userdata: *mut c_void, files: *const *const c_char, _filter: c_int) {
    if userdata.is_null() {
        return;
    }
    // SAFETY: `userdata` is the box `Dialogs::show` gave SDL, handed back once. It may come
    // back on another thread: its pointers point into its own strings, which move with it.
    let pending = unsafe { Box::from_raw(userdata.cast::<Pending>()) };
    // SAFETY: SDL passes a null-terminated list of C strings valid for the call, or null.
    let answer = unsafe { answer_of(files, crate::error::sdl_error) };
    pending
        .answers
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .push((pending.id, answer));
    // SAFETY: an all-zero event is valid plain data; SDL_PushEvent is thread-safe and copies
    // it.
    unsafe {
        let mut event: SDL_Event = core::mem::zeroed();
        event.user.r#type = pending.event;
        event.user.code = i32::try_from(pending.id.0).unwrap_or(i32::MAX);
        SDL_PushEvent(&raw mut event);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn answers_are_the_first_file_none_or_an_error() {
        let path = CString::new("C:/Documents/plan.koebi").unwrap();
        let chosen = [path.as_ptr(), core::ptr::null()];
        // SAFETY: a list of one valid C string, terminated.
        let answer = unsafe { answer_of(chosen.as_ptr(), String::new) };
        assert_eq!(
            answer,
            FileDialogAnswer::Chosen(PathBuf::from("C:/Documents/plan.koebi"))
        );
        let none = [core::ptr::null::<c_char>()];
        // SAFETY: an empty list, terminated.
        let answer = unsafe { answer_of(none.as_ptr(), String::new) };
        assert_eq!(answer, FileDialogAnswer::Canceled);
        // SAFETY: a null list is allowed.
        let answer = unsafe { answer_of(core::ptr::null(), || "no portal".to_owned()) };
        assert_eq!(answer, FileDialogAnswer::Failed("no portal".to_owned()));
    }

    #[test]
    fn answers_wait_until_taken_once() {
        let mut dialogs = Dialogs::default();
        dialogs
            .answers
            .lock()
            .unwrap()
            .push((DialogId(3), FileDialogAnswer::Canceled));
        assert_eq!(dialogs.take(DialogId(2)), None);
        assert_eq!(dialogs.take(DialogId(3)), Some(FileDialogAnswer::Canceled));
        assert_eq!(dialogs.take(DialogId(3)), None);
    }
}
