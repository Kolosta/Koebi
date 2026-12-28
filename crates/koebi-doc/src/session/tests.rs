use koebi_geom::Vector;

use super::*;
use crate::ops::{self, Shape};

const LEFT: Owner = Owner(1);
const RIGHT: Owner = Owner(2);

/// A session on a new document holding two rectangles, nothing to undo.
fn session() -> (Session, NodeId, NodeId) {
    let (mut document, page) = ops::new_document().unwrap();
    let a = ops::add_shape(
        &mut document,
        page.stack,
        Shape::Rectangle(Vector::new(10.0, 10.0)),
    )
    .unwrap();
    let b = ops::add_shape(
        &mut document,
        page.stack,
        Shape::Rectangle(Vector::new(20.0, 5.0)),
    )
    .unwrap();
    document.reset_history();
    (Session::new(document), a, b)
}

#[test]
fn selections_keep_their_order_and_their_active_object() {
    let (a, b, c) = (NodeId(1), NodeId(2), NodeId(3));
    let mut selection = Selection::default();
    assert!(selection.is_empty());
    selection.select(a);
    selection.select(b);
    assert_eq!(selection.objects(), [a, b]);
    assert_eq!(selection.active(), Some(b));
    // Shift+click on a selected object that is not active makes it active.
    selection.toggle(a);
    assert_eq!(selection.objects(), [a, b]);
    assert_eq!(selection.active(), Some(a));
    // Again, on the active one, deselects it; the last active is kept.
    selection.toggle(a);
    assert_eq!(selection.objects(), [b]);
    assert_eq!(selection.active(), None);
    assert_eq!(selection.last_active(), Some(a));
    selection.toggle(c);
    assert_eq!(selection.objects(), [b, c]);
    assert_eq!(selection.active(), Some(c));
    // Only a selected object can be active.
    selection.set_active(Some(a));
    assert_eq!(selection.active(), None);
    assert_eq!(selection.last_active(), Some(c));
    selection.clear();
    assert!(selection.is_empty());
    assert_eq!(selection.last_active(), Some(c));
    // Select All adds what is missing, in order, and keeps the active object.
    selection.select(b);
    selection.extend([a, b, c]);
    assert_eq!(selection.objects(), [b, a, c]);
    assert_eq!(selection.active(), Some(b));
}

#[test]
fn elements_and_marks_are_kept_sorted_and_once() {
    let element = |anchor, part| Element {
        object: NodeId(7),
        subpath: 0,
        anchor,
        part,
    };
    let mut selection = Selection::default();
    selection.select_element(element(2, Part::Point));
    selection.select_element(element(0, Part::Out));
    selection.select_element(element(2, Part::Point));
    assert_eq!(
        selection.elements(),
        [element(0, Part::Out), element(2, Part::Point)]
    );
    assert!(selection.contains_element(element(0, Part::Out)));
    selection.deselect_element(element(0, Part::Out));
    assert!(!selection.contains_element(element(0, Part::Out)));
    let mark = |index| MarkRef {
        stroke: NodeId(9),
        index,
    };
    selection.select_mark(mark(3));
    selection.select_mark(mark(1));
    selection.select_mark(mark(3));
    assert_eq!(selection.marks(), [mark(1), mark(3)]);
    selection.deselect_mark(mark(1));
    assert!(selection.contains_mark(mark(3)) && !selection.contains_mark(mark(1)));
}

#[test]
fn collections_are_kept_sorted_and_once_and_cleared_with_the_rest() {
    let (a, b) = (CollectionId(5), CollectionId(2));
    let mut selection = Selection::default();
    selection.select_collection(a);
    selection.select_collection(b);
    selection.select_collection(a);
    assert_eq!(selection.collections(), [b, a]);
    assert!(!selection.is_empty());
    selection.deselect_collection(b);
    assert!(selection.contains_collection(a) && !selection.contains_collection(b));
    // What deselects everything deselects collections too, as a click on the canvas does.
    selection.select(NodeId(3));
    selection.clear();
    assert!(selection.is_empty());
    assert_eq!(selection.last_active(), Some(NodeId(3)));
}

#[test]
fn nodes_select_apart_from_objects_and_keep_an_active_one() {
    let (a, b, object) = (NodeId(7), NodeId(3), NodeId(4));
    let mut selection = Selection::default();
    selection.select(object);
    // A toggle selects a node and makes it active; another becomes active in its turn.
    selection.toggle_node(a);
    selection.toggle_node(b);
    assert_eq!(selection.nodes(), [b, a]);
    assert_eq!(selection.active_node(), Some(b));
    // A selected node not active becomes active; the active one is deselected.
    selection.toggle_node(a);
    assert_eq!(selection.active_node(), Some(a));
    selection.toggle_node(a);
    assert_eq!(
        (selection.nodes(), selection.active_node()),
        (&[b][..], None)
    );
    // Only a selected node can be active; the objects stay as they were.
    selection.set_active_node(Some(a));
    assert_eq!(selection.active_node(), None);
    assert_eq!(selection.objects(), [object]);
    // Clearing the nodes leaves the objects, and clearing the objects leaves the nodes: the
    // Node Graph's selection is its own.
    selection.clear_nodes();
    assert_eq!(
        (selection.nodes(), selection.objects()),
        (&[][..], &[object][..])
    );
    selection.select_node(a);
    selection.clear();
    assert_eq!(
        (selection.nodes(), selection.objects()),
        (&[a][..], &[][..])
    );
    assert!(!selection.is_empty());
    selection.clear_nodes();
    assert!(selection.is_empty());
}

#[test]
fn elements_toggle_and_keep_an_active_one_as_objects_do() {
    let element = |object, anchor, part| Element {
        object: NodeId(object),
        subpath: 0,
        anchor,
        part,
    };
    let (a, b, c) = (
        element(4, 1, Part::Point),
        element(4, 1, Part::In),
        element(5, 0, Part::Point),
    );
    let mut selection = Selection::default();
    selection.select(NodeId(4));
    // A toggle selects an element and makes it active; another becomes active in its turn.
    selection.toggle_element(a);
    selection.toggle_element(c);
    assert_eq!(selection.active_element(), Some(c));
    // A selected element not active becomes active; the active one is deselected.
    selection.toggle_element(a);
    assert_eq!(selection.active_element(), Some(a));
    selection.toggle_element(a);
    assert_eq!(
        (selection.elements(), selection.active_element()),
        (&[c][..], None)
    );
    // Selecting leaves the active element; only a selected one can be active.
    selection.select_element(b);
    selection.set_active_element(Some(a));
    assert_eq!(selection.active_element(), None);
    selection.set_active_element(Some(b));
    assert_eq!(selection.active_element(), Some(b));
    // Each object's elements, in order.
    selection.select_element(a);
    assert_eq!(selection.elements_of(NodeId(4)), [a, b]);
    assert_eq!(selection.elements_of(NodeId(5)), [c]);
    assert_eq!(selection.elements_of(NodeId(6)), []);
    // Deselecting the active element leaves none active; clearing the elements keeps objects.
    selection.deselect_element(b);
    assert_eq!(selection.active_element(), None);
    selection.toggle_element(c);
    selection.clear_elements();
    assert!(selection.elements().is_empty() && selection.active_element().is_none());
    assert_eq!(selection.objects(), [NodeId(4)]);
}

#[test]
fn elements_follow_an_edit_of_their_object_and_others_stay() {
    let element = |object, anchor, part| Element {
        object: NodeId(object),
        subpath: 0,
        anchor,
        part,
    };
    let mut selection = Selection::default();
    for e in [
        element(4, 0, Part::Point),
        element(4, 2, Part::Out),
        element(4, 3, Part::Point),
        element(5, 0, Part::Point),
    ] {
        selection.toggle_element(e);
    }
    // Selected, not active: it becomes active.
    selection.toggle_element(element(4, 3, Part::Point));
    // Anchor 2 merged into 0, anchor 3 moved down to 1; the active element follows it.
    selection.remap_elements(NodeId(4), |e| match e.anchor {
        0 | 2 => Some(Element { anchor: 0, ..e }),
        3 => Some(Element { anchor: 1, ..e }),
        _ => None,
    });
    assert_eq!(
        selection.elements(),
        [
            element(4, 0, Part::Point),
            element(4, 0, Part::Out),
            element(4, 1, Part::Point),
            element(5, 0, Part::Point),
        ]
    );
    assert_eq!(selection.active_element(), Some(element(4, 1, Part::Point)));
    // Gone: deselected, and no longer active.
    selection.remap_elements(NodeId(4), |e| (e.anchor == 0).then_some(e));
    assert_eq!(selection.elements_of(NodeId(4)).len(), 2);
    assert_eq!(selection.active_element(), None);
}

#[test]
fn selection_and_mode_are_steps_that_change_nothing() {
    let (mut session, a, b) = session();
    let revision = session.document().focus_revision();
    let mut selection = Selection::default();
    selection.select(a);
    session.select(LEFT, selection.clone()).unwrap();
    selection.select(b);
    session.select(LEFT, selection.clone()).unwrap();
    session.set_mode(Mode::Edit).unwrap();
    assert_eq!(session.mode(), Mode::Edit);
    assert_eq!(session.selection().objects(), [a, b]);
    assert!(session.document().focus_revision() > revision);
    assert!(!session.document().is_changed());
    assert_eq!(
        session.document().undo_labels().collect::<Vec<_>>(),
        ["Select", "Select", "Mode"]
    );
    // The same selection again is no step.
    session.select(LEFT, selection).unwrap();
    assert_eq!(session.document().undo_labels().count(), 3);
    assert!(session.undo().unwrap());
    assert_eq!(session.mode(), Mode::Object);
    assert!(session.undo().unwrap());
    assert_eq!(session.selection().objects(), [a]);
    let undone = session.document().focus_revision();
    assert!(session.redo().unwrap());
    assert_eq!(session.selection().objects(), [a, b]);
    assert!(session.document().focus_revision() > undone);
    assert!(!session.document().is_changed());
}

#[test]
fn a_gesture_belongs_to_the_editor_that_began_it() {
    let (mut session, a, _) = session();
    let before = session.document().clone();
    session.begin(LEFT, "Move").unwrap();
    assert_eq!(session.owner(), Some(LEFT));
    assert!(session.may_edit(LEFT) && !session.may_edit(RIGHT));
    // Another editor can neither edit, select, undo nor begin.
    assert!(session.gesture(RIGHT).is_none());
    assert_eq!(session.begin(RIGHT, "Rotate"), Err(Busy(LEFT)));
    assert_eq!(session.select(RIGHT, Selection::default()), Err(Busy(LEFT)));
    assert_eq!(session.set_mode(Mode::Edit), Err(Busy(LEFT)));
    assert_eq!(session.undo(), Err(Busy(LEFT)));
    assert_eq!(session.redo(), Err(Busy(LEFT)));
    assert!(session.document_mut().is_none());
    assert_eq!(
        session.run("Delete", |_| Ok::<(), ()>(())),
        Err(RunError::Busy(Busy(LEFT)))
    );
    assert!(!session.commit(RIGHT));
    assert!(!session.cancel(RIGHT));
    // The owner's edits show at once, its selection too.
    let document = session.gesture(LEFT).unwrap();
    ops::add_fill(document, a).unwrap();
    let mut selection = Selection::default();
    selection.select(a);
    session.select(LEFT, selection).unwrap();
    assert_ne!(session.document().content(), before.content());
    // Cancelled, everything is as it was, selection included (revisions only move on).
    assert!(session.cancel(LEFT));
    assert_eq!(session.owner(), None);
    assert_eq!(session.document().content(), before.content());
    assert_eq!(session.selection(), before.selection());
    assert!(session.document().undo_labels().next().is_none());
    // Committed, it is one step, the selection with it.
    session.begin(LEFT, "Add fill").unwrap();
    ops::add_fill(session.gesture(LEFT).unwrap(), a).unwrap();
    let mut selection = Selection::default();
    selection.select(a);
    session.select(LEFT, selection).unwrap();
    assert!(session.commit(LEFT));
    assert_eq!(
        session.document().undo_labels().collect::<Vec<_>>(),
        ["Add fill"]
    );
    assert!(session.document().is_changed());
    assert!(session.undo().unwrap());
    assert_eq!(session.document().content(), before.content());
    assert!(session.selection().is_empty());
}

#[test]
fn one_shot_changes_commit_or_revert() {
    let (mut session, a, _) = session();
    let before = session.document().clone();
    let fill = session.run("Add fill", |document| ops::add_fill(document, a));
    assert!(fill.is_ok());
    assert_eq!(
        session.document().undo_labels().collect::<Vec<_>>(),
        ["Add fill"]
    );
    let failed = session.run("Add fills", |document| {
        ops::add_fill(document, a)?;
        // A page is no path object: the whole change is reverted.
        ops::add_fill(document, NodeId(u64::MAX))
    });
    assert!(matches!(failed, Err(RunError::Failed(_))));
    assert_eq!(session.document().undo_labels().count(), 1);
    assert!(session.undo().unwrap());
    assert_eq!(session.document().content(), before.content());
}

#[test]
fn a_new_document_ends_the_gesture_and_keeps_the_context_and_the_clipboard() {
    let (mut session, a, _) = session();
    session.context_mut().pivot = Pivot::Cursor;
    // An address in the document that leaves, whose ids another document may give again.
    session.context_mut().node_graph = vec![GroupId(7)];
    let copied = crate::clipboard::CopiedMark {
        mark: StrokeMark::default(),
        after: 0.0,
    };
    session.clipboard_mut().copy_marks(vec![copied.clone()]);
    session.begin(LEFT, "Move").unwrap();
    ops::add_fill(session.gesture(LEFT).unwrap(), a).unwrap();
    let (fresh, _) = ops::new_document().unwrap();
    let old = session.replace(fresh.clone());
    assert_eq!(session.owner(), None);
    assert_eq!(session.document(), &fresh);
    assert_eq!(session.context().pivot, Pivot::Cursor);
    assert_eq!(session.context().node_graph, []);
    assert_eq!(session.clipboard().marks(), [copied]);
    // The gesture was reverted in the document that left.
    assert!(!old.is_open());
    assert!(old.undo_labels().next().is_none());
}

#[test]
fn the_context_starts_with_its_defaults_and_remembers_tools() {
    let context = EditContext::default();
    assert_eq!(context.pivot, Pivot::MedianPoint);
    assert_eq!(context.orientation, Orientation::Global);
    assert!(!context.snapping.enabled);
    assert!(context.snapping.targets.contains(SnapTargets::INCREMENT));
    assert!(!context.snapping.targets.contains(SnapTargets::VERTEX));
    assert_eq!(
        (
            context.snapping.move_increment,
            context.snapping.rotate_increment
        ),
        (10.0, 5.0)
    );
    assert!(context.snapping.affect.contains(SnapAffect::ALL));
    let affect = SnapAffect::ALL.with(SnapAffect::ROTATE, false);
    assert!(affect.contains(SnapAffect::MOVE) && !affect.contains(SnapAffect::ROTATE));
    assert!(!context.cursor.placed);
    let targets = SnapTargets::NONE
        .with(SnapTargets::GRID, true)
        .with(SnapTargets::EDGE, true)
        .with(SnapTargets::GRID, false);
    assert!(targets.contains(SnapTargets::EDGE) && !targets.contains(SnapTargets::GRID));

    let mut tools = Tools::default();
    assert_eq!(tools.last(Mode::Object), None);
    tools.set_last(Mode::Object, "select");
    tools.set_last(Mode::Edit, "tweak");
    assert_eq!(tools.last(Mode::Object), Some("select"));
    assert_eq!(tools.last(Mode::Edit), Some("tweak"));
    assert_eq!(tools.last(Mode::LineMark), None);
    tools.set_variant("shape", "ellipse");
    tools.set_variant("shape", "triangle");
    assert_eq!(tools.variant("shape"), Some("triangle"));
    assert_eq!(tools.variant("curve"), None);
    // Options are off until turned on, each once.
    assert!(!tools.option("curve.asymmetric"));
    tools.set_option("curve.asymmetric", true);
    tools.set_option("curve.asymmetric", true);
    assert!(tools.option("curve.asymmetric"));
    tools.set_option("curve.asymmetric", false);
    assert!(!tools.option("curve.asymmetric"));
}

#[test]
fn a_savepoint_reverts_its_own_edits_exactly() {
    use crate::edit::Edit;
    use crate::kinds::path_object;
    use crate::value::Value;

    let (session, a, _) = session();
    let mut document = session.document().clone();
    let location = |document: &Document| {
        document
            .graph()
            .node(a)
            .unwrap()
            .input(path_object::LOCATION.index())
            .cloned()
    };
    let set = |document: &mut Document, x: f64| {
        document
            .apply(Edit::SetInput {
                node: a,
                index: path_object::LOCATION.index(),
                value: Value::Vector(Vector::new(x, 0.0)),
            })
            .unwrap();
    };
    let original = location(&document);
    document.begin("Move");
    set(&mut document, 1.0);
    // A savepoint whose edits set the same input again, and add a node.
    assert!(document.savepoint());
    set(&mut document, 2.0);
    let added = document.add_node(crate::kinds::color::KIND).unwrap();
    document.rollback();
    assert_eq!(
        location(&document),
        Some(Value::Vector(Vector::new(1.0, 0.0)))
    );
    assert!(document.graph().node(added).is_none());
    // Nested savepoints: the inner one released into the outer, both rolled back together.
    assert!(document.savepoint());
    set(&mut document, 3.0);
    assert!(document.savepoint());
    let inner = document.add_node(crate::kinds::color::KIND).unwrap();
    document.release();
    document.rollback();
    assert_eq!(
        location(&document),
        Some(Value::Vector(Vector::new(1.0, 0.0)))
    );
    assert!(document.graph().node(inner).is_none());
    // Released, a savepoint's edits are the transaction's.
    assert!(document.savepoint());
    set(&mut document, 4.0);
    document.release();
    document.cancel();
    assert_eq!(location(&document), original);
    assert!(!document.savepoint());
}

#[test]
fn an_operation_failing_within_a_gesture_leaves_the_gesture_going() {
    let (mut session, a, b) = session();
    session.begin(LEFT, "Fills").unwrap();
    ops::add_fill(session.gesture(LEFT).unwrap(), a).unwrap();
    let before = session.document().content().0.clone();
    // The page is no path object: nothing of this operation stays, the gesture goes on.
    let page = NodeId(2);
    assert!(ops::add_fill(session.gesture(LEFT).unwrap(), page).is_err());
    assert_eq!(
        session.document().content().0.nodes().count(),
        before.nodes().count()
    );
    ops::add_fill(session.gesture(LEFT).unwrap(), b).unwrap();
    assert!(session.commit(LEFT));
    assert_eq!(
        session.document().undo_labels().collect::<Vec<_>>(),
        ["Fills"]
    );
}

#[test]
fn marks_deleted_are_deselected_the_later_ones_of_their_strokes_moving_down() {
    use super::MarkRef;
    let (a, b) = (NodeId(7), NodeId(9));
    let mark = |stroke, index| MarkRef { stroke, index };
    let mut selection = Selection::default();
    selection.select(NodeId(1));
    for selected in [mark(a, 0), mark(a, 2), mark(a, 3), mark(a, 5), mark(b, 1)] {
        selection.select_mark(selected);
    }
    // Marks 1 and 2 of `a` deleted, and 0 of `b`: the later ones move down by those before.
    selection.remove_marks(&[mark(a, 1), mark(a, 2), mark(b, 0)]);
    assert_eq!(
        selection.marks(),
        [mark(a, 0), mark(a, 1), mark(a, 3), mark(b, 0)]
    );
    selection.clear_marks();
    assert_eq!(selection.marks(), []);
    assert_eq!(selection.objects(), [NodeId(1)]);
}
