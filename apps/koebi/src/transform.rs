//! Moving objects in a gesture (ADR 0032): the Select tool's click-drag now, G with its
//! constraints and typed values next (#301).
//!
//! A [`Translate`] opens its owner's gesture over the selected objects that no selected
//! object carries already (a child moves with its selected parent, a member with its selected
//! group). Each update sets every object's location from where it was when the gesture began,
//! so that the motion never drifts; the session's document shows each update in every editor.
//! Committed, the move is one undo step; cancelled, every object is back exactly.

use koebi_doc::session::Owner;
use koebi_doc::transforms;
use koebi_doc::{NodeId, Session, ops};
use koebi_geom::{Affine, Vector};

/// A move in progress.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Translate {
    owner: Owner,
    /// Each object moved, its location when the gesture began, and what turns a motion in the
    /// world into a motion of its location.
    objects: Vec<(NodeId, Vector, Affine)>,
}

impl Translate {
    /// Opens `owner`'s gesture moving the selection, named `label`. `None` when nothing selected
    /// can move, or another editor's gesture is in progress.
    pub(crate) fn begin(session: &mut Session, owner: Owner, label: &str) -> Option<Self> {
        let graph = session.document().graph();
        let selection = session.selection();
        let objects: Vec<(NodeId, Vector, Affine)> = selection
            .objects()
            .iter()
            .copied()
            // A child or a member moves with its selected parent or group.
            .filter(|&object| {
                transforms::ancestors(graph, object).all(|above| !selection.contains(above))
            })
            .filter_map(|object| {
                let location = transforms::local(graph, object)?.location;
                let map = transforms::world_to_location(graph, object)?;
                Some((object, location, map))
            })
            .collect();
        if objects.is_empty() {
            return None;
        }
        session.begin(owner, label).ok()?;
        Some(Self { owner, objects })
    }

    /// Moves every object by `motion` in the world from where it was when the gesture began.
    pub(crate) fn update(&self, session: &mut Session, motion: Vector) {
        let Some(document) = session.gesture(self.owner) else {
            return;
        };
        for &(object, from, map) in &self.objects {
            if let Err(error) = ops::set_location(document, object, from + map.apply_vector(motion))
            {
                koebi_core::warn!("an object could not move: {error:?}");
            }
        }
    }

    /// Ends the move as one undo step.
    pub(crate) fn commit(self, session: &mut Session) {
        session.commit(self.owner);
    }

    /// Ends the move by putting every object back.
    pub(crate) fn cancel(self, session: &mut Session) {
        session.cancel(self.owner);
    }
}

#[cfg(test)]
mod tests {
    use koebi_doc::ops::Shape;
    use koebi_doc::{Selection, Value};
    use koebi_geom::Point;

    use super::*;

    const OWNER: Owner = Owner(7);

    /// A session with a parent, its child and a third object, nothing to undo.
    fn session() -> (Session, NodeId, NodeId, NodeId) {
        let (mut document, page) = ops::new_document().unwrap();
        let square = Shape::Rectangle(Vector::new(10.0, 10.0));
        let parent = ops::add_shape(&mut document, page.stack, square.clone()).unwrap();
        let child = ops::add_shape(&mut document, page.stack, square.clone()).unwrap();
        let other = ops::add_shape(&mut document, page.stack, square).unwrap();
        let scale = koebi_doc::kinds::path_object::SCALE.index();
        ops::set_property(
            &mut document,
            parent,
            scale,
            Value::Vector(Vector::new(2.0, 2.0)),
        )
        .unwrap();
        ops::parent(&mut document, child, parent).unwrap();
        document.reset_history();
        (Session::new(document), parent, child, other)
    }

    fn origin(session: &Session, object: NodeId) -> Point {
        transforms::world(session.document().graph(), object) * Point::ORIGIN
    }

    #[test]
    fn a_move_follows_the_motion_from_its_start_and_is_one_step() {
        let (mut session, parent, child, other) = session();
        let mut selection = Selection::default();
        for object in [parent, child, other] {
            selection.select(object);
        }
        session.select(OWNER, selection).unwrap();
        let before = [parent, child, other].map(|object| origin(&session, object));
        let moving = Translate::begin(&mut session, OWNER, "Move").expect("something moves");
        // The child moves with its parent: it is not moved twice.
        assert_eq!(moving.objects.len(), 2);
        for step in [
            Vector::new(5.0, 0.0),
            Vector::new(12.0, -3.0),
            Vector::new(20.0, 8.0),
        ] {
            moving.update(&mut session, step);
        }
        let motion = Vector::new(20.0, 8.0);
        for (object, start) in [parent, child, other].into_iter().zip(before) {
            let moved = origin(&session, object) - start;
            assert!((moved - motion).length() < 1e-9, "{object:?}");
        }
        moving.commit(&mut session);
        assert_eq!(
            session.document().undo_labels().collect::<Vec<_>>(),
            ["Select", "Move"]
        );
    }

    #[test]
    fn a_cancelled_move_puts_everything_back() {
        let (mut session, parent, _, other) = session();
        let mut selection = Selection::default();
        selection.select(other);
        selection.select(parent);
        session.select(OWNER, selection).unwrap();
        let before = session.document().content().0.clone();
        let moving = Translate::begin(&mut session, OWNER, "Move").unwrap();
        moving.update(&mut session, Vector::new(30.0, 30.0));
        moving.cancel(&mut session);
        assert_eq!(session.document().content().0, &before);
        assert_eq!(session.owner(), None);
        // Nothing selected: nothing to move, no gesture.
        let mut selection = session.selection().clone();
        selection.clear();
        session.select(OWNER, selection).unwrap();
        assert!(Translate::begin(&mut session, OWNER, "Move").is_none());
        assert_eq!(session.owner(), None);
    }
}
