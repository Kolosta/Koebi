//! Groups and parents of the selected objects, by the rules of [ADR 0028]: each keeps its
//! place in the world, each operation is one undo step.
//!
//! - **Group** (Ctrl+G) puts the selected objects in a new group where the topmost of them lay,
//!   objects of other stacks with them; its origin is the center of what they show
//!   ([`ops::group`]). The group becomes the selection.
//! - **Ungroup** (Ctrl+Alt+G) puts the members of the selected groups in their place
//!   ([`ops::ungroup`]); those Select All would take become selected in their group's stead.
//! - **Parent to Active** (Ctrl+P) parents the other selected objects to the active one, each
//!   keeping its own location, rotation and scale ([`ops::parent`]).
//! - **Clear Parent** (Alt+P opens its menu) clears the parents of the selected objects: the
//!   child takes its own transform in its group's space, or keeps its place in the world, or
//!   keeps its parent without the inverse that held it in place ([`ops::clear_parent`]).
//!
//! What would close a loop is refused, and the Info editor says so, whether the operation ran
//! from its key or from a menu: a group lying in what one of its members shows, or under one of
//! them (through the parent of the group it goes in); a parent lying under its child (as under
//! a parent or a group) or showing it; an object without its parent in the space of a group it
//! places, by a measure of it.
//!
//! [ADR 0028]: https://github.com/Kolosta/Koebi/blob/develop/docs/adr/0028-document-node-graph.md

use koebi_core::input::{Key, ModifierKey};
use koebi_doc::kinds::group_object;
use koebi_doc::ops::{self, ClearParent, OpError};
use koebi_doc::session::RunError;
use koebi_doc::{Mode, NodeId, Session, transforms};
use koebi_i18n::{fill, n_, tr, trn};
use koebi_input::{ActionDef, Shortcut};

use super::super::{Menu, Operation, Outcome};
use super::{action, counted, selected};

/// Groups the selected objects.
pub(crate) static GROUP: ActionDef = action(
    "object.group",
    n_!("Group"),
    n_!("Puts the selected objects in a new group, where the topmost of them lay."),
    &[Shortcut::key(Key::G).primary()],
);

/// Ungroups the selected groups.
pub(crate) static UNGROUP: ActionDef = action(
    "object.ungroup",
    n_!("Ungroup"),
    n_!("Puts the members of the selected groups in their place, and removes the groups."),
    &[Shortcut::key(Key::G).primary().with(ModifierKey::Alt)],
);

/// Parents the other selected objects to the active one.
pub(crate) static PARENT_TO_ACTIVE: ActionDef = action(
    "object.parent-to-active",
    n_!("Parent to Active"),
    n_!(
        "Parents the other selected objects to the active one: each keeps its place and its own transform."
    ),
    &[Shortcut::key(Key::P).primary()],
);

/// Opens the *Clear Parent* menu.
pub(crate) static CLEAR_PARENT_MENU: ActionDef = action(
    "object.clear-parent-menu",
    n_!("Clear Parent Menu"),
    n_!("Opens the menu of the ways to clear the parents of the selected objects."),
    &[Shortcut::key(Key::P).with(ModifierKey::Alt)],
);

/// Clears the parents of the selected objects.
pub(crate) static CLEAR: ActionDef = action(
    "object.clear-parent",
    n_!("Clear Parent"),
    n_!(
        "Clears the parents of the selected objects: each takes its own transform in its group's space."
    ),
    &[],
);

/// Clears the parents of the selected objects, each keeping its place.
pub(crate) static CLEAR_KEEP_TRANSFORM: ActionDef = action(
    "object.clear-parent-keep-transform",
    n_!("Clear and Keep Transformation"),
    n_!("Clears the parents of the selected objects, each keeping its place in the world."),
    &[],
);

/// Clears the parent inverses of the selected objects.
pub(crate) static CLEAR_INVERSE: ActionDef = action(
    "object.clear-parent-inverse",
    n_!("Clear Parent Inverse"),
    n_!(
        "Keeps the parents of the selected objects, without what held each in place when parented: it moves by its parent's transform."
    ),
    &[],
);

/// The *Clear Parent* menu, which Alt+P opens.
pub(crate) static CLEAR_PARENT: Menu = Menu {
    title: n_!("Clear Parent"),
    items: &[
        Some(&CLEAR),
        Some(&CLEAR_KEEP_TRANSFORM),
        Some(&CLEAR_INVERSE),
    ],
};

/// The *Parent* menu of the canvas's context menu.
pub(crate) static PARENT: Menu = Menu {
    title: n_!("Parent"),
    items: &[
        Some(&PARENT_TO_ACTIVE),
        None,
        Some(&CLEAR),
        Some(&CLEAR_KEEP_TRANSFORM),
        Some(&CLEAR_INVERSE),
    ],
};

/// An operation on groups and parents: its action, and what it does.
#[derive(Debug)]
pub(crate) struct HierarchyChange {
    action: &'static ActionDef,
    change: Change,
}

/// What an operation on groups and parents does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Change {
    /// Groups the selected objects.
    Group,
    /// Ungroups the selected groups.
    Ungroup,
    /// Parents the other selected objects to the active one.
    Parent,
    /// Clears the parents of the selected objects, in a way.
    Clear(ClearParent),
}

/// The operations on groups and parents.
pub(crate) static OPERATIONS: [&dyn Operation; 6] = [
    &HierarchyChange {
        action: &GROUP,
        change: Change::Group,
    },
    &HierarchyChange {
        action: &UNGROUP,
        change: Change::Ungroup,
    },
    &HierarchyChange {
        action: &PARENT_TO_ACTIVE,
        change: Change::Parent,
    },
    &HierarchyChange {
        action: &CLEAR,
        change: Change::Clear(ClearParent::Clear),
    },
    &HierarchyChange {
        action: &CLEAR_KEEP_TRANSFORM,
        change: Change::Clear(ClearParent::KeepTransform),
    },
    &HierarchyChange {
        action: &CLEAR_INVERSE,
        change: Change::Clear(ClearParent::Inverse),
    },
];

impl Operation for HierarchyChange {
    fn action(&self) -> &'static ActionDef {
        self.action
    }

    fn poll(&self, session: &Session) -> bool {
        if session.owner().is_some() || session.mode() != Mode::Object {
            return false;
        }
        let graph = session.document().graph();
        let mut objects = selected(session);
        match self.change {
            Change::Group => objects.next().is_some(),
            Change::Ungroup => objects.any(|object| is_group(session, object)),
            Change::Parent => {
                let active = session.selection().active();
                active.is_some() && objects.any(|object| Some(object) != active)
            }
            Change::Clear(_) => objects.any(|object| transforms::parent(graph, object).is_some()),
        }
    }

    fn run(&self, session: &mut Session) -> Outcome {
        match self.change {
            Change::Group => group(session),
            Change::Ungroup => ungroup(session),
            Change::Parent => parent(session),
            Change::Clear(mode) => clear(session, mode),
        }
    }
}

/// Whether `object` is a group object.
fn is_group(session: &Session, object: NodeId) -> bool {
    let graph = session.document().graph();
    graph
        .node(object)
        .is_some_and(|node| node.kind().id() == group_object::KIND.id)
}

/// Groups the selected objects, and selects the group.
fn group(session: &mut Session) -> Outcome {
    let objects: Vec<NodeId> = selected(session).collect();
    let grouped = session.run(n_!("Group"), |document| {
        let group = ops::group(document, &objects)?;
        let mut selection = document.selection().clone();
        selection.clear();
        selection.select(group);
        document.select(selection, n_!("Select"));
        Ok::<(), OpError>(())
    });
    match grouped {
        Ok(()) => Outcome::Done(None),
        Err(RunError::Failed(OpError::Cycle)) => Outcome::Refused(
            tr("Not grouped: the group would close a loop, lying under one of the objects or in what one shows.")
                .to_owned(),
        ),
        Err(error) => failed("grouped", &error),
    }
}

/// Ungroups the selected groups; their members are selected in their stead. Those shown or
/// referred to elsewhere, or whose children would lie in groups they place, stay, selected
/// still; says how many.
fn ungroup(session: &mut Session) -> Outcome {
    let groups: Vec<NodeId> = selected(session)
        .filter(|&object| is_group(session, object))
        .collect();
    let (mut used, mut looping) = (0_u64, 0_u64);
    let ungrouped = session.run(n_!("Ungroup"), |document| {
        let mut selection = document.selection().clone();
        for &group in &groups {
            let members = match ops::ungroup(document, group) {
                Ok(members) => members,
                Err(OpError::Shared) => {
                    used += 1;
                    continue;
                }
                Err(OpError::Cycle) => {
                    looping += 1;
                    continue;
                }
                Err(error) => return Err(error),
            };
            selection.deselect(group);
            // Its objects, as Select All would: not a layer of another kind, a hidden object.
            for member in members {
                if ops::selectable(document, member) {
                    selection.select(member);
                }
            }
        }
        // None ungrouped: no step.
        if used + looping == groups.len() as u64 {
            return Err(OpError::Shared);
        }
        document.select(selection, n_!("Select"));
        Ok(())
    });
    let kept = counted([
        (
            used,
            trn(
                "{count} group could not be ungrouped: instances, copies, patterns or nodes use it.",
                "{count} groups could not be ungrouped: instances, copies, patterns or nodes use them.",
                used,
            ),
        ),
        (
            looping,
            trn(
                "{count} group could not be ungrouped: an object would lie in a group that it places, which would close a loop.",
                "{count} groups could not be ungrouped: objects would lie in groups that they place, which would close a loop.",
                looping,
            ),
        ),
    ]);
    match ungrouped {
        Ok(()) => Outcome::Done(kept),
        Err(RunError::Failed(OpError::Shared)) => kept.map_or(Outcome::Nothing, Outcome::Refused),
        Err(error) => failed("ungrouped", &error),
    }
}

/// Parents the other selected objects to the active one; says which could not be.
fn parent(session: &mut Session) -> Outcome {
    let Some(active) = session.selection().active() else {
        return Outcome::Nothing;
    };
    let children: Vec<NodeId> = selected(session)
        .filter(|&object| object != active)
        .collect();
    let parented = session.run(n_!("Parent to Active"), |document| {
        let mut refused = 0_u64;
        for &child in &children {
            match ops::parent(document, child, active) {
                Ok(()) => {}
                Err(OpError::Cycle) => refused += 1,
                Err(error) => return Err(error),
            }
        }
        // None parented: no step.
        if refused == children.len() as u64 {
            return Err(OpError::Cycle);
        }
        Ok(refused)
    });
    let said = |count: u64| {
        let text = trn(
            "{count} object could not be parented to the active one: it would close a loop.",
            "{count} objects could not be parented to the active one: each would close a loop.",
            count,
        );
        fill(text, &[("count", &count)])
    };
    match parented {
        Ok(0) => Outcome::Done(None),
        Ok(refused) => Outcome::Done(Some(said(refused))),
        Err(RunError::Failed(OpError::Cycle)) => Outcome::Refused(said(children.len() as u64)),
        Err(error) => failed("parented", &error),
    }
}

/// Clears the parents of the selected objects that have one, in the way `mode` says. Those that
/// would lie in a group they place keep theirs; says how many.
fn clear(session: &mut Session, mode: ClearParent) -> Outcome {
    let graph = session.document().graph();
    let children: Vec<NodeId> = selected(session)
        .filter(|&object| transforms::parent(graph, object).is_some())
        .collect();
    let label = match mode {
        ClearParent::Clear => n_!("Clear Parent"),
        ClearParent::KeepTransform => n_!("Clear and Keep Transformation"),
        ClearParent::Inverse => n_!("Clear Parent Inverse"),
    };
    let mut looping = 0_u64;
    let cleared = session.run(label, |document| {
        for &child in &children {
            match ops::clear_parent(document, child, mode) {
                Ok(()) => {}
                Err(OpError::Cycle) => looping += 1,
                Err(error) => return Err(error),
            }
        }
        // None cleared: no step.
        if looping > 0 && looping == children.len() as u64 {
            return Err(OpError::Cycle);
        }
        Ok(())
    });
    let kept = counted([(
        looping,
        trn(
            "{count} object kept its parent: it would lie in a group that it places, which would close a loop.",
            "{count} objects kept their parents: each would lie in a group that it places, which would close a loop.",
            looping,
        ),
    )]);
    match cleared {
        Ok(()) => Outcome::Done(kept),
        Err(RunError::Failed(OpError::Cycle)) => kept.map_or(Outcome::Nothing, Outcome::Refused),
        Err(error) => failed("cleared of their parents", &error),
    }
}

/// Nothing changed: the objects could not be `what`, for `error`.
fn failed(what: &str, error: &impl core::fmt::Debug) -> Outcome {
    koebi_core::warn!("the objects could not be {what}: {error:?}");
    Outcome::Nothing
}

#[cfg(test)]
mod tests;
