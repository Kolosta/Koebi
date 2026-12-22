//! The placement of a stroke's objects: on their sides, fused, blended or cut, gaps opening
//! the line and cutting what lies about them, repeats pinned by marks, along open and
//! closed lines.

use super::*;
use crate::instanced::StampMode;
use crate::marks::{Distribute, GapCap, MarkPhase, StrokeMark};

fn straight(length: f64) -> Contours {
    let mut contours = Contours::default();
    contours.push(Contour::new(
        vec![Segment::line(Point::new(0.0, 0.0), Point::new(length, 0.0))],
        false,
    ));
    contours
}

fn style(width: f64) -> StrokeStyle {
    StrokeStyle {
        width,
        ..StrokeStyle::default()
    }
}

const BLACK: LinearRgba = LinearRgba::new(0.0, 0.0, 0.0, 1.0);

#[test]
fn fused_ticks_join_the_stroke_blended_and_cut_ones_stand_apart() {
    let line = straight(40.0);
    let mut settings = StrokeSettings {
        repeats: vec![StrokeRepeat::default()],
        ..StrokeSettings::default()
    };
    // Fence ticks across a stroke 2 wide: 25% long either way (0.5), 100% across (2).
    let fused = decorate(&line, &style(2.0), &settings, BLACK, 1e-3);
    assert_eq!(fused.fused.contours().len(), 5);
    let tick = fused.fused.contours()[0]
        .segments()
        .iter()
        .fold(Rect::EMPTY, |bounds, segment| {
            bounds.union(segment.bounds())
        });
    assert!(
        (tick.width() - 1.0).abs() < 1e-6 && (tick.height() - 4.0).abs() < 1e-6,
        "{tick:?}"
    );
    settings.repeats[0].object.mode = StampMode::Blend;
    let blended = decorate(&line, &style(2.0), &settings, BLACK, 1e-3);
    assert!(blended.fused.is_empty() && blended.drawn.len() == 5);
    settings.repeats[0].object.mode = StampMode::Subtract;
    assert_eq!(
        decorate(&line, &style(2.0), &settings, BLACK, 1e-3)
            .cut
            .len(),
        5
    );
}

#[test]
fn objects_fused_on_both_sides_of_the_line_unite_where_they_overlap() {
    // Found while editing the objects at a gap's ends (#311): opposite windings cancelled.
    let line = straight(40.0);
    let shapes = [
        (MarkShape::Circle, MarkBend::Hard),
        (MarkShape::Rectangle, MarkBend::Hard),
        (MarkShape::Rectangle, MarkBend::Follow),
        (MarkShape::Diamond, MarkBend::Chord),
    ];
    // Every pair, one a unit to the left of the line, the other to its right, each reaching
    // 4 across: both cover the line.
    for (shape, bend) in shapes {
        for (other, other_bend) in shapes {
            let object = |shape, bend, side| MarkObject {
                shape,
                bend,
                size: 4.0,
                width: 4.0,
                percent: false,
                side: Some((side, 1.0)),
                ..MarkObject::default()
            };
            let settings = StrokeSettings {
                marks: vec![StrokeMark {
                    at: 0.5,
                    objects: vec![
                        object(shape, bend, MarkSide::Left),
                        object(other, other_bend, MarkSide::Right),
                    ],
                    ..StrokeMark::default()
                }],
                ..StrokeSettings::default()
            };
            let made = decorate(&line, &style(0.5), &settings, BLACK, 1e-3);
            for y in [-4.5, -0.3, 0.3, 4.5] {
                assert!(
                    made.fused.contains(Point::new(20.0, y), FillRule::NonZero),
                    "{shape:?} {bend:?} with {other:?} {other_bend:?}: a hole at {y}"
                );
            }
        }
    }
}

#[test]
fn objects_on_the_left_and_the_center_show_mirrored_turning_the_other_way() {
    let line = straight(40.0);
    let contour = &line.contours()[0];
    // The way a turn of `rotation` shows on `side`: positive from x toward y.
    let shown = |side: MarkSide, rotation: f64| {
        let settings = StrokeSettings {
            marks: vec![StrokeMark {
                at: 0.5,
                side,
                objects: vec![MarkObject {
                    shape: MarkShape::Triangle,
                    mode: StampMode::Blend,
                    size: 4.0,
                    width: 2.0,
                    percent: false,
                    rotation,
                    ..MarkObject::default()
                }],
                ..StrokeMark::default()
            }],
            ..StrokeSettings::default()
        };
        let made = decorate(&line, &style(1.0), &settings, BLACK, 1e-3);
        made.drawn[0].0.contours()[0].segments()[0].start() - Point::new(20.0, 0.0)
    };
    let sides = [
        MarkSide::Center,
        MarkSide::Left,
        MarkSide::Right,
        MarkSide::Inside,
        MarkSide::Outside,
    ];
    for side in sides {
        let (still, turned) = (shown(side, 0.0), shown(side, 0.1));
        let way = still.x * turned.y - still.y * turned.x;
        assert!(way.abs() > 1e-6, "{side:?} does not turn");
        assert_eq!(mirrored(contour, 20.0, side), way < 0.0, "{side:?}");
    }
    // Straight and open, the line has no inside: it is its left.
    assert!(mirrored(contour, 20.0, MarkSide::Inside));
    assert!(!mirrored(contour, 20.0, MarkSide::Right));
    // A mark tells its objects and its gap's ends, each on its own side or the mark's.
    let end = MarkObject {
        side: Some((MarkSide::Right, 0.0)),
        ..MarkObject::default()
    };
    let mark = StrokeMark {
        at: 0.5,
        side: MarkSide::Left,
        objects: vec![
            MarkObject {
                shape: MarkShape::Gap,
                gap_objects: [vec![MarkObject::default()], vec![end]],
                ..MarkObject::default()
            },
            MarkObject {
                side: Some((MarkSide::Right, 1.0)),
                ..MarkObject::default()
            },
        ],
        ..StrokeMark::default()
    };
    let mut flags = Vec::new();
    mark.mirrored(contour, &mut flags);
    assert_eq!(flags, [true, true, false, false]);
}

#[test]
fn marks_stamp_their_objects_on_their_side_and_open_gaps() {
    let line = straight(40.0);
    // A circle on the left of the line, at its middle, 2 units across.
    let settings = StrokeSettings {
        marks: vec![StrokeMark {
            at: 0.5,
            side: MarkSide::Left,
            offset: 2.0,
            objects: vec![MarkObject {
                size: 1.0,
                percent: false,
                ..MarkObject::default()
            }],
            ..StrokeMark::default()
        }],
        ..StrokeSettings::default()
    };
    let made = decorate(&line, &style(1.0), &settings, BLACK, 1e-3);
    let bounds = made.fused.bounds();
    // Left of a line going right is up, y down: centered at (20, -2).
    assert!((bounds.center().x - 20.0).abs() < 1e-6 && (bounds.center().y + 2.0).abs() < 1e-6);
    // A gap 6 long opens the line, its ends' objects at 17 and 23.
    let gap = StrokeSettings {
        marks: vec![StrokeMark {
            at: 0.5,
            objects: vec![MarkObject {
                shape: MarkShape::Gap,
                size: 6.0,
                percent: false,
                gap_objects: [
                    vec![MarkObject {
                        size: 0.5,
                        percent: false,
                        ..MarkObject::default()
                    }],
                    vec![MarkObject {
                        size: 0.5,
                        percent: false,
                        ..MarkObject::default()
                    }],
                ],
                ..MarkObject::default()
            }],
            ..StrokeMark::default()
        }],
        ..StrokeSettings::default()
    };
    let made = decorate(&line, &style(1.0), &gap, BLACK, 1e-3);
    assert_eq!(made.faded.len(), 0);
    let opening = made.opened.bounds();
    assert!((opening.min.x - 17.0).abs() < 1e-6 && (opening.max.x - 23.0).abs() < 1e-6);
    let ends = made.fused.bounds();
    assert!((ends.min.x - 16.5).abs() < 1e-6 && (ends.max.x - 23.5).abs() < 1e-6);
    // A mark that asks for a dash adds an anchor to the dashes.
    let phased = StrokeSettings {
        marks: vec![StrokeMark {
            at: 0.25,
            phase: MarkPhase::Gap,
            ..StrokeMark::default()
        }],
        ..StrokeSettings::default()
    };
    assert_eq!(phased.dashes().anchors.len(), 1);
}

#[test]
fn a_gap_shifted_along_the_line_opens_it_there_its_ends_with_it() {
    // The shift was left out (#311).
    let end = MarkObject {
        size: 0.5,
        percent: false,
        ..MarkObject::default()
    };
    // 6 long at the middle of a line of 40, half a width of 4 further: from 19 to 25.
    let mark = StrokeMark {
        at: 0.5,
        objects: vec![MarkObject {
            shape: MarkShape::Gap,
            size: 150.0,
            along: 50.0,
            gap_objects: [vec![end.clone()], vec![end]],
            ..MarkObject::default()
        }],
        ..StrokeMark::default()
    };
    let (ends, opening) = drawn(&mark);
    assert!(
        (opening.min.x - 19.0).abs() < 1e-6 && (opening.max.x - 25.0).abs() < 1e-6,
        "{opening:?}"
    );
    assert!(
        (ends.min.x - 18.5).abs() < 1e-6 && (ends.max.x - 25.5).abs() < 1e-6,
        "{ends:?}"
    );
}

/// A mark of `objects` at `at` along the line.
fn marked(at: f64, objects: Vec<MarkObject>) -> StrokeMark {
    StrokeMark {
        at,
        objects,
        ..StrokeMark::default()
    }
}

/// What `marks` make of a stroke 1 wide along `line`.
fn made(line: &Contours, marks: Vec<StrokeMark>) -> Decorations {
    let settings = StrokeSettings {
        marks,
        ..StrokeSettings::default()
    };
    decorate(line, &style(1.0), &settings, BLACK, 1e-3)
}

/// A circle of radius `size`, blended or fused.
fn circle(mode: StampMode, size: f64) -> MarkObject {
    MarkObject {
        mode,
        size,
        percent: false,
        ..MarkObject::default()
    }
}

/// A gap `length` long that cuts objects.
fn cutting(length: f64) -> MarkObject {
    MarkObject {
        shape: MarkShape::Gap,
        gap_cuts_objects: true,
        ..circle(StampMode::Fusion, length)
    }
}

/// A thin rectangle blended along the line, `size` either way.
fn bent(size: f64) -> MarkObject {
    MarkObject {
        shape: MarkShape::Rectangle,
        bend: MarkBend::Follow,
        width: 0.5,
        ..circle(StampMode::Blend, size)
    }
}

/// Whether `shape` covers (`x`, `y`).
fn covers(shape: &Contours, x: f64, y: f64) -> bool {
    shape.contains(Point::new(x, y), FillRule::NonZero)
}

#[test]
fn a_gap_that_cuts_objects_leaves_those_at_its_ends() {
    // From 17 to 23, a fused circle at its start and a blended one at its end; before it in
    // its mark a circle wider than it, and after it, in another, one inside it.
    let gap = MarkObject {
        gap_objects: [
            vec![circle(StampMode::Fusion, 1.0)],
            vec![circle(StampMode::Blend, 1.0)],
        ],
        ..cutting(6.0)
    };
    let marks = |gap: MarkObject| {
        let wide = circle(StampMode::Blend, 5.0);
        let inside = circle(StampMode::Fusion, 2.0);
        vec![marked(0.5, vec![wide, gap]), marked(0.5, vec![inside])]
    };
    let line = straight(40.0);
    let cut = made(&line, marks(gap.clone()));
    assert_eq!((cut.drawn.len(), cut.faded.len(), cut.cut.len()), (2, 0, 0));
    let (wide, end) = (&cut.drawn[0].0, &cut.drawn[1].0);
    for x in [16.0, 24.0] {
        assert!(covers(wide, x, 0.0), "{x}");
    }
    // Through all of it, though the line opens 1 either way only.
    for y in [-4.5, -2.0, 0.0, 2.0, 4.5] {
        assert!(!covers(wide, 20.0, y), "{y}");
    }
    assert!(!covers(&cut.fused, 20.0, 0.0) && covers(&cut.opened, 20.0, 0.0));
    // Both ends whole, in the gap and out.
    for x in [-0.9, 0.9] {
        assert!(covers(&cut.fused, 17.0 + x, 0.0), "{x}");
        assert!(covers(end, 23.0 + x, 0.0), "{x}");
    }
    // Letting some of the line show, or opening it alone: every object whole.
    let faint = MarkObject {
        opacity: 0.5,
        ..gap.clone()
    };
    let alone = MarkObject {
        gap_cuts_objects: false,
        ..gap
    };
    for gap in [faint, alone] {
        let whole = made(&line, marks(gap));
        assert!(covers(&whole.drawn[0].0, 20.0, 4.5) && covers(&whole.fused, 20.0, 0.0));
    }
}

#[test]
fn a_gap_cuts_the_end_of_another_and_its_caps_cut_as_they_open() {
    // Two that overlap, 10 to 16 and 14 to 20: the first's end circle, at 16, goes.
    let first = MarkObject {
        gap_objects: [Vec::new(), vec![circle(StampMode::Blend, 1.0)]],
        ..cutting(6.0)
    };
    let marks = vec![
        marked(13.0 / 40.0, vec![first]),
        marked(17.0 / 40.0, vec![cutting(6.0)]),
    ];
    assert_eq!(made(&straight(40.0), marks).drawn.len(), 0);
    // A round cap opens the line 1 past the gap's end, at 23: an object there goes with it.
    let round = MarkObject {
        gap_caps: [GapCap::Butt, GapCap::Round],
        ..cutting(6.0)
    };
    let beside = |at: f64| marked(at / 40.0, vec![circle(StampMode::Blend, 0.2)]);
    let marks = vec![marked(0.5, vec![round]), beside(16.5), beside(23.5)];
    let cut = made(&straight(40.0), marks);
    assert_eq!(cut.drawn.len(), 1);
    assert!(covers(&cut.drawn[0].0, 16.5, 0.0));
}

#[test]
fn a_gap_cuts_objects_about_it_on_the_line_not_across_a_bend() {
    // A hairpin, its legs 3 apart, 30 and 33 to 63 along: a gap at the middle of the first,
    // an object as tall as both on each.
    let mut hairpin = Contours::default();
    let points = [(0.0, 0.0), (30.0, 0.0), (30.0, 3.0), (0.0, 3.0)].map(|(x, y)| Point::new(x, y));
    hairpin.push(Contour::new(
        points
            .windows(2)
            .map(|pair| Segment::line(pair[0], pair[1]))
            .collect(),
        false,
    ));
    let tall = || vec![circle(StampMode::Blend, 4.0)];
    let marks = vec![
        marked(15.0 / 63.0, vec![cutting(4.0)]),
        marked(15.0 / 63.0, tall()),
        marked(48.0 / 63.0, tall()),
    ];
    let cut = made(&hairpin, marks);
    assert!(!covers(&cut.drawn[0].0, 15.0, 0.0) && covers(&cut.drawn[1].0, 15.0, 0.0));
    // One that bends along both: at the gap alone, whatever lies straight across from it.
    let marks = vec![
        marked(15.0 / 63.0, vec![cutting(4.0)]),
        marked(0.5, vec![bent(30.0)]),
    ];
    let cut = made(&hairpin, marks);
    assert!(!covers(&cut.drawn[0].0, 15.0, 0.0) && covers(&cut.drawn[0].0, 15.0, 3.0));
    // Round the start of a closed line: the gap there cuts what comes just before its end.
    let square = Path::rectangle(Rect::new(Point::ORIGIN, Point::new(10.0, 10.0))).contours();
    let marks = vec![
        marked(0.0, vec![cutting(4.0)]),
        marked(39.0 / 40.0, vec![circle(StampMode::Blend, 0.4)]),
        marked(37.0 / 40.0, vec![circle(StampMode::Blend, 0.4)]),
    ];
    let cut = made(&square, marks);
    assert_eq!(cut.drawn.len(), 1);
    assert!(covers(&cut.drawn[0].0, 0.0, 3.0));
    // As far along it as one that bends goes, though its ends come back near its middle.
    let marks = vec![
        marked(0.5, vec![cutting(1.0)]),
        marked(0.0, vec![bent(19.8)]),
    ];
    let cut = made(&square, marks);
    assert!(covers(&cut.drawn[0].0, 5.0, 0.0) && covers(&cut.drawn[0].0, 10.0, 9.0));
    assert!(!covers(&cut.drawn[0].0, 9.8, 10.0));
}

#[test]
fn a_gap_cuts_the_objects_the_line_ends_under() {
    // Shifted past the start, an object stands at it: in the gap there, 1 long.
    let shifted = MarkObject {
        along: -5.0,
        ..circle(StampMode::Blend, 1.0)
    };
    let marks = vec![marked(0.0, vec![shifted, cutting(2.0)])];
    let cut = made(&straight(40.0), marks);
    assert!(!covers(&cut.drawn[0].0, 0.5, 0.0) && covers(&cut.drawn[0].0, -0.5, 0.0));
}

#[test]
fn a_repeat_leaves_out_the_objects_off_an_open_line() {
    // Groups of five 2 apart centered on both ends: three of each on the line.
    let settings = StrokeSettings {
        repeats: vec![StrokeRepeat {
            object: circle(StampMode::Blend, 0.5),
            distribute: Distribute::Count(2),
            group_count: 5,
            group_pitch: 2.0,
            ..StrokeRepeat::default()
        }],
        ..StrokeSettings::default()
    };
    let drawn = decorate(&straight(40.0), &style(1.0), &settings, BLACK, 1e-3).drawn;
    let middles: Vec<f64> = drawn
        .iter()
        .map(|(outline, ..)| outline.bounds().center().x.round())
        .collect();
    assert_eq!(middles, [0.0, 2.0, 4.0, 36.0, 38.0, 40.0]);
}

#[test]
fn objects_go_round_the_start_of_a_closed_line() {
    // Found while placing gaps on closed lines (#311): the opening stopped at the start.
    let line = Path::rectangle(Rect::new(Point::ORIGIN, Point::new(20.0, 10.0))).contours();
    let object = |shape: MarkShape, size: f64| MarkObject {
        shape,
        size,
        width: 1.0,
        percent: false,
        ..MarkObject::default()
    };
    let mark = |object: MarkObject| StrokeSettings {
        marks: vec![StrokeMark {
            objects: vec![object],
            ..StrokeMark::default()
        }],
        ..StrokeSettings::default()
    };
    // At the corner the line starts from: 1 along the top, and 1 up the left side.
    let sides = [Point::new(1.0, 0.0), Point::new(0.0, 1.0)];
    let gap = MarkObject {
        gap_objects: [
            vec![object(MarkShape::Circle, 0.5)],
            vec![object(MarkShape::Circle, 0.5)],
        ],
        ..object(MarkShape::Gap, 6.0)
    };
    let made = decorate(&line, &style(1.0), &mark(gap), BLACK, 1e-3);
    for at in sides {
        assert!(made.opened.contains(at, FillRule::NonZero), "{at:?}");
    }
    // Its start, 3 before the line's: up the left side.
    for at in [Point::new(0.0, 3.0), Point::new(3.0, 0.0)] {
        assert!(made.fused.contains(at, FillRule::NonZero), "{at:?}");
    }
    // A rectangle following the line, and one that spans a chord: across the corner.
    let bent = |bend: MarkBend| {
        let object = MarkObject {
            bend,
            ..object(MarkShape::Rectangle, 4.0)
        };
        decorate(&line, &style(1.0), &mark(object), BLACK, 1e-3).fused
    };
    let following = bent(MarkBend::Follow);
    for at in sides {
        assert!(following.contains(at, FillRule::NonZero), "{at:?}");
    }
    assert!(bent(MarkBend::Chord).contains(Point::new(2.0, 2.0), FillRule::NonZero));
    // Shifted back from the start: up the left side too.
    let shifted = MarkObject {
        along: -5.0,
        ..object(MarkShape::Circle, 1.0)
    };
    let shifted = decorate(&line, &style(1.0), &mark(shifted), BLACK, 1e-3);
    assert!(
        shifted
            .fused
            .bounds()
            .center()
            .distance(Point::new(0.0, 5.0))
            < 1e-6
    );
}

#[test]
fn marks_pin_the_groups_of_the_repeats_of_their_subpath() {
    let mut lines = straight(40.0);
    lines.push(straight(40.0).contours()[0].clone());
    let anchor = |contour: usize, at: f64, repeat: RepeatPhase| StrokeMark {
        contour,
        at,
        repeat,
        ..StrokeMark::default()
    };
    let settings = StrokeSettings {
        repeats: vec![StrokeRepeat {
            distribute: Distribute::Pitch(10.0),
            object: MarkObject {
                mode: StampMode::Blend,
                size: 0.5,
                percent: false,
                ..MarkObject::default()
            },
            ..StrokeRepeat::default()
        }],
        marks: vec![
            anchor(0, 0.9, RepeatPhase::Group),
            anchor(0, 0.3, RepeatPhase::Group),
            anchor(0, 0.5, RepeatPhase::Neutral),
        ],
        ..StrokeSettings::default()
    };
    let made = decorate(&lines, &style(1.0), &settings, BLACK, 1e-3);
    let centers: Vec<f64> = made
        .drawn
        .iter()
        .map(|drawn| drawn.0.bounds().center().x)
        .collect();
    // The first line's groups from 12 to 36, two steps of 12, and the pitch beyond; the
    // second's follow their own cells.
    let expected = [2.0, 12.0, 24.0, 36.0, 5.0, 15.0, 25.0, 35.0];
    assert!(
        centers.len() == expected.len()
            && centers
                .iter()
                .zip(expected)
                .all(|(center, expected)| (center - expected).abs() < 1e-6),
        "{centers:?}"
    );
}

#[test]
fn a_following_rectangle_bends_with_the_line() {
    // A quarter circle of radius 20: a rectangle following it spans its stretch.
    let k = 0.552_284_749_830_793_6 * 20.0;
    let mut arc = Contours::default();
    arc.push(Contour::new(
        vec![Segment::cubic(
            Point::new(20.0, 0.0),
            Point::new(20.0, k),
            Point::new(k, 20.0),
            Point::new(0.0, 20.0),
        )],
        false,
    ));
    let settings = StrokeSettings {
        marks: vec![StrokeMark {
            at: 0.5,
            objects: vec![MarkObject {
                shape: MarkShape::Rectangle,
                bend: MarkBend::Follow,
                size: 8.0,
                width: 1.0,
                percent: false,
                ..MarkObject::default()
            }],
            ..StrokeMark::default()
        }],
        ..StrokeSettings::default()
    };
    let made = decorate(&arc, &style(1.0), &settings, BLACK, 1e-3);
    // Every point of the band lies within 1 of the circle of radius 20, give or take the
    // cubic's own departure from the circle (0.03%).
    for contour in made.fused.contours() {
        for segment in contour.segments() {
            for t in [0.0, 0.5, 1.0] {
                let radius = (segment.eval(t) - Point::ORIGIN).length();
                assert!((radius - 20.0).abs() <= 1.01, "{radius}");
            }
        }
    }
}

#[test]
fn a_mark_counted_the_other_way_draws_the_same() {
    let line = straight(40.0);
    // A rectangle shifted along and its own way across, then a gap with an object at its
    // start, in shares of a stroke 4 wide; the mark 50 % of the width from the line.
    let gap_end = MarkObject {
        size: 50.0,
        ..MarkObject::default()
    };
    let counted = StrokeMark {
        at: 0.5,
        side: MarkSide::Left,
        offset: 50.0,
        objects: vec![
            MarkObject {
                shape: MarkShape::Rectangle,
                size: 75.0,
                width: 25.0,
                along: 100.0,
                ..MarkObject::default()
            },
            MarkObject {
                shape: MarkShape::Gap,
                size: 200.0,
                gap_objects: [vec![gap_end], Vec::new()],
                ..MarkObject::default()
            },
            MarkObject {
                side: Some((MarkSide::Right, 150.0)),
                ..MarkObject::default()
            },
        ],
        ..StrokeMark::default()
    };
    let drawn = |mark: &StrokeMark| {
        let settings = StrokeSettings {
            marks: vec![mark.clone()],
            ..StrokeSettings::default()
        };
        let made = decorate(&line, &style(4.0), &settings, BLACK, 1e-3);
        (made.fused.bounds(), made.opened.bounds())
    };
    let before = drawn(&counted);
    let mut units = counted.clone();
    units.count_in(false, 4.0);
    assert!(!units.in_percent());
    assert_eq!(
        (units.offset, units.objects[0].size, units.objects[0].along),
        (2.0, 3.0, 4.0)
    );
    assert_eq!(units.objects[1].gap_objects[0][0].size, 2.0);
    assert_eq!(units.objects[2].side, Some((MarkSide::Right, 6.0)));
    let near =
        |a: Rect, b: Rect| (a.min - b.min).length() < 1e-6 && (a.max - b.max).length() < 1e-6;
    let after = drawn(&units);
    assert!(
        near(before.0, after.0) && near(before.1, after.1),
        "{before:?} {after:?}"
    );
    // Back in shares: as it was.
    units.count_in(true, 4.0);
    assert_eq!(units, counted);
    // Counted as it is already, or on a stroke without width: nothing moves.
    let mut same = counted.clone();
    same.count_in(true, 4.0);
    assert_eq!(same, counted);
    let mut flat = counted.clone();
    flat.count_in(false, 0.0);
    assert_eq!((flat.offset, flat.objects[0].size), (50.0, 75.0));
    assert!(!flat.in_percent());
}

/// A mark on the side `side`, 50 from the line, holding a rectangle in shares of the
/// width and a gap 4 long in lengths: each reads the mark's distance in its own unit.
pub(in crate::marks) fn counted_apart(side: MarkSide) -> StrokeMark {
    StrokeMark {
        at: 0.5,
        side,
        offset: 50.0,
        objects: vec![
            MarkObject {
                shape: MarkShape::Rectangle,
                size: 50.0,
                width: 25.0,
                ..MarkObject::default()
            },
            MarkObject {
                shape: MarkShape::Gap,
                size: 4.0,
                percent: false,
                ..MarkObject::default()
            },
        ],
        ..StrokeMark::default()
    }
}

/// The bounds of what `mark` fuses with a straight stroke 4 wide, and of what it opens.
pub(in crate::marks) fn drawn(mark: &StrokeMark) -> (Rect, Rect) {
    let settings = StrokeSettings {
        marks: vec![mark.clone()],
        ..StrokeSettings::default()
    };
    let made = decorate(&straight(40.0), &style(4.0), &settings, BLACK, 1e-3);
    (made.fused.bounds(), made.opened.bounds())
}

#[track_caller]
pub(in crate::marks) fn assert_drawn_alike(before: (Rect, Rect), after: (Rect, Rect)) {
    let near =
        |a: Rect, b: Rect| (a.min - b.min).length() < 1e-6 && (a.max - b.max).length() < 1e-6;
    assert!(
        near(before.0, after.0) && near(before.1, after.1),
        "{before:?} != {after:?}"
    );
}

#[test]
fn objects_counting_apart_keep_their_distance_when_their_mark_converts() {
    // Across the line too: a gap opens as wide as its distance asks.
    for side in [MarkSide::Left, MarkSide::Center] {
        let mark = counted_apart(side);
        for percent in [false, true] {
            let mut counted = mark.clone();
            counted.count_in(percent, 4.0);
            assert!(
                counted
                    .objects
                    .iter()
                    .all(|object| object.percent == percent)
            );
            assert_drawn_alike(drawn(&mark), drawn(&counted));
        }
    }
}
