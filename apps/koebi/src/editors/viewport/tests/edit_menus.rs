//! Edit mode's menus over a viewport: V, M and X where the pointer is, the Path menu (the
//! right button), steady frames with them open, and a golden image of the Path menu.

use koebi_core::Vec2;
use koebi_core::input::{Key, Modifiers, MouseButton};
use koebi_doc::Mode;
use koebi_geom::{HandleKind, Point, Spline};

use super::edit_mode::{POINTS, anchors, at, click_on, edited, select, tab};
use super::{Offscreen, assert_golden, choose_in, click_at};

/// `key` with the pointer at document point `point`, then the item `item` of the menu it
/// opened.
fn keyed(harness: &mut super::Harness, key: Key, point: Point, item: usize) {
    harness.move_to(at(harness, point));
    harness.frame();
    harness.press(key);
    harness.frame();
    assert!(harness.view.context.is_open(), "{key:?} opens its menu");
    choose_in(harness, |view| view.context.highlighted(), &[item]);
    assert!(!harness.view.context.is_open());
    // Keys reach the canvas again from the next frame: the menu took them in the last one.
    harness.frame();
}

/// The Path menu's items: its title, *Select ▸*, *Show/Hide ▸*, a line, then these.
const HANDLES: usize = 4;
const SPLINE: usize = 5;
const TOGGLE_CYCLIC: usize = 6;

/// Opens the Handles submenu of the Path menu, open: its first item.
fn open_handles(harness: &mut super::Harness) {
    for _ in 0..16 {
        if harness.view.context.highlighted() == Some(HANDLES) {
            break;
        }
        harness.press(Key::Down);
        harness.frame();
    }
    assert_eq!(harness.view.context.highlighted(), Some(HANDLES));
    harness.press(Key::Right);
    harness.frame();
}

/// Shift and a click on the point at `point`: one more point selected.
fn shift_click_on(harness: &mut super::Harness, point: Point) {
    harness.hold(Modifiers::LEFT_SHIFT);
    click_on(harness, point);
    harness.hold(Modifiers::NONE);
    harness.frame();
}

#[test]
fn v_m_and_x_open_their_menus_where_the_pointer_is_and_run_the_choice() {
    let (mut harness, [curve, ..]) = edited(Vec2::new(800.0, 600.0));
    tab(&mut harness);
    click_on(&mut harness, POINTS[1]);
    // V: the Handles menu, its title first; Automatic Handles.
    let aside = Point::new(150.0, 160.0);
    keyed(&mut harness, Key::V, aside, 4);
    assert_eq!(anchors(&harness, curve)[1].kind, HandleKind::Auto);
    assert_eq!(
        harness.session.document().undo_labels().last(),
        Some("Automatic Handles")
    );
    // M: the Merge menu; the middle and last points merged at their center.
    shift_click_on(&mut harness, POINTS[2]);
    keyed(&mut harness, Key::M, aside, 1);
    let merged = anchors(&harness, curve);
    assert_eq!(merged.len(), 2);
    assert_eq!(merged[1].position, POINTS[1].midpoint(POINTS[2]));
    // X: the Delete menu; the merged point deleted.
    keyed(&mut harness, Key::X, aside, 1);
    assert_eq!(anchors(&harness, curve).len(), 1);
    // In Object mode, V opens nothing.
    tab(&mut harness);
    assert_eq!(harness.session.mode(), Mode::Object);
    harness.press(Key::V);
    harness.frame();
    assert!(!harness.view.context.is_open());
}

#[test]
fn the_path_menu_makes_splines_and_toggles_cyclic() {
    let (mut harness, [curve, ..]) = edited(Vec2::new(800.0, 600.0));
    tab(&mut harness);
    click_on(&mut harness, POINTS[0]);
    let path = |harness: &super::Harness| {
        koebi_doc::ops::path_of(harness.session.document(), curve)
            .expect("a path")
            .subpaths[0]
            .clone()
    };
    // Spline ▸ Make NURBS: the same curve, its handles' ends control points now.
    let aside = at(&harness, Point::new(150.0, 160.0));
    click_at(&mut harness, aside, MouseButton::Right);
    choose_in(
        &mut harness,
        |view| view.context.highlighted(),
        &[SPLINE, 2],
    );
    let nurbs = path(&harness);
    assert!(matches!(nurbs.spline, Spline::Nurbs { order: 4, .. }));
    assert_eq!(nurbs.anchors.len(), 7);
    // Toggle Cyclic: closed.
    click_at(&mut harness, aside, MouseButton::Right);
    choose_in(
        &mut harness,
        |view| view.context.highlighted(),
        &[TOGGLE_CYCLIC],
    );
    assert!(path(&harness).closed);
    assert_eq!(
        harness.session.document().undo_labels().last(),
        Some("Toggle Cyclic")
    );
}

#[test]
fn steady_frames_with_edit_modes_menus_open_allocate_nothing() {
    let (mut harness, [curve, nurbs, _]) = edited(Vec2::new(800.0, 600.0));
    select(&mut harness, &[curve, nurbs]);
    tab(&mut harness);
    click_on(&mut harness, POINTS[1]);
    let mut scene = koebi_render::Scene::new();
    let mut failures = Vec::new();
    let mut check = |harness: &mut super::Harness, what: &str| {
        for _ in 0..5 {
            harness.frame_into(&mut scene);
        }
        let (count, ()) = koebi_testkit::allocations(|| harness.frame_into(&mut scene));
        if count > 0 {
            failures.push(format!("{what}: {count}"));
        }
    };
    let aside = at(&harness, Point::new(150.0, 160.0));
    harness.move_to(aside);
    harness.frame();
    harness.press(Key::V);
    harness.frame();
    check(&mut harness, "the Handles menu open");
    harness.press(Key::Escape);
    harness.frame();
    click_at(&mut harness, aside, MouseButton::Right);
    open_handles(&mut harness);
    check(&mut harness, "the Path menu open, its Handles submenu too");
    harness.press(Key::Escape);
    harness.frame();
    assert!(
        failures.is_empty(),
        "allocations in steady frames: {failures:#?}"
    );
}

#[test]
fn the_path_menu_golden() {
    let Some(gpu) = koebi_testkit::gpu_or_skip("the_path_menu_golden") else {
        return;
    };
    let mut offscreen = Offscreen::new(&gpu);
    let (mut harness, [curve, ..]) = edited(Vec2::new(560.0, 480.0));
    tab(&mut harness);
    // The first point a vector and the middle one automatic, all three selected: their
    // handles in their kinds' colors.
    click_on(&mut harness, POINTS[0]);
    keyed(&mut harness, Key::V, Point::new(150.0, 160.0), 5);
    click_on(&mut harness, POINTS[1]);
    keyed(&mut harness, Key::V, Point::new(150.0, 160.0), 4);
    shift_click_on(&mut harness, POINTS[0]);
    shift_click_on(&mut harness, POINTS[2]);
    assert_eq!(anchors(&harness, curve)[0].kind, HandleKind::Vector);
    // The Path menu below the curve, its Handles submenu open.
    let below = at(&harness, Point::new(100.0, 140.0));
    click_at(&mut harness, below, MouseButton::Right);
    open_handles(&mut harness);
    let mut evaluator = koebi_doc::eval::Evaluator::new();
    offscreen.pages = evaluator.programs(harness.session.document()).to_vec();
    assert_golden(&offscreen.settled(&mut harness), "viewport_path_menu");
    gpu.assert_no_validation_errors();
}
