use koebi_doc::eval::Evaluator;
use koebi_doc::ops::{self, Shape};
use koebi_doc::session::{DefaultStroke, NewMark};
use koebi_geom::{Path, Spline, Subpath};

use super::*;

/// A session in Line Mark mode over a stroked line from (0, 0) to (100, 0) with a dash tick
/// at a quarter, and an unstroked square; the line, its stroke and the programs.
fn session() -> (Session, NodeId, NodeId, Vec<Arc<Program>>) {
    let (mut document, page) = ops::new_document().unwrap();
    let line = Path {
        subpaths: vec![Subpath {
            anchors: vec![
                koebi_geom::Anchor::corner(Point::new(0.0, 0.0)),
                koebi_geom::Anchor::corner(Point::new(100.0, 0.0)),
            ],
            closed: false,
            spline: Spline::Bezier,
        }],
    };
    let object = ops::add_shape(&mut document, page.stack, Shape::Path(line)).unwrap();
    let stroke = DefaultStroke {
        color: koebi_core::LinearRgba::new(0.0, 0.0, 0.0, 1.0),
        width: 2.0,
    };
    ops::set_stroke(&mut document, object, Some(stroke)).unwrap();
    let top = ops::mark_strokes(&document, object).last().unwrap();
    ops::set_marks(&mut document, top, vec![NewMark::tick(0, 0.25)]).unwrap();
    ops::add_shape(
        &mut document,
        page.stack,
        Shape::Rectangle(Vector::new(10.0, 10.0)),
    )
    .unwrap();
    let mut evaluator = Evaluator::new();
    let pages = evaluator.programs(&document).to_vec();
    let mut session = Session::new(document);
    session.set_mode(Mode::LineMark).unwrap();
    (session, object, top, pages)
}

#[allow(clippy::cast_possible_truncation, reason = "test coordinates, small")]
fn screen(point: Point) -> Vec2 {
    Vec2::new(point.x as f32, point.y as f32)
}

fn world(point: Vec2) -> Point {
    Point::new(f64::from(point.x), f64::from(point.y))
}

#[test]
fn the_lines_of_strokes_and_their_marks_are_gathered_in_line_mark_mode_alone() {
    let (mut session, object, stroke, pages) = session();
    let mut lines = Lines::default();
    lines.refresh(&session, 0, &pages);
    assert_eq!(lines.stroked.len(), 1);
    assert_eq!(lines.stroked[0].object, object);
    assert_eq!(
        lines.handles,
        [Handle {
            mark: MarkRef { stroke, index: 0 },
            at: Point::new(25.0, 0.0),
            tangent: Vector::new(1.0, 0.0),
            phase: MarkPhase::Dash,
        }]
    );
    // Object mode shows none.
    session.set_mode(Mode::Object).unwrap();
    lines.refresh(&session, 0, &pages);
    assert_eq!((lines.stroked.len(), lines.handles.len()), (0, 0));
}

#[test]
fn aiming_takes_the_nearest_point_of_a_line_within_reach_as_a_share_of_its_length() {
    let (session, object, stroke, pages) = session();
    let mut lines = Lines::default();
    lines.refresh(&session, 0, &pages);
    let aim = lines.aim(&world, Vec2::new(60.0, 10.0), 14.0).unwrap();
    assert_eq!((aim.object, aim.stroke, aim.contour), (object, stroke, 0));
    assert!((aim.at - 0.6).abs() < 1e-9, "{aim:?}");
    assert_eq!(aim.point, Point::new(60.0, 0.0));
    assert_eq!(lines.aim(&world, Vec2::new(60.0, 20.0), 14.0), None);
    // The tick's handle is picked within reach, not beyond.
    assert_eq!(
        lines.pick(&screen, Vec2::new(28.0, 4.0), 9.0),
        Some(MarkRef { stroke, index: 0 })
    );
    assert_eq!(lines.pick(&screen, Vec2::new(40.0, 0.0), 9.0), None);
    // What the pointer aims at: the mark over the line it lies on, the line elsewhere.
    let design = DesignSystem::new(&koebi_tokens::KOEBI).unwrap();
    let style = LineMarkStyle::resolve(&design);
    let ways: (&dyn Fn(Point) -> Vec2, &dyn Fn(Vec2) -> Point) = (&screen, &world);
    assert_eq!(
        lines.aimed(ways, Vec2::new(26.0, 2.0), &style),
        Some(Aimed::Mark(MarkRef { stroke, index: 0 }))
    );
    assert!(matches!(
        lines.aimed(ways, Vec2::new(70.0, 2.0), &style),
        Some(Aimed::Line(Aim { object: o, .. })) if o == object
    ));
    assert_eq!(lines.aimed(ways, Vec2::new(70.0, 60.0), &style), None);
}

/// An L of two legs 10 long, from (0, 0) to (10, 0) then up to (10, 10), stroked, its object
/// scaled by (3, 1), in Line Mark mode; its stroke and the programs.
fn scaled_l() -> (Session, NodeId, Vec<Arc<Program>>) {
    let (mut document, page) = ops::new_document().unwrap();
    let corners = [(0.0, 0.0), (10.0, 0.0), (10.0, 10.0)];
    let l = Path {
        subpaths: vec![Subpath {
            anchors: corners
                .map(|(x, y)| koebi_geom::Anchor::corner(Point::new(x, y)))
                .to_vec(),
            closed: false,
            spline: Spline::Bezier,
        }],
    };
    let object = ops::add_shape(&mut document, page.stack, Shape::Path(l)).unwrap();
    let stroke = DefaultStroke {
        color: koebi_core::LinearRgba::new(0.0, 0.0, 0.0, 1.0),
        width: 1.0,
    };
    ops::set_stroke(&mut document, object, Some(stroke)).unwrap();
    let scaled = koebi_geom::Transform {
        scale: Vector::new(3.0, 1.0),
        ..koebi_geom::Transform::IDENTITY
    };
    ops::set_transform(&mut document, object, scaled).unwrap();
    let top = ops::mark_strokes(&document, object).last().unwrap();
    let mut evaluator = Evaluator::new();
    let pages = evaluator.programs(&document).to_vec();
    let mut session = Session::new(document);
    session.set_mode(Mode::LineMark).unwrap();
    (session, top, pages)
}

#[test]
fn marks_are_measured_in_their_objects_space_as_evaluation_places_them() {
    let (mut session, stroke, pages) = scaled_l();
    let mut lines = Lines::default();
    lines.refresh(&session, 0, &pages);
    // In the world the first leg is 30 long and the second 10; in the object's space both are
    // 10: the corner lies halfway, the first leg's middle at a quarter.
    let corner = lines.aim(&world, Vec2::new(31.0, -1.0), 14.0).unwrap();
    assert!((corner.at - 0.5).abs() < 1e-9, "{corner:?}");
    assert_eq!(corner.point, Point::new(30.0, 0.0));
    // A point of the second leg one unit up lies a tenth of the way along it.
    let up = lines.aim(&world, Vec2::new(30.0, 1.0), 14.0).unwrap();
    assert!((up.at - 0.55).abs() < 1e-9, "{up:?}");
    let middle = lines.aim(&world, Vec2::new(15.0, 1.0), 14.0).unwrap();
    assert!((middle.at - 0.25).abs() < 1e-9, "{middle:?}");
    // Three quarters lie halfway up the second leg, in the world as evaluation draws it.
    let (at, tangent) = lines.stroked[0].place(0, 0.75).unwrap();
    assert!((at - Point::new(30.0, 5.0)).length() < 1e-9, "{at:?}");
    assert!(
        (tangent - Vector::new(0.0, 1.0)).length() < 1e-9,
        "{tangent:?}"
    );
    // A mark placed where the pointer aimed shows its handle there.
    session
        .run("Set marks", |document| {
            ops::set_marks(document, stroke, vec![NewMark::tick(0, middle.at)])
        })
        .unwrap();
    lines.refresh(&session, 0, &pages);
    assert!((lines.handles[0].at - Point::new(15.0, 0.0)).length() < 1e-9);
    // The ends and every corner of a contour of several segments place back on themselves.
    for (share, point) in [(0.0, (0.0, 0.0)), (1.0, (30.0, 10.0))] {
        let (at, _) = lines.stroked[0].place(0, share).unwrap();
        assert!(
            (at - Point::new(point.0, point.1)).length() < 1e-9,
            "{share}: {at:?}"
        );
    }
}
