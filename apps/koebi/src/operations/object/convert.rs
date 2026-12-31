//! Objects made of what others are painted with (the *Convert* menu of the canvas's context menu;
//! no key by default), by the rules of [ADR 0043].
//!
//! - **Outline to Object** adds, above each selected object, one filled with what its strokes
//!   cover, in the topmost's color; **Fill to Object** with what its fills cover
//!   ([`ops::paints_to_object`]). The object stays, and the one added follows its shape and its
//!   paints: a wider stroke makes it wider. One undo step.
//! - **What they add becomes the selection**, the active object's active, to move or to paint.
//!
//! The Info editor says how many objects were left as they were, and why; when all were, it
//! warns.
//!
//! [ADR 0043]: https://github.com/Kolosta/Koebi/blob/develop/docs/adr/0043-regions-and-measures.md

use koebi_doc::eval::Evaluator;
use koebi_doc::ops::{self, ObjectCopy, OpError};
use koebi_doc::{Mode, NodeId, ObjectPaints, Session};
use koebi_i18n::{n_, trn};
use koebi_input::ActionDef;

use super::super::{Menu, Operation, Outcome};
use super::{action, counted, selected};

/// Makes objects of what the strokes of the selected ones cover.
pub(crate) static OUTLINE_TO_OBJECT: ActionDef = action(
    "object.outline-to-object",
    n_!("Outline to Object"),
    n_!(
        "Adds an object filled with what the strokes of each selected object cover; it follows them as they change."
    ),
    &[],
);

/// Makes objects of what the fills of the selected ones cover.
pub(crate) static FILL_TO_OBJECT: ActionDef = action(
    "object.fill-to-object",
    n_!("Fill to Object"),
    n_!(
        "Adds an object filled with what the fills of each selected object cover; it follows them as they change."
    ),
    &[],
);

/// The *Convert* menu of the canvas's context menu.
pub(crate) static CONVERT: Menu = Menu {
    title: n_!("Convert"),
    items: &[Some(&OUTLINE_TO_OBJECT), Some(&FILL_TO_OBJECT)],
};

/// An operation making objects of paints: its action, and which paints.
#[derive(Debug)]
pub(crate) struct Convert {
    action: &'static ActionDef,
    paints: ObjectPaints,
}

/// The operations making objects of paints.
pub(crate) static OPERATIONS: [&dyn Operation; 2] = [
    &Convert {
        action: &OUTLINE_TO_OBJECT,
        paints: ObjectPaints::Strokes,
    },
    &Convert {
        action: &FILL_TO_OBJECT,
        paints: ObjectPaints::Fills,
    },
];

impl Operation for Convert {
    fn action(&self) -> &'static ActionDef {
        self.action
    }

    fn poll(&self, session: &Session) -> bool {
        session.owner().is_none()
            && session.mode() == Mode::Object
            && selected(session).next().is_some()
    }

    fn run(&self, session: &mut Session) -> Outcome {
        let objects: Vec<NodeId> = selected(session).collect();
        // One evaluation of the document for every region.
        let mut evaluator = Evaluator::new();
        let left = session.run(self.action.label, |document| {
            let mut left = Left::default();
            let mut added = Vec::with_capacity(objects.len());
            for &of in &objects {
                match ops::paints_to_object(document, &mut evaluator, of, self.paints) {
                    Ok(copy) => added.push(ObjectCopy { of, copy }),
                    // Nothing changed for it: the others still do.
                    Err(OpError::NothingCovered(_)) => left.uncovered += 1,
                    Err(OpError::Degenerate) => left.flat += 1,
                    Err(OpError::Customized(_)) => left.unstacked += 1,
                    Err(error) => return Err(error),
                }
            }
            if !added.is_empty() {
                left.converted = true;
                let mut selection = document.selection().clone();
                selection.select_copies(&added);
                document.select(selection, n_!("Select"));
            }
            Ok::<_, OpError>(left)
        });
        match left {
            Ok(left) => left.outcome(self.paints),
            Err(error) => {
                koebi_core::warn!("no object made of the objects' paints: {error:?}");
                Outcome::Nothing
            }
        }
    }
}

/// The selected objects of which none was made, counted for the Info editor.
#[derive(Clone, Copy, Debug, Default)]
struct Left {
    /// Whether one was made of another.
    converted: bool,
    /// None of their strokes, or fills, covers a region.
    uncovered: u64,
    /// A scale of zero flattens them.
    flat: u64,
    /// They lie in no stack, or in several.
    unstacked: u64,
}

impl Left {
    /// What the Info editor says: nothing when one was made of every object, a warning when
    /// none was.
    fn outcome(self, paints: ObjectPaints) -> Outcome {
        let uncovered = if paints == ObjectPaints::Strokes {
            trn(
                "{count} object was left as it was: it has no stroke with an outline. A stroke measured in the view's pixels has none.",
                "{count} objects were left as they were: they have no stroke with an outline. A stroke measured in the view's pixels has none.",
                self.uncovered,
            )
        } else {
            trn(
                "{count} object was left as it was: it has no plain fill. Pattern and instanced fills draw objects.",
                "{count} objects were left as they were: they have no plain fill. Pattern and instanced fills draw objects.",
                self.uncovered,
            )
        };
        let said = counted([
            (self.uncovered, uncovered),
            (
                self.flat,
                trn(
                    "{count} object was left as it was: a scale of zero flattens it.",
                    "{count} objects were left as they were: a scale of zero flattens them.",
                    self.flat,
                ),
            ),
            (
                self.unstacked,
                trn(
                    "{count} object was left as it was: it lies in no stack, or in several.",
                    "{count} objects were left as they were: they lie in no stack, or in several.",
                    self.unstacked,
                ),
            ),
        ]);
        match said {
            Some(said) if !self.converted => Outcome::Refused(said),
            said => Outcome::Done(said),
        }
    }
}

#[cfg(test)]
mod tests;
