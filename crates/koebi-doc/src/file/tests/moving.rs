//! A Transform geometry of a graph format before 12, which had no values of its own: it reads
//! with values that move nothing, and moves by its transform alone, as it did.

use koebi_geom::{Affine, Vector};

use super::super::*;
use super::shown::of_format;
use super::{copy, each_of, file_of, keep, with_graph};
use crate::kinds::transform_geometry;
use crate::ops::{self, Shape};
use crate::value::Value;
use crate::{Edit, SocketValue};

/// `bytes` with no value of `names` in any Transform geometry's record, as a format before 12
/// wrote it.
fn without_inputs(bytes: &[u8], names: &'static [&'static str]) -> Vec<u8> {
    with_graph(bytes, |record| {
        each_of(record, "nodes", &|_, node| {
            if node.text("kind").unwrap() != Some(transform_geometry::KIND.id) {
                return copy(node, &keep);
            }
            let mut writer = copy(node, &|writer, field| {
                if field.name != "inputs" {
                    keep(writer, field);
                }
            });
            if let Some(inputs) = node.record("inputs").unwrap() {
                let kept = copy(&inputs, &|writer, field| {
                    if !names.contains(&field.name) {
                        keep(writer, field);
                    }
                });
                writer.record("inputs", kept);
            }
            writer
        })
    })
}

#[test]
fn an_older_transform_geometry_moves_by_its_transform_alone() {
    let (mut doc, page) = ops::new_document().expect("a document");
    let square = Shape::Rectangle(Vector::new(10.0, 10.0));
    let object = ops::add_shape(&mut doc, page.stack, square).expect("a square");
    let moved = ops::add_modifier(&mut doc, object, transform_geometry::KIND).expect("a modifier");
    let transform = Affine::translate(Vector::new(3.0, 4.0)) * Affine::rotate(0.5);
    doc.apply(Edit::SetInput {
        node: moved,
        index: transform_geometry::TRANSFORM.index(),
        value: transform.into_value(),
    })
    .expect("set");
    let bytes = write(&file_of(doc.clone()));
    let names = &["Translation", "Rotation", "Scale", "Pivot"];
    let older = of_format(&without_inputs(&bytes, names), 11);
    assert_ne!(older, of_format(&bytes, 11), "the values are written");
    let (file, issues) = read(&older).expect("a document");
    assert_eq!(issues, []);
    // The same document: its own values move nothing, its transform stays.
    assert_eq!(file.document.content(), doc.content());
    let node = file.document.graph().node(moved).expect("the modifier");
    let value = |index: usize| node.input(index).cloned();
    assert_eq!(
        value(transform_geometry::TRANSFORM.index()),
        Some(Value::Transform(transform))
    );
    assert_eq!(
        value(transform_geometry::SCALE.index()),
        Some(Value::Vector(Vector::new(1.0, 1.0)))
    );
}
