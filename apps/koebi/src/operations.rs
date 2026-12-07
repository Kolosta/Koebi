//! Operations: every change of the document goes through one ([ADR 0032]).
//!
//! An operation is a type with the action that runs it from the keymap and the menus, a poll
//! that says whether it can run now (menus grey it out otherwise), and what it does to the
//! [`Session`]. A one-shot operation changes the document in one undo step
//! ([`Session::run`]). A modal one (a transform, a drag of points) opens the transaction of a
//! gesture, owned by the editor that started it, and comes with the tools that start it.
//!
//! The registry ([`OPERATIONS`]) is what the window reads: an action triggered by the keymap or
//! chosen in a menu runs its operation, which polls first.
//!
//! [ADR 0032]: https://github.com/Kolosta/Koebi/blob/develop/docs/adr/0032-editing-across-editors.md

use koebi_core::input::{Key, ModifierKey};
use koebi_doc::Session;
use koebi_i18n::{fill, n_, tr};
use koebi_input::{ActionDef, ActionGroup, ActionKind, Hint, Shortcut};

use crate::actions::APP;

/// Undoes the last step.
pub(crate) static UNDO: ActionDef = ActionDef {
    id: "edit.undo",
    label: n_!("Undo"),
    description: n_!("Undoes the last change of the document, of the selection or of the mode."),
    context: APP,
    defaults: &[Shortcut::key(Key::Z).primary()],
    repeats: true,
    when: None,
    hint: Some(Hint::new(ActionKind::Edit, 1)),
};

/// Redoes the last step undone.
pub(crate) static REDO: ActionDef = ActionDef {
    id: "edit.redo",
    label: n_!("Redo"),
    description: n_!("Redoes the last change undone."),
    context: APP,
    defaults: &[Shortcut::key(Key::Z).primary().with(ModifierKey::Shift)],
    repeats: true,
    when: None,
    hint: Some(Hint::new(ActionKind::Edit, 1)),
};

/// The actions of the operations, for the keymap.
pub(crate) static ACTIONS: ActionGroup = ActionGroup {
    name: n_!("Edit"),
    actions: &[&UNDO, &REDO],
};

/// What an operation that ran tells the person, in the Info editor.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Outcome {
    /// It changed the session; the text says what, when it says something.
    Done(Option<String>),
    /// It found nothing to do.
    Nothing,
}

/// A change of the session, run by an action.
pub(crate) trait Operation: Sync {
    /// The action that runs it.
    fn action(&self) -> &'static ActionDef;

    /// Whether it can run now.
    fn poll(&self, session: &Session) -> bool;

    /// Runs it. Callers poll first.
    fn run(&self, session: &mut Session) -> Outcome;
}

/// Undo: the last step goes back.
#[derive(Debug)]
pub(crate) struct Undo;

impl Operation for Undo {
    fn action(&self) -> &'static ActionDef {
        &UNDO
    }

    fn poll(&self, session: &Session) -> bool {
        session.owner().is_none() && session.document().undo_labels().next().is_some()
    }

    fn run(&self, session: &mut Session) -> Outcome {
        let step = session.document().undo_labels().last().map(str::to_owned);
        match (session.undo(), step) {
            (Ok(true), Some(step)) => {
                Outcome::Done(Some(fill(tr("Undone: {step}."), &[("step", &tr(&step))])))
            }
            (Ok(true), None) => Outcome::Done(None),
            (Ok(false) | Err(_), _) => Outcome::Nothing,
        }
    }
}

/// Redo: the last step undone comes back.
#[derive(Debug)]
pub(crate) struct Redo;

impl Operation for Redo {
    fn action(&self) -> &'static ActionDef {
        &REDO
    }

    fn poll(&self, session: &Session) -> bool {
        session.owner().is_none() && session.document().redo_labels().next().is_some()
    }

    fn run(&self, session: &mut Session) -> Outcome {
        let step = session.document().redo_labels().next().map(str::to_owned);
        match (session.redo(), step) {
            (Ok(true), Some(step)) => {
                Outcome::Done(Some(fill(tr("Redone: {step}."), &[("step", &tr(&step))])))
            }
            (Ok(true), None) => Outcome::Done(None),
            (Ok(false) | Err(_), _) => Outcome::Nothing,
        }
    }
}

/// Every operation the keymap and the menus run.
pub(crate) static OPERATIONS: [&dyn Operation; 2] = [&Undo, &Redo];

/// The operation of the action `id`.
pub(crate) fn find(id: &str) -> Option<&'static dyn Operation> {
    OPERATIONS
        .iter()
        .copied()
        .find(|operation| operation.action().id == id)
}

/// Runs the operation of the action `id` on `session`, when it can run. `None` when there is no
/// such operation or it cannot run now.
pub(crate) fn run(id: &str, session: &mut Session) -> Option<Outcome> {
    let operation = find(id)?;
    operation.poll(session).then(|| operation.run(session))
}

#[cfg(test)]
mod tests {
    use koebi_doc::session::Owner;
    use koebi_doc::{Edit, ops};

    use super::*;

    /// A session whose page was renamed once, as a step.
    fn session() -> Session {
        let (document, page) = ops::new_document().unwrap();
        let mut session = Session::new(document);
        session
            .run("Rename", |document| {
                document.apply(Edit::Rename {
                    node: page.page,
                    name: "Sheet".into(),
                })
            })
            .unwrap();
        session
    }

    #[test]
    fn undo_and_redo_go_through_the_history_and_say_what() {
        let mut session = session();
        assert!(Undo.poll(&session));
        assert!(!Redo.poll(&session));
        assert_eq!(
            run(UNDO.id, &mut session),
            Some(Outcome::Done(Some("Undone: Rename.".to_owned())))
        );
        assert_eq!(session.document().undo_labels().count(), 0);
        assert!(!Undo.poll(&session));
        assert!(Redo.poll(&session));
        // Nothing left to undo: the action does nothing.
        assert_eq!(run(UNDO.id, &mut session), None);
        assert_eq!(
            run(REDO.id, &mut session),
            Some(Outcome::Done(Some("Redone: Rename.".to_owned())))
        );
        assert_eq!(session.document().undo_labels().count(), 1);
    }

    #[test]
    fn nothing_is_undone_during_a_gesture() {
        let mut session = session();
        session.begin(Owner(1), "Move").unwrap();
        assert!(!Undo.poll(&session));
        assert_eq!(run(UNDO.id, &mut session), None);
        assert!(session.commit(Owner(1)));
        assert!(Undo.poll(&session));
    }

    #[test]
    fn every_operation_is_found_by_its_action() {
        for operation in OPERATIONS {
            let found = find(operation.action().id).expect("registered");
            assert_eq!(found.action().id, operation.action().id);
        }
        assert!(find("edit.nothing").is_none());
        // Each action of the group runs an operation.
        for action in ACTIONS.actions {
            assert!(find(action.id).is_some(), "{}", action.id);
        }
    }
}
