//! Operations: every change of the document goes through one ([ADR 0032]).
//!
//! An operation is a type with the action that runs it from the keymap and the menus, a poll
//! that says whether it can run now (menus grey it out otherwise), and what it does to the
//! [`Session`]. A one-shot operation changes the document in one undo step
//! ([`Session::run`]). A modal one (a transform, a drag of points) opens the transaction of a
//! gesture, owned by the editor that started it, and comes with the tools that start it.
//!
//! The registry ([`all`]) is what the window reads: an action triggered by the keymap or chosen
//! in a menu runs its operation, which polls first. Edit mode's operations are in [`edit`], its
//! selection's in [`edit::select`].
//!
//! [ADR 0032]: https://github.com/Kolosta/Koebi/blob/develop/docs/adr/0032-editing-across-editors.md

use koebi_core::input::{Key, ModifierKey};
use koebi_doc::kind::Family;
use koebi_doc::session::Owner;
use koebi_doc::{KindRef, Session};
use koebi_i18n::{fill, n_, tr};
use koebi_input::{ActionDef, ActionGroup, ActionKind, Hint, Shortcut};

use crate::actions::APP;
use crate::editors::viewport::OBJECT_MODE;

pub(crate) mod edit;

/// The owner of the selections operations change, which no editor starts: they apply only while
/// no gesture is in progress.
pub(crate) const APPLICATION: Owner = Owner(0);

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

/// Selects every object.
pub(crate) static SELECT_ALL: ActionDef = ActionDef {
    id: "object.select-all",
    label: n_!("Select All"),
    description: n_!("Selects every object of the document; the active one stays."),
    context: OBJECT_MODE,
    defaults: &[Shortcut::key(Key::A)],
    repeats: false,
    when: None,
    hint: Some(Hint::new(ActionKind::Select, 3)),
};

/// Deselects every object.
pub(crate) static DESELECT_ALL: ActionDef = ActionDef {
    id: "object.deselect-all",
    label: n_!("Deselect All"),
    description: n_!("Deselects every object."),
    context: OBJECT_MODE,
    defaults: &[Shortcut::key(Key::A).with(ModifierKey::Alt)],
    repeats: false,
    when: None,
    hint: Some(Hint::new(ActionKind::Select, 4)),
};

/// Deletes the selected objects.
pub(crate) static DELETE: ActionDef = ActionDef {
    id: "object.delete",
    label: n_!("Delete"),
    description: n_!(
        "Deletes the selected objects, with what only they use; their children stay where they are."
    ),
    context: OBJECT_MODE,
    defaults: &[Shortcut::key(Key::X), Shortcut::key(Key::Delete)],
    repeats: false,
    when: None,
    hint: Some(Hint::new(ActionKind::Edit, 2)),
};

/// The actions of the operations, for the keymap.
pub(crate) static ACTIONS: ActionGroup = ActionGroup {
    name: n_!("Edit"),
    actions: &[&UNDO, &REDO, &SELECT_ALL, &DESELECT_ALL, &DELETE],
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

/// Select All: every object of the document.
#[derive(Debug)]
pub(crate) struct SelectAll;

/// The objects of the document, in the graph's order.
fn objects(session: &Session) -> impl Iterator<Item = koebi_doc::NodeId> + '_ {
    session
        .document()
        .graph()
        .nodes()
        .filter(
            |node| matches!(node.kind(), KindRef::Static(kind) if kind.family == Family::Object),
        )
        .map(koebi_doc::Node::id)
}

impl Operation for SelectAll {
    fn action(&self) -> &'static ActionDef {
        &SELECT_ALL
    }

    fn poll(&self, session: &Session) -> bool {
        session.owner().is_none()
            && objects(session).any(|object| !session.selection().contains(object))
    }

    fn run(&self, session: &mut Session) -> Outcome {
        let mut selection = session.selection().clone();
        selection.extend(objects(session));
        match session.select(APPLICATION, selection) {
            Ok(()) => Outcome::Done(None),
            Err(_) => Outcome::Nothing,
        }
    }
}

/// Deselect All.
#[derive(Debug)]
pub(crate) struct DeselectAll;

impl Operation for DeselectAll {
    fn action(&self) -> &'static ActionDef {
        &DESELECT_ALL
    }

    fn poll(&self, session: &Session) -> bool {
        session.owner().is_none() && !session.selection().objects().is_empty()
    }

    fn run(&self, session: &mut Session) -> Outcome {
        let mut selection = session.selection().clone();
        selection.clear();
        match session.select(APPLICATION, selection) {
            Ok(()) => Outcome::Done(None),
            Err(_) => Outcome::Nothing,
        }
    }
}

/// Delete: the selected objects go, and the selection with them.
#[derive(Debug)]
pub(crate) struct Delete;

impl Operation for Delete {
    fn action(&self) -> &'static ActionDef {
        &DELETE
    }

    fn poll(&self, session: &Session) -> bool {
        let graph = session.document().graph();
        session.owner().is_none()
            && session
                .selection()
                .objects()
                .iter()
                .any(|&object| graph.node(object).is_some())
    }

    fn run(&self, session: &mut Session) -> Outcome {
        let selected = session.selection().objects().to_vec();
        let deleted = session.run(n_!("Delete"), |document| {
            for object in selected {
                // A member of a group deleted before it is gone already.
                if document.graph().node(object).is_some() {
                    koebi_doc::ops::delete(document, object)?;
                }
            }
            let mut selection = document.selection().clone();
            selection.clear();
            document.select(selection, n_!("Select"));
            Ok::<(), koebi_doc::ops::OpError>(())
        });
        match deleted {
            Ok(()) => Outcome::Done(None),
            Err(error) => {
                koebi_core::warn!("the selection could not be deleted: {error:?}");
                Outcome::Nothing
            }
        }
    }
}

/// The operations of every mode, besides Edit mode's ([`edit::OPERATIONS`]).
static OPERATIONS: [&dyn Operation; 5] = [&Undo, &Redo, &SelectAll, &DeselectAll, &Delete];

/// Every operation the keymap and the menus run.
pub(crate) fn all() -> impl Iterator<Item = &'static dyn Operation> {
    OPERATIONS
        .iter()
        .chain(&edit::OPERATIONS)
        .chain(&edit::select::OPERATIONS)
        .copied()
}

/// The operation of the action `id`.
pub(crate) fn find(id: &str) -> Option<&'static dyn Operation> {
    all().find(|operation| operation.action().id == id)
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
    use koebi_doc::{Edit, Selection, ops};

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
    fn select_all_takes_every_object_and_deselect_all_none() {
        let (mut document, page) = ops::new_document().unwrap();
        let shape = ops::Shape::Rectangle(koebi_geom::Vector::new(10.0, 10.0));
        let a = ops::add_shape(&mut document, page.stack, shape.clone()).unwrap();
        let b = ops::add_shape(&mut document, page.stack, shape).unwrap();
        document.reset_history();
        let mut session = Session::new(document);
        assert!(!DeselectAll.poll(&session));
        assert_eq!(run(SELECT_ALL.id, &mut session), Some(Outcome::Done(None)));
        assert_eq!(session.selection().objects(), [a, b]);
        // Everything selected: nothing more to select.
        assert!(!SelectAll.poll(&session));
        assert_eq!(
            run(DESELECT_ALL.id, &mut session),
            Some(Outcome::Done(None))
        );
        assert_eq!(session.selection().objects(), []);
        // Steps of the history, which change nothing.
        assert!(!session.document().is_changed());
        assert_eq!(
            run(UNDO.id, &mut session),
            Some(Outcome::Done(Some("Undone: Select.".to_owned())))
        );
        assert_eq!(session.selection().objects(), [a, b]);
    }

    #[test]
    fn delete_takes_the_selected_objects_and_empties_the_selection_in_one_step() {
        let (mut document, page) = ops::new_document().unwrap();
        let shape = ops::Shape::Rectangle(koebi_geom::Vector::new(10.0, 10.0));
        let a = ops::add_shape(&mut document, page.stack, shape.clone()).unwrap();
        let b = ops::add_shape(&mut document, page.stack, shape.clone()).unwrap();
        let c = ops::add_shape(&mut document, page.stack, shape).unwrap();
        let group = ops::group(&mut document, &[b]).unwrap();
        document.reset_history();
        let mut session = Session::new(document);
        assert!(!Delete.poll(&session));
        let mut selection = Selection::default();
        // The group first: its member goes with it, then is skipped.
        for object in [group, b, a] {
            selection.select(object);
        }
        session.select(APPLICATION, selection).unwrap();
        assert_eq!(run(DELETE.id, &mut session), Some(Outcome::Done(None)));
        let graph = session.document().graph();
        assert!(graph.node(a).is_none() && graph.node(b).is_none() && graph.node(group).is_none());
        assert!(graph.node(c).is_some());
        assert_eq!(session.selection().objects(), []);
        assert_eq!(
            session.document().undo_labels().collect::<Vec<_>>(),
            ["Select", "Delete"]
        );
        assert!(session.undo().unwrap());
        assert_eq!(session.selection().objects(), [group, b, a]);
        assert!(session.document().graph().node(a).is_some());
    }

    #[test]
    fn every_operation_is_found_by_its_action() {
        for operation in all() {
            let found = find(operation.action().id).expect("registered");
            assert_eq!(found.action().id, operation.action().id);
        }
        assert!(find("edit.nothing").is_none());
        // Each action of the groups runs an operation, but those opening Edit mode's menus,
        // whose items all do.
        let menus: Vec<&str> = edit::MENUS.iter().map(|(action, _)| action.id).collect();
        let groups = [&ACTIONS, &edit::ACTIONS, &edit::select::ACTIONS];
        for action in groups.iter().flat_map(|group| group.actions) {
            assert!(
                find(action.id).is_some() || menus.contains(&action.id),
                "{}",
                action.id
            );
        }
        let menus = [
            &edit::HANDLES,
            &edit::SPLINE,
            &edit::MERGE,
            &edit::DELETE,
            &edit::select::SELECT,
            &edit::select::SHOW_HIDE,
        ];
        let items = menus
            .into_iter()
            .flat_map(|menu| menu.items.iter().flatten());
        for item in items {
            assert!(find(item.id).is_some(), "{}", item.id);
        }
    }
}
