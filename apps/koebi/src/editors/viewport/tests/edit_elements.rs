//! Edit mode's element modes over a viewport: 1, 2 and 3 choose points, segments or faces;
//! clicks and Shift+clicks pick segments and faces whole; steady frames; golden images of the
//! segments and the faces shown.

use koebi_core::Vec2;
use koebi_core::input::{Key, Modifiers, MouseButton};
use koebi_doc::NodeId;
use koebi_doc::session::{ElementMode, Part};
use koebi_geom::Point;

use super::edit_mode::{POINTS, at, edited, release, select, tab};
use super::edit_select::chord;
use super::{Harness, Offscreen, assert_golden, click_at, drag_to};

/// The middle of the curve's first segment, from its corner to its smooth point.
const FIRST_SEGMENT: Point = Point::new(88.125, 68.75);

/// A point near the middle of the curve's second segment.
const SECOND_SEGMENT: Point = Point::new(150.0, 72.0);

/// The NURBS triangle's dot: the mean of its points.
const TRIANGLE: Point = Point::new(760.0 / 3.0, 110.0);

/// The selected points of `object`, by subpath and anchor; no handle among them.
fn points(harness: &Harness, object: NodeId) -> Vec<(u32, u32)> {
    let elements = harness.session.selection().elements_of(object);
    assert!(elements.iter().all(|element| element.part == Part::Point));
    elements
        .iter()
        .map(|element| (element.subpath, element.anchor))
        .collect()
}

/// Clicks at document point `point`, Shift held when `extend`.
fn click(harness: &mut Harness, point: Point, extend: bool) {
    let screen = at(harness, point);
    if extend {
        harness.hold(Modifiers::LEFT_SHIFT);
    }
    click_at(harness, screen, MouseButton::Left);
    harness.hold(Modifiers::NONE);
}

#[test]
fn keys_1_2_3_choose_segments_and_faces_which_clicks_select_whole() {
    let (mut harness, [curve, nurbs, _]) = edited(Vec2::new(800.0, 600.0));
    select(&mut harness, &[curve, nurbs]);
    tab(&mut harness);
    chord(&mut harness, Modifiers::NONE, Key::Digit2);
    assert_eq!(harness.session.context().element_mode, ElementMode::Segment);
    // A click on a segment selects its two points; Shift+click on it again deselects them.
    click(&mut harness, FIRST_SEGMENT, false);
    assert_eq!(points(&harness, curve), [(0, 0), (0, 1)]);
    click(&mut harness, FIRST_SEGMENT, true);
    assert_eq!(points(&harness, curve), []);
    // A click away from every segment deselects them.
    click(&mut harness, FIRST_SEGMENT, false);
    click(
        &mut harness,
        POINTS[1] + koebi_geom::Vector::new(0.0, -30.0),
        false,
    );
    assert_eq!(points(&harness, curve), []);
    // Faces: the closed triangle, by its dot; the open curve is none. A segment selected
    // before is no whole face, which 3 lets go.
    click(&mut harness, FIRST_SEGMENT, false);
    chord(&mut harness, Modifiers::NONE, Key::Digit3);
    assert_eq!(harness.session.context().element_mode, ElementMode::Face);
    assert_eq!(points(&harness, curve), []);
    click(&mut harness, TRIANGLE, false);
    assert_eq!(points(&harness, nurbs), [(0, 0), (0, 1), (0, 2)]);
    click(&mut harness, FIRST_SEGMENT, false);
    assert_eq!(points(&harness, nurbs), []);
    // Inside the triangle, away from its dot, Shift adds it; 1 keeps the selection.
    click(&mut harness, Point::new(236.0, 128.0), true);
    assert_eq!(points(&harness, nurbs), [(0, 0), (0, 1), (0, 2)]);
    chord(&mut harness, Modifiers::NONE, Key::Digit1);
    assert_eq!(harness.session.context().element_mode, ElementMode::Point);
    assert_eq!(points(&harness, nurbs), [(0, 0), (0, 1), (0, 2)]);
}

#[test]
fn shift_click_on_one_of_two_selected_segments_keeps_the_other_whole() {
    let (mut harness, [curve, ..]) = edited(Vec2::new(800.0, 600.0));
    tab(&mut harness);
    chord(&mut harness, Modifiers::NONE, Key::Digit2);
    click(&mut harness, FIRST_SEGMENT, false);
    click(&mut harness, SECOND_SEGMENT, true);
    assert_eq!(points(&harness, curve), [(0, 0), (0, 1), (0, 2)]);
    // The smooth point they share stays for the second one.
    click(&mut harness, FIRST_SEGMENT, true);
    assert_eq!(points(&harness, curve), [(0, 1), (0, 2)]);
}

#[test]
fn drags_move_the_segment_picked_and_boxes_hold_whole_segments() {
    let (mut harness, [curve, ..]) = edited(Vec2::new(800.0, 600.0));
    tab(&mut harness);
    chord(&mut harness, Modifiers::NONE, Key::Digit2);
    // A box around the first segment's points holds it, not the second one it cuts.
    let (from, to) = (
        at(&harness, Point::new(40.0, 40.0)),
        at(&harness, Point::new(150.0, 120.0)),
    );
    drag_to(&mut harness, from, to, 3);
    release(&mut harness);
    assert_eq!(points(&harness, curve), [(0, 0), (0, 1)]);
    // A drag from the second segment selects it alone and moves its two points.
    let before = super::edit_mode::anchors(&harness, curve);
    let from = at(&harness, SECOND_SEGMENT);
    drag_to(&mut harness, from, from + Vec2::new(0.0, 20.0), 3);
    release(&mut harness);
    assert_eq!(points(&harness, curve), [(0, 1), (0, 2)]);
    let after = super::edit_mode::anchors(&harness, curve);
    assert_eq!(after[0].position, before[0].position);
    assert!(after[1].position.y > before[1].position.y);
    assert!(after[2].position.y > before[2].position.y);
}

#[test]
fn steady_frames_in_segment_and_face_modes_allocate_nothing() {
    let (mut harness, [curve, nurbs, _]) = edited(Vec2::new(800.0, 600.0));
    select(&mut harness, &[curve, nurbs]);
    tab(&mut harness);
    let mut scene = koebi_render::Scene::new();
    let mut failures = Vec::new();
    let mut check = |harness: &mut Harness, what: &str| {
        for _ in 0..5 {
            harness.frame_into(&mut scene);
        }
        let (count, ()) = koebi_testkit::allocations(|| harness.frame_into(&mut scene));
        if count > 0 {
            failures.push(format!("{what}: {count}"));
        }
    };
    chord(&mut harness, Modifiers::NONE, Key::Digit2);
    check(&mut harness, "the segments shown");
    click(&mut harness, FIRST_SEGMENT, false);
    harness.move_to(at(&harness, FIRST_SEGMENT));
    check(&mut harness, "a segment selected, the pointer over it");
    chord(&mut harness, Modifiers::NONE, Key::Digit3);
    check(&mut harness, "the faces shown");
    click(&mut harness, TRIANGLE, false);
    harness.move_to(at(&harness, TRIANGLE));
    check(&mut harness, "a face selected, the pointer over its dot");
    assert!(
        failures.is_empty(),
        "allocations in steady frames: {failures:#?}"
    );
}

#[test]
fn segments_and_faces_golden() {
    let Some(gpu) = koebi_testkit::gpu_or_skip("segments_and_faces_golden") else {
        return;
    };
    let mut offscreen = Offscreen::new(&gpu);
    let (mut harness, [curve, nurbs, _]) = edited(Vec2::new(480.0, 320.0));
    select(&mut harness, &[nurbs, curve]);
    tab(&mut harness);
    let mut evaluator = koebi_doc::eval::Evaluator::new();
    offscreen.pages = evaluator.programs(harness.session.document()).to_vec();
    // Segment mode: the curve's first segment selected, wider; the triangle's sides.
    chord(&mut harness, Modifiers::NONE, Key::Digit2);
    click(&mut harness, FIRST_SEGMENT, false);
    harness.move_to(at(&harness, Point::new(150.0, 180.0)));
    assert_golden(&offscreen.settled(&mut harness), "viewport_edit_segments");
    // Face mode: the triangle selected, its dot and its sides in the selection's color.
    chord(&mut harness, Modifiers::NONE, Key::Digit3);
    click(&mut harness, TRIANGLE, false);
    harness.move_to(at(&harness, Point::new(150.0, 180.0)));
    assert_golden(&offscreen.settled(&mut harness), "viewport_edit_faces");
    gpu.assert_no_validation_errors();
}
