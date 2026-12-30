use koebi_doc::kinds::{array, boolean, float, offset, rotate_geometry, stroke};
use koebi_doc::ops::Shape;
use koebi_doc::{Document, EnumKind, Selection, SocketRef, Value, transforms};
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
fn what_could_not_follow_is_said_and_a_selection_left_whole_is_warned_of() {
    let (mut session, a, b) = session();
    let scale = path_object::SCALE.index();
    session
        .run("Prepare", |document| {
            // An instance of `a`: applying its scale would change it.
            ops::duplicate_linked(document, &[a], Vector::new(0.0, 30.0))?;
            // A stroke `b` shares with `a`: it cannot follow `b`'s scale.
            let shared = ops::add_stroke(document, a)?;
            let out = SocketRef::new(shared, stroke::PAINT.index());
            document.link(out, SocketRef::new(b, path_object::PAINTS.index()))?;
            let twice = Value::Vector(Vector::new(2.0, 2.0));
            ops::set_property(document, b, scale, twice)
        })
        .unwrap();
    select(&mut session, &[a]);
    let shared = "1 object was left as it was: other objects show it, through instances, \
        patterns or their geometry, and would change.";
    assert_eq!(
        run(APPLY_SCALE.id, &mut session),
        Some(Outcome::Refused(shared.to_owned()))
    );
    select(&mut session, &[a, b]);
    let changed = "1 object's strokes or fills changed: others share them, links drive them, \
        or they are laid out anew.";
    assert_eq!(
        run(APPLY_SCALE.id, &mut session),
        Some(Outcome::Done(Some(format!("{shared} {changed}"))))
    );
    let local = transforms::local(session.document().graph(), b).unwrap();
    assert_eq!(local.scale, Vector::new(1.0, 1.0));
    // Links drive its rotation: left as it was.
    session
        .run("Drive", |document| {
            let number = document.add_node(float::KIND)?;
            let rotation = SocketRef::new(b, path_object::ROTATION.index());
            document.link(SocketRef::new(number, 0), rotation)
        })
        .unwrap();
    select(&mut session, &[b]);
    let driven = "1 object was left as it was: links drive its transform or its modifiers.";
    assert_eq!(
        run(APPLY_ROTATION.id, &mut session),
        Some(Outcome::Refused(driven.to_owned()))
    );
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

#[test]
fn an_offset_applied_under_a_stretch_is_told() {
    // Baked at the source of a chain the Boolean reads in the object's space, the Offset takes
    // the mean scale: no distance grows the stretched square as the stretch of the grown one.
    let (mut document, page) = ops::new_document().unwrap();
    let host = square(&mut document, page.stack, (20.0, 20.0));
    let cutter = square(&mut document, page.stack, (25.0, 20.0));
    ops::add_modifier(&mut document, host, offset::KIND).unwrap();
    let cut = ops::add_modifier(&mut document, host, boolean::KIND).unwrap();
    ops::set_operand(&mut document, cut, Some(cutter)).unwrap();
    let stretch = Value::Vector(Vector::new(2.0, 1.0));
    ops::set_property(&mut document, host, path_object::SCALE.index(), stretch).unwrap();
    document.reset_history();
    let mut session = Session::new(document);
    select(&mut session, &[host]);
    let told = "1 object's offsets changed: no distance grows a stretched or skewed shape alike.";
    assert_eq!(
        run(APPLY_SCALE.id, &mut session),
        Some(Outcome::Done(Some(told.to_owned())))
    );
    let local = transforms::local(session.document().graph(), host).unwrap();
    assert_eq!(local.scale, Vector::new(1.0, 1.0));
}

#[test]
fn an_object_whose_rotate_cannot_follow_a_stretch_is_left_and_told() {
    // Beside a Boolean reading the object's space, a turn of what a stretch made is no turn.
    let (mut document, page) = ops::new_document().unwrap();
    let host = square(&mut document, page.stack, (20.0, 20.0));
    let cutter = square(&mut document, page.stack, (25.0, 20.0));
    let turned = ops::add_modifier(&mut document, host, rotate_geometry::KIND).unwrap();
    let angle = rotate_geometry::ANGLE.index();
    ops::set_property(&mut document, turned, angle, Value::Float(0.5)).unwrap();
    let cut = ops::add_modifier(&mut document, host, boolean::KIND).unwrap();
    ops::set_operand(&mut document, cut, Some(cutter)).unwrap();
    let stretch = Value::Vector(Vector::new(2.0, 1.0));
    ops::set_property(&mut document, host, path_object::SCALE.index(), stretch).unwrap();
    document.reset_history();
    let mut session = Session::new(document);
    select(&mut session, &[host]);
    let told = "1 object was left as it was: its Rotate or Scale modifiers cannot do the same \
        to a stretched or turned shape.";
    assert_eq!(
        run(APPLY_SCALE.id, &mut session),
        Some(Outcome::Refused(told.to_owned()))
    );
    let local = transforms::local(session.document().graph(), host).unwrap();
    assert_eq!(local.scale, Vector::new(2.0, 1.0));
    // No step after the one that selected it.
    assert_eq!(last_step(&session), Some("Select"));
}

#[test]
fn copies_an_array_cannot_keep_in_place_are_told() {
    // Round a circle, each copy turned to face out: moved with the origin, the circle's center
    // moves too, and no radius keeps the copies where they were. Facing the way they lie, they
    // stay.
    let told = "1 object's copies moved: its modifiers cannot lay them out where they were.";
    for (is_aligned, said) in [(true, Some(told.to_owned())), (false, None)] {
        let (mut document, page) = ops::new_document().unwrap();
        let object = square(&mut document, page.stack, (20.0, 20.0));
        let copies = ops::add_modifier(&mut document, object, array::KIND).unwrap();
        let circle = Value::Enum(EnumKind::ArrayMode, 2);
        ops::set_property(&mut document, copies, array::MODE.index(), circle).unwrap();
        let align = Value::Bool(is_aligned);
        ops::set_property(&mut document, copies, array::ALIGN.index(), align).unwrap();
        document.reset_history();
        let mut session = Session::new(document);
        select(&mut session, &[object]);
        session.context_mut().cursor.position = Point::new(40.0, 50.0);
        assert_eq!(
            run(ORIGIN_TO_CURSOR.id, &mut session),
            Some(Outcome::Done(said)),
            "aligned: {is_aligned}"
        );
    }
}
