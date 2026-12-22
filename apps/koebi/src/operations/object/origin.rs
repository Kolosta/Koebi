//! Origins and transforms baked into what objects hold, by Blender's rules ([ADR 0028]): each
//! runs over the selected path objects and groups, in one undo step, and each object looks the
//! same after, but for Geometry to Origin, which moves it.
//!
//! - **Set Origin** (its menu, in the canvas's context menu; no key by default) moves the
//!   origins of the selected objects to the center of their geometry, or to the 2D cursor, the
//!   objects and their children staying where they lie; or moves their geometry onto their
//!   origins, their children staying ([`ops::set_origin`]).
//! - **Apply** (Ctrl+A opens its menu) bakes the location, the rotation, the scale or the
//!   whole transform of the selected objects into what they hold and resets it
//!   ([`ops::apply_transform`]): paths and shapes take it exactly where they can, strokes in
//!   document units stay as thick.
//!
//! An object a scale of zero flattens is left as it was, and the Info editor says how many.
//!
//! [ADR 0028]: https://github.com/Kolosta/Koebi/blob/develop/docs/adr/0028-document-node-graph.md

use koebi_core::input::Key;
use koebi_doc::kinds::{group_object, path_object};
use koebi_doc::ops::{self, Apply, OpError, SetOrigin};
use koebi_doc::{Mode, NodeId, Session};
use koebi_i18n::{fill, n_, trn};
use koebi_input::{ActionDef, Shortcut};

use super::super::{Menu, Operation, Outcome};
use super::{action, selected};

/// Moves the origins of the selected objects to the center of their geometry.
pub(crate) static ORIGIN_TO_GEOMETRY: ActionDef = action(
    "object.origin-to-geometry",
    n_!("Origin to Geometry"),
    n_!(
        "Moves the origins of the selected objects to the center of their geometry; they stay where they are."
    ),
    &[],
);

/// Moves the geometry of the selected objects onto their origins.
pub(crate) static GEOMETRY_TO_ORIGIN: ActionDef = action(
    "object.geometry-to-origin",
    n_!("Geometry to Origin"),
    n_!(
        "Moves the geometry of the selected objects onto their origins, the center of each there; their children stay."
    ),
    &[],
);

/// Moves the origins of the selected objects to the 2D cursor.
pub(crate) static ORIGIN_TO_CURSOR: ActionDef = action(
    "object.origin-to-cursor",
    n_!("Origin to 2D Cursor"),
    n_!("Moves the origins of the selected objects to the 2D cursor; they stay where they are."),
    &[],
);

/// Opens the *Set Origin* menu.
pub(crate) static SET_ORIGIN_MENU: ActionDef = action(
    "object.set-origin-menu",
    n_!("Set Origin Menu"),
    n_!("Opens the menu of the ways to set the origins of the selected objects."),
    &[],
);

/// Bakes the locations of the selected objects.
pub(crate) static APPLY_LOCATION: ActionDef = action(
    "object.apply-location",
    n_!("Apply Location"),
    n_!(
        "Bakes the locations of the selected objects into what they hold: their origins go to the world's, and they stay where they are."
    ),
    &[],
);

/// Bakes the rotations of the selected objects.
pub(crate) static APPLY_ROTATION: ActionDef = action(
    "object.apply-rotation",
    n_!("Apply Rotation"),
    n_!("Bakes the rotations of the selected objects into what they hold; they look the same."),
    &[],
);

/// Bakes the scales of the selected objects.
pub(crate) static APPLY_SCALE: ActionDef = action(
    "object.apply-scale",
    n_!("Apply Scale"),
    n_!(
        "Bakes the scales of the selected objects into what they hold, their strokes as thick; they look the same."
    ),
    &[],
);

/// Bakes the whole transforms of the selected objects.
pub(crate) static APPLY_ALL: ActionDef = action(
    "object.apply-all",
    n_!("Apply All Transforms"),
    n_!(
        "Bakes the locations, rotations and scales of the selected objects into what they hold; they look the same."
    ),
    &[],
);

/// Opens the *Apply* menu.
pub(crate) static APPLY_MENU: ActionDef = action(
    "object.apply-menu",
    n_!("Apply Menu"),
    n_!("Opens the menu of what to bake of the selected objects' transforms into what they hold."),
    &[Shortcut::key(Key::A).primary()],
);

/// The *Set Origin* menu of the canvas's context menu.
pub(crate) static SET_ORIGIN: Menu = Menu {
    title: n_!("Set Origin"),
    items: &[
        Some(&ORIGIN_TO_GEOMETRY),
        Some(&GEOMETRY_TO_ORIGIN),
        Some(&ORIGIN_TO_CURSOR),
    ],
};

/// The *Apply* menu, which Ctrl+A opens.
pub(crate) static APPLY: Menu = Menu {
    title: n_!("Apply"),
    items: &[
        Some(&APPLY_LOCATION),
        Some(&APPLY_ROTATION),
        Some(&APPLY_SCALE),
        None,
        Some(&APPLY_ALL),
    ],
};

/// An operation on origins and applied transforms: its action, and what it does.
#[derive(Debug)]
pub(crate) struct OriginChange {
    action: &'static ActionDef,
    change: Change,
}

/// What an operation on origins and applied transforms does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Change {
    /// The origins to the geometry's centers.
    ToGeometry,
    /// The geometry onto the origins.
    GeometryToOrigin,
    /// The origins to the 2D cursor.
    ToCursor,
    /// A part of the transforms baked.
    Apply(Apply),
}

/// The operations on origins and applied transforms.
pub(crate) static OPERATIONS: [&dyn Operation; 7] = [
    &OriginChange {
        action: &ORIGIN_TO_GEOMETRY,
        change: Change::ToGeometry,
    },
    &OriginChange {
        action: &GEOMETRY_TO_ORIGIN,
        change: Change::GeometryToOrigin,
    },
    &OriginChange {
        action: &ORIGIN_TO_CURSOR,
        change: Change::ToCursor,
    },
    &OriginChange {
        action: &APPLY_LOCATION,
        change: Change::Apply(Apply::Location),
    },
    &OriginChange {
        action: &APPLY_ROTATION,
        change: Change::Apply(Apply::Rotation),
    },
    &OriginChange {
        action: &APPLY_SCALE,
        change: Change::Apply(Apply::Scale),
    },
    &OriginChange {
        action: &APPLY_ALL,
        change: Change::Apply(Apply::All),
    },
];

impl Operation for OriginChange {
    fn action(&self) -> &'static ActionDef {
        self.action
    }

    fn poll(&self, session: &Session) -> bool {
        session.owner().is_none()
            && session.mode() == Mode::Object
            && selected(session).any(|object| holds(session, object))
    }

    fn run(&self, session: &mut Session) -> Outcome {
        let objects: Vec<NodeId> = selected(session)
            .filter(|&object| holds(session, object))
            .collect();
        let cursor = session.context().cursor.position;
        let change = self.change;
        let changed = session.run(self.action.label, |document| {
            let mut flat = 0_u64;
            for &object in &objects {
                let done = match change {
                    Change::ToGeometry => ops::set_origin(document, object, SetOrigin::ToGeometry),
                    Change::GeometryToOrigin => {
                        ops::set_origin(document, object, SetOrigin::GeometryToOrigin)
                    }
                    Change::ToCursor => {
                        ops::set_origin(document, object, SetOrigin::ToPoint(cursor))
                    }
                    Change::Apply(what) => ops::apply_transform(document, object, what),
                };
                match done {
                    Ok(()) => {}
                    // Nothing changed of it: the others still are.
                    Err(OpError::Degenerate) => flat += 1,
                    Err(error) => return Err(error),
                }
            }
            Ok(flat)
        });
        match changed {
            Ok(0) => Outcome::Done(None),
            Ok(flat) => {
                let text = trn(
                    "{count} object was left as it was: a scale of zero flattens it.",
                    "{count} objects were left as they were: a scale of zero flattens them.",
                    flat,
                );
                Outcome::Done(Some(fill(text, &[("count", &flat)])))
            }
            Err(error) => {
                koebi_core::warn!("the objects' origins or transforms did not change: {error:?}");
                Outcome::Nothing
            }
        }
    }
}

/// Whether `object` holds what its transform can be baked into: a path object's geometry, a
/// group's members.
fn holds(session: &Session, object: NodeId) -> bool {
    session.document().graph().node(object).is_some_and(|node| {
        let kind = node.kind().id();
        kind == path_object::KIND.id || kind == group_object::KIND.id
    })
}

#[cfg(test)]
mod tests;
