//! The nodes that move geometry (#514): Transform, Translate, Rotate and Scale geometry show
//! what they do in their fields, each edited in one step, their labels whole in every language.

use koebi_doc::kinds::{rotate_geometry, scale_geometry, transform_geometry, translate_geometry};
use koebi_doc::{Document, Edit, NodeId, Value, ops};
use koebi_geom::{Point, Vector};

use super::Harness;
use super::edit::field;
use crate::editors::golden::assert_golden;

/// A document of a Translate, a Rotate, a Scale and a Transform geometry, placed apart, each
/// with values of its own.
fn movers() -> (Document, [NodeId; 4]) {
    let mut document = Document::new();
    let vector = |x: f64, y: f64| Value::Vector(Vector::new(x, y));
    let mut add = |kind, at: (f64, f64), values: &[(usize, Value)]| {
        let node = document.add_node(kind).expect("a node");
        for (input, value) in values {
            ops::set_property(&mut document, node, *input, value.clone()).expect("set");
        }
        let place = Some(Point::new(at.0, at.1));
        ops::place_nodes(&mut document, &[], &[(node, place)]).expect("placed");
        node
    };
    let nodes = [
        add(
            translate_geometry::KIND,
            (0.0, 0.0),
            &[(translate_geometry::TRANSLATION.index(), vector(12.0, -4.5))],
        ),
        add(
            rotate_geometry::KIND,
            (0.0, 145.0),
            &[
                (
                    rotate_geometry::ANGLE.index(),
                    Value::Float(core::f64::consts::FRAC_PI_4),
                ),
                (rotate_geometry::PIVOT.index(), vector(20.0, 0.0)),
            ],
        ),
        add(
            scale_geometry::KIND,
            (200.0, 0.0),
            &[(scale_geometry::SCALE.index(), vector(2.0, 0.5))],
        ),
        add(transform_geometry::KIND, (400.0, 0.0), &[]),
    ];
    (document, nodes)
}

#[test]
fn a_mover_s_field_edits_it_in_one_step() {
    let (document, [_, rotated, ..]) = movers();
    let mut harness = Harness::new(document);
    let angle = rotate_geometry::ANGLE.index();
    harness.centered(rotated, angle);
    let steps = harness.steps().len();
    harness.type_into(field(rotated, angle), "90");
    let Value::Float(turn) = harness.value(rotated, angle) else {
        panic!("an angle");
    };
    assert!(
        (turn - core::f64::consts::FRAC_PI_2).abs() < 1e-12,
        "{turn}"
    );
    assert_eq!(harness.steps().len(), steps + 1);
}

#[test]
fn nodes_moving_geometry_cut_no_label_in_any_language() {
    let (document, nodes) = movers();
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
fn the_node_graph_moving_geometry_golden() {
    // Translate over Rotate geometry, Scale beside them: each says what it does.
    let (mut document, [.., transform]) = movers();
    (document.apply(Edit::RemoveNode(transform))).expect("removed");
    let mut harness = Harness::new(document);
    harness.view.is_framed = false;
    harness.frame();
    assert_golden(&mut harness, "node_graph_moving_geometry");
}
