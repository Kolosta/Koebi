//! The Curve tool in Edit mode over a viewport: curves drawn into the path edited, going on
//! from an open end, branching from a point or apart; circles and curves drawn by hand into it
//! too; the canvas's transforms wait while a curve is drawn.

use koebi_core::Vec2;
use koebi_core::input::{Key, MouseButton};
use koebi_doc::session::Part;
use koebi_doc::{NodeId, ops};
use koebi_geom::{Path, Point};

use super::edit_mode::{POINTS, at, click_on, edited, element, tab};
use super::{Harness, Offscreen, assert_golden, drag_to, same_point};
use crate::tools;

/// A viewport in Edit mode over the curve, the Curve tool chosen in its `variant`.
pub(super) fn pen(variant: &'static str) -> (Harness, NodeId) {
    let (mut harness, [curve, ..]) = edited(Vec2::new(800.0, 600.0));
    tab(&mut harness);
    harness
        .session
        .context_mut()
        .tools
        .set_variant("curve", variant);
    harness.press(Key::C);
    harness.frame();
    (harness, curve)
}

pub(super) fn path(harness: &Harness, object: NodeId) -> Path {
    (**ops::path_of(harness.session.document(), object).expect("a path")).clone()
}

/// Enter: the curve kept.
pub(super) fn enter(harness: &mut Harness) {
    harness.press(Key::Enter);
    harness.frame();
}

#[test]
fn the_pen_goes_on_from_either_end_and_keeps_the_last_point_active() {
    let (mut harness, curve) = pen("bezier");
    // From the last point: the curve's points go on.
    click_on(&mut harness, POINTS[2]);
    let after = Point::new(220.0, 140.0);
    click_on(&mut harness, after);
    enter(&mut harness);
    let anchors = path(&harness, curve).subpaths[0].anchors.clone();
    assert_eq!(anchors.len(), 4);
    assert_eq!(anchors[2].position, POINTS[2]);
    assert!(same_point(anchors[3].position, after));
    let active = harness.session.selection().active_element();
    assert_eq!(active, Some(element(curve, 3, Part::Point)));
    assert_eq!(
        harness.session.document().undo_labels().last(),
        Some("Draw Bézier curve")
    );
    // From the first point: they go on before it.
    click_on(&mut harness, POINTS[0]);
    let before = Point::new(20.0, 140.0);
    click_on(&mut harness, before);
    enter(&mut harness);
    let anchors = path(&harness, curve).subpaths[0].anchors.clone();
    assert_eq!(anchors.len(), 5);
    assert!(same_point(anchors[0].position, before));
    assert_eq!(anchors[1].position, POINTS[0]);
    let active = harness.session.selection().active_element();
    assert_eq!(active, Some(element(curve, 0, Part::Point)));
    // Escape takes a curve going on away.
    click_on(&mut harness, after);
    click_on(&mut harness, Point::new(260.0, 200.0));
    harness.press(Key::Escape);
    harness.frame();
    assert_eq!(path(&harness, curve).subpaths[0].anchors, anchors);
}

#[test]
fn g_r_and_s_wait_while_the_pen_draws_and_enter_keeps_the_curve_as_one_step() {
    let (mut harness, curve) = pen("bezier");
    let steps = harness.session.document().undo_labels().count();
    click_on(&mut harness, POINTS[2]);
    click_on(&mut harness, Point::new(220.0, 140.0));
    // The new point is selected, yet no transform starts: the curve is still being drawn.
    for key in [Key::G, Key::R, Key::S] {
        harness.press(key);
        harness.frame();
        assert!(harness.view.modal.is_none(), "{key:?} started a transform");
        assert!(
            matches!(harness.view.tools.drag, Some(tools::Drag::Pen(_))),
            "{key:?} ended the curve"
        );
    }
    assert_eq!(harness.session.document().undo_labels().count(), steps);
    enter(&mut harness);
    assert_eq!(path(&harness, curve).subpaths[0].anchors.len(), 4);
    let labels: Vec<&str> = harness.session.document().undo_labels().collect();
    assert_eq!(labels.len(), steps + 1);
    assert_eq!(labels.last(), Some(&"Draw Bézier curve"));
}

#[test]
fn the_pen_branches_from_a_middle_point_and_draws_apart_elsewhere() {
    let (mut harness, curve) = pen("bezier");
    click_on(&mut harness, POINTS[1]);
    let up = Point::new(120.0, 20.0);
    click_on(&mut harness, up);
    enter(&mut harness);
    let branched = path(&harness, curve);
    assert_eq!(branched.subpaths.len(), 2);
    let junction = branched.subpaths[0].anchors[1].junction;
    assert!(junction.is_some());
    assert_eq!(branched.subpaths[1].anchors[0].junction, junction);
    assert!(same_point(branched.subpaths[1].anchors[1].position, up));
    let active = harness.session.selection().active_element();
    assert_eq!(
        active.map(|element| (element.subpath, element.anchor)),
        Some((1, 1))
    );
    // Away from any point: a new subpath of the path edited, no new object.
    let objects = harness.session.document().graph().nodes().count();
    click_on(&mut harness, Point::new(230.0, 160.0));
    click_on(&mut harness, Point::new(290.0, 200.0));
    enter(&mut harness);
    let apart = path(&harness, curve);
    assert_eq!(apart.subpaths.len(), 3);
    assert_eq!(apart.subpaths[2].anchors.len(), 2);
    assert_eq!(harness.session.document().graph().nodes().count(), objects);
}

#[test]
fn a_click_on_the_other_end_closes_the_subpath_gone_on() {
    let (mut harness, curve) = pen("poly-line");
    click_on(&mut harness, POINTS[2]);
    click_on(&mut harness, Point::new(120.0, 200.0));
    // Within reach of the first point of the subpath: it closes, and is kept.
    click_on(&mut harness, POINTS[0] + koebi_geom::Vector::new(2.0, 1.0));
    let closed = &path(&harness, curve).subpaths[0];
    assert!(closed.closed);
    assert_eq!(closed.anchors.len(), 4);
    assert!(harness.session.owner().is_none());
}

#[test]
fn circles_and_curves_by_hand_go_into_the_path_edited() {
    let (mut harness, curve) = pen("bezier-circle");
    let from = at(&harness, Point::new(220.0, 130.0));
    let to = at(&harness, Point::new(250.0, 160.0));
    drag_to(&mut harness, from, to, 4);
    harness.button(MouseButton::Left, false);
    harness.frame();
    let circled = path(&harness, curve);
    assert_eq!(circled.subpaths.len(), 2);
    assert!(circled.subpaths[1].closed);
    assert_eq!(circled.subpaths[1].anchors.len(), 4);
    harness
        .session
        .context_mut()
        .tools
        .set_variant("curve", "free");
    let from = at(&harness, Point::new(200.0, 190.0));
    let to = at(&harness, Point::new(290.0, 210.0));
    drag_to(&mut harness, from, to, 8);
    harness.button(MouseButton::Left, false);
    harness.frame();
    assert_eq!(path(&harness, curve).subpaths.len(), 3);
    assert_eq!(
        harness.session.document().undo_labels().last(),
        Some("Draw free curve")
    );
}

#[test]
fn the_pen_going_on_golden() {
    let Some(gpu) = koebi_testkit::gpu_or_skip("the_pen_going_on_golden") else {
        return;
    };
    let mut offscreen = Offscreen::new(&gpu);
    let (mut harness, _) = edited(Vec2::new(480.0, 360.0));
    tab(&mut harness);
    harness
        .session
        .context_mut()
        .tools
        .set_variant("curve", "bezier");
    harness.press(Key::C);
    harness.frame();
    // From the curve's end, a point below, the pointer by the first point: the band closes
    // onto it, the ring around it.
    click_on(&mut harness, POINTS[2]);
    click_on(&mut harness, Point::new(120.0, 180.0));
    harness.move_to(at(&harness, POINTS[0] + koebi_geom::Vector::new(3.0, 2.0)));
    harness.frame();
    let mut evaluator = koebi_doc::eval::Evaluator::new();
    offscreen.pages = evaluator.programs(harness.session.document()).to_vec();
    assert_golden(&offscreen.settled(&mut harness), "viewport_pen_going_on");
    gpu.assert_no_validation_errors();
}
