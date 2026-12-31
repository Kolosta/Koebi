//! Object mode's copies over a viewport: Ctrl+C, Ctrl+X and Ctrl+V, Ctrl+D, and Shift+D and
//! Alt+D, whose copies follow the pointer.

use koebi_core::Vec2;
use koebi_core::input::{Key, Modifiers, MouseButton};
use koebi_doc::kinds::{instance_object, path_object};
use koebi_doc::ops::COPY_STEP;
use koebi_doc::{NodeId, transforms};
use koebi_geom::{Point, Vector};

use koebi_workspace::EditorId;

use super::edit_mode::{at, edited, select};
use super::edit_select::chord;
use super::{Harness, PRIMARY, click_at, same_point};
use crate::tools;
use crate::transform::{self, Change};

/// The kind of `object`.
fn kind(harness: &Harness, object: NodeId) -> String {
    let graph = harness.session.document().graph();
    graph.node(object).unwrap().kind().id().to_owned()
}

/// Where the origin of `object` lies.
fn origin(harness: &Harness, object: NodeId) -> Point {
    transforms::world(harness.session.document().graph(), object) * Point::ORIGIN
}

/// The only selected object, active.
fn only(harness: &Harness) -> NodeId {
    let selection = harness.session.selection();
    let &[object] = selection.objects() else {
        panic!("{:?} are selected", selection.objects());
    };
    assert_eq!(selection.active(), Some(object));
    object
}

/// The labels of the undo steps, the last `count`.
fn steps(harness: &Harness, count: usize) -> Vec<&str> {
    let labels: Vec<_> = harness.session.document().undo_labels().collect();
    labels[labels.len() - count..].to_vec()
}

/// Shift+D or Alt+D, `modifier`, with the pointer at document point `from`, then the pointer at
/// `to`, the modifier still held, then released.
fn duplicate(harness: &mut Harness, modifier: Modifiers, from: Point, to: Point) {
    harness.move_to(at(harness, from));
    harness.frame();
    harness.hold(modifier);
    harness.press(Key::D);
    harness.frame();
    harness.move_to(at(harness, to));
    harness.frame();
    harness.hold(Modifiers::NONE);
    harness.frame();
}

const FROM: Point = Point::new(150.0, 160.0);
const BY: Vector = Vector::new(20.0, -8.0);

#[test]
fn the_copies_of_shift_d_follow_the_pointer_until_a_click_keeps_them() {
    let (mut harness, [_, _, rectangle]) = edited(Vec2::new(800.0, 600.0));
    select(&mut harness, &[rectangle]);
    let start = origin(&harness, rectangle);
    duplicate(&mut harness, Modifiers::LEFT_SHIFT, FROM, FROM + BY);
    // The Shift of the key does not slow the pointer.
    let copy = only(&harness);
    assert_ne!(copy, rectangle);
    assert!(same_point(origin(&harness, copy), start + BY));
    assert!(same_point(origin(&harness, rectangle), start));
    // Held again, it does.
    harness.hold(Modifiers::LEFT_SHIFT);
    harness.move_to(at(&harness, FROM + BY * 2.0));
    harness.frame();
    harness.hold(Modifiers::NONE);
    assert!(same_point(origin(&harness, copy), start + BY * 1.1));
    let pointer = at(&harness, FROM + BY * 2.0);
    click_at(&mut harness, pointer, MouseButton::Left);
    assert_eq!(steps(&harness, 1), ["Duplicate & Move"]);
    assert_eq!(only(&harness), copy);
    assert_eq!(kind(&harness, copy), path_object::KIND.id);
    // One step, the selection with it.
    assert!(harness.session.undo().unwrap());
    assert_eq!(only(&harness), rectangle);
    assert!(harness.session.document().graph().node(copy).is_none());
}

#[test]
fn escape_takes_the_copies_back() {
    let (mut harness, [_, _, rectangle]) = edited(Vec2::new(800.0, 600.0));
    select(&mut harness, &[rectangle]);
    let before = harness.session.document().clone();
    for modifier in [Modifiers::LEFT_SHIFT, Modifiers::LEFT_ALT] {
        duplicate(&mut harness, modifier, FROM, FROM + BY);
        assert_ne!(only(&harness), rectangle);
        harness.press(Key::Escape);
        harness.frame();
        let document = harness.session.document();
        assert_eq!(document.content(), before.content());
        assert_eq!(only(&harness), rectangle);
        assert_eq!(document.undo_labels().count(), before.undo_labels().count());
    }
}

#[test]
fn alt_d_moves_an_instance_and_the_redo_panel_moves_it_again() {
    let (mut harness, [_, _, rectangle]) = edited(Vec2::new(800.0, 600.0));
    select(&mut harness, &[rectangle]);
    let start = origin(&harness, rectangle);
    duplicate(&mut harness, Modifiers::LEFT_ALT, FROM, FROM + BY);
    harness.input.typed("30");
    harness.frame();
    harness.press(Key::Enter);
    harness.frame();
    let instance = only(&harness);
    assert_eq!(kind(&harness, instance), instance_object::KIND.id);
    assert!(same_point(
        origin(&harness, instance),
        start + Vector::new(30.0, 0.0)
    ));
    assert_eq!(steps(&harness, 1), ["Duplicate Linked & Move"]);
    let count = harness.session.document().undo_labels().count();
    // The redo panel makes the copy again, elsewhere, in place of the step.
    let done = harness.view.redo.last().expect("the last transform");
    let change = Change::Move(Vector::new(0.0, 15.0));
    let owner = tools::owner(EditorId::from_saved(1));
    assert!(transform::redo(
        &mut harness.session,
        owner,
        done.label(),
        done.bounds,
        done.added,
        change
    ));
    let again = only(&harness);
    assert!(same_point(
        origin(&harness, again),
        start + Vector::new(0.0, 15.0)
    ));
    assert_eq!(kind(&harness, again), instance_object::KIND.id);
    assert_eq!(steps(&harness, 1), ["Duplicate Linked & Move"]);
    assert_eq!(harness.session.document().undo_labels().count(), count);
}

#[test]
fn ctrl_d_and_ctrl_v_put_copies_a_step_further_and_ctrl_x_leaves_none() {
    let (mut harness, [curve, _, rectangle]) = edited(Vec2::new(800.0, 600.0));
    select(&mut harness, &[curve, rectangle]);
    let start = origin(&harness, rectangle);
    chord(&mut harness, PRIMARY, Key::D);
    let selection = harness.session.selection();
    assert_eq!(selection.objects().len(), 2);
    let copy = selection.active().unwrap();
    assert!(same_point(origin(&harness, copy), start + COPY_STEP));
    // Copied, then pasted twice: each a step further than the last copy pasted, the first over
    // the duplicate (a paste steps away from its own copies only).
    select(&mut harness, &[rectangle]);
    chord(&mut harness, PRIMARY, Key::C);
    for step in [1.0, 2.0] {
        chord(&mut harness, PRIMARY, Key::V);
        let pasted = only(&harness);
        assert!(same_point(
            origin(&harness, pasted),
            start + COPY_STEP * step
        ));
    }
    assert_eq!(steps(&harness, 2), ["Paste", "Paste"]);
    // Cut: pasted where it was.
    select(&mut harness, &[curve]);
    let place = origin(&harness, curve);
    chord(&mut harness, PRIMARY, Key::X);
    assert!(harness.session.selection().is_empty());
    let graph = harness.session.document().graph();
    assert!(graph.node(curve).is_none());
    chord(&mut harness, PRIMARY, Key::V);
    let pasted = only(&harness);
    assert!(same_point(origin(&harness, pasted), place));
    assert_eq!(steps(&harness, 2), ["Cut", "Paste"]);
}

/// Review of #312: the copies of Shift+D snapped by the pivot alone, the pages drawn before them
/// showing none of their points.
#[test]
fn the_copies_of_shift_d_snap_by_their_corners_onto_their_originals() {
    use koebi_doc::session::SnapTargets;

    let (mut harness, [_, _, rectangle]) = edited(Vec2::new(800.0, 600.0));
    select(&mut harness, &[rectangle]);
    let snapping = &mut harness.session.context_mut().snapping;
    snapping.enabled = true;
    snapping.targets = SnapTargets::VERTEX;
    harness.frame();
    let bounds = super::shape_bounds(&mut harness, rectangle);
    let start = origin(&harness, rectangle);
    // The copy's left corners brought a few pixels off the original's right ones.
    let across = Vector::new(bounds.width(), 0.0);
    let off = harness.view.to_screen_f32(harness.area(), FROM + across) + Vec2::new(3.0, -2.0);
    let to = harness.under(off);
    duplicate(&mut harness, Modifiers::LEFT_SHIFT, FROM, to);
    let copy = only(&harness);
    assert!(
        same_point(origin(&harness, copy), start + across),
        "{:?} is not {:?}",
        origin(&harness, copy),
        start + across
    );
}

/// Review of #312: the copies of Shift+D snapped by the points of children left uncopied, which
/// do not move.
#[test]
fn the_copies_of_shift_d_snap_by_none_of_the_children_left_uncopied() {
    use koebi_doc::ops::{self, Shape};
    use koebi_doc::session::SnapTargets;

    let (mut harness, [_, _, rectangle]) = edited(Vec2::new(800.0, 600.0));
    let stack = transforms::stack_of(harness.session.document().graph(), rectangle).unwrap();
    // A child of the rectangle, and a square one of whose corners the child's would reach.
    harness
        .session
        .run("Add", |document| {
            let mut square = |(x, y): (f64, f64)| {
                let side = Shape::Rectangle(Vector::new(10.0, 10.0));
                let square = ops::add_shape(document, stack, side)?;
                ops::set_location(document, square, Vector::new(x, y))?;
                Ok::<_, ops::OpError>(square)
            };
            let child = square((250.0, 220.0))?;
            square((320.0, 230.0))?;
            ops::parent(document, child, rectangle)
        })
        .unwrap();
    select(&mut harness, &[rectangle]);
    let snapping = &mut harness.session.context_mut().snapping;
    snapping.enabled = true;
    snapping.targets = SnapTargets::VERTEX;
    harness.frame();
    let start = origin(&harness, rectangle);
    // The child's corner (255, 225), brought a few pixels off the square's (315, 225).
    let across = Vector::new(60.0, 0.0);
    let off = harness.view.to_screen_f32(harness.area(), FROM + across) + Vec2::new(3.0, -2.0);
    let to = harness.under(off);
    duplicate(&mut harness, Modifiers::LEFT_SHIFT, FROM, to);
    let copy = only(&harness);
    let followed = start + (to - FROM);
    assert!(
        same_point(origin(&harness, copy), followed),
        "{:?} is not {:?}",
        origin(&harness, copy),
        followed
    );
}

/// Review of #312: the copies of Shift+D snapped by the points of a member of a group copied
/// whose parent lies outside it: its copy follows that parent, and does not move.
#[test]
fn the_copies_of_shift_d_snap_by_none_of_the_members_another_carries() {
    use koebi_doc::ops::{self, Shape};
    use koebi_doc::session::SnapTargets;

    let (mut harness, [_, _, rectangle]) = edited(Vec2::new(800.0, 600.0));
    let stack = transforms::stack_of(harness.session.document().graph(), rectangle).unwrap();
    // A group of two, one parented to a square outside it; and a square one of whose corners
    // the parented one's would reach.
    let group = harness
        .session
        .run("Add", |document| {
            let mut square = |(x, y): (f64, f64)| {
                let side = Shape::Rectangle(Vector::new(10.0, 10.0));
                let square = ops::add_shape(document, stack, side)?;
                ops::set_location(document, square, Vector::new(x, y))?;
                Ok::<_, ops::OpError>(square)
            };
            let carried = square((250.0, 220.0))?;
            let other = square((200.0, 260.0))?;
            let parent = square((400.0, 400.0))?;
            square((320.0, 230.0))?;
            ops::parent(document, carried, parent)?;
            ops::group(document, &[carried, other])
        })
        .unwrap();
    select(&mut harness, &[group]);
    let snapping = &mut harness.session.context_mut().snapping;
    snapping.enabled = true;
    snapping.targets = SnapTargets::VERTEX;
    harness.frame();
    let start = origin(&harness, group);
    // The carried one's corner (255, 225), brought a few pixels off the square's (315, 225).
    let across = Vector::new(60.0, 0.0);
    let off = harness.view.to_screen_f32(harness.area(), FROM + across) + Vec2::new(3.0, -2.0);
    let to = harness.under(off);
    duplicate(&mut harness, Modifiers::LEFT_SHIFT, FROM, to);
    let copy = only(&harness);
    let followed = start + (to - FROM);
    assert!(
        same_point(origin(&harness, copy), followed),
        "{:?} is not {:?}",
        origin(&harness, copy),
        followed
    );
}

/// Regression (#312): a member carried by a parent left uncopied stays, though a copied object
/// carries that parent in turn: none of its points snap the copies.
#[test]
fn the_copies_of_shift_d_snap_by_none_of_the_members_a_parent_left_out_carries() {
    use koebi_doc::ops::{self, Shape};
    use koebi_doc::session::SnapTargets;

    let (mut harness, [_, _, rectangle]) = edited(Vec2::new(800.0, 600.0));
    let stack = transforms::stack_of(harness.session.document().graph(), rectangle).unwrap();
    // A group of two, one parented to a square outside it, itself parented to another square;
    // and a square one of whose corners the parented one's would reach.
    let (group, top) = harness
        .session
        .run("Add", |document| {
            let mut square = |(x, y): (f64, f64)| {
                let side = Shape::Rectangle(Vector::new(10.0, 10.0));
                let square = ops::add_shape(document, stack, side)?;
                ops::set_location(document, square, Vector::new(x, y))?;
                Ok::<_, ops::OpError>(square)
            };
            let carried = square((250.0, 220.0))?;
            let other = square((200.0, 260.0))?;
            let parent = square((400.0, 400.0))?;
            let top = square((600.0, 80.0))?;
            square((320.0, 230.0))?;
            ops::parent(document, carried, parent)?;
            ops::parent(document, parent, top)?;
            Ok::<_, ops::OpError>((ops::group(document, &[carried, other])?, top))
        })
        .unwrap();
    select(&mut harness, &[group, top]);
    let snapping = &mut harness.session.context_mut().snapping;
    snapping.enabled = true;
    snapping.targets = SnapTargets::VERTEX;
    harness.frame();
    let starts = [origin(&harness, group), origin(&harness, top)];
    // The carried one's corner (255, 225), brought a few pixels off the square's (315, 225).
    let across = Vector::new(60.0, 0.0);
    let off = harness.view.to_screen_f32(harness.area(), FROM + across) + Vec2::new(3.0, -2.0);
    let to = harness.under(off);
    duplicate(&mut harness, Modifiers::LEFT_SHIFT, FROM, to);
    let copies = harness.session.selection().objects().to_vec();
    assert_eq!(copies.len(), 2);
    for (copy, start) in copies.into_iter().zip(starts) {
        let followed = start + (to - FROM);
        let at = origin(&harness, copy);
        assert!(same_point(at, followed), "{at:?} is not {followed:?}");
    }
}
