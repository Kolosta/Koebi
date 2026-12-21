use core::f64::consts::FRAC_PI_2;

use koebi_core::LinearRgba;
use koebi_doc::Selection;
use koebi_doc::session::Part;
use koebi_geom::{Anchor, Point, Spline, Subpath, Transform, Vector};

use super::*;
use crate::operations::{UNDO, find, run};

/// A rectangle 10 wide on `stack`.
fn rectangle(document: &mut Document, stack: NodeId) -> NodeId {
    ops::add_shape(document, stack, Shape::Rectangle(Vector::new(10.0, 10.0))).unwrap()
}

/// Selects `objects` alone, the last active.
fn select(session: &mut Session, objects: &[NodeId]) {
    let mut selection = Selection::default();
    for &object in objects {
        selection.select(object);
    }
    session.select(APPLICATION, selection).unwrap();
}

/// The selected objects, sorted.
fn selected(session: &Session) -> Vec<NodeId> {
    let mut objects = session.selection().objects().to_vec();
    objects.sort_unstable();
    objects
}

/// Sorted.
fn sorted<const N: usize>(mut objects: [NodeId; N]) -> [NodeId; N] {
    objects.sort_unstable();
    objects
}

#[test]
fn select_all_takes_every_object_and_deselect_all_none() {
    let (mut document, page) = ops::new_document().unwrap();
    let a = rectangle(&mut document, page.stack);
    let b = rectangle(&mut document, page.stack);
    document.reset_history();
    let mut session = Session::new(document);
    assert!(!find(DESELECT_ALL.id).unwrap().poll(&session));
    assert_eq!(run(SELECT_ALL.id, &mut session), Some(Outcome::Done(None)));
    assert_eq!(session.selection().objects(), [a, b]);
    // Everything selected: nothing more to select.
    assert!(!find(SELECT_ALL.id).unwrap().poll(&session));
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
fn invert_selects_the_others_and_leaves_no_object_active() {
    let (empty, _) = ops::new_document().unwrap();
    // No object: nothing to invert.
    assert!(!find(SELECT_INVERT.id).unwrap().poll(&Session::new(empty)));
    let (mut document, page) = ops::new_document().unwrap();
    let a = rectangle(&mut document, page.stack);
    let b = rectangle(&mut document, page.stack);
    let c = rectangle(&mut document, page.stack);
    let mut session = Session::new(document);
    select(&mut session, &[a]);
    assert_eq!(
        run(SELECT_INVERT.id, &mut session),
        Some(Outcome::Done(None))
    );
    assert_eq!(selected(&session), sorted([b, c]));
    assert_eq!(session.selection().active(), None);
    run(SELECT_INVERT.id, &mut session);
    assert_eq!(selected(&session), [a]);
}

#[test]
fn deselect_all_deselects_the_points_too_as_a_click_on_nothing() {
    let (mut document, page) = ops::new_document().unwrap();
    let line = Path {
        subpaths: vec![open_line(Point::new(0.0, 0.0), Point::new(10.0, 0.0))],
    };
    let object = ops::add_shape(&mut document, page.stack, Shape::Path(line)).unwrap();
    let mut session = Session::new(document);
    let mut selection = Selection::default();
    selection.select(object);
    selection.select_element(Element {
        object,
        subpath: 0,
        anchor: 1,
        part: Part::Point,
    });
    session.select(APPLICATION, selection).unwrap();
    run(DESELECT_ALL.id, &mut session);
    assert!(session.selection().is_empty());
}

#[test]
fn hidden_and_locked_objects_are_not_selected_at_once() {
    let (mut document, page) = ops::new_document().unwrap();
    let shown = rectangle(&mut document, page.stack);
    let hidden = rectangle(&mut document, page.stack);
    let locked = rectangle(&mut document, page.stack);
    let back = ops::add_collection(&mut document, "Back", None).unwrap();
    let fixed = ops::add_collection(&mut document, "Fixed", None).unwrap();
    ops::link_to_collection(&mut document, back, hidden).unwrap();
    ops::link_to_collection(&mut document, fixed, locked).unwrap();
    ops::set_collection_visible(&mut document, back, false).unwrap();
    ops::set_collection_selectable(&mut document, fixed, false).unwrap();
    let mut session = Session::new(document);
    run(SELECT_ALL.id, &mut session);
    assert_eq!(selected(&session), [shown]);
    // Every object that can be is selected: nothing more.
    assert!(!find(SELECT_ALL.id).unwrap().poll(&session));
    run(SELECT_INVERT.id, &mut session);
    assert_eq!(selected(&session), []);
    // Nor by relation: the three are rectangles.
    select(&mut session, &[shown]);
    assert_eq!(
        run(SELECT_SAME_TYPE.id, &mut session),
        Some(Outcome::Nothing)
    );
}

/// A page of objects related every way: a rectangle at the top with a rectangle as child and
/// an ellipse as grandchild; a group of a rectangle and a red ellipse; a red path, in a
/// collection with the rectangle at the top.
struct Related {
    session: Session,
    top: NodeId,
    child: NodeId,
    grandchild: NodeId,
    group: NodeId,
    member: NodeId,
    round: NodeId,
    line: NodeId,
}

fn related() -> Related {
    let (mut document, page) = ops::new_document().unwrap();
    let stack = page.stack;
    let ellipse = |document: &mut Document, radius: f64| {
        let shape = Shape::Ellipse(Vector::new(radius, radius));
        ops::add_shape(document, stack, shape).unwrap()
    };
    let top = rectangle(&mut document, stack);
    let child = rectangle(&mut document, stack);
    let grandchild = ellipse(&mut document, 2.0);
    let member = rectangle(&mut document, stack);
    let round = ellipse(&mut document, 3.0);
    let path = Path {
        subpaths: vec![open_line(Point::new(0.0, 0.0), Point::new(10.0, 0.0))],
    };
    let line = ops::add_shape(&mut document, stack, Shape::Path(path)).unwrap();
    ops::parent(&mut document, child, top).unwrap();
    ops::parent(&mut document, grandchild, child).unwrap();
    let group = ops::group(&mut document, &[member, round]).unwrap();
    let roads = ops::add_collection(&mut document, "Roads", None).unwrap();
    ops::link_to_collection(&mut document, roads, top).unwrap();
    ops::link_to_collection(&mut document, roads, line).unwrap();
    let red = Some(LinearRgba::new(1.0, 0.0, 0.0, 1.0));
    ops::set_fill(&mut document, round, red).unwrap();
    ops::set_fill(&mut document, line, red).unwrap();
    document.reset_history();
    Related {
        session: Session::new(document),
        top,
        child,
        grandchild,
        group,
        member,
        round,
        line,
    }
}

/// An open subpath of two corners.
fn open_line(from: Point, to: Point) -> Subpath {
    Subpath {
        anchors: vec![Anchor::corner(from), Anchor::corner(to)],
        closed: false,
        spline: Spline::Bezier,
    }
}

/// What Select Grouped by `action` selects from `active` alone.
fn grouped(scene: &mut Related, action: &ActionDef, active: NodeId) -> Vec<NodeId> {
    select(&mut scene.session, &[active]);
    run(action.id, &mut scene.session);
    selected(&scene.session)
}

#[test]
fn select_grouped_adds_what_relates_to_the_active_object() {
    let mut scene = related();
    let Related {
        top,
        child,
        grandchild,
        group,
        member,
        round,
        line,
        ..
    } = scene;
    assert_eq!(
        grouped(&mut scene, &SELECT_CHILDREN, top),
        sorted([top, child, grandchild])
    );
    // A group's members are its children.
    assert_eq!(
        grouped(&mut scene, &SELECT_CHILDREN, group),
        sorted([group, member, round])
    );
    assert_eq!(
        grouped(&mut scene, &SELECT_IMMEDIATE_CHILDREN, top),
        sorted([top, child])
    );
    // Siblings lie under the same object, or at the top of the same stack.
    assert_eq!(
        grouped(&mut scene, &SELECT_SIBLINGS, member),
        sorted([member, round])
    );
    assert_eq!(
        grouped(&mut scene, &SELECT_SIBLINGS, top),
        sorted([top, line, group])
    );
    assert_eq!(
        grouped(&mut scene, &SELECT_SAME_TYPE, top),
        sorted([top, child, member])
    );
    assert_eq!(
        grouped(&mut scene, &SELECT_SAME_COLLECTION, top),
        sorted([top, line])
    );
    assert_eq!(
        grouped(&mut scene, &SELECT_SAME_COLOR, round),
        sorted([round, line])
    );
    // Colors only: a wider stroke of the same color is the same color.
    let red = LinearRgba::new(1.0, 0.0, 0.0, 1.0);
    let stroke = |width| Some(koebi_doc::session::DefaultStroke { color: red, width });
    scene
        .session
        .run("Stroke", |document| {
            ops::set_stroke(document, round, stroke(1.0))?;
            ops::set_stroke(document, line, stroke(4.0))
        })
        .unwrap();
    assert_eq!(
        grouped(&mut scene, &SELECT_SAME_COLOR, round),
        sorted([round, line])
    );
    // The selection is extended, the active object kept.
    select(&mut scene.session, &[line, member]);
    run(SELECT_SAME_TYPE.id, &mut scene.session);
    assert_eq!(selected(&scene.session), sorted([top, child, member, line]));
    assert_eq!(scene.session.selection().active(), Some(member));
}

#[test]
fn select_parent_makes_the_parent_active_to_climb() {
    let mut scene = related();
    let Related {
        top,
        child,
        grandchild,
        ..
    } = scene;
    assert_eq!(
        grouped(&mut scene, &SELECT_PARENT, grandchild),
        sorted([child, grandchild])
    );
    assert_eq!(scene.session.selection().active(), Some(child));
    assert_eq!(
        run(SELECT_PARENT.id, &mut scene.session),
        Some(Outcome::Done(None))
    );
    assert_eq!(selected(&scene.session), sorted([top, child, grandchild]));
    assert_eq!(scene.session.selection().active(), Some(top));
    // At the top: nothing to climb to, the active object stays.
    assert_eq!(
        run(SELECT_PARENT.id, &mut scene.session),
        Some(Outcome::Nothing)
    );
    assert_eq!(scene.session.selection().active(), Some(top));
    // The parent selected already still becomes active.
    select(&mut scene.session, &[child, grandchild]);
    run(SELECT_PARENT.id, &mut scene.session);
    assert_eq!(scene.session.selection().active(), Some(child));
}

#[test]
fn select_grouped_needs_an_active_object_and_may_find_nothing() {
    let mut scene = related();
    let Related { grandchild, .. } = scene;
    let polls = |scene: &Related, action: &ActionDef| find(action.id).unwrap().poll(&scene.session);
    // No active object: nothing relates to it.
    select(&mut scene.session, &[]);
    assert!(!polls(&scene, &SELECT_SAME_TYPE));
    // An active object without children: nothing to add, no step.
    select(&mut scene.session, &[grandchild]);
    assert!(polls(&scene, &SELECT_CHILDREN));
    let steps = scene.session.document().undo_labels().count();
    assert_eq!(
        run(SELECT_CHILDREN.id, &mut scene.session),
        Some(Outcome::Nothing)
    );
    assert_eq!(scene.session.document().undo_labels().count(), steps);
    assert_eq!(scene.session.selection().active(), Some(grandchild));
}

#[test]
fn delete_takes_the_selected_objects_and_empties_the_selection_in_one_step() {
    let (mut document, page) = ops::new_document().unwrap();
    let a = rectangle(&mut document, page.stack);
    let b = rectangle(&mut document, page.stack);
    let c = rectangle(&mut document, page.stack);
    let group = ops::group(&mut document, &[b]).unwrap();
    document.reset_history();
    let mut session = Session::new(document);
    assert!(!find(DELETE.id).unwrap().poll(&session));
    // The group first: its member goes with it, then is skipped.
    select(&mut session, &[group, b, a]);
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
fn copies_need_a_selection_and_a_paste_something_copied() {
    use super::copies::{COPY, CUT, DUPLICATE, PASTE};

    let (mut document, page) = ops::new_document().unwrap();
    let a = rectangle(&mut document, page.stack);
    let b = rectangle(&mut document, page.stack);
    document.reset_history();
    let mut session = Session::new(document);
    let can = |action: &ActionDef, session: &Session| find(action.id).unwrap().poll(session);
    for action in [&COPY, &CUT, &PASTE, &DUPLICATE] {
        assert!(!can(action, &session), "{}", action.id);
    }
    select(&mut session, &[a, b]);
    assert!(can(&COPY, &session) && can(&CUT, &session) && can(&DUPLICATE, &session));
    assert!(!can(&PASTE, &session));
    // Copying changes nothing: no step.
    let steps = session.document().undo_labels().count();
    assert_eq!(run(COPY.id, &mut session), Some(Outcome::Done(None)));
    assert_eq!(session.document().undo_labels().count(), steps);
    // Pasted, the copies are selected, the active object's active.
    select(&mut session, &[b, a]);
    assert_eq!(run(PASTE.id, &mut session), Some(Outcome::Done(None)));
    let pasted = session.selection().objects().to_vec();
    assert_eq!(pasted.len(), 2);
    assert!(!pasted.contains(&a) && !pasted.contains(&b));
    assert_eq!(session.selection().active(), Some(pasted[0]));
    // Cut takes them away, and what was copied before: one step.
    assert_eq!(run(CUT.id, &mut session), Some(Outcome::Done(None)));
    assert!(session.selection().is_empty());
    let graph = session.document().graph();
    assert!(pasted.iter().all(|&object| graph.node(object).is_none()));
    assert_eq!(
        run(UNDO.id, &mut session),
        Some(Outcome::Done(Some("Undone: Cut.".to_owned())))
    );
    assert_eq!(session.selection().objects(), pasted);
    // In another document, what was copied still pastes.
    let (other, _) = ops::new_document().unwrap();
    session.replace(other);
    assert_eq!(run(PASTE.id, &mut session), Some(Outcome::Done(None)));
    assert_eq!(session.selection().objects().len(), 2);
    // Edit mode and Line Mark mode copy and paste what they edit, not objects.
    for mode in [Mode::Edit, Mode::LineMark] {
        session.set_mode(mode).unwrap();
        for action in [&COPY, &CUT, &PASTE, &DUPLICATE] {
            assert!(!can(action, &session), "{} in {mode:?}", action.id);
        }
    }
}

/// Asserts `got` is `want` but for rounding.
#[track_caller]
fn assert_near(got: Point, want: Point) {
    assert!((got - want).length() < 1e-9, "{got:?} is not {want:?}");
}

#[test]
fn join_puts_the_paths_into_the_active_object_where_they_lie() {
    let (mut document, page) = ops::new_document().unwrap();
    let into = Path {
        subpaths: vec![open_line(Point::new(0.0, 0.0), Point::new(10.0, 0.0))],
    };
    // A point at (10, 5) whose handle goes 4 along x.
    let mut other = Path {
        subpaths: vec![open_line(Point::new(0.0, 0.0), Point::new(10.0, 5.0))],
    };
    other.subpaths[0].anchors[1].handle_out = Some(Vector::new(4.0, 0.0));
    let into = ops::add_shape(&mut document, page.stack, Shape::Path(into)).unwrap();
    let other = ops::add_shape(&mut document, page.stack, Shape::Path(other)).unwrap();
    let square = rectangle(&mut document, page.stack);
    // Transforms that do not commute: the active object turned a quarter, the other stretched.
    let placed = |x, y, rotation, sx| Transform {
        location: Vector::new(x, y),
        rotation,
        scale: Vector::new(sx, 1.0),
    };
    ops::set_transform(&mut document, into, placed(100.0, 0.0, FRAC_PI_2, 1.0)).unwrap();
    ops::set_transform(&mut document, other, placed(0.0, 50.0, 0.0, 2.0)).unwrap();
    document.reset_history();
    let mut session = Session::new(document);
    let join = find(JOIN.id).unwrap();
    // The active object alone, or a rectangle active: nothing to join.
    select(&mut session, &[into]);
    assert!(!join.poll(&session));
    select(&mut session, &[into, square]);
    assert!(!join.poll(&session));
    // The other's end point selected: it stays selected, in the active object.
    let mut selection = Selection::default();
    for object in [other, square, into] {
        selection.select(object);
    }
    let end = |object, subpath| Element {
        object,
        subpath,
        anchor: 1,
        part: Part::Point,
    };
    selection.select_element(end(other, 0));
    session.select(APPLICATION, selection).unwrap();
    assert!(join.poll(&session));
    assert_eq!(run(JOIN.id, &mut session), Some(Outcome::Done(None)));
    let document = session.document();
    let joined = ops::path_of(document, into).unwrap();
    assert_eq!(joined.subpaths.len(), 2);
    // In the world, (10, 5) stretched is (20, 5), moved (20, 55); from the active object,
    // 100 right and turned a quarter, it is (55, 80). The handle, (8, 0) in the world, is
    // (0, -8).
    let anchor = joined.subpaths[1].anchors[1];
    assert_near(anchor.position, Point::new(55.0, 80.0));
    let handle = anchor.handle_out.expect("the handle is kept");
    assert_near(Point::ORIGIN + handle, Point::new(0.0, -8.0));
    // The path object joined is gone; the rectangle stays, selected.
    assert!(document.graph().node(other).is_none());
    assert_eq!(selected(&session), sorted([into, square]));
    assert_eq!(session.selection().active(), Some(into));
    assert_eq!(session.selection().elements(), [end(into, 1)]);
    assert_eq!(session.document().undo_labels().last(), Some("Join"));
    assert!(session.undo().unwrap());
    assert_eq!(
        ops::path_of(session.document(), into)
            .unwrap()
            .subpaths
            .len(),
        1
    );
    assert!(session.document().graph().node(other).is_some());
    assert_eq!(session.selection().elements(), [end(other, 0)]);
}

#[test]
fn object_mode_operations_wait_for_object_mode() {
    let mut scene = related();
    let Related { line, .. } = scene;
    select(&mut scene.session, &[line]);
    scene.session.set_mode(Mode::Edit).unwrap();
    for operation in &OPERATIONS {
        assert!(!operation.poll(&scene.session), "{}", operation.action().id);
    }
}
