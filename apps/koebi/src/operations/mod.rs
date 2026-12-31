//! Operations: every change of the document goes through one ([ADR 0032]).
//!
//! An operation is a type with the action that runs it from the keymap and the menus, a poll
//! that says whether it can run now (menus grey it out otherwise), and what it does to the
//! [`Session`]. A one-shot operation changes the document in one undo step
//! ([`Session::run`]). A modal one (a transform, a drag of points) opens the transaction of a
//! gesture, owned by the editor that started it, and comes with the tools that start it.
//!
//! The registry ([`all`]) is what the window reads: an action triggered by the keymap or chosen
//! in a menu runs its operation, which polls first. Object mode's operations are in [`object`],
//! [`object::copies`] and [`object::hierarchy`], Edit mode's in [`edit`], its selection's in
//! [`edit::select`] and [`edit::element_mode`], Line Mark mode's in [`line_mark`], the
//! Outliner's in [`outliner`], the Node Graph's in [`node_graph`]. Some come through menus
//! ([`Menu`]), which keys open over the canvas too ([`MENUS`]).
//!
//! [ADR 0032]: https://github.com/Kolosta/Koebi/blob/develop/docs/adr/0032-editing-across-editors.md

use koebi_core::input::{Key, ModifierKey};
use koebi_doc::Session;
use koebi_doc::session::Owner;
use koebi_i18n::{fill, n_, tr, trc};
use koebi_input::{ActionDef, ActionGroup, ActionKind, Hint, Shortcut};

use crate::actions::APP;

pub(crate) mod edit;
pub(crate) mod line_mark;
pub(crate) mod node_graph;
pub(crate) mod object;
pub(crate) mod outliner;

/// The owner of the selections operations change, which no editor starts: they apply only while
/// no gesture is in progress.
pub(crate) const APPLICATION: Owner = Owner(0);

/// What ends the context a step's name is translated in, before the name, as gettext keys its
/// messages: a step named `"node\u{4}Blend mode"` is named as the node input, and says so in the
/// interface's language ([`step_name`]).
pub(crate) const STEP_CONTEXT: char = '\u{4}';

/// The name of `step` in the interface's language: a message of its own, or one of the context
/// written before [`STEP_CONTEXT`].
pub(crate) fn step_name(step: &str) -> &str {
    match step.split_once(STEP_CONTEXT) {
        Some((context, name)) => trc(context, name),
        None => tr(step),
    }
}

/// The name of `step` in English, for the logs: without its context.
pub(crate) fn step_id(step: &str) -> &str {
    step.split_once(STEP_CONTEXT).map_or(step, |(_, name)| name)
}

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
    /// It changed nothing, for what the text says: a warning.
    Refused(String),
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

/// A menu of operations: a submenu of the canvas's context menu, which a key may open too.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Menu {
    /// Its title, a message to translate.
    pub(crate) title: &'static str,
    /// Its operations' actions, `None` for a line between groups.
    pub(crate) items: &'static [Option<&'static ActionDef>],
}

/// The menus keys open over the canvas, with the actions opening them: each in its mode.
pub(crate) static MENUS: [(&ActionDef, &Menu); 7] = [
    (&object::SELECT_GROUPED_MENU, &object::SELECT_GROUPED),
    (
        &object::hierarchy::CLEAR_PARENT_MENU,
        &object::hierarchy::CLEAR_PARENT,
    ),
    (
        &object::origin::SET_ORIGIN_MENU,
        &object::origin::SET_ORIGIN,
    ),
    (&object::origin::APPLY_MENU, &object::origin::APPLY),
    (&edit::HANDLES_MENU, &edit::HANDLES),
    (&edit::MERGE_MENU, &edit::MERGE),
    (&edit::DELETE_MENU, &edit::DELETE),
];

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
                let name = step_name(&step);
                Outcome::Done(Some(fill(tr("Undone: {step}."), &[("step", &name)])))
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
                let name = step_name(&step);
                Outcome::Done(Some(fill(tr("Redone: {step}."), &[("step", &name)])))
            }
            (Ok(true), None) => Outcome::Done(None),
            (Ok(false) | Err(_), _) => Outcome::Nothing,
        }
    }
}

/// The operations of every mode: the history's.
static OPERATIONS: [&dyn Operation; 2] = [&Undo, &Redo];

/// Every operation the keymap and the menus run.
pub(crate) fn all() -> impl Iterator<Item = &'static dyn Operation> {
    OPERATIONS
        .iter()
        .chain(&object::OPERATIONS)
        .chain(&object::copies::OPERATIONS)
        .chain(&object::hierarchy::OPERATIONS)
        .chain(&object::origin::OPERATIONS)
        .chain(&object::convert::OPERATIONS)
        .chain(&edit::OPERATIONS)
        .chain(&edit::select::OPERATIONS)
        .chain(&edit::element_mode::OPERATIONS)
        .chain(&line_mark::OPERATIONS)
        .chain(&outliner::OPERATIONS)
        .chain(&node_graph::OPERATIONS)
        .copied()
}

/// The operation of the action `id`.
pub(crate) fn find(id: &str) -> Option<&'static dyn Operation> {
    all().find(|operation| operation.action().id == id)
}

/// Whether the operation of `action` can run on `session` now: what a menu listing it dims.
pub(crate) fn polls(action: &ActionDef, session: &Session) -> bool {
    find(action.id).is_some_and(|operation| operation.poll(session))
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
    fn a_step_s_name_is_translated_in_its_context() {
        let french = koebi_i18n::find("fr").expect("French");
        koebi_i18n::with_language(french, || {
            let step = format!("node{STEP_CONTEXT}Merge");
            assert_eq!(step_name(&step), trc("node", "Merge"));
            assert_ne!(step_name(&step), tr("Merge"));
            assert_eq!(step_name("Rename"), tr("Rename"));
            assert_eq!(step_id(&step), "Merge");
        });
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
        for operation in all() {
            let found = find(operation.action().id).expect("registered");
            assert_eq!(found.action().id, operation.action().id);
        }
        assert!(find("edit.nothing").is_none());
        // Each action of the groups runs an operation, but those opening menus, whose items all
        // do.
        let menus: Vec<&str> = MENUS.iter().map(|(action, _)| action.id).collect();
        let groups = [
            &ACTIONS,
            &object::ACTIONS,
            &edit::ACTIONS,
            &edit::select::ACTIONS,
            &edit::element_mode::ACTIONS,
            &line_mark::ACTIONS,
        ];
        for action in groups.iter().flat_map(|group| group.actions) {
            assert!(
                find(action.id).is_some() || menus.contains(&action.id),
                "{}",
                action.id
            );
        }
        let menus = [
            &object::SELECT_GROUPED,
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
