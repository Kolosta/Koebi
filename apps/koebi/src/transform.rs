//! Transforming objects in a gesture (ADR 0032): the Select tool's click-drag, and G, R and S
//! over a Viewport's canvas.
//!
//! A [`Gesture`] opens its owner's transaction over the selected objects that no selected
//! object carries already (a child moves with its selected parent, a member with its selected
//! group). Each update applies a [`Change`] in the world to every object from where it was when
//! the gesture began, so that nothing drifts; the session's document shows each update in every
//! editor. Committed, the gesture is one undo step; cancelled, every object is back exactly.
//!
//! - **Moves** set locations alone, exactly.
//! - **Rotations and scales** turn and scale each object's world placement about the pivot (the
//!   session's pivot point, or each object's own origin), scales along the axes of the
//!   session's orientation; the new placement is brought back into each object's space and
//!   held as its location, rotation and scale. A non-uniform scale of a turned object through
//!   a parent would shear: the shear is left out, as Blender does.

use koebi_doc::session::{Orientation, Owner, Pivot};
use koebi_doc::transforms;
use koebi_doc::{NodeId, Session, ops};
use koebi_geom::{Affine, Point, Transform, Vector};

/// What a gesture does, in the world, from where the objects were when it began.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Change {
    /// A move by this vector.
    Move(Vector),
    /// A turn by this angle (radians, from x toward y) about the pivot.
    Rotate(f64),
    /// A scale by these factors along the orientation's axes, about the pivot.
    Scale(Vector),
}

/// About what a gesture turns and scales.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Center {
    /// This point of the world.
    Point(Point),
    /// Each object's own origin.
    Individual,
}

/// An object a gesture holds: where it was, and what brings the world into its space.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Held {
    object: NodeId,
    /// Its location, rotation and scale when the gesture began.
    local: Transform,
    /// Its world placement then.
    world: Affine,
    /// The inverse of its space and parent inverse: the world into its local values.
    to_local: Affine,
    /// The linear part of `to_local`: a motion in the world into a motion of its location.
    to_location: Affine,
}

/// A transform in progress.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Gesture {
    owner: Owner,
    objects: Vec<Held>,
    center: Center,
    /// The median of the objects' origins: where the guides of individual origins start.
    median: Point,
    /// The active object's origin, when it is selected.
    active: Option<Point>,
    /// The orientation's axes, as a rotation: its first column is x, its second y.
    basis: Affine,
}

impl Gesture {
    /// Opens `owner`'s gesture named `label` over the selection, about the session's pivot
    /// point in the session's orientation; `bounds` is the center of the selection's bounds,
    /// when known. `None` when nothing selected can move, or another editor's gesture is in
    /// progress.
    pub(crate) fn begin(
        session: &mut Session,
        owner: Owner,
        label: &str,
        bounds: Option<Point>,
    ) -> Option<Self> {
        let objects = held(session);
        let median = median_of(&objects)?;
        let graph = session.document().graph();
        let selection = session.selection();
        let context = session.context();
        let active = selection.active().and_then(|active| {
            graph.node(active)?;
            Some(transforms::world(graph, active))
        });
        let center = match context.pivot {
            Pivot::MedianPoint => Center::Point(median),
            Pivot::BoundingBoxCenter => Center::Point(bounds.unwrap_or(median)),
            Pivot::Cursor => Center::Point(context.cursor.position),
            Pivot::IndividualOrigins => Center::Individual,
            Pivot::ActiveElement => {
                Center::Point(active.map_or(median, |world| world * Point::ORIGIN))
            }
        };
        let turn = |affine: Affine| Affine::rotate(affine.decompose().transform.rotation);
        let basis = match context.orientation {
            Orientation::Global | Orientation::View => Affine::IDENTITY,
            Orientation::Local => active.map_or(Affine::IDENTITY, turn),
            Orientation::Cursor => Affine::rotate(context.cursor.rotation),
            Orientation::Parent => selection
                .active()
                .and_then(|active| transforms::parent(graph, active))
                .map_or(Affine::IDENTITY, |parent| {
                    turn(transforms::world(graph, parent))
                }),
        };
        session.begin(owner, label).ok()?;
        Some(Self {
            owner,
            objects,
            center,
            median,
            active: active.map(|world| world * Point::ORIGIN),
            basis,
        })
    }

    /// The pivot, when the gesture turns and scales about one point.
    #[cfg(test)]
    pub(crate) const fn pivot(&self) -> Option<Point> {
        match self.center {
            Center::Point(point) => Some(point),
            Center::Individual => None,
        }
    }

    /// Where the gesture's guides start: the pivot, or the median of the origins when each
    /// object turns about its own.
    pub(crate) const fn reference(&self) -> Point {
        match self.center {
            Center::Point(point) => point,
            Center::Individual => self.median,
        }
    }

    /// The median of the objects' origins.
    pub(crate) const fn median(&self) -> Point {
        self.median
    }

    /// The active object's origin, when it is selected.
    pub(crate) const fn active(&self) -> Option<Point> {
        self.active
    }

    /// Whether `object` moves with the gesture: it is held, or lies under one held.
    pub(crate) fn moves(&self, graph: &koebi_doc::Graph, object: NodeId) -> bool {
        let held = |id: NodeId| self.objects.iter().any(|held| held.object == id);
        held(object) || transforms::ancestors(graph, object).any(held)
    }

    /// The orientation's axis `index` (0 for x, 1 for y), a unit vector in the world.
    pub(crate) fn axis(&self, index: usize) -> Vector {
        self.basis.apply_vector(if index == 0 {
            Vector::new(1.0, 0.0)
        } else {
            Vector::new(0.0, 1.0)
        })
    }

    /// Applies `change` to every object from where it was when the gesture began.
    pub(crate) fn update(&self, session: &mut Session, change: Change) {
        let Some(document) = session.gesture(self.owner) else {
            return;
        };
        for held in &self.objects {
            let result = match change {
                Change::Move(motion) => ops::set_location(
                    document,
                    held.object,
                    held.local.location + held.to_location.apply_vector(motion),
                ),
                Change::Rotate(_) | Change::Scale(_) => {
                    let pivot = match self.center {
                        Center::Point(point) => point,
                        Center::Individual => held.world * Point::ORIGIN,
                    };
                    let linear = match change {
                        Change::Rotate(angle) => Affine::rotate(angle),
                        Change::Scale(factors) => {
                            let inverse = self.basis.inverse().unwrap_or(Affine::IDENTITY);
                            self.basis
                                * Affine::new([factors.x, 0.0, 0.0, factors.y, 0.0, 0.0])
                                * inverse
                        }
                        Change::Move(_) => Affine::IDENTITY,
                    };
                    let about = Affine::translate(pivot - Point::ORIGIN)
                        * linear
                        * Affine::translate(Point::ORIGIN - pivot);
                    let local = (held.to_local * about * held.world).decompose().transform;
                    ops::set_transform(document, held.object, local)
                }
            };
            if let Err(error) = result {
                koebi_core::warn!("an object could not be transformed: {error:?}");
            }
        }
    }

    /// Ends the gesture as one undo step.
    pub(crate) fn commit(&self, session: &mut Session) {
        session.commit(self.owner);
    }

    /// Ends the gesture by putting every object back.
    pub(crate) fn cancel(&self, session: &mut Session) {
        session.cancel(self.owner);
    }
}

/// The selected objects that no selected object carries (a child moves with its selected
/// parent, a member with its selected group), as they are.
fn held(session: &Session) -> Vec<Held> {
    let graph = session.document().graph();
    let selection = session.selection();
    selection
        .objects()
        .iter()
        .copied()
        .filter(|&object| {
            transforms::ancestors(graph, object).all(|above| !selection.contains(above))
        })
        .filter_map(|object| {
            let local = transforms::local(graph, object)?;
            let around =
                transforms::space(graph, object) * transforms::parent_inverse(graph, object);
            let to_local = around.inverse()?;
            let [a, b, c, d, _, _] = to_local.coefficients;
            Some(Held {
                object,
                local,
                world: transforms::world(graph, object),
                to_local,
                to_location: Affine::new([a, b, c, d, 0.0, 0.0]),
            })
        })
        .collect()
}

/// The median of the origins of `objects`; `None` without any.
fn median_of(objects: &[Held]) -> Option<Point> {
    if objects.is_empty() {
        return None;
    }
    #[allow(clippy::cast_precision_loss, reason = "a selection's size")]
    let count = objects.len() as f64;
    let sum = objects.iter().fold(Vector::ZERO, |sum, held| {
        sum + ((held.world * Point::ORIGIN) - Point::ORIGIN)
    });
    Some(Point::ORIGIN + sum * (1.0 / count))
}

/// The median of the origins of the selected objects that move together (see [`Gesture`]);
/// `None` when nothing selected moves.
pub(crate) fn median(session: &Session) -> Option<Point> {
    median_of(&held(session))
}

/// Moves the selected objects that move together (see [`Gesture`]) so that each origin lands
/// where `to` takes it in the world, as one undo step named `label`: the snap pie's moves of
/// the selection. False when nothing selected moves, or a gesture is in progress.
pub(crate) fn place_each(session: &mut Session, label: &str, to: &dyn Fn(Point) -> Point) -> bool {
    let objects = held(session);
    if objects.is_empty() {
        return false;
    }
    session
        .run(label, |document| {
            objects.iter().try_for_each(|held| {
                let origin = held.world * Point::ORIGIN;
                let motion = to(origin) - origin;
                ops::set_location(
                    document,
                    held.object,
                    held.local.location + held.to_location.apply_vector(motion),
                )
            })
        })
        .is_ok()
}

/// Does `change` again in place of the last step, as `owner`'s gesture named `label` with the
/// selection's bounds centered at `bounds` then: the redo panel's adjustment. False when there
/// is nothing to undo, or nothing selected moves.
pub(crate) fn redo(
    session: &mut Session,
    owner: Owner,
    label: &str,
    bounds: Option<Point>,
    change: Change,
) -> bool {
    if session.undo() != Ok(true) {
        return false;
    }
    let Some(gesture) = Gesture::begin(session, owner, label, bounds) else {
        return false;
    };
    gesture.update(session, change);
    gesture.commit(session);
    true
}

#[cfg(test)]
mod tests {
    use koebi_doc::ops::Shape;
    use koebi_doc::{Selection, Value};

    use super::*;

    const OWNER: Owner = Owner(7);

    /// A session with a parent at the origin (scaled twice), its child, and a third object at
    /// (100, 50); nothing to undo.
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
        ops::set_location(&mut document, child, Vector::new(30.0, 10.0)).unwrap();
        ops::set_location(&mut document, other, Vector::new(100.0, 50.0)).unwrap();
        ops::parent(&mut document, child, parent).unwrap();
        document.reset_history();
        (Session::new(document), parent, child, other)
    }

    fn select(session: &mut Session, objects: &[NodeId]) {
        let mut selection = Selection::default();
        for &object in objects {
            selection.select(object);
        }
        session.select(OWNER, selection).unwrap();
    }

    fn origin(session: &Session, object: NodeId) -> Point {
        transforms::world(session.document().graph(), object) * Point::ORIGIN
    }

    fn near(a: Point, b: Point) -> bool {
        (a - b).length() < 1e-9
    }

    #[test]
    fn a_move_follows_the_motion_from_its_start_and_is_one_step() {
        let (mut session, parent, child, other) = session();
        select(&mut session, &[parent, child, other]);
        let before = [parent, child, other].map(|object| origin(&session, object));
        let moving = Gesture::begin(&mut session, OWNER, "Move", None).expect("something moves");
        // The child moves with its parent: it is not moved twice.
        assert_eq!(moving.objects.len(), 2);
        for step in [
            Vector::new(5.0, 0.0),
            Vector::new(12.0, -3.0),
            Vector::new(20.0, 8.0),
        ] {
            moving.update(&mut session, Change::Move(step));
        }
        for (object, start) in [parent, child, other].into_iter().zip(before) {
            assert!(near(
                origin(&session, object),
                start + Vector::new(20.0, 8.0)
            ));
        }
        moving.commit(&mut session);
        assert_eq!(
            session.document().undo_labels().collect::<Vec<_>>(),
            ["Select", "Move"]
        );
    }

    #[test]
    fn rotations_and_scales_turn_about_the_pivot_or_each_origin() {
        let (mut session, parent, child, other) = session();
        // At (0, 0) and (100, 50): their median point is (50, 25).
        select(&mut session, &[parent, other]);
        let child_before = origin(&session, child);
        let turning = Gesture::begin(&mut session, OWNER, "Rotate", None).unwrap();
        assert_eq!(turning.pivot(), Some(Point::new(50.0, 25.0)));
        turning.update(&mut session, Change::Rotate(core::f64::consts::PI));
        // A half turn swaps them about the median, and turns each; the child turns with its
        // parent.
        assert!(near(origin(&session, parent), Point::new(100.0, 50.0)));
        assert!(near(origin(&session, other), Point::ORIGIN));
        let local = transforms::local(session.document().graph(), other).unwrap();
        assert!((local.rotation.abs() - core::f64::consts::PI).abs() < 1e-9);
        let turned = Point::new(100.0 - child_before.x, 50.0 - child_before.y);
        assert!(near(origin(&session, child), turned));
        turning.cancel(&mut session);
        assert!(near(origin(&session, other), Point::new(100.0, 50.0)));
        // Scaled about each origin: they stay, and grow.
        session.context_mut().pivot = Pivot::IndividualOrigins;
        let scaling = Gesture::begin(&mut session, OWNER, "Scale", None).unwrap();
        assert_eq!(scaling.pivot(), None);
        scaling.update(&mut session, Change::Scale(Vector::new(3.0, 0.5)));
        assert!(near(origin(&session, other), Point::new(100.0, 50.0)));
        let local = transforms::local(session.document().graph(), other).unwrap();
        assert!((local.scale - Vector::new(3.0, 0.5)).length() < 1e-9);
        scaling.cancel(&mut session);
        // About the 2D cursor, along its axes: the cursor's x is the world's y.
        select(&mut session, &[other]);
        let context = session.context_mut();
        context.pivot = Pivot::Cursor;
        context.cursor.position = Point::new(100.0, 0.0);
        context.orientation = Orientation::Cursor;
        context.cursor.rotation = core::f64::consts::FRAC_PI_2;
        let along = Gesture::begin(&mut session, OWNER, "Scale", None).unwrap();
        assert!((along.axis(0) - Vector::new(0.0, 1.0)).length() < 1e-9);
        along.update(&mut session, Change::Scale(Vector::new(2.0, 1.0)));
        assert!(near(origin(&session, other), Point::new(100.0, 100.0)));
        along.cancel(&mut session);
    }

    #[test]
    fn a_redo_does_the_change_again_in_place_of_the_last_step() {
        let (mut session, _, _, other) = session();
        select(&mut session, &[other]);
        let moving = Gesture::begin(&mut session, OWNER, "Move", None).unwrap();
        moving.update(&mut session, Change::Move(Vector::new(5.0, 5.0)));
        moving.commit(&mut session);
        assert!(redo(
            &mut session,
            OWNER,
            "Move",
            None,
            Change::Move(Vector::new(-10.0, 0.0))
        ));
        assert!(near(origin(&session, other), Point::new(90.0, 50.0)));
        // Still one step after the selection.
        assert_eq!(
            session.document().undo_labels().collect::<Vec<_>>(),
            ["Select", "Move"]
        );
        // Nothing to undo: nothing redone.
        let (mut fresh, _, _, _) = tests::session();
        assert!(!redo(
            &mut fresh,
            OWNER,
            "Move",
            None,
            Change::Move(Vector::ZERO)
        ));
    }

    #[test]
    fn a_cancelled_gesture_puts_everything_back_and_nothing_selected_opens_none() {
        let (mut session, parent, _, other) = session();
        select(&mut session, &[other, parent]);
        let before = session.document().content().0.clone();
        let moving = Gesture::begin(&mut session, OWNER, "Move", None).unwrap();
        moving.update(&mut session, Change::Move(Vector::new(30.0, 30.0)));
        moving.cancel(&mut session);
        assert_eq!(session.document().content().0, &before);
        assert_eq!(session.owner(), None);
        select(&mut session, &[]);
        assert!(Gesture::begin(&mut session, OWNER, "Move", None).is_none());
        assert_eq!(session.owner(), None);
    }
}
