//! Edit mode's E over a viewport: the active point extruded, the point added following the
//! pointer, E again taking the next way, a branch from a junction, and a golden image of one.

use koebi_core::input::{Key, MouseButton};
use koebi_core::{Vec2, input::Modifiers};
use koebi_doc::ops;
use koebi_doc::session::Part;
use koebi_geom::{Path, Point, Vector};

use super::edit_mode::{POINTS, anchors, at, click_on, edited, element, tab};
use super::{Harness, Offscreen, assert_golden, click_at, same_point};

/// The path of `object`.
fn path(harness: &Harness, object: koebi_doc::NodeId) -> Path {
    (**ops::path_of(harness.session.document(), object).expect("a path")).clone()
}

/// E with the pointer at document point `from`, then the pointer at `to`.
fn extrude(harness: &mut Harness, from: Point, to: Point) {
    harness.move_to(at(harness, from));
    harness.frame();
    harness.press(Key::E);
    harness.frame();
    harness.move_to(at(harness, to));
    harness.frame();
}

#[test]
fn e_extrudes_the_active_point_and_e_again_takes_the_next_way() {
    let (mut harness, [curve, ..]) = edited(Vec2::new(800.0, 600.0));
    tab(&mut harness);
    click_on(&mut harness, POINTS[2]);
    // Beyond the curve's end: a new end, following the pointer.
    let beyond = POINTS[2] + Vector::new(40.0, 0.0);
    extrude(&mut harness, beyond, beyond + Vector::new(10.0, 0.0));
    let added = POINTS[2] + Vector::new(10.0, 0.0);
    // Whether the curve's points are `expected`, within a thousandth.
    let points = |harness: &Harness, expected: [Point; 4]| {
        let anchors = anchors(harness, curve);
        anchors.len() == 4
            && anchors
                .iter()
                .zip(expected)
                .all(|(anchor, point)| same_point(anchor.position, point))
    };
    assert!(points(&harness, [POINTS[0], POINTS[1], POINTS[2], added]));
    // E again: into the end's segment instead, still under the pointer.
    harness.press(Key::E);
    harness.frame();
    assert!(points(&harness, [POINTS[0], POINTS[1], added, POINTS[2]]));
    // And back outward.
    harness.press(Key::E);
    harness.frame();
    assert!(points(&harness, [POINTS[0], POINTS[1], POINTS[2], added]));
    // A click keeps it: one step, the point added selected alone and active.
    let pointer = at(&harness, beyond + Vector::new(10.0, 0.0));
    click_at(&mut harness, pointer, MouseButton::Left);
    let selection = harness.session.selection();
    assert_eq!(selection.elements(), [element(curve, 3, Part::Point)]);
    assert_eq!(
        selection.active_element(),
        Some(element(curve, 3, Part::Point))
    );
    assert_eq!(
        harness.session.document().undo_labels().last(),
        Some("Extrude")
    );
    // Escape during another takes it all back.
    extrude(&mut harness, beyond, beyond + Vector::new(20.0, 0.0));
    assert_eq!(anchors(&harness, curve).len(), 5);
    harness.press(Key::Escape);
    harness.frame();
    assert!(points(&harness, [POINTS[0], POINTS[1], POINTS[2], added]));
}

#[test]
fn e_twice_on_a_middle_point_grows_a_branch_from_a_junction() {
    let (mut harness, [curve, ..]) = edited(Vec2::new(800.0, 600.0));
    tab(&mut harness);
    click_on(&mut harness, POINTS[1]);
    let above = POINTS[1] + Vector::new(0.0, -40.0);
    extrude(&mut harness, above, above + Vector::new(0.0, -10.0));
    harness.press(Key::E);
    harness.frame();
    harness.press(Key::Enter);
    harness.frame();
    let path = path(&harness, curve);
    assert_eq!(path.subpaths.len(), 2);
    let branch = &path.subpaths[1].anchors;
    assert_eq!(branch[0].position, POINTS[1]);
    assert_eq!(branch[0].junction, path.subpaths[0].anchors[1].junction);
    assert!(branch[0].junction.is_some());
    assert!(same_point(
        branch[1].position,
        POINTS[1] + Vector::new(0.0, -10.0)
    ));
    // Moving the junction's point moves the branch's start with it.
    click_on(&mut harness, POINTS[1]);
    harness.move_to(at(&harness, POINTS[1]));
    harness.frame();
    harness.press(Key::G);
    harness.frame();
    harness.input.typed("5");
    harness.frame();
    harness.press(Key::Enter);
    harness.frame();
    let moved = self::path(&harness, curve);
    let start = moved.subpaths[1].anchors[0].position;
    assert_eq!(start, moved.subpaths[0].anchors[1].position);
    assert_eq!(start, POINTS[1] + Vector::new(5.0, 0.0));
}

#[test]
fn an_extruded_branch_golden() {
    let Some(gpu) = koebi_testkit::gpu_or_skip("an_extruded_branch_golden") else {
        return;
    };
    let mut offscreen = Offscreen::new(&gpu);
    let (mut harness, [curve, ..]) = edited(Vec2::new(560.0, 480.0));
    tab(&mut harness);
    click_on(&mut harness, POINTS[1]);
    // A branch up from the middle point, then its end pulled out past the curve's end.
    let above = POINTS[1] + Vector::new(0.0, -20.0);
    extrude(&mut harness, above, above + Vector::new(-10.0, -40.0));
    harness.press(Key::E);
    harness.frame();
    harness.press(Key::Enter);
    harness.frame();
    let end = POINTS[2];
    click_on(&mut harness, end);
    let beyond = end + Vector::new(20.0, 0.0);
    extrude(&mut harness, beyond, beyond + Vector::new(20.0, 10.0));
    harness.press(Key::Enter);
    harness.frame();
    // The junction's point selected too: the branch's start shows its handle.
    harness.hold(Modifiers::LEFT_SHIFT);
    click_on(&mut harness, POINTS[1]);
    harness.hold(Modifiers::NONE);
    harness.frame();
    assert_eq!(path(&harness, curve).subpaths.len(), 2);
    let mut evaluator = koebi_doc::eval::Evaluator::new();
    offscreen.pages = evaluator.programs(harness.session.document()).to_vec();
    assert_golden(&offscreen.settled(&mut harness), "viewport_extruded_branch");
    gpu.assert_no_validation_errors();
}
