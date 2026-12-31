//! Object fields in the Node Graph's nodes (ADR 0042): an Object Info node's Object input shows
//! its object, chosen by name in a search, picked with the eyedropper or cleared in one step
//! each, named as the input, and selected by its button; the objects listed follow the
//! references set elsewhere; the eyedropper's session lasts as the view zooms out, and another
//! gesture ends it; inside a node group it shows none; steady frames with its menu open
//! allocate nothing; its object renamed, the node's picture is recorded again, and only then;
//! no label cut in any language; the image of the field empty and set.

use std::time::Duration;

use koebi_core::Vec2;
use koebi_doc::kinds::{object_info, path_data};
use koebi_doc::session::Owner;
use koebi_doc::{Document, Interface, KindRef, NodeId, Value, ops};
use koebi_geom::{Point, Vector};
use koebi_ui::{MENU_CLOSE, TEXT_CONFIRM, WidgetId};

use super::Harness;
use super::detail::all_at;
use super::edit::field;
use crate::editors::golden::assert_golden;
use crate::editors::object_field::ids as field_ids;

/// The Object input of an Object Info node.
const OBJECT: usize = object_info::OBJECT.index();

/// A new document with a square "Square", a rectangle "Wide" and an Object Info node: the
/// document, the square, the rectangle and the node.
fn objects() -> (Document, NodeId, NodeId, NodeId) {
    let (mut document, page) = ops::new_document().expect("a document");
    let mut shape = |name: &str, size: Vector| {
        let object = ops::add_shape(&mut document, page.stack, ops::Shape::Rectangle(size))
            .expect("a shape");
        ops::rename(&mut document, object, name).expect("renamed");
        object
    };
    let square = shape("Square", Vector::new(20.0, 20.0));
    let wide = shape("Wide", Vector::new(40.0, 10.0));
    let info = document.add_node(object_info::KIND).expect("a node");
    (document, square, wide, info)
}

/// The part `part` of the object field of `node`'s Object input.
fn part(node: NodeId, part: u64) -> WidgetId {
    field(node, OBJECT).with(part)
}

/// The object `node`'s Object input refers to in `harness`'s document.
fn referred(harness: &Harness, node: NodeId) -> Option<NodeId> {
    match harness.value(node, OBJECT) {
        Value::Object(object) => object,
        other => panic!("an object input holds {other:?}"),
    }
}

impl Harness {
    /// How many steps the document can undo.
    fn undoable(&self) -> usize {
        self.session.document().undo_labels().count()
    }
}

#[test]
fn an_object_field_chooses_its_object_by_name_and_clears_it_in_one_step_each() {
    let (document, square, wide, info) = objects();
    let mut harness = Harness::new(document);
    harness.centered(info, OBJECT);
    // Its menu lists the objects by name, and its search finds them.
    harness.click_widget(part(info, field_ids::DROPDOWN));
    assert_eq!(harness.view.fields.open(), Some(field(info, OBJECT)));
    assert_eq!(harness.view.fields.found(), [square, wide]);
    harness.input.typed("wid");
    harness.frame();
    harness.frame();
    assert_eq!(harness.view.fields.found(), [wide]);
    let steps = harness.undoable();
    harness.input.trigger(&TEXT_CONFIRM);
    harness.frame();
    harness.frame();
    assert_eq!(referred(&harness, info), Some(wide));
    assert_eq!(harness.undoable(), steps + 1);
    assert_eq!(harness.last_step().as_deref(), Some("Object"));
    // The cross clears it, in one step.
    harness.click_widget(part(info, field_ids::CLEAR));
    assert_eq!(referred(&harness, info), None);
    assert_eq!(harness.undoable(), steps + 2);
}

#[test]
fn the_eyedropper_picks_the_object_in_one_step_and_the_select_button_selects_it() {
    let (document, square, _, info) = objects();
    let mut harness = Harness::new(document);
    harness.centered(info, OBJECT);
    let steps = harness.undoable();
    harness.click_widget(part(info, field_ids::EYEDROPPER));
    assert!(harness.picking.is_picking(), "the eyedropper picks");
    // The node itself is no object: the session goes on.
    assert!(!harness.picking.pick(info));
    assert!(harness.picking.pick(square));
    harness.frame();
    harness.frame();
    assert_eq!(referred(&harness, info), Some(square));
    assert_eq!(harness.undoable(), steps + 1);
    assert_eq!(harness.last_step().as_deref(), Some("Object"));
    // Its button selects the square alone, active.
    harness.click_widget(part(info, field_ids::SELECT));
    let selection = harness.session.document().selection();
    assert_eq!(selection.objects(), [square]);
    assert_eq!(selection.active(), Some(square));
    assert_eq!(referred(&harness, info), Some(square));
}

#[test]
fn inside_a_node_group_an_object_input_shows_no_field() {
    let (mut document, ..) = objects();
    let group = document
        .add_group("Group", Interface::default())
        .expect("a group");
    let inner = document
        .add_node_in(&[group], KindRef::Static(object_info::KIND))
        .expect("a node");
    let user = document.use_group(group).expect("a use");
    let mut harness = Harness::entered(document, user);
    harness.centered(inner, OBJECT);
    let dropdown = part(inner, field_ids::DROPDOWN);
    assert!(harness.state.widget_rect(dropdown).is_none());
}

#[test]
fn steady_frames_with_an_object_field_s_menu_open_allocate_nothing() {
    let (document, square, _, info) = objects();
    let mut harness = Harness::new(document);
    harness.edit(|document| {
        ops::refer(document, &[], info, OBJECT, Some(square)).expect("referred");
    });
    harness.centered(info, OBJECT);
    for _ in 0..3 {
        harness.frame();
    }
    let (count, ()) = koebi_testkit::allocations(|| harness.frame());
    assert_eq!(count, 0, "a steady frame with an object field allocates");
    harness.click_widget(part(info, field_ids::DROPDOWN));
    for _ in 0..3 {
        harness.frame();
    }
    let (count, ()) = koebi_testkit::allocations(|| harness.frame());
    assert_eq!(count, 0, "a steady frame with its menu open allocates");
    harness.input.trigger(&MENU_CLOSE);
    harness.frame();
}

#[test]
fn renaming_the_object_records_the_node_s_picture_again() {
    let (document, square, wide, info) = objects();
    let mut harness = Harness::new(document);
    harness.edit(|document| {
        ops::refer(document, &[], info, OBJECT, Some(square)).expect("referred");
    });
    harness.frame();
    all_at(&mut harness, 0.2);
    harness.frame();
    harness.view.pictures.take_recorded();
    harness.frame();
    assert_eq!(harness.view.pictures.take_recorded(), (0, 0));
    // Another object renamed: its own node alone.
    harness.edit(|document| {
        ops::rename(document, wide, "Band").expect("renamed");
    });
    harness.frame();
    assert_eq!(harness.view.pictures.take_recorded().0, 1);
    // The square renamed: its own node, and the node showing its name.
    harness.edit(|document| {
        ops::rename(document, square, "Tile").expect("renamed");
    });
    harness.frame();
    assert_eq!(harness.view.pictures.take_recorded().0, 2);
}

#[test]
fn the_node_graph_object_fields_golden() {
    // Two Object Info nodes, their unused sockets hidden: one reading nothing, one the square.
    let (mut document, square, _, empty) = objects();
    let set = document.add_node(object_info::KIND).expect("a node");
    ops::refer(&mut document, &[], set, OBJECT, Some(square)).expect("referred");
    let places = [
        (empty, Some(Point::new(1000.0, 1000.0))),
        (set, Some(Point::new(1000.0, 1080.0))),
    ];
    ops::place_nodes(&mut document, &[], &places).expect("placed");
    let mut harness = Harness::new(document);
    harness.view.is_hiding_unused = true;
    harness.frame();
    let width = harness.width(empty);
    harness.up_close(empty, Vec2::new(width * 0.5, 60.0));
    assert_golden(&mut harness, "node_graph_object_fields");
}

/// A new document with two path objects of their own points, "First" and "Second": the
/// document, the objects and their path nodes.
fn two_paths() -> (Document, [NodeId; 2], [NodeId; 2]) {
    let (mut document, page) = ops::new_document().expect("a document");
    let mut path = |name: &str| {
        let shape = ops::Shape::Path(koebi_geom::Path::default());
        let object = ops::add_shape(&mut document, page.stack, shape).expect("a path");
        ops::rename(&mut document, object, name).expect("renamed");
        object
    };
    let objects = [path("First"), path("Second")];
    let data = objects.map(|object| ops::path_data_of(&document, object).expect("a path node"));
    (document, objects, data)
}

#[test]
fn the_objects_listed_follow_the_references_set_elsewhere() {
    let (document, [first, second], [data, other]) = two_paths();
    let input = path_data::OBJECT.index();
    let mut harness = Harness::new(document);
    harness.centered(data, input);
    let listed = |harness: &mut Harness| {
        harness.click_widget(field(data, input).with(field_ids::DROPDOWN));
        let found = harness.view.fields.found();
        harness.input.trigger(&MENU_CLOSE);
        harness.frame();
        found
    };
    assert!(listed(&mut harness).contains(&second));
    // The second takes the first's path: the first may no longer take the second's.
    harness.edit(|document| {
        ops::refer(document, &[], other, input, Some(first)).expect("referred");
    });
    harness.frame();
    assert!(!listed(&mut harness).contains(&second));
    // Cleared: listed again, and the eyedropper takes it.
    harness.edit(|document| {
        ops::refer(document, &[], other, input, None).expect("cleared");
    });
    harness.frame();
    assert!(listed(&mut harness).contains(&second));
    harness.click_widget(field(data, input).with(field_ids::EYEDROPPER));
    assert!(harness.picking.pick(second));
    harness.frame();
    harness.frame();
    assert_eq!(harness.value(data, input), Value::Object(Some(second)));
}

#[test]
fn the_eyedropper_s_session_lasts_as_the_view_zooms_out_and_another_gesture_ends_it() {
    let (document, square, _, info) = objects();
    let mut harness = Harness::new(document);
    harness.centered(info, OBJECT);
    harness.click_widget(part(info, field_ids::EYEDROPPER));
    assert!(harness.picking.is_picking());
    // Too small to edit, the node drawn from its picture: the session goes on.
    all_at(&mut harness, 0.2);
    for _ in 0..3 {
        harness.frame();
    }
    assert!(harness.picking.is_picking());
    assert!(harness.picking.pick(square));
    harness.frame();
    harness.frame();
    assert_eq!(referred(&harness, info), Some(square));
    // Another editor's gesture ends a session, and the field waits for it.
    harness.centered(info, OBJECT);
    harness.click_widget(part(info, field_ids::EYEDROPPER));
    assert!(harness.picking.is_picking());
    let cross = harness.rect_of(part(info, field_ids::CLEAR)).center();
    (harness.session.begin(Owner(1), "Another")).expect("no gesture runs");
    harness.frame();
    assert!(!harness.picking.is_picking());
    harness
        .input
        .set_time(harness.input.time() + Duration::from_secs(1));
    harness.click_on(cross);
    assert_eq!(referred(&harness, info), Some(square));
    assert!(harness.session.cancel(Owner(1)));
}

#[test]
fn object_fields_cut_no_label_in_any_language() {
    let (mut document, square, _, empty) = objects();
    let set = document.add_node(object_info::KIND).expect("a node");
    ops::refer(&mut document, &[], set, OBJECT, Some(square)).expect("referred");
    for language in koebi_i18n::languages() {
        koebi_i18n::with_language(language, || {
            let mut harness = Harness::new(document.clone());
            for node in [empty, set] {
                harness.centered(node, OBJECT);
                harness.frame();
                let cut: Vec<_> = harness.state.truncated_labels().collect();
                assert!(cut.is_empty(), "{}: {cut:?}", language.code());
            }
        });
    }
}
