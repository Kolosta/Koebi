//! Object mode's operations ([ADR 0032]): which objects are selected, and what becomes of them.
//! Every object, none or the others; those related to the active one; the selected objects
//! deleted, or their paths joined into the active one. Those that copy them are in [`copies`],
//! those that group and parent them in [`hierarchy`], those that set their origins and apply
//! their transforms in [`origin`], those that make objects of what they are painted with in
//! [`convert`].
//!
//! - **Selecting is a step of the history,** which changes nothing in the document. What
//!   selects many objects at once leaves those hidden or locked ([`ops::selectable`]).
//!   Deselecting all, as inverting, deselects Edit mode's points too, as a click on nothing.
//! - **Select Grouped** (Shift+G opens its menu) adds to the selection the objects related to
//!   the active one: its children, all or the immediate ones, which lie under it as under a
//!   parent or a group; its parent, made active so that choosing it again climbs; its siblings,
//!   which lie under what it lies under (or in its stack, at the top); the objects of its type
//!   ([`ops::type_of`]), of its collections, of its fill and stroke colors. Its poll only asks
//!   for an active object: relations are found when it runs, a hierarchy worked out once.
//! - **Join** (Ctrl+J) puts the paths of the selected path objects into the active one, where
//!   they lie, and deletes them: one undo step. The active object keeps its paints and its place;
//!   their selected points stay selected in it, their children where they are; objects of
//!   another geometry (a rectangle, a group) stay as they are.
//!
//! [ADR 0032]: https://github.com/Kolosta/Koebi/blob/develop/docs/adr/0032-editing-across-editors.md

use std::collections::{BTreeMap, BTreeSet};

use koebi_core::LinearRgba;
use koebi_core::input::{Key, ModifierKey};
use koebi_doc::kind::Family;
use koebi_doc::ops::{self, OpError, Shape};
use koebi_doc::session::Element;
use koebi_doc::{Document, KindRef, Mode, NodeId, Session, transforms};
use koebi_geom::Path;
use koebi_i18n::{fill, n_};
use koebi_input::{ActionDef, ActionGroup, ActionKind, Hint, Shortcut};

use super::{APPLICATION, Menu, Operation, Outcome};
use crate::editors::viewport::OBJECT_MODE;

pub(crate) mod convert;
pub(crate) mod copies;
pub(crate) mod hierarchy;
pub(crate) mod origin;

/// An action of Object mode, `defaults` its shortcuts.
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
        context: OBJECT_MODE,
        defaults,
        repeats: false,
        when: None,
        hint: None,
    }
}

/// Selects every object.
pub(crate) static SELECT_ALL: ActionDef = ActionDef {
    hint: Some(Hint::new(ActionKind::Select, 3)),
    ..action(
        "object.select-all",
        n_!("Select All"),
        n_!("Selects every object of the document; the active one stays."),
        &[Shortcut::key(Key::A)],
    )
};

/// Deselects every object.
pub(crate) static DESELECT_ALL: ActionDef = ActionDef {
    hint: Some(Hint::new(ActionKind::Select, 4)),
    ..action(
        "object.deselect-all",
        n_!("Deselect All"),
        n_!("Deselects every object."),
        &[Shortcut::key(Key::A).with(ModifierKey::Alt)],
    )
};

/// Selects the objects not selected, and deselects the others.
pub(crate) static SELECT_INVERT: ActionDef = action(
    "object.select-invert",
    n_!("Invert Selection"),
    n_!("Selects the objects that are not selected, and deselects those that are."),
    &[Shortcut::key(Key::I).primary()],
);

/// Opens the *Select Grouped* menu.
pub(crate) static SELECT_GROUPED_MENU: ActionDef = action(
    "object.select-grouped-menu",
    n_!("Select Grouped"),
    n_!(
        "Opens the menu of the objects to select with the active one: its children, its parent, those of its type…"
    ),
    &[Shortcut::key(Key::G).with(ModifierKey::Shift)],
);

/// Selects the objects lying under the active one, however deep.
pub(crate) static SELECT_CHILDREN: ActionDef = action(
    "object.select-grouped-children",
    n_!("Select Children"),
    n_!(
        "Selects the objects lying under the active one, as under a parent or a group, however deep."
    ),
    &[],
);

/// Selects the objects lying right under the active one.
pub(crate) static SELECT_IMMEDIATE_CHILDREN: ActionDef = action(
    "object.select-grouped-immediate-children",
    n_!("Select Immediate Children"),
    n_!(
        "Selects the objects lying right under the active one: its children and its group's members."
    ),
    &[],
);

/// Selects the active object's parent, and makes it active.
pub(crate) static SELECT_PARENT: ActionDef = action(
    "object.select-grouped-parent",
    n_!("Select Parent"),
    n_!("Selects what the active object lies under, its parent or its group, and makes it active."),
    &[],
);

/// Selects the objects lying under what the active one lies under.
pub(crate) static SELECT_SIBLINGS: ActionDef = action(
    "object.select-grouped-siblings",
    n_!("Select Siblings"),
    n_!(
        "Selects the objects lying under what the active one lies under, or in its stack at the top."
    ),
    &[],
);

/// Selects the objects of the active one's type.
pub(crate) static SELECT_SAME_TYPE: ActionDef = action(
    "object.select-grouped-type",
    n_!("Select Same Type"),
    n_!("Selects the objects of the active one's type: rectangles, ellipses, paths, groups…"),
    &[],
);

/// Selects the objects of the active one's collections.
pub(crate) static SELECT_SAME_COLLECTION: ActionDef = action(
    "object.select-grouped-collection",
    n_!("Select Same Collection"),
    n_!("Selects the objects of the collections the active one is in."),
    &[],
);

/// Selects the objects painted the active one's colors.
pub(crate) static SELECT_SAME_COLOR: ActionDef = action(
    "object.select-grouped-color",
    n_!("Select Same Color"),
    n_!("Selects the objects whose fill and stroke colors are the active one's."),
    &[],
);

/// Deletes the selected objects.
pub(crate) static DELETE: ActionDef = ActionDef {
    hint: Some(Hint::new(ActionKind::Edit, 2)),
    ..action(
        "object.delete",
        n_!("Delete"),
        n_!(
            "Deletes the selected objects, with what only they use; their children stay where they are."
        ),
        &[Shortcut::key(Key::X), Shortcut::key(Key::Delete)],
    )
};

/// Joins the selected path objects into the active one.
pub(crate) static JOIN: ActionDef = action(
    "object.join",
    n_!("Join"),
    n_!(
        "Puts the paths of the selected path objects into the active one, where they lie, and deletes them."
    ),
    &[Shortcut::key(Key::J).primary()],
);

/// The actions of Object mode, for the keymap.
pub(crate) static ACTIONS: ActionGroup = ActionGroup {
    name: n_!("Object Mode"),
    actions: &[
        &SELECT_ALL,
        &DESELECT_ALL,
        &SELECT_INVERT,
        &SELECT_GROUPED_MENU,
        &SELECT_CHILDREN,
        &SELECT_IMMEDIATE_CHILDREN,
        &SELECT_PARENT,
        &SELECT_SIBLINGS,
        &SELECT_SAME_TYPE,
        &SELECT_SAME_COLLECTION,
        &SELECT_SAME_COLOR,
        &copies::COPY,
        &copies::CUT,
        &copies::PASTE,
        &copies::DUPLICATE,
        &DELETE,
        &JOIN,
        &hierarchy::GROUP,
        &hierarchy::UNGROUP,
        &hierarchy::PARENT_TO_ACTIVE,
        &hierarchy::CLEAR_PARENT_MENU,
        &hierarchy::CLEAR,
        &hierarchy::CLEAR_KEEP_TRANSFORM,
        &hierarchy::CLEAR_INVERSE,
        &origin::SET_ORIGIN_MENU,
        &origin::ORIGIN_TO_GEOMETRY,
        &origin::GEOMETRY_TO_ORIGIN,
        &origin::ORIGIN_TO_CURSOR,
        &origin::APPLY_MENU,
        &origin::APPLY_LOCATION,
        &origin::APPLY_ROTATION,
        &origin::APPLY_SCALE,
        &origin::APPLY_ALL,
        &convert::OUTLINE_TO_OBJECT,
        &convert::FILL_TO_OBJECT,
    ],
};

/// The *Select Grouped* menu.
pub(crate) static SELECT_GROUPED: Menu = Menu {
    title: n_!("Select Grouped"),
    items: &[
        Some(&SELECT_CHILDREN),
        Some(&SELECT_IMMEDIATE_CHILDREN),
        Some(&SELECT_PARENT),
        Some(&SELECT_SIBLINGS),
        None,
        Some(&SELECT_SAME_TYPE),
        Some(&SELECT_SAME_COLLECTION),
        Some(&SELECT_SAME_COLOR),
    ],
};

/// What an operation of Object mode does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Change {
    /// Changes which objects are selected.
    Select(Choice),
    /// Deletes the selected objects.
    Delete,
    /// Puts the paths of the selected path objects into the active one's.
    Join,
}

/// Which objects become selected.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Choice {
    /// Every object that can be.
    All,
    /// None.
    Nothing,
    /// Those that can be and are not.
    Invert,
    /// Those related to the active one, besides the selected ones.
    Grouped(Relation),
}

/// How an object relates to the active one, for Select Grouped.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Relation {
    /// It lies under the active one, however deep.
    Child,
    /// It lies right under the active one.
    ImmediateChild,
    /// The active one lies right under it.
    Parent,
    /// It lies under what the active one lies under.
    Sibling,
    /// It is of the active one's type.
    SameType,
    /// It is in one of the active one's collections.
    SameCollection,
    /// Its fill and stroke colors are the active one's.
    SameColor,
}

/// An operation of Object mode: its action, and what it does.
#[derive(Debug)]
pub(crate) struct ObjectChange {
    action: &'static ActionDef,
    change: Change,
}

/// The operation of `action` selecting `choice`.
const fn selecting(action: &'static ActionDef, choice: Choice) -> ObjectChange {
    ObjectChange {
        action,
        change: Change::Select(choice),
    }
}

/// Object mode's operations.
pub(crate) static OPERATIONS: [&dyn Operation; 12] = [
    &selecting(&SELECT_ALL, Choice::All),
    &selecting(&DESELECT_ALL, Choice::Nothing),
    &selecting(&SELECT_INVERT, Choice::Invert),
    &selecting(&SELECT_CHILDREN, Choice::Grouped(Relation::Child)),
    &selecting(
        &SELECT_IMMEDIATE_CHILDREN,
        Choice::Grouped(Relation::ImmediateChild),
    ),
    &selecting(&SELECT_PARENT, Choice::Grouped(Relation::Parent)),
    &selecting(&SELECT_SIBLINGS, Choice::Grouped(Relation::Sibling)),
    &selecting(&SELECT_SAME_TYPE, Choice::Grouped(Relation::SameType)),
    &selecting(
        &SELECT_SAME_COLLECTION,
        Choice::Grouped(Relation::SameCollection),
    ),
    &selecting(&SELECT_SAME_COLOR, Choice::Grouped(Relation::SameColor)),
    &ObjectChange {
        action: &DELETE,
        change: Change::Delete,
    },
    &ObjectChange {
        action: &JOIN,
        change: Change::Join,
    },
];

/// The objects of `document` that can be selected at once ([`ops::selectable`]), in the
/// graph's order.
fn selectable(document: &Document) -> impl Iterator<Item = NodeId> + '_ {
    document
        .graph()
        .nodes()
        .filter(
            |node| matches!(node.kind(), KindRef::Static(kind) if kind.family == Family::Object),
        )
        .map(koebi_doc::Node::id)
        .filter(|&object| ops::selectable(document, object))
}

/// The fill and stroke colors of path object `object`.
fn colors(document: &Document, object: NodeId) -> Option<(Option<LinearRgba>, Option<LinearRgba>)> {
    let style = ops::style_of(document, object)?;
    Some((style.fill, style.stroke.map(|stroke| stroke.color)))
}

impl Relation {
    /// The objects of `document` related so to `active` that can be selected, in the graph's
    /// order. What the active object stands for (its type, its collections…) is found once.
    fn of(self, document: &Document, active: NodeId) -> Vec<NodeId> {
        let graph = document.graph();
        let others = || selectable(document).filter(move |&object| object != active);
        match self {
            Self::Child | Self::ImmediateChild => {
                // Down from the active object, each object once: a cycle of parents ends it.
                let mut below: BTreeMap<NodeId, Vec<NodeId>> = BTreeMap::new();
                for (object, up) in transforms::hierarchy(graph) {
                    below.entry(up).or_default().push(object);
                }
                let mut found = BTreeSet::new();
                let mut next = below.get(&active).cloned().unwrap_or_default();
                while let Some(object) = next.pop() {
                    if found.insert(object) && self == Self::Child {
                        next.extend(below.get(&object).into_iter().flatten());
                    }
                }
                others().filter(|object| found.contains(object)).collect()
            }
            Self::Parent => {
                let parent = transforms::above(graph, active);
                others().filter(|&object| Some(object) == parent).collect()
            }
            Self::Sibling => {
                let above = transforms::hierarchy(graph);
                let up = above.get(&active);
                let stack = transforms::stack_of(graph, active);
                // At the top, siblings share the stack: the page's.
                others()
                    .filter(|object| {
                        above.get(object) == up
                            && (up.is_some() || transforms::stack_of(graph, *object) == stack)
                    })
                    .collect()
            }
            Self::SameType => match ops::type_of(document, active) {
                Some(kind) => others()
                    .filter(|&object| ops::type_of(document, object) == Some(kind))
                    .collect(),
                None => Vec::new(),
            },
            Self::SameCollection => {
                let members: BTreeSet<NodeId> = document
                    .collections()
                    .of(active)
                    .flat_map(|collection| collection.members.iter().copied())
                    .collect();
                others().filter(|object| members.contains(object)).collect()
            }
            Self::SameColor => match colors(document, active) {
                Some(colors_of_active) => others()
                    .filter(|&object| colors(document, object) == Some(colors_of_active))
                    .collect(),
                None => Vec::new(),
            },
        }
    }
}

/// The selected path objects joined into `active`: those but it whose geometry is a path.
fn joined(session: &Session, active: NodeId) -> impl Iterator<Item = NodeId> + '_ {
    let document = session.document();
    session
        .selection()
        .objects()
        .iter()
        .copied()
        .filter(move |&object| object != active && ops::path_of(document, object).is_some())
}

impl Choice {
    /// Whether it may change the selection now. Allocates nothing, and leaves relations to
    /// the run: the menus poll it every frame they show.
    fn applies(self, session: &Session) -> bool {
        let document = session.document();
        let selection = session.selection();
        match self {
            Self::All => {
                // Selected objects are each once: fewer selected than selectable leaves some.
                let selected = selection.objects().iter();
                let selected = selected.filter(|&&object| ops::selectable(document, object));
                selectable(document).count() > selected.count()
            }
            Self::Nothing => !selection.objects().is_empty(),
            Self::Invert => {
                !selection.objects().is_empty() || selectable(document).next().is_some()
            }
            Self::Grouped(_) => selection.active().is_some(),
        }
    }

    /// Selects its objects, as a step of the history; nothing when the selection stays.
    fn run(self, session: &mut Session) -> Outcome {
        let document = session.document();
        let before = session.selection();
        let mut selection = before.clone();
        match self {
            Self::All => selection.extend(selectable(document)),
            // As a click on nothing: the points and marks too.
            Self::Nothing => selection.clear(),
            Self::Invert => {
                let selected: BTreeSet<NodeId> = before.objects().iter().copied().collect();
                selection.clear();
                selection.extend(selectable(document).filter(|object| !selected.contains(object)));
            }
            Self::Grouped(relation) => {
                let Some(active) = before.active() else {
                    return Outcome::Nothing;
                };
                let related = relation.of(document, active);
                let parent = related.first().copied();
                selection.extend(related);
                // The parent becomes active, so that choosing it again climbs.
                if relation == Relation::Parent && parent.is_some() {
                    selection.set_active(parent);
                }
            }
        }
        if selection == *session.selection() {
            return Outcome::Nothing;
        }
        match session.select(APPLICATION, selection) {
            Ok(()) => Outcome::Done(None),
            Err(_) => Outcome::Nothing,
        }
    }
}

/// Deletes `objects`, and the selection with them, in one step named `label`.
fn delete(session: &mut Session, objects: &[NodeId], label: &'static str) -> Outcome {
    let deleted = session.run(label, |document| {
        for &object in objects {
            // A member of a group deleted before it is gone already.
            if document.graph().node(object).is_some() {
                ops::delete(document, object)?;
            }
        }
        let mut selection = document.selection().clone();
        selection.clear();
        document.select(selection, n_!("Select"));
        Ok::<(), OpError>(())
    });
    match deleted {
        Ok(()) => Outcome::Done(None),
        Err(error) => {
            koebi_core::warn!("the selection could not be deleted: {error:?}");
            Outcome::Nothing
        }
    }
}

/// The selected objects the document holds.
fn selected(session: &Session) -> impl Iterator<Item = NodeId> + '_ {
    let graph = session.document().graph();
    let objects = session.selection().objects().iter().copied();
    objects.filter(|&object| graph.node(object).is_some())
}

/// What the Info editor says of an operation that left some of its objects: each text whose
/// count is not zero, with its `{count}`. `None` when all are.
fn counted<const N: usize>(texts: [(u64, &str); N]) -> Option<String> {
    let counts = texts.into_iter().filter(|(count, _)| *count > 0);
    let said: Vec<String> = counts
        .map(|(count, text)| fill(text, &[("count", &count)]))
        .collect();
    (!said.is_empty()).then(|| said.join(" "))
}

/// Puts the paths of the selected path objects into the active one's, where they lie, and
/// deletes them, in one step. Their selected points stay selected, in the active object.
fn join(session: &mut Session) -> Outcome {
    let document = session.document();
    let graph = document.graph();
    let Some(active) = session.selection().active() else {
        return Outcome::Nothing;
    };
    let Some(into) = ops::path_of(document, active) else {
        return Outcome::Nothing;
    };
    // Polled without it: a scale of 0 is found here.
    let Some(to_active) = transforms::world(graph, active).inverse() else {
        koebi_core::warn!("nothing joined: the active object is scaled to nothing");
        return Outcome::Nothing;
    };
    let mut path = Path::clone(into);
    // Each object joined, with where its subpaths begin in the path joined.
    let mut placed = Vec::new();
    for object in joined(session, active) {
        if let Some(other) = ops::path_of(document, object) {
            placed.push((object, path.subpaths.len()));
            path.append(other, to_active * transforms::world(graph, object));
        }
    }
    let ran = session.run(n_!("Join"), |document| {
        ops::reshape(document, active, Shape::Path(path))?;
        let mut selection = document.selection().clone();
        for (object, first) in placed {
            ops::delete(document, object)?;
            selection.deselect(object);
            let first = u32::try_from(first).unwrap_or(u32::MAX);
            selection.remap_elements(object, |element| {
                Some(Element {
                    object: active,
                    subpath: element.subpath.checked_add(first)?,
                    ..element
                })
            });
        }
        document.select(selection, n_!("Select"));
        Ok::<(), OpError>(())
    });
    match ran {
        Ok(()) => Outcome::Done(None),
        Err(error) => {
            koebi_core::warn!("the paths could not be joined: {error:?}");
            Outcome::Nothing
        }
    }
}

impl Operation for ObjectChange {
    fn action(&self) -> &'static ActionDef {
        self.action
    }

    fn poll(&self, session: &Session) -> bool {
        if session.owner().is_some() || session.mode() != Mode::Object {
            return false;
        }
        let document = session.document();
        let selection = session.selection();
        match self.change {
            Change::Select(choice) => choice.applies(session),
            Change::Delete => selection
                .objects()
                .iter()
                .any(|&object| document.graph().node(object).is_some()),
            Change::Join => selection.active().is_some_and(|active| {
                ops::path_of(document, active).is_some() && joined(session, active).next().is_some()
            }),
        }
    }

    fn run(&self, session: &mut Session) -> Outcome {
        match self.change {
            Change::Select(choice) => choice.run(session),
            Change::Delete => {
                let objects = session.selection().objects().to_vec();
                delete(session, &objects, n_!("Delete"))
            }
            Change::Join => join(session),
        }
    }
}

#[cfg(test)]
mod tests;
