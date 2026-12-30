//! Groups on the GPU (#517): a group blends with what lies below it as one layer, and what it
//! clips shows inside what it draws only, in the group and in an instance of it.

mod common;

use std::sync::Arc;

use common::{Session, assert_matches};
use koebi_canvas::{View, reference};
use koebi_core::{Extent, LinearRgba};
use koebi_doc::eval::{Evaluator, Program};
use koebi_doc::kinds::path_object;
use koebi_doc::ops::{self, NewPage, Shape};
use koebi_doc::{BlendMode, Document, Edit, NodeId, Value};
use koebi_geom::{Point, Vector};
use koebi_testkit::gpu_or_skip;

const WHITE: [f32; 4] = [1.0; 4];
const RED: [f32; 4] = [1.0, 0.0, 0.0, 1.0];
const GREEN: [f32; 4] = [0.0, 1.0, 0.0, 1.0];
const BLUE: [f32; 4] = [0.0, 0.0, 1.0, 1.0];
const YELLOW: [f32; 4] = [1.0, 1.0, 0.0, 1.0];
const CYAN: [f32; 4] = [0.0, 1.0, 1.0, 1.0];
const MAGENTA: [f32; 4] = [1.0, 0.0, 1.0, 1.0];

/// A document of one page 120 × 60, white.
fn document() -> (Document, NewPage) {
    let (mut doc, page) = ops::new_document().expect("a document");
    ops::resize_page(&mut doc, page.page, Vector::new(120.0, 60.0)).expect("resized");
    (doc, page)
}

/// A rectangle of `color` on top of `page`, `size` large, centered on `at`.
fn add(doc: &mut Document, page: NewPage, color: [f32; 4], at: [f64; 2], size: [f64; 2]) -> NodeId {
    let shape = Shape::Rectangle(Vector::new(size[0], size[1]));
    let object = ops::add_shape(doc, page.stack, shape).expect("a shape");
    doc.apply(Edit::SetInput {
        node: object,
        index: path_object::LOCATION.index(),
        value: Value::Vector(Vector::new(at[0], at[1])),
    })
    .expect("placed");
    let [r, g, b, a] = color;
    ops::set_fill(doc, object, Some(LinearRgba::new(r, g, b, a))).expect("filled");
    object
}

/// The page of `doc` drawn at one pixel per unit, checked against the CPU reference, then the
/// colors at the points `expected` names.
#[track_caller]
fn assert_shows(session: &mut Session<'_>, doc: &Document, expected: &[([f64; 2], [f32; 4])]) {
    let view = view();
    let pages: Vec<Arc<Program>> = Evaluator::new().programs(doc).to_vec();
    let pixels = session.render_pages(&pages, &view).expect("drawn");
    assert_matches(&pixels, &reference::render_pages(&pages, &view), &view);
    for &([x, y], color) in expected {
        let [px, py] = view.to_target(Point::new(x, y));
        #[allow(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "inside a small view"
        )]
        let pixel = pixels[py as usize * view.extent.width as usize + px as usize];
        let near = |(a, b): (&f32, f32)| (a - b).abs() < 2.0 / 255.0;
        assert!(
            pixel.iter().zip(color).all(near),
            "({x}, {y}): {pixel:?} is not {color:?}"
        );
    }
}

fn view() -> View {
    View {
        center: Point::new(60.0, 30.0),
        zoom: 1.0,
        extent: Extent::new(120, 60),
    }
}

#[test]
fn a_group_multiplies_what_lies_below_it_as_one_layer() {
    let Some(gpu) = gpu_or_skip("a_group_multiplies_what_lies_below_it_as_one_layer") else {
        return;
    };
    let (mut doc, page) = document();
    // A yellow band across the page's middle; a cyan then a magenta square, half over it, which
    // meet from 50 to 60.
    add(&mut doc, page, YELLOW, [60.0, 45.0], [120.0, 30.0]);
    let cyan = add(&mut doc, page, CYAN, [40.0, 30.0], [40.0, 40.0]);
    let magenta = add(&mut doc, page, MAGENTA, [70.0, 30.0], [40.0, 40.0]);
    let group = ops::group(&mut doc, &[cyan, magenta]).expect("grouped");
    let mut session = Session::new(&gpu, view().extent);
    let above = [([30.0, 20.0], CYAN), ([55.0, 20.0], MAGENTA)];
    assert_shows(&mut session, &doc, &above);
    assert_shows(&mut session, &doc, &[([30.0, 40.0], CYAN)]);

    ops::set_blend(&mut doc, group, BlendMode::Multiply).expect("blended");
    assert_shows(&mut session, &doc, &above);
    // Over the yellow: cyan gives green, magenta gives red, also where both members lie. Each
    // multiplying alone, they would give black there.
    let below = [
        ([30.0, 40.0], GREEN),
        ([55.0, 40.0], RED),
        ([80.0, 40.0], RED),
        ([110.0, 40.0], YELLOW),
    ];
    assert_shows(&mut session, &doc, &below);
    gpu.assert_no_validation_errors();
}

#[test]
fn what_a_group_clips_shows_inside_it_only_and_in_its_instance() {
    let Some(gpu) = gpu_or_skip("what_a_group_clips_shows_inside_it_only") else {
        return;
    };
    let (mut doc, page) = document();
    // Two red squares, from 10 to 20 and from 30 to 40, in a group; a blue bar across both, from
    // 5 to 45, clipped inside the group.
    let left = add(&mut doc, page, RED, [15.0, 30.0], [10.0, 40.0]);
    let right = add(&mut doc, page, RED, [35.0, 30.0], [10.0, 40.0]);
    let bar = add(&mut doc, page, BLUE, [25.0, 30.0], [40.0, 10.0]);
    let group = ops::group(&mut doc, &[left, right]).expect("grouped");
    ops::clip_inside(&mut doc, &[bar], group).expect("clipped");
    let shift = Vector::new(60.0, 0.0);
    ops::duplicate_linked(&mut doc, &[group], shift).expect("an instance");
    let expected: Vec<_> = [0.0, 60.0]
        .into_iter()
        .flat_map(|x| {
            [
                ([15.0 + x, 30.0], BLUE),
                ([35.0 + x, 30.0], BLUE),
                ([15.0 + x, 15.0], RED),
                ([35.0 + x, 45.0], RED),
                // Between the squares and beside them, the bar does not show.
                ([25.0 + x, 30.0], WHITE),
                ([7.0 + x, 30.0], WHITE),
                ([43.0 + x, 30.0], WHITE),
            ]
        })
        .collect();
    let mut session = Session::new(&gpu, view().extent);
    assert_shows(&mut session, &doc, &expected);
    gpu.assert_no_validation_errors();
}
