//! Object mode's keys over a viewport: Ctrl+I inverts the selection, Shift+G opens *Select
//! Grouped* where the pointer is (steady frames with it open allocate nothing), Ctrl+J joins
//! the selected paths into the active one, which Edit mode then edits whole. Ctrl+G and
//! Ctrl+Alt+G group and ungroup, Ctrl+P parents to the active object, Alt+P opens *Clear
//! Parent*.

use koebi_core::Vec2;
use koebi_core::input::{Key, Modifiers, MouseButton};
use koebi_doc::ops;
use koebi_doc::session::Part;
use koebi_geom::Point;

use super::edit_mode::{at, edited, select, tab};
use super::edit_select::chord;
use super::{PRIMARY, choose_in, click_at, context_menu};

/// The *Select Grouped* menu's items: its title, *Select Children*, *Select Immediate
/// Children*, *Select Parent*, *Select Siblings*, a line, then this.
const SAME_TYPE: usize = 6;

/// The *Clear Parent* menu's items: its title, *Clear Parent*, then this.
const KEEP_TRANSFORM: usize = 2;

/// The Object menu's *Parent* submenu.
const PARENT: usize = 15;

/// The Object menu's *Set Origin* submenu.
const SET_ORIGIN: usize = 16;

/// The *Apply* menu's items: its title, *Apply Location*, *Apply Rotation*, then this.
const APPLY_SCALE: usize = 3;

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
fn steady_frames_with_clear_parent_or_the_parent_menu_open_allocate_nothing() {
    let (mut harness, [curve, nurbs, rectangle]) = edited(Vec2::new(800.0, 600.0));
    // A child with a parent selected: the polls take their whole way.
    harness
        .session
        .run("Parent", |document| ops::parent(document, rectangle, curve))
        .unwrap();
    select(&mut harness, &[rectangle, nurbs, curve]);
    let at = at(&harness, Point::new(150.0, 40.0));
    harness.move_to(at);
    harness.frame();
    harness.hold(Modifiers::LEFT_ALT);
    harness.press(Key::P);
    harness.hold(Modifiers::NONE);
    harness.frame();
    assert!(harness.view.context.is_open());
    let mut scene = koebi_render::Scene::new();
    for _ in 0..5 {
        harness.frame_into(&mut scene);
    }
    let (count, ()) = koebi_testkit::allocations(|| harness.frame_into(&mut scene));
    assert_eq!(count, 0, "allocations with Clear Parent open");
    harness.press(Key::Escape);
    harness.frame();
    // The Object menu, its Parent submenu open.
    click_at(&mut harness, at, MouseButton::Right);
    assert!(harness.view.context.is_open());
    for _ in 0..24 {
        if harness.view.context.highlighted() == Some(PARENT) {
            break;
        }
        harness.press(Key::Down);
        harness.frame();
    }
    assert_eq!(harness.view.context.highlighted(), Some(PARENT));
    harness.press(Key::Right);
    harness.frame();
    for _ in 0..5 {
        harness.frame_into(&mut scene);
    }
    let (count, ()) = koebi_testkit::allocations(|| harness.frame_into(&mut scene));
    assert_eq!(count, 0, "allocations with the Parent menu open");
}

/// A frame with the pointer over document point (150, 40), then `modifiers` and `key`.
fn keys_at_the_page(harness: &mut super::Harness, modifiers: Modifiers, key: Key) {
    harness.move_to(at(harness, Point::new(150.0, 40.0)));
    harness.frame();
    harness.hold(modifiers);
    harness.press(key);
    harness.hold(Modifiers::NONE);
    harness.frame();
}

#[test]
fn ctrl_a_applies_and_the_context_menu_sets_origins() {
    use koebi_doc::kinds::path_object;
    use koebi_doc::{Value, transforms};
    use koebi_geom::Vector;

    let (mut harness, [_, _, rectangle]) = edited(Vec2::new(800.0, 600.0));
    let scale = path_object::SCALE.index();
    harness
        .session
        .run("Scale", |document| {
            ops::set_property(
                document,
                rectangle,
                scale,
                Value::Vector(Vector::new(2.0, 2.0)),
            )
        })
        .unwrap();
    select(&mut harness, &[rectangle]);
    // Ctrl+A: Apply's menu where the pointer is; Apply Scale.
    keys_at_the_page(&mut harness, PRIMARY, Key::A);
    assert!(harness.view.context.is_open(), "Ctrl+A opens its menu");
    choose_in(
        &mut harness,
        |view| view.context.highlighted(),
        &[APPLY_SCALE],
    );
    let document = harness.session.document();
    let local = transforms::local(document.graph(), rectangle).unwrap();
    assert_eq!(local.scale, Vector::new(1.0, 1.0));
    assert_eq!(document.undo_labels().last(), Some("Apply Scale"));
    // The context menu: Set Origin ▸ Origin to 2D Cursor.
    let cursor = Point::new(120.0, 30.0);
    harness.session.context_mut().cursor.position = cursor;
    let pointer = at(&harness, Point::new(150.0, 40.0));
    context_menu(&mut harness, pointer, &[SET_ORIGIN, 2]);
    let world = transforms::world(harness.session.document().graph(), rectangle);
    assert!(((world * Point::ORIGIN) - cursor).length() < 1e-9);
}

#[test]
fn steady_frames_with_apply_or_set_origin_open_allocate_nothing() {
    let (mut harness, [curve, nurbs, rectangle]) = edited(Vec2::new(800.0, 600.0));
    select(&mut harness, &[rectangle, nurbs, curve]);
    keys_at_the_page(&mut harness, PRIMARY, Key::A);
    assert!(harness.view.context.is_open());
    let mut scene = koebi_render::Scene::new();
    for _ in 0..5 {
        harness.frame_into(&mut scene);
    }
    let (count, ()) = koebi_testkit::allocations(|| harness.frame_into(&mut scene));
    assert_eq!(count, 0, "allocations with Apply open");
    harness.press(Key::Escape);
    harness.frame();
    // The Object menu, its Set Origin submenu open.
    let at = at(&harness, Point::new(150.0, 40.0));
    click_at(&mut harness, at, MouseButton::Right);
    assert!(harness.view.context.is_open());
    for _ in 0..24 {
        if harness.view.context.highlighted() == Some(SET_ORIGIN) {
            break;
        }
        harness.press(Key::Down);
        harness.frame();
    }
    assert_eq!(harness.view.context.highlighted(), Some(SET_ORIGIN));
    harness.press(Key::Right);
    harness.frame();
    for _ in 0..5 {
        harness.frame_into(&mut scene);
    }
    let (count, ()) = koebi_testkit::allocations(|| harness.frame_into(&mut scene));
    assert_eq!(count, 0, "allocations with Set Origin open");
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

#[test]
fn ctrl_g_groups_ctrl_alt_g_ungroups_ctrl_p_parents_and_alt_p_clears() {
    use koebi_doc::transforms;

    let (mut harness, [curve, nurbs, rectangle]) = edited(Vec2::new(800.0, 600.0));
    let graph = |harness: &super::Harness| harness.session.document().graph().clone();
    // Ctrl+G: the group alone selected, its origin at the center of what they show.
    select(&mut harness, &[nurbs, rectangle]);
    chord(&mut harness, PRIMARY, Key::G);
    let &[group] = harness.session.selection().objects() else {
        panic!("the group alone selected");
    };
    assert_eq!(
        transforms::group_of(&graph(&harness), rectangle),
        Some(group)
    );
    assert_eq!(
        harness.session.document().undo_labels().last(),
        Some("Group")
    );
    // Ctrl+Alt+G: its members in its place, selected.
    chord(&mut harness, PRIMARY.union(Modifiers::LEFT_ALT), Key::G);
    assert_eq!(selected(&harness), [nurbs, rectangle]);
    assert!(graph(&harness).node(group).is_none());
    // Ctrl+P: the other selected objects parented to the active one.
    select(&mut harness, &[rectangle, nurbs, curve]);
    chord(&mut harness, PRIMARY, Key::P);
    let parented = graph(&harness);
    assert_eq!(transforms::parent(&parented, rectangle), Some(curve));
    assert_eq!(transforms::parent(&parented, nurbs), Some(curve));
    // Alt+P: Clear Parent's menu where the pointer is; Clear and Keep Transformation.
    select(&mut harness, &[rectangle]);
    let placed = transforms::world(&graph(&harness), rectangle);
    harness.move_to(at(&harness, Point::new(150.0, 40.0)));
    harness.frame();
    harness.hold(Modifiers::LEFT_ALT);
    harness.press(Key::P);
    harness.hold(Modifiers::NONE);
    harness.frame();
    assert!(harness.view.context.is_open(), "Alt+P opens its menu");
    choose_in(
        &mut harness,
        |view| view.context.highlighted(),
        &[KEEP_TRANSFORM],
    );
    let cleared = graph(&harness);
    assert_eq!(transforms::parent(&cleared, rectangle), None);
    assert_eq!(transforms::parent(&cleared, nurbs), Some(curve));
    assert!(transforms::close(
        transforms::world(&cleared, rectangle),
        placed,
        1e-9
    ));
    assert_eq!(
        harness.session.document().undo_labels().last(),
        Some("Clear and Keep Transformation")
    );
}
