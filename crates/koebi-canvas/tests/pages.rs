//! A document's pages in one view (ADR 0029): each page's background at its place, its content
//! over it, and a page that clips its content showing it only inside, to the eye and to picks.

mod common;

use std::sync::Arc;

use common::{Session, assert_matches};
use koebi_canvas::{View, reference};
use koebi_core::{Extent, LinearRgba};
use koebi_doc::eval::{Evaluator, Program};
use koebi_doc::kinds::path_object;
use koebi_doc::ops::{self, Shape};
use koebi_doc::{Document, Edit, NodeId, Value};
use koebi_geom::{Point, Vector};
use koebi_testkit::gpu_or_skip;

const RED: LinearRgba = LinearRgba::new(1.0, 0.0, 0.0, 1.0);

/// Two pages 100 × 80, the second 20 to the right of the first; a red bar 40 × 20 across the
/// first page's right edge, from 80 to 120; the first page's id and the bar.
fn document() -> (Document, NodeId, NodeId) {
    let (mut doc, first) = ops::new_document().expect("a document");
    ops::resize_page(&mut doc, first.page, Vector::new(100.0, 80.0)).expect("resized");
    let second = ops::add_page(&mut doc).expect("a page");
    ops::resize_page(&mut doc, second.page, Vector::new(100.0, 80.0)).expect("resized");
    let bar = ops::add_shape(
        &mut doc,
        first.stack,
        Shape::Rectangle(Vector::new(40.0, 20.0)),
    )
    .expect("a shape");
    doc.apply(Edit::SetInput {
        node: bar,
        index: path_object::LOCATION.index(),
        value: Value::Vector(Vector::new(100.0, 40.0)),
    })
    .expect("placed");
    ops::set_fill(&mut doc, bar, Some(RED)).expect("red");
    (doc, first.page, bar)
}

/// The view of both pages at one pixel per unit: 240 × 100 from (-10, -10).
fn view() -> View {
    View {
        center: Point::new(110.0, 40.0),
        zoom: 1.0,
        extent: Extent::new(240, 100),
    }
}

/// The pixel of `pixels` at document point (`x`, `y`) of `view`.
fn at(pixels: &[[f32; 4]], view: &View, x: f64, y: f64) -> [f32; 4] {
    let [px, py] = view.to_target(Point::new(x, y));
    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "inside a small view"
    )]
    let index = py as usize * view.extent.width as usize + px as usize;
    pixels[index]
}

#[track_caller]
fn assert_color(pixel: [f32; 4], expected: [f32; 4]) {
    assert!(
        pixel
            .iter()
            .zip(expected)
            .all(|(a, b)| (a - b).abs() < 2.0 / 255.0),
        "{pixel:?} is not {expected:?}"
    );
}

#[test]
fn pages_draw_at_their_places_and_a_clipping_page_hides_its_content_outside() {
    let Some(gpu) = gpu_or_skip("pages_draw_at_their_places") else {
        return;
    };
    let (mut doc, first, bar) = document();
    let view = view();
    let mut evaluator = Evaluator::new();
    let pages: Vec<Arc<Program>> = evaluator.programs(&doc).to_vec();
    assert_eq!(pages.len(), 2);
    let mut session = Session::new(&gpu, view.extent);
    let pixels = session.render_pages(&pages, &view).expect("drawn");
    assert_matches(&pixels, &reference::render_pages(&pages, &view), &view);
    let (white, red, clear) = ([1.0; 4], [1.0, 0.0, 0.0, 1.0], [0.0; 4]);
    // Each page's background where it lies; nothing around or between them.
    assert_color(at(&pixels, &view, 10.0, 10.0), white);
    assert_color(at(&pixels, &view, 150.0, 10.0), white);
    assert_color(at(&pixels, &view, 110.0, 10.0), clear);
    assert_color(at(&pixels, &view, -5.0, 40.0), clear);
    // The bar crosses the gap.
    assert_color(at(&pixels, &view, 90.0, 40.0), red);
    assert_color(at(&pixels, &view, 110.0, 40.0), red);
    // Nothing changed: nothing is drawn again.
    assert!(session.render_pages(&pages, &view).is_none());
    let pick = |session: &mut Session<'_>, x: f64, y: f64| {
        session.target.pick(view.to_target(Point::new(x, y)), 0.0)
    };
    assert_eq!(pick(&mut session, 110.0, 40.0), Some(bar));

    // Clipped, the first page shows the bar only inside; outside, a pick finds nothing.
    ops::set_page_clip(&mut doc, first, true).expect("clipped");
    let pages: Vec<Arc<Program>> = evaluator.programs(&doc).to_vec();
    let pixels = session.render_pages(&pages, &view).expect("drawn again");
    assert_matches(&pixels, &reference::render_pages(&pages, &view), &view);
    assert_color(at(&pixels, &view, 90.0, 40.0), red);
    assert_color(at(&pixels, &view, 110.0, 40.0), clear);
    assert_eq!(pick(&mut session, 90.0, 40.0), Some(bar));
    assert_eq!(pick(&mut session, 110.0, 40.0), None);

    // Moved, the page takes its content along.
    ops::move_page(&mut doc, first, Vector::new(0.0, -50.0)).expect("moved");
    let pages: Vec<Arc<Program>> = evaluator.programs(&doc).to_vec();
    let pixels = session.render_pages(&pages, &view).expect("drawn again");
    assert_color(at(&pixels, &view, 90.0, -10.0 + 0.5), red);
    assert_color(at(&pixels, &view, 50.0, 40.0), clear);
    gpu.assert_no_validation_errors();
}
