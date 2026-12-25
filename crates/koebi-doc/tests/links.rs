//! Inputs a link drives, as the property editors show them: where the value comes from and the
//! object holding the node it comes from, none through a link kept invalid; and unlinking,
//! which keeps what shows in one step, drops a Swatch node feeding nothing else, and refuses
//! what holds no value.

use koebi_core::LinearRgba;
use koebi_doc::kinds::{fill, path_object, preview, rectangle, swatch, vector};
use koebi_doc::ops::{self, LinkSource, OpError, Shape};
use koebi_doc::{Document, Edit, NodeId, Settings, SocketRef, Value, transforms};
use koebi_geom::Vector;

const TEAL: LinearRgba = LinearRgba::new(0.0, 0.4, 0.5, 1.0);

/// The output of a fill passing its color through.
fn fill_color_out() -> usize {
    fill::KIND
        .pass_through_of(fill::COLOR.index())
        .expect("a fill passes its color through")
}

/// A document of one page holding two squares: their objects and their fills.
fn document() -> (Document, [NodeId; 2], [NodeId; 2]) {
    let (mut doc, page) = ops::new_document().expect("a document");
    let objects = [0.0, 40.0].map(|x| {
        let shape = Shape::Rectangle(Vector::new(20.0, 20.0));
        let object = ops::add_shape(&mut doc, page.stack, shape).expect("a square");
        ops::set_location(&mut doc, object, Vector::new(x, 0.0)).expect("placed");
        object
    });
    let fills = objects.map(|object| ops::paints(&doc, object).last().expect("a fill"));
    (doc, objects, fills)
}

/// The color input of fill `paint`.
fn color(paint: NodeId) -> SocketRef {
    SocketRef::new(paint, fill::COLOR.index())
}

/// What input `input` shows, as the property editors read it.
fn shown(doc: &Document, input: SocketRef) -> Option<Value> {
    transforms::input_value(doc.graph(), input)
}

#[test]
fn a_color_driven_by_another_fill_comes_from_that_fill_of_its_object() {
    let (mut doc, [first, second], [paint, driven]) = document();
    let output = SocketRef::new(paint, fill_color_out());
    doc.link(output, color(driven)).expect("a color link");
    assert_eq!(
        ops::link_source(&doc, color(driven)),
        Some(LinkSource {
            output,
            object: Some(first),
        })
    );
    // An object holds itself, and its geometry's source.
    assert_eq!(ops::holding_object(&doc, first), Some(first));
    let geometry = doc
        .graph()
        .links_into(SocketRef::new(second, path_object::GEOMETRY.index()))[0];
    let source = doc.graph().link_of(geometry).expect("a link").from.node;
    assert_eq!(ops::holding_object(&doc, source), Some(second));
    // An input no link drives has none.
    assert_eq!(ops::link_source(&doc, color(paint)), None);
}

#[test]
fn a_value_node_driving_a_location_belongs_to_no_object() {
    let (mut doc, [_, object], _) = document();
    let node = doc.add_node(vector::KIND).expect("a vector node");
    let inputs = ops::placement_inputs(&doc, object).expect("an object");
    let location = inputs.location;
    assert_eq!(
        location,
        SocketRef::new(object, path_object::LOCATION.index())
    );
    assert_eq!(
        inputs.opacity,
        SocketRef::new(object, path_object::OPACITY.index())
    );
    doc.link(SocketRef::new(node, 0), location)
        .expect("a vector link");
    assert_eq!(
        ops::link_source(&doc, location),
        Some(LinkSource {
            output: SocketRef::new(node, 0),
            object: None,
        })
    );
    assert_eq!(ops::placement_inputs(&doc, node), None);
}

#[test]
fn a_link_kept_invalid_drives_nothing_and_has_no_source() {
    let (mut doc, _, [paint, _]) = document();
    // Its own color passed through into itself: a cycle, kept invalid.
    doc.link(SocketRef::new(paint, fill_color_out()), color(paint))
        .expect("kept");
    assert!(!transforms::is_driven(doc.graph(), color(paint)));
    assert_eq!(ops::link_source(&doc, color(paint)), None);
}

#[test]
fn unlinking_keeps_what_shows_in_one_step() {
    let (mut doc, _, [paint, driven]) = document();
    ops::set_color(&mut doc, paint, fill::COLOR.index(), TEAL).expect("teal");
    doc.link(SocketRef::new(paint, fill_color_out()), color(driven))
        .expect("a color link");
    let steps = doc.undo_labels().count();
    ops::unlink_input(&mut doc, driven, fill::COLOR.index()).expect("unlinked");
    assert_eq!(doc.undo_labels().count(), steps + 1);
    assert_eq!(doc.graph().links_into(color(driven)), []);
    assert_eq!(shown(&doc, color(driven)), Some(Value::Color(TEAL)));
    // Undone whole: the link drives the input again.
    assert!(doc.undo());
    assert!(transforms::is_driven(doc.graph(), color(driven)));
    // Nothing to unlink: nothing changes.
    assert!(doc.redo());
    let steps = doc.undo_labels().count();
    ops::unlink_input(&mut doc, driven, fill::COLOR.index()).expect("nothing to do");
    assert_eq!(doc.undo_labels().count(), steps);
}

#[test]
fn unlinking_from_a_swatch_node_feeding_nothing_else_drops_it() {
    let (mut doc, _, [paint, _]) = document();
    let node = doc.add_node(swatch::KIND).expect("a swatch node");
    doc.link(SocketRef::new(node, swatch::COLOR.index()), color(paint))
        .expect("a color link");
    let before = shown(&doc, color(paint));
    ops::unlink_input(&mut doc, paint, fill::COLOR.index()).expect("unlinked");
    assert!(doc.graph().node(node).is_none());
    assert_eq!(shown(&doc, color(paint)), before);
}

#[test]
fn unlinking_a_number_a_swatch_node_drives_keeps_the_number_and_drops_the_node() {
    let (mut doc, _, [paint, _]) = document();
    let node = doc.add_node(swatch::KIND).expect("a swatch node");
    doc.apply(Edit::SetSettings {
        node,
        settings: Box::new(Settings::Swatch {
            swatch: None,
            color: LinearRgba::new(0.8, 0.1, 0.1, 1.0),
        }),
    })
    .expect("red");
    // Its luminance drives the fill's opacity.
    let opacity = SocketRef::new(paint, fill::OPACITY.index());
    doc.link(SocketRef::new(node, swatch::COLOR.index()), opacity)
        .expect("a number link");
    let before = shown(&doc, opacity);
    assert!(matches!(before, Some(Value::Float(value)) if value < 0.5));
    ops::unlink_input(&mut doc, paint, fill::OPACITY.index()).expect("unlinked");
    assert!(doc.graph().node(node).is_none());
    assert_eq!(shown(&doc, opacity), before);
}

#[test]
fn a_swatch_node_feeding_another_input_stays_when_one_is_unlinked() {
    let (mut doc, _, [paint, other]) = document();
    let node = doc.add_node(swatch::KIND).expect("a swatch node");
    let out = SocketRef::new(node, swatch::COLOR.index());
    for to in [paint, other] {
        doc.link(out, color(to)).expect("a color link");
    }
    ops::unlink_input(&mut doc, paint, fill::COLOR.index()).expect("unlinked");
    assert!(doc.graph().node(node).is_some());
    assert_eq!(doc.graph().links_into(color(paint)), []);
    assert!(transforms::is_driven(doc.graph(), color(other)));
}

#[test]
fn the_object_holding_a_node_is_found_through_masks_past_inspectors() {
    let (mut doc, [first, second], _) = document();
    // A fill alone feeds no object.
    let alone = doc.add_node(fill::KIND).expect("a fill");
    assert_eq!(ops::holding_object(&doc, alone), None);
    // The second masking the first: its coverage node is the first's.
    ops::use_as_mask(&mut doc, &[second], first).expect("masked");
    let coverage = doc
        .graph()
        .links()
        .find(|link| {
            link.to.node == first
                && doc.graph().node(link.from.node).is_some_and(|node| {
                    node.kind().output(link.from.index) == Some(koebi_doc::SocketType::Coverage)
                })
        })
        .map(|link| link.from.node)
        .expect("a coverage node");
    assert_eq!(ops::holding_object(&doc, coverage), Some(first));
    // A geometry an inspector read first still goes to its object.
    let shape = doc.add_node(rectangle::KIND).expect("a rectangle");
    let inspector = doc.add_node(preview::KIND).expect("a preview");
    let geometry = SocketRef::new(shape, rectangle::GEOMETRY.index());
    doc.link(geometry, SocketRef::new(inspector, preview::VALUE.index()))
        .expect("inspected");
    doc.link(
        geometry,
        SocketRef::new(second, path_object::GEOMETRY.index()),
    )
    .expect("its geometry");
    assert_eq!(ops::holding_object(&doc, shape), Some(second));
}

#[test]
fn what_holds_no_value_and_an_objects_parent_are_not_unlinked() {
    let (mut doc, [first, second], _) = document();
    let paints = path_object::PAINTS.index();
    assert_eq!(
        ops::unlink_input(&mut doc, first, paints),
        Err(OpError::WrongKind(first))
    );
    let parent = path_object::PARENT.index();
    assert_eq!(
        ops::unlink_input(&mut doc, second, parent),
        Err(OpError::WrongKind(second))
    );
    let missing = NodeId(u64::MAX);
    assert_eq!(
        ops::unlink_input(&mut doc, missing, 0),
        Err(OpError::NoNode(missing))
    );
}
