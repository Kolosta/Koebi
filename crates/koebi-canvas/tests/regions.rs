//! What a stroke covers, as geometry (#520): an object filled with the region Object to Geometry
//! gives of another draws what that one's stroke draws, its joins, caps and dashes, its fence
//! ticks, gaps and cuts with it.

mod common;

use std::sync::Arc;

use common::{Session, assert_matches};
use koebi_canvas::{View, reference};
use koebi_core::{Extent, LinearRgba};
use koebi_doc::eval::{Evaluator, Program};
use koebi_doc::instanced::StampMode;
use koebi_doc::kinds::{fill, object_to_geometry, path_object, stroke};
use koebi_doc::marks::{MarkObject, MarkShape, StrokeMark, StrokeRepeat, StrokeSettings};
use koebi_doc::ops::{self, Shape};
use koebi_doc::{
    Document, Edit, NodeId, Settings, SocketRef, SocketValue, StrokeCap, StrokeJoin, Value,
};
use koebi_geom::{Anchor, Dashes, FillRule, Path, Point, Spline, Subpath};
use koebi_testkit::gpu_or_skip;

const INK: LinearRgba = LinearRgba::new(0.05, 0.1, 0.4, 1.0);

fn set(doc: &mut Document, node: NodeId, index: usize, value: Value) {
    doc.apply(Edit::SetInput { node, index, value })
        .expect("a value of its type");
}

/// The node painting `object` first.
fn paint(doc: &Document, object: NodeId) -> NodeId {
    let paints = SocketRef::new(object, path_object::PAINTS.index());
    let link = doc.graph().links_into(paints)[0];
    doc.graph().link_of(link).expect("a paint").from.node
}

/// An open path of three corners, painted by a stroke 5 wide alone, its joins round and its caps
/// square, with `settings` as its dashes, repeats and marks; and an object filled with what that
/// stroke covers. The programs of both, each alone on its page.
fn drawn_and_covered(settings: StrokeSettings) -> [Arc<Program>; 2] {
    let (mut doc, page) = ops::new_document().expect("a document");
    let corners = [(10.0, 38.0), (24.0, 10.0), (36.0, 36.0), (54.0, 12.0)];
    let bent = Path {
        subpaths: vec![Subpath {
            anchors: (corners.iter())
                .map(|&(x, y)| Anchor::corner(Point::new(x, y)))
                .collect(),
            closed: false,
            spline: Spline::Bezier,
        }],
    };
    let object = ops::add_shape(&mut doc, page.stack, Shape::Path(bent)).expect("a path");
    let filled = paint(&doc, object);
    ops::remove_paint(&mut doc, object, filled).expect("no fill");
    let line = ops::add_stroke(&mut doc, object).expect("a stroke");
    set(&mut doc, line, stroke::WIDTH.index(), Value::Float(5.0));
    set(&mut doc, line, stroke::COLOR.index(), Value::Color(INK));
    let (cap, join) = (
        StrokeCap::Square.into_value(),
        StrokeJoin::Round.into_value(),
    );
    set(&mut doc, line, stroke::CAP.index(), cap);
    set(&mut doc, line, stroke::JOIN.index(), join);
    doc.apply(Edit::SetSettings {
        node: line,
        settings: Box::new(Settings::Stroke(Arc::new(settings))),
    })
    .expect("settings");
    let drawn = Arc::clone(&Evaluator::new().programs(&doc)[0]);
    // The other, in its place: what the stroke covers, whatever it reads.
    let region = doc.add_node(object_to_geometry::KIND).expect("a region");
    let input = object_to_geometry::OBJECT.index();
    ops::refer(&mut doc, &[], region, input, Some(object)).expect("referred");
    let empty = Shape::Path(Path::default());
    let covered = ops::add_shape(&mut doc, page.stack, empty).expect("a path");
    ops::link_into(
        &mut doc,
        &[],
        SocketRef::new(region, object_to_geometry::RESULT.index()),
        SocketRef::new(covered, path_object::GEOMETRY.index()),
        0,
    )
    .expect("linked");
    let filled = paint(&doc, covered);
    set(&mut doc, filled, fill::COLOR.index(), Value::Color(INK));
    let rule = FillRule::NonZero.into_value();
    set(&mut doc, filled, fill::RULE.index(), rule);
    ops::set_visible(&mut doc, object, false).expect("hidden");
    [drawn, Arc::clone(&Evaluator::new().programs(&doc)[0])]
}

/// How many pixels of `a` and `b` are further apart than a level of 255, and how far at most.
fn apart(a: &[[f32; 4]], b: &[[f32; 4]]) -> (usize, f32) {
    let deltas = a.iter().zip(b).map(|(a, b)| {
        (0..4)
            .map(|channel| (a[channel] - b[channel]).abs())
            .fold(0.0, f32::max)
    });
    deltas.fold((0, 0.0), |(count, most), delta| {
        (count + usize::from(delta > 1.5 / 255.0), delta.max(most))
    })
}

#[test]
fn a_region_filled_draws_what_its_stroke_draws() {
    let Some(gpu) = gpu_or_skip("a_region_filled_draws_what_its_stroke_draws") else {
        return;
    };
    let extent = Extent::new(256, 192);
    let mut session = Session::new(&gpu, extent);
    let view = View {
        center: Point::new(32.0, 24.0),
        zoom: 4.0,
        extent,
    };
    let circle = |size: f64| MarkObject {
        size,
        percent: false,
        ..MarkObject::default()
    };
    let mark = |at: f64, object: MarkObject| StrokeMark {
        at,
        objects: vec![object],
        ..StrokeMark::default()
    };
    let gap = MarkObject {
        shape: MarkShape::Gap,
        gap_objects: [vec![circle(4.0)], Vec::new()],
        ..circle(8.0)
    };
    let cut = MarkObject {
        mode: StampMode::Subtract,
        ..circle(1.5)
    };
    // Behind the line, off it: drawn apart from it.
    let beside = MarkObject {
        mode: StampMode::Blend,
        ..circle(3.0)
    };
    // `crossing`: the pixels two edges may cross in, where the region alone is exact. An outline
    // crossing itself there covers the pixel by the sum of its parts, and an eraser takes its
    // share of what the line covers.
    for (what, settings, crossing) in [
        ("plain", StrokeSettings::default(), 0),
        (
            "dashed",
            StrokeSettings {
                dashes: Dashes {
                    pattern: vec![8.0, 7.0],
                    ..Dashes::default()
                },
                ..StrokeSettings::default()
            },
            8,
        ),
        (
            "ticked and opened",
            StrokeSettings {
                repeats: vec![StrokeRepeat::default()],
                marks: vec![mark(0.5, gap)],
                ..StrokeSettings::default()
            },
            0,
        ),
        (
            "cut, an object over it",
            StrokeSettings {
                marks: vec![mark(0.2, cut), mark(0.7, beside)],
                ..StrokeSettings::default()
            },
            16,
        ),
    ] {
        let [drawn, covered] = drawn_and_covered(settings);
        let line = session.render(&drawn, &view).expect("drawn");
        let region = session.render(&covered, &view).expect("drawn");
        assert_matches(&region, &reference::render(&covered, &view), &view);
        let (count, most) = apart(&line, &region);
        assert!(count <= crossing, "{what}: {count} pixels, {most} at most");
        assert!(most < 0.25, "{what}: {most}");
        let inked = region.iter().filter(|pixel| pixel[2] < 0.9).count();
        assert!(inked > 1000, "{what}: {inked} pixels drawn");
    }
    gpu.assert_no_validation_errors();
}
