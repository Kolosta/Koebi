//! The Outliner's operations: what its keys do to the rows it selects.
//!
//! - **Delete** (X, Delete): the selected objects, with what only they use, and the selected
//!   collections, in one step. The collections and objects inside a collection deleted move
//!   up to its parent; at the top, its objects stay in the document (Blender's *Delete*, not
//!   *Delete Hierarchy*, which its context menu offers).

use koebi_core::input::Key;
use koebi_doc::Session;
use koebi_doc::ops::{self, OpError};
use koebi_i18n::n_;
use koebi_input::{ActionDef, ActionKind, Hint, Shortcut};

use super::{Operation, Outcome};
use crate::editors::outliner::OUTLINER;

/// Deletes the selected objects and collections.
pub(crate) static DELETE: ActionDef = ActionDef {
    id: "outliner.delete",
    label: n_!("Delete"),
    description: n_!(
        "Deletes the selected objects, with what only they use, and the selected collections; what a collection holds moves up to its parent."
    ),
    context: OUTLINER,
    defaults: &[Shortcut::key(Key::X), Shortcut::key(Key::Delete)],
    repeats: false,
    when: None,
    hint: Some(Hint::new(ActionKind::Edit, 7)),
};

/// Deletes the selected objects and collections, in one step.
#[derive(Debug)]
pub(crate) struct Delete;

impl Operation for Delete {
    fn action(&self) -> &'static ActionDef {
        &DELETE
    }

    fn poll(&self, session: &Session) -> bool {
        let document = session.document();
        let selection = document.selection();
        session.owner().is_none()
            && (selection
                .objects()
                .iter()
                .any(|&object| document.graph().node(object).is_some())
                || selection
                    .collections()
                    .iter()
                    .any(|&collection| document.collections().get(collection).is_some()))
    }

    fn run(&self, session: &mut Session) -> Outcome {
        let selection = session.document().selection().clone();
        let deleted = session.run(n_!("Delete"), |document| {
            for &object in selection.objects() {
                // A member of a group deleted before it is gone already.
                if document.graph().node(object).is_some() {
                    ops::delete(document, object)?;
                }
            }
            for &collection in selection.collections() {
                if document.collections().get(collection).is_some() {
                    ops::remove_collection(document, collection)?;
                }
            }
            let mut cleared = document.selection().clone();
            cleared.clear();
            document.select(cleared, n_!("Select"));
            Ok::<(), OpError>(())
        });
        match deleted {
            Ok(()) => Outcome::Done(None),
            Err(error) => {
                koebi_core::warn!("the outliner's selection could not be deleted: {error:?}");
                Outcome::Nothing
            }
        }
    }
}

/// The Outliner's operations.
pub(crate) static OPERATIONS: [&dyn Operation; 1] = [&Delete];
