//! Object mode's keys over a viewport: Ctrl+I inverts the selection, Shift+G opens *Select
//! Grouped* where the pointer is (steady frames with it open allocate nothing), Ctrl+J joins
//! the selected paths into the active one, which Edit mode then edits whole.

use koebi_core::Vec2;
use koebi_core::input::{Key, Modifiers};
use koebi_doc::ops;
use koebi_doc::session::Part;
use koebi_geom::Point;

use super::edit_mode::{at, edited, select, tab};
use super::edit_select::chord;
use super::{PRIMARY, choose_in};

/// The *Select Grouped* menu's items: its title, *Select Children*, *Select Immediate
/// Children*, *Select Parent*, *Select Siblings*, a line, then this.
const SAME_TYPE: usize = 6;

/// The selected objects, sorted.
fn selected(harness: &super::Harness) -> Vec<koebi_doc::NodeId> {
    let mut objects = harness.session.selection().objects().to_vec();
    objects.sort_unstable();
    objects
}

#[test]
fn ctrl_i_inverts_and_shift_g_selects_the_objects_of_the_active_ones_type() {
    let (mut harness, [curve, nurbs, rectangle]) = edited(Vec2::new(800.0, 600.0));
    chord(&mut harness, PRIMARY, Key::I);
    assert_eq!(selected(&harness), [nurbs, rectangle]);
    assert_eq!(harness.session.selection().active(), None);
    select(&mut harness, &[curve]);
    harness.move_to(at(&harness, Point::new(150.0, 40.0)));
    harness.frame();
    harness.hold(Modifiers::LEFT_SHIFT);
    harness.press(Key::G);
    harness.hold(Modifiers::NONE);
    harness.frame();
    assert!(harness.view.context.is_open(), "Shift+G opens its menu");
    // No transform started: G alone moves, Shift+G chooses.
    assert!(harness.view.modal.is_none());
    choose_in(
        &mut harness,
        |view| view.context.highlighted(),
        &[SAME_TYPE],
    );
    // The other path, not the rectangle; the curve still active.
    assert_eq!(selected(&harness), [curve, nurbs]);
    assert_eq!(harness.session.selection().active(), Some(curve));
}

#[test]
fn ctrl_j_joins_the_selected_paths_which_edit_mode_edits_whole() {
    let (mut harness, [curve, nurbs, rectangle]) = edited(Vec2::new(800.0, 600.0));
    select(&mut harness, &[rectangle, nurbs, curve]);
    chord(&mut harness, PRIMARY, Key::J);
    let document = harness.session.document();
    assert!(document.graph().node(nurbs).is_none());
    let path = ops::path_of(document, curve).expect("the curve is a path");
    assert_eq!(path.subpaths.len(), 2);
    // Both objects at the origin: the triangle's points where they were.
    assert_eq!(
        path.subpaths[1].anchors[0].position,
        Point::new(240.0, 60.0)
    );
    assert_eq!(selected(&harness), [curve, rectangle]);
    assert_eq!(document.undo_labels().last(), Some("Join"));
    // Edit mode edits the curve and the triangle as one path: A selects their six points.
    tab(&mut harness);
    chord(&mut harness, Modifiers::NONE, Key::A);
    let elements = harness.session.selection().elements_of(curve);
    let points = elements
        .iter()
        .filter(|element| element.part == Part::Point);
    assert_eq!(points.count(), 6);
}

#[test]
fn steady_frames_with_select_grouped_open_allocate_nothing() {
    let (mut harness, [curve, nurbs, rectangle]) = edited(Vec2::new(800.0, 600.0));
    select(&mut harness, &[rectangle, nurbs, curve]);
    harness.move_to(at(&harness, Point::new(150.0, 40.0)));
    harness.frame();
    harness.hold(Modifiers::LEFT_SHIFT);
    harness.press(Key::G);
    harness.hold(Modifiers::NONE);
    harness.frame();
    assert!(harness.view.context.is_open());
    let mut scene = koebi_render::Scene::new();
    for _ in 0..5 {
        harness.frame_into(&mut scene);
    }
    let (count, ()) = koebi_testkit::allocations(|| harness.frame_into(&mut scene));
    assert_eq!(count, 0, "allocations with Select Grouped open");
}
