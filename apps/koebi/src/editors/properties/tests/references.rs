//! The Curve panel's object (ADR 0042): a path object takes another object's path, chosen by
//! name, picked with the eyedropper or cleared in one undo step each, the rows of its own points
//! giving way meanwhile; the objects that would close a loop not listed, as references set
//! elsewhere decide; the select button selecting it; a link driving it showing what it gives,
//! dimmed, and its source, which a square unlinks; its steady frames and its image.

use koebi_doc::kinds::path_data;
use koebi_doc::{GroupSocket, Interface, KindRef, Quantity, SocketType};
use koebi_geom::{Anchor, Path, Point, Spline, Subpath};

use super::*;
use crate::editors::object_field::ids as field_ids;

/// The id of the Curve panel's part `part`.
fn curve(part: u64) -> WidgetId {
    ID.with(ids::CURVE).with(curve_ids::OBJECT).with(part)
}

/// Whether the Curve panel shows its spline's row.
fn shows_spline(harness: &Harness) -> bool {
    let spline = ID.with(ids::CURVE).with(curve_ids::SPLINE);
    harness.state.widget_rect(spline).is_some()
}

/// A document of a path object "Mine" of a Bézier line, selected and active, beside a square
/// named "Target": the document, the path object and the square.
fn two_objects() -> (Document, NodeId, NodeId) {
    let (mut document, page) = ops::new_document().unwrap();
    let target = ops::add_shape(
        &mut document,
        page.stack,
        Shape::Rectangle(Vector::new(20.0, 20.0)),
    )
    .unwrap();
    ops::rename(&mut document, target, "Target").unwrap();
    let line = Subpath {
        anchors: (0..3)
            .map(|i| Anchor::corner(Point::new(f64::from(i) * 10.0, 0.0)))
            .collect(),
        closed: false,
        spline: Spline::Bezier,
    };
    let path = Path {
        subpaths: vec![line],
    };
    let mine = ops::add_shape(&mut document, page.stack, Shape::Path(path)).unwrap();
    ops::rename(&mut document, mine, "Mine").unwrap();
    let mut selection = Selection::default();
    selection.select(mine);
    document.select(selection, "Select");
    (document, mine, target)
}

/// The object `object`'s path node refers to in `harness`'s document.
fn referred(harness: &Harness, object: NodeId) -> Option<NodeId> {
    let document = harness.document();
    let node = ops::path_data_of(document, object).expect("a path node");
    let input = SocketRef::new(node, path_data::OBJECT.index());
    document.graph().reference(input)
}

/// Frames enough for the panel to measure its rows again and show them.
fn settle(harness: &mut Harness) {
    for _ in 0..3 {
        harness.frame();
    }
}

#[test]
fn a_path_object_takes_another_object_s_path_chosen_by_name_or_cleared_in_one_step_each() {
    let (document, mine, target) = two_objects();
    let mut harness = Harness::new(document);
    assert!(shows_spline(&harness));
    // Itself, which would close a loop, is not listed; the square is.
    harness.click(curve(field_ids::DROPDOWN));
    let found = harness.view.path.found();
    assert_eq!(found, vec![target]);
    harness.input.trigger(&MENU_CLOSE);
    harness.frame();
    let steps = harness.steps();
    harness.pick(curve(field_ids::DROPDOWN), "targ");
    assert_eq!(referred(&harness, mine), Some(target));
    assert_eq!(harness.steps(), steps + 1);
    assert_eq!(harness.last_step(), Some("Set Object"));
    // Its own points are kept, unused: their rows give way.
    assert!(ops::path_of(harness.document(), mine).is_none());
    settle(&mut harness);
    assert!(!shows_spline(&harness));
    // The cross clears it, in one step: its own points show again.
    harness.click(curve(field_ids::CLEAR));
    assert_eq!(referred(&harness, mine), None);
    assert_eq!(harness.steps(), steps + 2);
    settle(&mut harness);
    assert!(shows_spline(&harness));
    assert!(harness.session.undo().unwrap());
    assert_eq!(referred(&harness, mine), Some(target));
}

#[test]
fn the_eyedropper_picks_the_object_in_one_step_and_the_select_button_selects_it() {
    let (document, mine, target) = two_objects();
    let mut harness = Harness::new(document);
    let steps = harness.steps();
    // The path object itself may not stand there: the session goes on, until pressed again.
    assert!(!harness.eyedrop(curve(field_ids::EYEDROPPER), mine));
    harness.click(curve(field_ids::EYEDROPPER));
    assert!(!harness.picking.is_picking());
    assert_eq!(harness.steps(), steps);
    assert!(harness.eyedrop(curve(field_ids::EYEDROPPER), target));
    assert_eq!(referred(&harness, mine), Some(target));
    assert_eq!(harness.steps(), steps + 1);
    assert_eq!(harness.last_step(), Some("Set Object"));
    // The select button selects the square alone, active: the editor then shows it.
    harness.click(curve(field_ids::SELECT));
    let selection = harness.document().selection();
    assert_eq!(selection.objects(), [target]);
    assert_eq!(selection.active(), Some(target));
    assert_eq!(referred(&harness, mine), Some(target));
}

#[test]
fn a_link_driving_the_object_shows_what_it_gives_dimmed_and_its_source() {
    let (mut document, mine, target) = two_objects();
    // A node group passing an object through, its use driving the path node's Object input.
    let socket = |name: &str| GroupSocket {
        name: name.into(),
        ty: SocketType::Object,
        quantity: Quantity::Scalar,
    };
    let interface = Interface {
        inputs: vec![socket("Object")],
        outputs: vec![socket("Object")],
    };
    let group = document.add_group("Pass", interface).unwrap();
    let inner = &document.graph().group(group).unwrap().graph;
    let end = |is_input: bool| {
        inner
            .nodes()
            .find(|node| match node.kind() {
                KindRef::GroupInput(_) => is_input,
                KindRef::GroupOutput(_) => !is_input,
                _ => false,
            })
            .map(koebi_doc::Node::id)
            .unwrap()
    };
    let (input, output) = (end(true), end(false));
    let (from, to) = (SocketRef::new(input, 0), SocketRef::new(output, 0));
    document.link_in(&[group], from, to).unwrap();
    let user = document.use_group(group).unwrap();
    ops::refer(&mut document, &[], user, 0, Some(target)).unwrap();
    let node = ops::path_data_of(&document, mine).unwrap();
    let into = SocketRef::new(node, path_data::OBJECT.index());
    document.link(SocketRef::new(user, 0), into).unwrap();
    let mut harness = Harness::new(document);
    let steps = harness.steps();
    harness.click(curve(field_ids::DROPDOWN));
    assert!(
        harness.view.path.found().is_empty(),
        "the menu stays closed"
    );
    harness.click(curve(field_ids::EYEDROPPER));
    assert!(!harness.picking.is_picking());
    // Neither selects nor clears.
    harness.click(curve(field_ids::SELECT));
    harness.click(curve(field_ids::CLEAR));
    assert_eq!(harness.document().selection().objects(), [mine]);
    assert_eq!(harness.steps(), steps);
    // It shows what the link gives, and below it the source, which a square unlinks: the
    // object the link gave becomes the input's own, in one step.
    assert_eq!(
        (super::super::picker::PATH.of)(harness.document(), mine),
        Some(target)
    );
    let row = ID.with(ids::CURVE).with(curve_ids::OBJECT);
    assert!(harness.state.widget_rect(row.with(40)).is_some());
    harness.click(row.with(41));
    assert_eq!(harness.document().graph().links_into(into), []);
    assert_eq!(referred(&harness, mine), Some(target));
    assert_eq!(harness.steps(), steps + 1);
}

#[test]
fn the_objects_listed_follow_the_references_set_elsewhere() {
    let (mut document, mine, _) = two_objects();
    let line = Path {
        subpaths: vec![Subpath {
            anchors: vec![Anchor::corner(Point::new(0.0, 30.0))],
            closed: false,
            spline: Spline::Bezier,
        }],
    };
    let stack = transforms::stack_of(document.graph(), mine).unwrap();
    let other = ops::add_shape(&mut document, stack, Shape::Path(line)).unwrap();
    ops::rename(&mut document, other, "Other").unwrap();
    let theirs = ops::path_data_of(&document, other).unwrap();
    let input = path_data::OBJECT.index();
    let mut harness = Harness::new(document);
    let listed = |harness: &mut Harness| {
        harness.click(curve(field_ids::DROPDOWN));
        let found = harness.view.path.found();
        harness.input.trigger(&MENU_CLOSE);
        harness.frame();
        found
    };
    assert!(listed(&mut harness).contains(&other));
    // The other takes this one's path: this one may no longer take the other's.
    let document = harness.session.document_mut().unwrap();
    ops::refer(document, &[], theirs, input, Some(mine)).unwrap();
    harness.frame();
    assert!(!listed(&mut harness).contains(&other));
    // Cleared: listed again, and the eyedropper takes it.
    let document = harness.session.document_mut().unwrap();
    ops::refer(document, &[], theirs, input, None).unwrap();
    harness.frame();
    assert!(listed(&mut harness).contains(&other));
    assert!(harness.eyedrop(curve(field_ids::EYEDROPPER), other));
    assert_eq!(referred(&harness, mine), Some(other));
}

#[test]
fn a_steady_frame_of_the_curve_panel_taking_another_object_s_path_allocates_nothing() {
    let (mut document, mine, target) = two_objects();
    let node = ops::path_data_of(&document, mine).unwrap();
    ops::refer(
        &mut document,
        &[],
        node,
        path_data::OBJECT.index(),
        Some(target),
    )
    .unwrap();
    let mut harness = Harness::new(document);
    settle(&mut harness);
    let (count, ()) = koebi_testkit::allocations(|| harness.frame());
    assert_eq!(
        count, 0,
        "a steady frame of the Curve panel's object allocates nothing"
    );
}

#[test]
fn the_curve_panel_s_object_golden() {
    // Taking the square's path, the Transform panel folded.
    let (mut document, mine, target) = two_objects();
    let node = ops::path_data_of(&document, mine).unwrap();
    ops::refer(
        &mut document,
        &[],
        node,
        path_data::OBJECT.index(),
        Some(target),
    )
    .unwrap();
    let mut harness = Harness::sized(document, 160.0);
    harness.view.fold(Panel::Transform);
    settle(&mut harness);
    assert!(!shows_spline(&harness));
    assert_golden(&mut harness, "properties_curve_object");
}
