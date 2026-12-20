//! Copies of the selected objects: Copy, Cut, Paste and Duplicate.
//!
//! - **Copy** (Ctrl+C) keeps them aside in the session's clipboard, with all that draws them
//!   ([`ops::copy_objects`]); no step of the history. **Cut** (Ctrl+X) deletes them then, one
//!   undo step.
//! - **Paste** (Ctrl+V) puts copies of those on the active page, above all it holds, where they
//!   lay on their own page or a step further than the last copy there
//!   ([`ops::paste_objects`]): in this document, or in the one opened since.
//! - **Duplicate** (Ctrl+D) copies them beside themselves, a step further, above each in its
//!   stack ([`ops::duplicate`]). Shift+D and Alt+D, which move the copies with the pointer, are
//!   the Viewport's ([`crate::editors::viewport::modal`]).
//! - **The copies become the selection**, the active object's active
//!   ([`Selection::select_copies`]).

use koebi_core::input::Key;
use koebi_doc::ops::{self, COPY_STEP, OpError};
use koebi_doc::{Mode, NodeId, Session};
use koebi_i18n::n_;
use koebi_input::{ActionDef, Shortcut};

use super::super::{Operation, Outcome};
use super::{action, delete};

/// Copies the selected objects.
pub(crate) static COPY: ActionDef = action(
    "object.copy",
    n_!("Copy"),
    n_!("Copies the selected objects, to paste them on any page or in another document."),
    &[Shortcut::key(Key::C).primary()],
);

/// Copies the selected objects, then deletes them.
pub(crate) static CUT: ActionDef = action(
    "object.cut",
    n_!("Cut"),
    n_!("Copies the selected objects, then deletes them."),
    &[Shortcut::key(Key::X).primary()],
);

/// Pastes the objects copied on the active page.
pub(crate) static PASTE: ActionDef = action(
    "object.paste",
    n_!("Paste"),
    n_!(
        "Puts the objects copied on the active page, above the others, where they lay on their own."
    ),
    &[Shortcut::key(Key::V).primary()],
);

/// Duplicates the selected objects beside themselves.
pub(crate) static DUPLICATE: ActionDef = action(
    "object.duplicate",
    n_!("Duplicate"),
    n_!("Copies the selected objects a little further, each just above its original."),
    &[Shortcut::key(Key::D).primary()],
);

/// An operation on copies: its action, and what it does.
#[derive(Debug)]
pub(crate) struct CopyChange {
    action: &'static ActionDef,
    change: Change,
}

/// What an operation on copies does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Change {
    /// Keeps the selected objects aside.
    Copy,
    /// Keeps them aside and deletes them.
    Cut,
    /// Puts copies of those kept aside on the active page.
    Paste,
    /// Copies the selected objects beside themselves.
    Duplicate,
}

/// The operations on copies.
pub(crate) static OPERATIONS: [&dyn Operation; 4] = [
    &CopyChange {
        action: &COPY,
        change: Change::Copy,
    },
    &CopyChange {
        action: &CUT,
        change: Change::Cut,
    },
    &CopyChange {
        action: &PASTE,
        change: Change::Paste,
    },
    &CopyChange {
        action: &DUPLICATE,
        change: Change::Duplicate,
    },
];

impl Operation for CopyChange {
    fn action(&self) -> &'static ActionDef {
        self.action
    }

    fn poll(&self, session: &Session) -> bool {
        if session.owner().is_some() || session.mode() != Mode::Object {
            return false;
        }
        match self.change {
            Change::Copy | Change::Cut | Change::Duplicate => selected(session).next().is_some(),
            Change::Paste => {
                session.clipboard().objects().is_some()
                    && ops::active_page(session.document()).is_some()
            }
        }
    }

    fn run(&self, session: &mut Session) -> Outcome {
        let objects: Vec<NodeId> = selected(session).collect();
        match self.change {
            Change::Copy => copy(session, &objects),
            Change::Cut => match copy(session, &objects) {
                Outcome::Done(_) => delete(session, &objects, n_!("Cut")),
                Outcome::Nothing => Outcome::Nothing,
            },
            Change::Paste => paste(session),
            Change::Duplicate => {
                let copied = session.run(n_!("Duplicate"), |document| {
                    let copies = ops::duplicate(document, &objects, COPY_STEP)?;
                    let mut selection = document.selection().clone();
                    selection.select_copies(&copies);
                    document.select(selection, n_!("Select"));
                    Ok::<(), OpError>(())
                });
                match copied {
                    Ok(()) => Outcome::Done(None),
                    Err(error) => failed("duplicated", &error),
                }
            }
        }
    }
}

/// The selected objects the document holds.
fn selected(session: &Session) -> impl Iterator<Item = NodeId> + '_ {
    let graph = session.document().graph();
    let objects = session.selection().objects().iter().copied();
    objects.filter(|&object| graph.node(object).is_some())
}

/// Keeps `objects` aside in the clipboard.
fn copy(session: &mut Session, objects: &[NodeId]) -> Outcome {
    match ops::copy_objects(session.document(), objects) {
        Ok(Some(copied)) => {
            session.clipboard_mut().copy_objects(copied);
            Outcome::Done(None)
        }
        Ok(None) => Outcome::Nothing,
        Err(error) => failed("copied", &error),
    }
}

/// Pastes the objects kept aside on the active page, and selects the copies.
fn paste(session: &mut Session) -> Outcome {
    let Some(page) = ops::active_page(session.document()) else {
        return Outcome::Nothing;
    };
    match session.paste_objects(page) {
        Ok(pasted) if pasted.is_empty() => Outcome::Nothing,
        Ok(_) => Outcome::Done(None),
        Err(error) => failed("pasted", &error),
    }
}

/// Nothing changed: the objects could not be `what`, for `error`.
fn failed(what: &str, error: &impl core::fmt::Debug) -> Outcome {
    koebi_core::warn!("the objects could not be {what}: {error:?}");
    Outcome::Nothing
}
