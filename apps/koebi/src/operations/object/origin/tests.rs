use koebi_doc::ops::Shape;
use koebi_doc::{Document, Selection, Value, transforms};
use koebi_geom::{Point, Vector};

use super::*;
use crate::operations::{APPLICATION, find, run};

/// A square 10 wide on `stack`, its center at (`x`, `y`).
fn square(document: &mut Document, stack: NodeId, (x, y): (f64, f64)) -> NodeId {
    let shape = Shape::Rectangle(Vector::new(10.0, 10.0));
    let square = ops::add_shape(document, stack, shape).unwrap();
    ops::set_location(document, square, Vector::new(x, y)).unwrap();
    square
}

/// Selects `objects` alone, the last active.
fn select(session: &mut Session, objects: &[NodeId]) {
    let mut selection = Selection::default();
    for &object in objects {
        selection.select(object);
    }
    session.select(APPLICATION, selection).unwrap();
}

/// The label of the last step.
fn last_step(session: &Session) -> Option<&str> {
    session.document().undo_labels().last()
}

/// A session over two squares on a page, `a` scaled twice, with no step.
fn session() -> (Session, NodeId, NodeId) {
    let (mut document, page) = ops::new_document().unwrap();
    let a = square(&mut document, page.stack, (20.0, 20.0));
    let b = square(&mut document, page.stack, (60.0, 20.0));
    let scale = path_object::SCALE.index();
    ops::set_property(
        &mut document,
        a,
        scale,
        Value::Vector(Vector::new(2.0, 2.0)),
    )
    .unwrap();
    document.reset_history();
    (Session::new(document), a, b)
}

#[test]
fn set_origin_and_apply_run_over_the_selected_shapes_as_one_step_each() {
    let (mut session, a, b) = session();
    for operation in OPERATIONS {
        assert!(!operation.poll(&session), "{}", operation.action().id);
    }
    select(&mut session, &[a, b]);
    for operation in OPERATIONS {
        assert!(operation.poll(&session), "{}", operation.action().id);
    }
    // To the 2D cursor: both origins there, the squares where they were.
    let cursor = Point::new(40.0, 50.0);
    session.context_mut().cursor.position = cursor;
    let steps = session.document().undo_labels().count();
    assert_eq!(
        run(ORIGIN_TO_CURSOR.id, &mut session),
        Some(Outcome::Done(None))
    );
    assert_eq!(session.document().undo_labels().count(), steps + 1);
    assert_eq!(last_step(&session), Some("Origin to 2D Cursor"));
    for object in [a, b] {
        let origin = transforms::world(session.document().graph(), object) * Point::ORIGIN;
        assert!((origin - cursor).length() < 1e-9);
    }
    // Back to their geometry, then their scales applied.
    assert_eq!(
        run(ORIGIN_TO_GEOMETRY.id, &mut session),
        Some(Outcome::Done(None))
    );
    assert_eq!(run(APPLY_SCALE.id, &mut session), Some(Outcome::Done(None)));
    assert_eq!(last_step(&session), Some("Apply Scale"));
    let local = transforms::local(session.document().graph(), a).unwrap();
    assert_eq!(local.scale, Vector::new(1.0, 1.0));
    assert_eq!(local.location, Vector::new(20.0, 20.0));
}

#[test]
fn an_object_a_scale_of_zero_flattens_is_left_and_said() {
    let (mut session, a, b) = session();
    let scale = path_object::SCALE.index();
    session
        .run("Flatten", |document| {
            ops::set_property(document, b, scale, Value::Vector(Vector::new(0.0, 1.0)))
        })
        .unwrap();
    select(&mut session, &[a, b]);
    let said = "1 object was left as it was: a scale of zero flattens it.".to_owned();
    assert_eq!(
        run(APPLY_LOCATION.id, &mut session),
        Some(Outcome::Done(Some(said)))
    );
    // The other applied.
    let local = transforms::local(session.document().graph(), a).unwrap();
    assert_eq!(local.location, Vector::ZERO);
}

#[test]
fn only_object_mode_with_a_shape_or_a_group_selected_sets_origins() {
    let (mut session, a, _) = session();
    select(&mut session, &[a]);
    session.set_mode(Mode::Edit).unwrap();
    for operation in OPERATIONS {
        assert!(!operation.poll(&session), "{}", operation.action().id);
    }
    // An instance holds nothing of its own to bake.
    session.set_mode(Mode::Object).unwrap();
    let instance = session
        .run("Duplicate", |document| {
            ops::duplicate_linked(document, &[a], Vector::new(0.0, 30.0))
        })
        .unwrap()[0]
        .copy;
    select(&mut session, &[instance]);
    assert!(!find(APPLY_ALL.id).unwrap().poll(&session));
}
