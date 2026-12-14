use koebi_doc::Selection;
use koebi_doc::clipboard::CopiedMark;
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
            line: 0,
            contour: 0,
            share: 0.25,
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

#[test]
fn a_line_whose_geometry_stayed_is_kept_as_measured_when_the_programs_change() {
    let (mut session, _, stroke, _) = session();
    let mut evaluator = Evaluator::new();
    let pages = evaluator.programs(session.document()).to_vec();
    let mut lines = Lines::default();
    lines.refresh(&session, 0, &pages);
    let measured = lines.stroked[0].contours.as_ptr();
    // A mark moved: the programs change, the line does not, nor its measures.
    session
        .run("Set marks", |document| {
            ops::set_marks(document, stroke, vec![NewMark::tick(0, 0.5)])
        })
        .unwrap();
    let again = evaluator.programs(session.document()).to_vec();
    assert_ne!(again[0].revision(), pages[0].revision());
    lines.refresh(&session, 0, &again);
    assert_eq!(lines.stroked.len(), 1);
    assert_eq!(lines.handles[0].at, Point::new(50.0, 0.0));
    assert!(core::ptr::eq(lines.stroked[0].contours.as_ptr(), measured));
    // The object moved: its line is measured again, its handles where it went.
    let object = lines.stroked[0].object;
    session
        .run("Move", |document| {
            ops::set_location(document, object, Vector::new(0.0, 40.0))
        })
        .unwrap();
    let moved = evaluator.programs(session.document()).to_vec();
    lines.refresh(&session, 0, &moved);
    assert!(!core::ptr::eq(lines.stroked[0].contours.as_ptr(), measured));
    assert!((lines.handles[0].at - Point::new(50.0, 40.0)).length() < 1e-9);
}

#[test]
fn boxes_hold_the_marks_whose_handles_lie_inside() {
    let (session, _, stroke, pages) = session();
    let mut lines = Lines::default();
    lines.refresh(&session, 0, &pages);
    let mut inside = Vec::new();
    let around = Rect::from_min_max(Vec2::new(20.0, -5.0), Vec2::new(30.0, 5.0));
    lines.boxed(&screen, around, &mut inside);
    assert_eq!(inside, [MarkRef { stroke, index: 0 }]);
    inside.clear();
    let beside = Rect::from_min_max(Vec2::new(30.0, -5.0), Vec2::new(90.0, 5.0));
    lines.boxed(&screen, beside, &mut inside);
    assert_eq!(inside, []);
}

#[test]
fn a_slide_takes_the_grabbed_mark_to_the_pointer_and_the_others_as_far_in_the_world() {
    // The scaled L: 30 along x, then 10 up, in the world; both legs 10 long in its own space.
    let (mut session, stroke, pages) = scaled_l();
    let ticks = vec![NewMark::tick(0, 0.1), NewMark::tick(0, 0.5)];
    session
        .run("Set marks", |document| {
            ops::set_marks(document, stroke, ticks)
        })
        .unwrap();
    let mut lines = Lines::default();
    lines.refresh(&session, 0, &pages);
    let (first, corner) = (MarkRef { stroke, index: 0 }, MarkRef { stroke, index: 1 });
    let mut selection = Selection::default();
    selection.select_mark(first);
    selection.select_mark(corner);
    // Only a selected mark is grabbed.
    assert!(Slide::new(&lines, &Selection::default(), first).is_none());
    let mut slide = Slide::new(&lines, &selection, first).unwrap();
    assert_eq!(slide.marks(), [first, corner]);
    // The first mark lies 6 along in the world: the pointer near 12 along takes it there, and
    // the corner mark (30 along) 6 farther, 6 up the second leg, at 0.5 + 6 / 20.
    slide.to(Point::new(12.0, 3.0));
    let share = |slide: &Slide, mark| slide.share(mark).unwrap();
    assert!((share(&slide, first) - 0.2).abs() < 1e-9, "{slide:?}");
    assert!((share(&slide, corner) - 0.8).abs() < 1e-9, "{slide:?}");
    // Past the end of an open line, they stop there.
    slide.to(Point::new(29.0, 0.0));
    assert!((share(&slide, corner) - 1.0).abs() < 1e-9);
    // Back past the start, the first mark stops there, the other one as far as it went.
    slide.to(Point::new(-5.0, 0.0));
    assert!(share(&slide, first).abs() < 1e-9);
    assert!((share(&slide, corner) - 0.4).abs() < 1e-9, "{slide:?}");
    assert_eq!(slide.share(MarkRef { stroke, index: 5 }), None);
}

/// A stroked square 40 around, its marks `marks`, in Line Mark mode; its stroke and the
/// programs.
fn square(marks: Vec<StrokeMark>) -> (Session, NodeId, Vec<Arc<Program>>) {
    let (mut document, page) = ops::new_document().unwrap();
    let square = ops::add_shape(
        &mut document,
        page.stack,
        Shape::Rectangle(Vector::new(10.0, 10.0)),
    )
    .unwrap();
    let stroke = DefaultStroke {
        color: koebi_core::LinearRgba::new(0.0, 0.0, 0.0, 1.0),
        width: 1.0,
    };
    ops::set_stroke(&mut document, square, Some(stroke)).unwrap();
    let top = ops::mark_strokes(&document, square).last().unwrap();
    ops::set_marks(&mut document, top, marks).unwrap();
    let mut evaluator = Evaluator::new();
    let pages = evaluator.programs(&document).to_vec();
    let mut session = Session::new(document);
    session.set_mode(Mode::LineMark).unwrap();
    (session, top, pages)
}

#[test]
fn around_a_closed_contour_a_slide_goes_on_past_its_start() {
    // A square 40 around, its marks at its start and halfway.
    let (session, top, pages) = square(vec![NewMark::tick(0, 0.0), NewMark::tick(0, 0.5)]);
    let mut lines = Lines::default();
    lines.refresh(&session, 0, &pages);
    let (start, half) = (
        MarkRef {
            stroke: top,
            index: 0,
        },
        MarkRef {
            stroke: top,
            index: 1,
        },
    );
    let mut selection = Selection::default();
    selection.select_mark(start);
    selection.select_mark(half);
    let mut slide = Slide::new(&lines, &selection, half).unwrap();
    // Walk the half mark a quarter turn on at a time, by the corners it reaches: each step
    // goes on from the last, and the start mark goes around with it, past the start.
    let at = |share: f64| lines.stroked[0].place(0, share).unwrap().0;
    let wrapped = |share: f64| share.rem_euclid(1.0);
    let near = |a: f64, b: f64| (a - b).abs() < 1e-9 || (a - b).abs() > 1.0 - 1e-9;
    let quarters = |count: u8| 0.25 * f64::from(count);
    for (count, toward) in (1..).zip([0.75, 1.0, 0.25, 0.5]) {
        assert!(slide.to(at(toward)));
        let went = quarters(count);
        assert!(
            near(share_of(&slide, half), wrapped(0.5 + went)),
            "{count}: {slide:?}"
        );
        assert!(
            near(share_of(&slide, start), wrapped(went)),
            "{count}: {slide:?}"
        );
    }
    // The same pointer again slides nothing; one nowhere neither.
    assert!(!slide.to(at(0.5)));
    assert!(!slide.to(Point::new(f64::NAN, 0.0)));
    // Back the other way, past the start again: the marks follow, a quarter turn at a time.
    for (count, toward) in (1..).zip([0.25, 0.0, 0.75]) {
        assert!(slide.to(at(toward)));
        let went = 1.0 - quarters(count);
        assert!(
            near(share_of(&slide, half), wrapped(0.5 + went)),
            "{count}: {slide:?}"
        );
        assert!(
            near(share_of(&slide, start), wrapped(went)),
            "{count}: {slide:?}"
        );
    }
    // Back where it began, each mark lies exactly where it was: the start, not its end.
    assert!(slide.to(at(0.5)));
    assert_eq!(share_of(&slide, start).to_bits(), 0.0_f64.to_bits());
    assert_eq!(share_of(&slide, half).to_bits(), 0.5_f64.to_bits());
}

fn share_of(slide: &Slide, mark: MarkRef) -> f64 {
    slide.share(mark).unwrap()
}

#[test]
fn the_selected_mark_nearest_the_pointer_is_found_with_the_middle_of_the_selected() {
    let (mut session, _, stroke, pages) = session();
    session
        .run("Add", |document| {
            ops::add_mark(document, stroke, NewMark::tick(0, 0.75))
        })
        .unwrap();
    let mut lines = Lines::default();
    lines.refresh(&session, 0, &pages);
    let (quarter, three) = (MarkRef { stroke, index: 0 }, MarkRef { stroke, index: 1 });
    // Nothing selected: nothing to find.
    let none = Selection::default();
    assert_eq!(
        lines.selected_near(&none, &screen, Vec2::new(70.0, 5.0)),
        None
    );
    assert_eq!(lines.selected(&none).count(), 0);
    let mut both = Selection::default();
    both.select_mark(quarter);
    both.select_mark(three);
    let (near, middle) = lines
        .selected_near(&both, &screen, Vec2::new(70.0, 5.0))
        .unwrap();
    assert_eq!(near, three);
    assert!((middle - Point::new(50.0, 0.0)).length() < 1e-9);
    let mut selected: Vec<MarkRef> = lines.selected(&both).collect();
    selected.sort_unstable();
    assert_eq!(selected, [quarter, three]);
}

#[test]
fn a_slide_to_a_distance_goes_from_where_the_marks_began_around_a_closed_contour() {
    // A square 40 around, a mark halfway.
    let (mut document, page) = ops::new_document().unwrap();
    let square = ops::add_shape(
        &mut document,
        page.stack,
        Shape::Rectangle(Vector::new(10.0, 10.0)),
    )
    .unwrap();
    let stroke = DefaultStroke {
        color: koebi_core::LinearRgba::new(0.0, 0.0, 0.0, 1.0),
        width: 1.0,
    };
    ops::set_stroke(&mut document, square, Some(stroke)).unwrap();
    let top = ops::mark_strokes(&document, square).last().unwrap();
    ops::set_marks(&mut document, top, vec![NewMark::tick(0, 0.5)]).unwrap();
    let mut evaluator = Evaluator::new();
    let pages = evaluator.programs(&document).to_vec();
    let mut session = Session::new(document);
    session.set_mode(Mode::LineMark).unwrap();
    let mut lines = Lines::default();
    lines.refresh(&session, 0, &pages);
    let half = MarkRef {
        stroke: top,
        index: 0,
    };
    let mut selection = Selection::default();
    selection.select_mark(half);
    let mut slide = Slide::new(&lines, &selection, half).unwrap();
    // Three quarters on, past the start; then from where it began again, not from there.
    slide.go_to(30.0);
    assert!((share_of(&slide, half) - 0.25).abs() < 1e-9, "{slide:?}");
    slide.go_to(-30.0);
    assert!((share_of(&slide, half) - 0.75).abs() < 1e-9, "{slide:?}");
    // None: exactly where it was.
    slide.go_to(0.0);
    assert_eq!(share_of(&slide, half).to_bits(), 0.5_f64.to_bits());
}

#[test]
fn objects_show_mirrored_by_their_side_or_by_their_line_placed_mirrored_not_both() {
    let (mut session, object, stroke, pages) = session();
    let circle = NewMark::default().mark(0, 0.5);
    session
        .run("Add", |document| ops::add_mark(document, stroke, circle))
        .unwrap();
    let mark = MarkRef { stroke, index: 1 };
    let mut lines = Lines::default();
    lines.refresh(&session, 0, &pages);
    let settings = |session: &Session| {
        ops::stroke_settings(session.document(), stroke)
            .unwrap()
            .marks[1]
            .clone()
    };
    let mirrored = |lines: &Lines, settings: &StrokeMark| {
        let mut flags = Vec::new();
        assert!(lines.mirrored(mark, settings, &mut flags));
        flags
    };
    // On the center, as on the left: mirrored. On the right: not.
    let mut placed = settings(&session);
    assert_eq!(mirrored(&lines, &placed), [true]);
    placed.side = koebi_doc::marks::MarkSide::Right;
    assert_eq!(mirrored(&lines, &placed), [false]);
    // A mark that does not show tells nothing.
    let mut flags = Vec::new();
    let hidden = MarkRef { stroke, index: 9 };
    assert!(!lines.mirrored(hidden, &placed, &mut flags));
    assert_eq!(flags, []);
    // The line's object mirrored in the world: the other way round.
    let flipped = koebi_geom::Transform {
        scale: Vector::new(-1.0, 1.0),
        ..koebi_geom::Transform::IDENTITY
    };
    session
        .run("Flip", |document| {
            ops::set_transform(document, object, flipped)
        })
        .unwrap();
    let mut evaluator = Evaluator::new();
    let flipped_pages = evaluator.programs(session.document()).to_vec();
    lines.refresh(&session, 0, &flipped_pages);
    assert_eq!(mirrored(&lines, &settings(&session)), [false]);
}

#[test]
fn a_copy_keeps_how_far_after_the_first_each_selected_mark_lies_in_the_world() {
    // The scaled L: 30 along x, then 10 up, in the world; both legs 10 long in its own space.
    let (mut session, stroke, pages) = scaled_l();
    let placed = vec![
        NewMark::tick(0, 0.1),
        NewMark::default().mark(0, 0.5),
        NewMark::tick(0, 0.75),
    ];
    session
        .run("Set marks", |document| {
            ops::set_marks(document, stroke, placed)
        })
        .unwrap();
    let mut lines = Lines::default();
    lines.refresh(&session, 0, &pages);
    let mut selection = Selection::default();
    assert_eq!(lines.copied(&selection, session.document()), []);
    // The corner mark lies 30 along in the world, the last 35: it is copied 5 after the first.
    // A mark that does not show is not copied.
    for index in [2, 7, 1] {
        selection.select_mark(MarkRef { stroke, index });
    }
    let copied = lines.copied(&selection, session.document());
    let marks = &ops::stroke_settings(session.document(), stroke)
        .unwrap()
        .marks;
    assert_eq!(copied.len(), 2, "{copied:?}");
    assert_eq!((&copied[0].mark, &copied[1].mark), (&marks[1], &marks[2]));
    assert_after(&copied, &[0.0, 5.0]);
}

/// Asserts that the marks `copied` lie `after` the first of their contour, in the world.
#[track_caller]
fn assert_after(copied: &[CopiedMark], after: &[f64]) {
    let got: Vec<f64> = copied.iter().map(|copied| copied.after).collect();
    assert_eq!(got.len(), after.len(), "{got:?} is not {after:?}");
    for (got_one, want) in got.iter().zip(after) {
        assert!((got_one - want).abs() < 1e-9, "{got:?} is not {after:?}");
    }
}

#[test]
fn around_a_closed_contour_a_copy_starts_after_the_widest_gap_between_its_marks() {
    // A square 40 around: marks 2 after its start, halfway, and 2 before its start.
    let ticks = [0.05, 0.5, 0.95]
        .map(|share| NewMark::tick(0, share))
        .to_vec();
    let (session, stroke, pages) = square(ticks);
    let mut lines = Lines::default();
    lines.refresh(&session, 0, &pages);
    let copy = |indices: &[u32]| {
        let mut selection = Selection::default();
        for &index in indices {
            selection.select_mark(MarkRef { stroke, index });
        }
        lines.copied(&selection, session.document())
    };
    // On either side of the start, 4 apart across it: the one before the start comes first.
    assert_after(&copy(&[0, 2]), &[4.0, 0.0]);
    // All three: the widest gaps lie on either side of the middle one, the first of them
    // before it; the marks keep their spacing around the contour.
    assert_after(&copy(&[0, 1, 2]), &[22.0, 0.0, 18.0]);
    // Evenly spread, the marks start where the contour does.
    let quarters = [0.0, 0.25, 0.5, 0.75]
        .map(|share| NewMark::tick(0, share))
        .to_vec();
    let (session, stroke, pages) = square(quarters);
    let mut lines = Lines::default();
    lines.refresh(&session, 0, &pages);
    let mut selection = Selection::default();
    for index in 0..4 {
        selection.select_mark(MarkRef { stroke, index });
    }
    let copied = lines.copied(&selection, session.document());
    assert_after(&copied, &[0.0, 10.0, 20.0, 30.0]);
}

/// Asserts that `paste` would add marks to `stroke` at `shares` of its contour's length.
#[track_caller]
fn assert_laid(paste: &Paste, lines: &Lines, stroke: NodeId, shares: &[f64]) {
    let (on, laid) = paste.marks(lines).unwrap();
    assert_eq!(on, stroke);
    let at: Vec<f64> = laid.iter().map(|mark| mark.at).collect();
    assert_eq!(at.len(), shares.len());
    for (at, share) in at.iter().zip(shares) {
        assert!((at - share).abs() < 1e-9, "{at:?} is not {shares:?}");
    }
}

#[test]
fn a_paste_lays_the_first_mark_nearest_the_pointer_at_any_distance_and_the_others_as_far() {
    let (mut session, stroke, pages) = scaled_l();
    let mut lines = Lines::default();
    lines.refresh(&session, 0, &pages);
    assert_eq!(Paste::new(&[]), None);
    let (dash, circle) = (NewMark::tick(0, 0.9), NewMark::default().mark(0, 0.9));
    let copied = [
        CopiedMark {
            mark: dash.clone(),
            after: 0.0,
        },
        CopiedMark {
            mark: circle.clone(),
            after: 12.0,
        },
    ];
    let mut paste = Paste::new(&copied).unwrap();
    assert_eq!((paste.aimed(), paste.marks(&lines)), (None, None));
    // 50 below the first leg, 3 along it in the world, a tenth of it in its own space: the
    // first mark goes there, the other 12 farther, at 15 in the world, halfway along the leg.
    assert!(paste.aim(&lines, Point::new(3.0, -50.0)));
    assert_eq!(
        paste.aimed().map(|aim| aim.point),
        Some(Point::new(3.0, 0.0))
    );
    assert_laid(&paste, &lines, stroke, &[0.05, 0.25]);
    // Each keeps all but where it lies.
    let (_, laid) = paste.marks(&lines).unwrap();
    let anywhere = |mark: &StrokeMark| StrokeMark {
        at: 0.0,
        ..mark.clone()
    };
    assert_eq!(anywhere(&laid[0]), anywhere(&dash));
    assert_eq!(anywhere(&laid[1]), anywhere(&circle));
    // The same pointer lays nothing again; one nowhere neither.
    assert!(!paste.aim(&lines, Point::new(3.0, -50.0)));
    assert!(!paste.aim(&lines, Point::new(f64::NAN, 0.0)));
    // Near the end of the open line, the other stops there.
    assert!(paste.aim(&lines, Point::new(28.0, -1.0)));
    assert_laid(&paste, &lines, stroke, &[28.0 / 60.0, 1.0]);
    // Along the same line, nothing is measured again: nothing is allocated.
    let (count, moved) = koebi_testkit::allocations(|| paste.aim(&lines, Point::new(9.0, -2.0)));
    assert!(moved);
    assert_eq!(count, 0);
    assert_laid(&paste, &lines, stroke, &[0.15, 0.35]);
    // The lines gathered again, the same pointer lays the marks again, where the line went.
    let object = lines.stroked[0].object;
    session
        .run("Move", |document| {
            ops::set_location(document, object, Vector::new(0.0, 40.0))
        })
        .unwrap();
    let moved = Evaluator::new().programs(session.document()).to_vec();
    lines.refresh(&session, 0, &moved);
    // What was laid over the lines before they changed pastes nothing.
    assert_eq!(paste.marks(&lines), None);
    assert!(paste.aim(&lines, Point::new(9.0, -2.0)));
    assert_laid(&paste, &lines, stroke, &[0.15, 0.35]);
    assert_eq!(
        paste.aimed().map(|aim| aim.point),
        Some(Point::new(9.0, 40.0))
    );
    // No line to aim at: nothing to paste.
    session.set_mode(Mode::Object).unwrap();
    lines.refresh(&session, 0, &moved);
    assert!(paste.aim(&lines, Point::new(9.0, -2.0)));
    assert_eq!((paste.aimed(), paste.marks(&lines)), (None, None));
}

#[test]
fn around_a_closed_contour_a_paste_goes_on_past_its_start() {
    let (session, stroke, pages) = square(Vec::new());
    let mut lines = Lines::default();
    lines.refresh(&session, 0, &pages);
    // Three quarters of the way around after the first mark.
    let copied = [0.0, 30.0].map(|after| CopiedMark {
        mark: NewMark::tick(0, 0.0),
        after,
    });
    let mut paste = Paste::new(&copied).unwrap();
    let (at, _) = lines.stroked[0].place(0, 0.625).unwrap();
    assert!(paste.aim(&lines, at));
    assert_laid(&paste, &lines, stroke, &[0.625, 0.375]);
}
