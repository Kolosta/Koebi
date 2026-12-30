//! The nodes giving what paints cover and measuring geometry (#520): Paint to Geometry, Object to
//! Geometry and Geometry Info, their labels whole in every language, and their image.

use koebi_doc::kinds::{geometry_info, object_to_geometry, paint_to_geometry, path_object, stroke};
use koebi_doc::{Document, Edit, NodeId, SocketRef, SocketValue, StrokeUnits, ops};
use koebi_geom::{Point, Vector};

use super::Harness;
use crate::editors::golden::assert_golden;

/// A document with a square "Tile", what its fill covers, what its strokes cover and the
/// measures of the latter: the document and the three nodes.
fn regions() -> (Document, [NodeId; 3]) {
    let (mut document, page) = ops::new_document().expect("a document");
    let square = ops::Shape::Rectangle(Vector::new(20.0, 20.0));
    let object = ops::add_shape(&mut document, page.stack, square).expect("a square");
    ops::rename(&mut document, object, "Tile").expect("renamed");
    let kinds = [
        paint_to_geometry::KIND,
        object_to_geometry::KIND,
        geometry_info::KIND,
    ];
    let nodes = kinds.map(|kind| document.add_node(kind).expect("a node"));
    let [painted, drawn, info] = nodes;
    let feeding = |document: &Document, index: usize| {
        let link = document.graph().links_into(SocketRef::new(object, index))[0];
        document.graph().link_of(link).expect("a link").from
    };
    let shape = feeding(&document, path_object::GEOMETRY.index());
    let paint = feeding(&document, path_object::PAINTS.index());
    let region = SocketRef::new(drawn, object_to_geometry::RESULT.index());
    for (from, node, input) in [
        (shape, painted, paint_to_geometry::GEOMETRY.index()),
        (paint, painted, paint_to_geometry::PAINT.index()),
        (region, info, geometry_info::GEOMETRY.index()),
    ] {
        (document.link(from, SocketRef::new(node, input))).expect("linked");
    }
    let input = object_to_geometry::OBJECT.index();
    ops::refer(&mut document, &[], drawn, input, Some(object)).expect("referred");
    let places = [
        (painted, Some(Point::new(1000.0, 1000.0))),
        (drawn, Some(Point::new(1000.0, 1105.0))),
        (info, Some(Point::new(1255.0, 1000.0))),
    ];
    ops::place_nodes(&mut document, &[], &places).expect("placed");
    (document, nodes)
}

#[test]
fn nodes_giving_regions_cut_no_label_in_any_language() {
    let (document, nodes) = regions();
    for language in koebi_i18n::languages() {
        koebi_i18n::with_language(language, || {
            let mut harness = Harness::new(document.clone());
            for node in nodes {
                harness.centered(node, 0);
                harness.frame();
                let cut: Vec<_> = harness.state.truncated_labels().collect();
                assert_eq!(cut, Vec::<&str>::new(), "{}", language.code());
            }
        });
    }
}

#[test]
fn a_link_from_a_paint_covering_no_region_says_why() {
    let (mut document, [painted, ..]) = regions();
    let input = SocketRef::new(painted, paint_to_geometry::PAINT.index());
    let is_object = |node: &&koebi_doc::Node| node.kind().id() == path_object::KIND.id;
    let object = (document.graph().nodes().find(is_object))
        .map(koebi_doc::Node::id)
        .expect("the square");
    let line = ops::add_stroke(&mut document, object).expect("a stroke");
    (document.link(SocketRef::new(line, stroke::PAINT.index()), input)).expect("linked");
    let link = document.graph().links_into(input)[0];
    let mut harness = Harness::new(document);
    harness.up_close(painted, koebi_core::Vec2::ZERO);
    let gives_nothing = |harness: &Harness| {
        let wires = harness.view.shapes.wires();
        let wire = wires
            .iter()
            .find(|wire| wire.link == link)
            .expect("laid out");
        wire.gives_nothing
    };
    assert!(!gives_nothing(&harness));
    // Resting on the link, just before its input.
    let end = harness.view.shapes.wire(link).expect("laid out")[3];
    let reach = super::super::linking::reach(&harness.style(), harness.view.camera.zoom);
    let at = harness.screen(end - koebi_core::Vec2::new(reach + 2.0, 0.0));
    harness.input.pointer_moved(at);
    harness.frame();
    assert_eq!(harness.view.tip, None);
    // The value deciding it changes, which moves no node.
    let units = |harness: &mut Harness, units: StrokeUnits| {
        harness.edit(|document| {
            let index = stroke::UNITS.index();
            let value = units.into_value();
            (document.apply(Edit::SetInput {
                node: line,
                index,
                value,
            }))
            .expect("set");
        });
        harness.frame();
        harness.frame();
    };
    units(&mut harness, StrokeUnits::Viewport);
    assert!(gives_nothing(&harness));
    let tip = harness.view.tip.as_ref().map(|tip| tip.reason.as_str());
    let why = "This stroke is measured in the view's pixels: what it covers changes with the \
               zoom, so it gives no geometry.";
    assert_eq!(tip, Some(why));
    units(&mut harness, StrokeUnits::Document);
    assert!(!gives_nothing(&harness));
}

#[test]
fn the_node_graph_regions_golden() {
    // The two regions one above the other, the measures beside them.
    let (document, [_, drawn, _]) = regions();
    let mut harness = Harness::new(document);
    harness.up_close(drawn, koebi_core::Vec2::new(158.0, 10.0));
    assert_golden(&mut harness, "node_graph_regions");
}
