//! A Transform modifier's panel: its own values, and the transform it applies after them, which
//! shows while it is set, through a drag passing by its rest too, and reads back as it was
//! written; its image.

use koebi_doc::Value;
use koebi_doc::kinds::{transform, transform_geometry};
use koebi_geom::Affine;

use super::modifiers::{input, modified};
use super::*;

/// The transform of Transform modifier `modifier`.
fn transform_of(harness: &Harness, modifier: NodeId) -> Affine {
    match (harness.document().graph().node(modifier))
        .and_then(|node| node.input(transform_geometry::TRANSFORM.index()))
    {
        Some(Value::Transform(affine)) => *affine,
        other => panic!("a transform: {other:?}"),
    }
}

/// Sets the transform Transform modifier `modifier` applies after its own values to `affine`.
pub(super) fn set_transform(harness: &mut Harness, modifier: NodeId, affine: Affine) {
    let value = Value::Transform(affine);
    let input = transform_geometry::TRANSFORM.index();
    (harness.session)
        .run("Set up", |document| {
            ops::set_property(document, modifier, input, value)
        })
        .expect("set");
    harness.settle();
}

/// A move, for a transform that shows whatever its other parts hold.
pub(super) fn a_move() -> Affine {
    Affine::translate(Vector::new(5.0, 0.0))
}

#[test]
fn a_transform_s_transform_shows_while_it_is_set_and_through_a_drag_passing_by_its_rest() {
    let (mut harness, _, _, added) = modified(&[transform_geometry::KIND], 900.0);
    let moved = added[0];
    let transform = transform_geometry::TRANSFORM.index();
    let scale_x = input(moved, transform).with(2).with(0);
    let shows = |harness: &Harness| harness.state.widget_rect(scale_x).is_some();
    // At rest, its own values alone.
    assert!(!shows(&harness));
    let own = input(moved, transform_geometry::PIVOT.index()).with(0);
    assert!(harness.state.widget_rect(own).is_some());
    // Set, it shows, below them.
    set_transform(&mut harness, moved, Affine::scale(1.5, 1.0));
    assert!(harness.rect_of(scale_x).min.y > harness.rect_of(own).max.y);
    // A drag from which it comes to rest, then goes on: the field stays under the pointer.
    let press = |harness: &mut Harness| {
        let at = harness.rect_of(scale_x).center();
        harness.input.pointer_moved(at);
        harness.frame();
        harness.input.primary_button(true, at);
        harness.frame();
        at
    };
    let drag = |harness: &mut Harness, at: &mut Vec2| {
        at.x -= 10.0;
        harness.input.pointer_moved_by(Vec2::new(-10.0, 0.0));
        harness.input.pointer_moved(*at);
        harness.frame();
    };
    let release = |harness: &mut Harness, at: Vec2| {
        harness.input.primary_button(false, at);
        harness.frame();
        harness.settle();
    };
    let mut at = press(&mut harness);
    drag(&mut harness, &mut at);
    drag(&mut harness, &mut at);
    let from = transform_of(&harness, moved).coefficients[0];
    drag(&mut harness, &mut at);
    let step = from - transform_of(&harness, moved).coefficients[0];
    assert!(step > 0.0);
    release(&mut harness, at);
    set_transform(&mut harness, moved, Affine::scale(1.0 + 3.0 * step, 1.0));
    let steps = harness.steps();
    let mut at = press(&mut harness);
    let mut rested = false;
    for _ in 0..8 {
        drag(&mut harness, &mut at);
        rested |= transform_of(&harness, moved) == Affine::IDENTITY;
        assert!(shows(&harness));
    }
    assert!(rested, "the drag passed by the rest");
    assert!(transform_of(&harness, moved).coefficients[0] < 1.0);
    release(&mut harness, at);
    assert_eq!(harness.steps(), steps + 1);
    // Typed back to rest, it hides.
    harness.type_in(scale_x, "1");
    harness.frame();
    assert!(!shows(&harness));
    // A link into it shows it, dimmed, with where it comes from.
    harness
        .session
        .run("Link", |document| {
            let value = document.add_node(transform::KIND)?;
            let from = SocketRef::new(value, 0);
            document
                .link(from, SocketRef::new(moved, transform))
                .map(drop)
        })
        .expect("linked");
    harness.frame();
    harness.frame();
    assert!(shows(&harness));
}

/// Whether the linear parts of `affine` are `expected` (a, b, c, d) within a hair.
fn is_linear(affine: Affine, expected: [f64; 4]) -> bool {
    (affine.coefficients.iter().zip(expected)).all(|(found, wanted)| (found - wanted).abs() < 1e-9)
}

#[test]
fn a_transform_s_parts_read_as_they_were_written_mirrored_turned_or_flat() {
    // The fields read the parts back from the matrix, which writes a mirror as a half turn and
    // loses the turn of a scale flat along both axes.
    let (mut harness, _, _, added) = modified(&[transform_geometry::KIND], 900.0);
    let moved = added[0];
    set_transform(&mut harness, moved, a_move());
    let key = input(moved, transform_geometry::TRANSFORM.index());
    let (rotation, scale_x, scale_y) = (key.with(1), key.with(2).with(0), key.with(2).with(1));
    harness.type_in(scale_x, "-1");
    harness.type_in(rotation, "90");
    // Mirrored along x, then turned a quarter: x goes to (0, -1), y to (-1, 0).
    let mirrored = [0.0, -1.0, -1.0, 0.0];
    let found = transform_of(&harness, moved);
    assert!(is_linear(found, mirrored), "{found:?}");
    // Flat, then whole again: the turn and the mirror stay.
    harness.type_in(scale_x, "0");
    harness.type_in(scale_y, "0");
    harness.type_in(scale_x, "-1");
    harness.type_in(scale_y, "1");
    let found = transform_of(&harness, moved);
    assert!(is_linear(found, mirrored), "{found:?}");
}

#[test]
fn a_transform_s_scale_dragged_below_zero_holds_still() {
    // Each frame read the mirror back as a half turn, and the drag wrote it flipped again.
    let (mut harness, _, _, added) = modified(&[transform_geometry::KIND], 900.0);
    let moved = added[0];
    set_transform(&mut harness, moved, a_move());
    let scale_x = input(moved, transform_geometry::TRANSFORM.index())
        .with(2)
        .with(0);
    let mut at = harness.rect_of(scale_x).center();
    harness.input.pointer_moved(at);
    harness.frame();
    harness.input.primary_button(true, at);
    harness.frame();
    // Leftwards until the scale goes below zero.
    for _ in 0..400 {
        // As the window feeds it: the position, and the motion a locked pointer reports alone.
        at.x -= 10.0;
        harness.input.pointer_moved_by(Vec2::new(-10.0, 0.0));
        harness.input.pointer_moved(at);
        harness.frame();
        if transform_of(&harness, moved).coefficients[0] < 0.0 {
            break;
        }
    }
    let dragged = transform_of(&harness, moved);
    assert!(dragged.coefficients[0] < 0.0, "{dragged:?}");
    // Held still: it stays mirrored, frame after frame.
    for _ in 0..3 {
        harness.frame();
        assert_eq!(transform_of(&harness, moved), dragged);
    }
    harness.input.primary_button(false, at);
    harness.frame();
    assert_eq!(transform_of(&harness, moved), dragged);
}

#[test]
fn a_steady_frame_of_a_transform_with_its_transform_set_allocates_nothing() {
    let (mut harness, _, _, added) = modified(&[transform_geometry::KIND], 900.0);
    set_transform(&mut harness, added[0], a_move());
    harness.frame();
    let (count, ()) = koebi_testkit::allocations(|| harness.frame());
    assert_eq!(count, 0, "a steady frame with a transform set allocated");
}

#[test]
fn a_transform_s_panel_golden() {
    // Scrolled down to its end: its pivot, then the transform it applies after its own values.
    let (mut harness, _, _, added) = modified(&[transform_geometry::KIND], 240.0);
    let pivot = Value::Vector(Vector::new(12.0, -4.5));
    harness
        .session
        .run("Set up", |document| {
            ops::set_property(document, added[0], transform_geometry::PIVOT.index(), pivot)
        })
        .expect("set up");
    let after = Transform {
        location: Vector::new(5.0, 2.5),
        rotation: core::f64::consts::FRAC_PI_6,
        scale: Vector::new(2.0, 0.5),
    };
    set_transform(&mut harness, added[0], after.to_affine());
    harness.input.pointer_moved(Vec2::new(60.0, 150.0));
    harness.frame();
    harness.input.scrolled(Vec2::new(0.0, -40.0));
    harness.frame();
    harness.input.pointer_moved(Vec2::new(-10.0, -10.0));
    harness.settle();
    assert_golden(&mut harness, "properties_transform_modifier");
}
