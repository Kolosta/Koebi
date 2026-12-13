//! Line Mark mode's operations (#310): what becomes of the selected marks. Each runs on every
//! mark selected, across strokes and objects, as one undo step.
//!
//! - **Delete Marks** (X, Delete) deletes them; the marks after them on their strokes keep their
//!   selection ([`ops::delete_marks`]).
//! - **Cycle Side of Marks** (V) moves their objects across the line, to its left, then to its
//!   right ([`MarkSide::next`]).
//! - **Cycle Phase of Marks** (P) cycles what they make of the dashes: nothing, a dash, a gap
//!   ([`MarkPhase::next`]).
//!
//! [`MarkSide::next`]: koebi_doc::marks::MarkSide::next
//! [`MarkPhase::next`]: koebi_doc::marks::MarkPhase::next

use koebi_core::input::Key;
use koebi_doc::ops;
use koebi_doc::{Mode, Session};
use koebi_i18n::n_;
use koebi_input::{ActionDef, ActionGroup, Shortcut};

use super::{Operation, Outcome};
use crate::editors::viewport::LINE_MARK_MODE;

/// An action of Line Mark mode, `defaults` its shortcuts.
const fn action(
    id: &'static str,
    label: &'static str,
    description: &'static str,
    defaults: &'static [Shortcut],
) -> ActionDef {
    ActionDef {
        id,
        label,
        description,
        context: LINE_MARK_MODE,
        defaults,
        repeats: false,
        when: None,
        hint: None,
    }
}

/// Deletes the selected marks.
pub(crate) static DELETE: ActionDef = action(
    "line-mark.delete",
    n_!("Delete Marks"),
    n_!("Deletes the selected marks."),
    &[Shortcut::key(Key::X), Shortcut::key(Key::Delete)],
);

/// Cycles the side of the selected marks' objects.
pub(crate) static CYCLE_SIDE: ActionDef = action(
    "line-mark.cycle-side",
    n_!("Cycle Side of Marks"),
    n_!(
        "Moves the objects of the selected marks across the line, to its left, then to its right, \
        walking from its start."
    ),
    &[Shortcut::key(Key::V)],
);

/// Cycles the phase of the selected marks.
pub(crate) static CYCLE_PHASE: ActionDef = action(
    "line-mark.cycle-phase",
    n_!("Cycle Phase of Marks"),
    n_!("Cycles what the selected marks make of the dashes: nothing, a dash, a gap."),
    &[Shortcut::key(Key::P)],
);

/// The actions of Line Mark mode's operations, for the keymap.
pub(crate) static ACTIONS: ActionGroup = ActionGroup {
    name: n_!("Line Mark Mode"),
    actions: &[&DELETE, &CYCLE_SIDE, &CYCLE_PHASE],
};

/// What becomes of the selected marks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Change {
    Delete,
    Side,
    Phase,
}

/// An operation on the selected marks.
#[derive(Debug)]
pub(crate) struct MarkChange {
    action: &'static ActionDef,
    change: Change,
}

/// Line Mark mode's operations.
pub(crate) static OPERATIONS: [&dyn Operation; 3] = [
    &MarkChange {
        action: &DELETE,
        change: Change::Delete,
    },
    &MarkChange {
        action: &CYCLE_SIDE,
        change: Change::Side,
    },
    &MarkChange {
        action: &CYCLE_PHASE,
        change: Change::Phase,
    },
];

impl Operation for MarkChange {
    fn action(&self) -> &'static ActionDef {
        self.action
    }

    fn poll(&self, session: &Session) -> bool {
        session.owner().is_none()
            && session.mode() == Mode::LineMark
            && !session.selection().marks().is_empty()
    }

    fn run(&self, session: &mut Session) -> Outcome {
        let marks = session.selection().marks().to_vec();
        let ran = session.run(self.action.label, |document| match self.change {
            Change::Delete => ops::delete_marks(document, &marks),
            Change::Side => ops::update_marks(document, &marks, |_, mark| {
                mark.side = mark.side.next();
            }),
            Change::Phase => ops::update_marks(document, &marks, |_, mark| {
                mark.phase = mark.phase.next();
            }),
        });
        match ran {
            Ok(0) => Outcome::Nothing,
            Ok(_) => Outcome::Done(None),
            Err(error) => {
                koebi_core::warn!("the selected marks could not change: {error:?}");
                Outcome::Nothing
            }
        }
    }
}

#[cfg(test)]
mod tests;
