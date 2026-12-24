use koebi_doc::Selection;
use koebi_doc::ops::Shape;
use koebi_doc::session::{Element, Owner, Part};
use koebi_geom::{Anchor, Spline, Subpath};

use super::*;
use crate::operations::{APPLICATION, find, run};

/// An open line of corners along x, 10 apart from x = 0, at `y`.
fn line(count: usize, y: f64) -> Subpath {
    Subpath {
        anchors: (0..count)
            .map(|i| Anchor::corner(Point::new(i as f64 * 10.0, y)))
            .collect(),
        closed: false,
        spline: Spline::Bezier,
    }
}

/// A session in Edit mode over a path object of two lines, four points at y = 0 and two at
/// y = 20, moved by (100, 0); the path selected, Edit mode the one step to undo.
fn session() -> (Session, NodeId) {
    let (mut document, page) = ops::new_document().unwrap();
    let path = Path {
        subpaths: vec![line(4, 0.0), line(2, 20.0)],
    };
    let object = ops::add_shape(&mut document, page.stack, Shape::Path(path)).unwrap();
    ops::set_location(&mut document, object, Vector::new(100.0, 0.0)).unwrap();
    let mut selection = Selection::default();
    selection.select(object);
    document.select(selection, "Select");
    document.reset_history();
    let mut session = Session::new(document);
    session.set_mode(Mode::Edit).unwrap();
    (session, object)
}

fn point(object: NodeId, subpath: u32, anchor: u32) -> Element {
    Element {
        object,
        subpath,
        anchor,
        part: Part::Point,
    }
}

/// Selects `elements`, the last active.
fn select(session: &mut Session, elements: &[Element]) {
    let mut selection = session.selection().clone();
    selection.clear_elements();
    for &element in elements {
        selection.toggle_element(element);
    }
    session.select(APPLICATION, selection).unwrap();
}

fn path(session: &Session, object: NodeId) -> Path {
    (**ops::path_of(session.document(), object).unwrap()).clone()
}

fn xs(subpath: &Subpath) -> Vec<f64> {
    subpath
        .anchors
        .iter()
        .map(|anchor| anchor.position.x)
        .collect()
}

#[test]
fn operations_poll_in_edit_mode_with_points_selected() {
    let (mut session, object) = session();
    let edit = find(TOGGLE_CYCLIC.id).unwrap();
    assert!(!edit.poll(&session));
    select(&mut session, &[point(object, 0, 1)]);
    assert!(edit.poll(&session));
    // Merging at the active point needs one.
    let mut selection = session.selection().clone();
    selection.set_active_element(None);
    session.select(APPLICATION, selection).unwrap();
    assert!(!find(MERGE_AT_ACTIVE.id).unwrap().poll(&session));
    assert!(find(MERGE_AT_CURSOR.id).unwrap().poll(&session));
    // Not in Object mode, nor during a gesture.
    session.set_mode(Mode::Object).unwrap();
    assert!(!edit.poll(&session));
    session.set_mode(Mode::Edit).unwrap();
    session.begin(Owner(3), "Move").unwrap();
    assert!(!edit.poll(&session));
    assert!(session.cancel(Owner(3)));
}

#[test]
fn merging_makes_one_selected_point_in_one_step() {
    let (mut session, object) = session();
    select(
        &mut session,
        &[
            point(object, 0, 1),
            point(object, 0, 2),
            point(object, 0, 3),
        ],
    );
    // The mean of the three, in the world: (120, 0); in the path, (20, 0).
    assert_eq!(
        run(MERGE_AT_CENTER.id, &mut session),
        Some(Outcome::Done(None))
    );
    let line = &path(&session, object).subpaths[0];
    assert_eq!(xs(line), [0.0, 20.0]);
    assert_eq!(session.selection().elements(), [point(object, 0, 1)]);
    assert_eq!(
        session.selection().active_element(),
        Some(point(object, 0, 1))
    );
    assert_eq!(
        session.document().undo_labels().collect::<Vec<_>>(),
        ["Mode", "Select", "Merge at Center"]
    );
    // Undone, the points and their selection come back.
    session.undo().unwrap();
    assert_eq!(path(&session, object).subpaths[0].anchors.len(), 4);
    assert_eq!(session.selection().elements().len(), 3);
}

#[test]
fn merging_at_the_cursor_or_the_active_point_joins_the_ends_that_meet() {
    let (mut session, object) = session();
    // The first ends of both lines, at the cursor: one subpath through it.
    session.context_mut().cursor.position = Point::new(100.0, 10.0);
    select(&mut session, &[point(object, 0, 0), point(object, 1, 0)]);
    run(MERGE_AT_CURSOR.id, &mut session);
    let joined = path(&session, object);
    assert_eq!(joined.subpaths.len(), 1);
    assert_eq!(
        joined.subpaths[0].anchors[3].position,
        Point::new(0.0, 10.0)
    );
    assert_eq!(session.selection().elements(), [point(object, 0, 3)]);
    session.undo().unwrap();
    // At the active point: the other one goes there.
    select(&mut session, &[point(object, 1, 1), point(object, 0, 3)]);
    run(MERGE_AT_ACTIVE.id, &mut session);
    let joined = path(&session, object);
    assert_eq!(joined.subpaths.len(), 1);
    assert_eq!(xs(&joined.subpaths[0]), [0.0, 10.0, 20.0, 30.0, 0.0]);
}

#[test]
fn deleting_points_or_segments_keeps_the_selection_on_what_is_left() {
    let (mut session, object) = session();
    let handle = Element {
        part: Part::Out,
        ..point(object, 0, 2)
    };
    select(&mut session, &[point(object, 0, 1), point(object, 1, 1)]);
    run(DELETE_POINTS.id, &mut session);
    let shorter = path(&session, object);
    assert_eq!(xs(&shorter.subpaths[0]), [0.0, 20.0, 30.0]);
    assert_eq!(shorter.subpaths[1].anchors.len(), 1);
    assert_eq!(session.selection().elements(), []);
    session.undo().unwrap();
    // The segment between the second and third points: two pieces, the selection with them.
    select(&mut session, &[point(object, 0, 1), point(object, 0, 2)]);
    run(DELETE_SEGMENTS.id, &mut session);
    let split = path(&session, object);
    assert_eq!(split.subpaths.len(), 3);
    assert_eq!(xs(&split.subpaths[1]), [20.0, 30.0]);
    assert_eq!(
        session.selection().elements(),
        [point(object, 0, 1), point(object, 1, 0)]
    );
    // Handles taken away are no longer selected.
    session.undo().unwrap();
    run(AUTO_HANDLES.id, &mut session);
    select(&mut session, &[point(object, 0, 2), handle]);
    run(REMOVE_HANDLES.id, &mut session);
    assert_eq!(session.selection().elements(), [point(object, 0, 2)]);
}

#[test]
fn handles_splines_and_cyclic_change_the_subpaths_of_the_selected_points() {
    let (mut session, object) = session();
    select(&mut session, &[point(object, 0, 1)]);
    run(AUTO_HANDLES.id, &mut session);
    let auto = path(&session, object);
    assert_eq!(auto.subpaths[0].anchors[1].kind, HandleKind::Auto);
    // Along the line, the chord times κ/√2.
    let handle = auto.subpaths[0].anchors[1].handle_out.unwrap();
    assert!(
        (handle - Vector::new(3.905_243, 0.0)).length() < 1e-6,
        "{handle:?}"
    );
    assert_eq!(auto.subpaths[1], line(2, 20.0));
    // NURBS and back: the same curve, the point still selected.
    run(MAKE_NURBS.id, &mut session);
    assert_eq!(path(&session, object).subpaths[0].anchors.len(), 10);
    assert_eq!(session.selection().elements(), [point(object, 0, 3)]);
    run(MAKE_BEZIER.id, &mut session);
    assert_eq!(path(&session, object).subpaths[0].anchors.len(), 4);
    assert_eq!(session.selection().elements(), [point(object, 0, 1)]);
    run(TOGGLE_CYCLIC.id, &mut session);
    assert!(path(&session, object).subpaths[0].closed);
    // Each a step, after Edit mode and the selection.
    assert_eq!(session.document().undo_labels().count(), 6);
}

#[test]
fn an_operation_changing_nothing_is_no_step() {
    let (mut session, object) = session();
    select(&mut session, &[point(object, 0, 1)]);
    assert_eq!(
        run(CORNER_HANDLES.id, &mut session),
        Some(Outcome::Done(None))
    );
    // The corner already has its handles: nothing more to do.
    let steps = session.document().undo_labels().count();
    assert_eq!(run(CORNER_HANDLES.id, &mut session), Some(Outcome::Nothing));
    assert_eq!(session.document().undo_labels().count(), steps);
}
