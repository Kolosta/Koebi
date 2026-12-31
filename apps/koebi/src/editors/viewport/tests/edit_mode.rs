//! Edit mode over a viewport: Tab, the Select tool's clicks, drags and boxes over points and
//! handles, G, R and S on them, steady frames, and a golden image of their marks.

use koebi_core::input::{Key, Modifiers, MouseButton};
use koebi_doc::ops::{self, Shape};
use koebi_doc::session::{Element, Part, Pivot};
use koebi_doc::{Mode, NodeId, Selection, Session, transforms};
use koebi_geom::{Anchor, HandleKind, NurbsKnots, Path, Point, Spline, Subpath, Vector};

use super::{Harness, Offscreen, assert_golden, click_at, drag_to};
use crate::tools;

/// The curve's points: a corner, a smooth point and a symmetric one.
pub(super) const POINTS: [Point; 3] = [
    Point::new(60.0, 100.0),
    Point::new(120.0, 60.0),
    Point::new(180.0, 100.0),
];

/// An open Bézier curve through [`POINTS`]: the corner's out handle up and right, the smooth
/// point's handles of two lengths along x, the symmetric point's along a diagonal.
fn curve() -> Path {
    let anchor = |position, kind, handle_in, handle_out| Anchor {
        handle_in: Some(handle_in),
        handle_out: Some(handle_out),
        kind,
        ..Anchor::corner(position)
    };
    let anchors = vec![
        anchor(
            POINTS[0],
            HandleKind::Corner,
            Vector::new(-10.0, 10.0),
            Vector::new(20.0, -30.0),
        ),
        anchor(
            POINTS[1],
            HandleKind::Smooth,
            Vector::new(-25.0, 0.0),
            Vector::new(15.0, 0.0),
        ),
        anchor(
            POINTS[2],
            HandleKind::Symmetric,
            Vector::new(-20.0, -20.0),
            Vector::new(20.0, 20.0),
        ),
    ];
    Path {
        subpaths: vec![Subpath {
            anchors,
            closed: false,
            spline: Spline::Bezier,
        }],
    }
}

/// A closed NURBS triangle beside the curve.
fn nurbs() -> Path {
    let anchors = [(240.0, 60.0), (300.0, 130.0), (220.0, 140.0)]
        .map(|(x, y)| Anchor::corner(Point::new(x, y)))
        .to_vec();
    Path {
        subpaths: vec![Subpath {
            anchors,
            closed: true,
            spline: Spline::Nurbs {
                order: 3,
                knots: NurbsKnots::default(),
            },
        }],
    }
}

/// A viewport of `size` over the curve, the NURBS triangle and a rectangle, the curve selected
/// in Object mode; nothing to undo.
pub(super) fn edited(size: koebi_core::Vec2) -> (Harness, [NodeId; 3]) {
    let mut harness = Harness::sized(size);
    let (mut document, page) = ops::new_document().unwrap();
    let curve = ops::add_shape(&mut document, page.stack, Shape::Path(curve())).unwrap();
    let nurbs = ops::add_shape(&mut document, page.stack, Shape::Path(nurbs())).unwrap();
    let rectangle = ops::add_shape(
        &mut document,
        page.stack,
        Shape::Rectangle(Vector::new(40.0, 30.0)),
    )
    .unwrap();
    ops::set_location(&mut document, rectangle, Vector::new(100.0, 160.0)).unwrap();
    let mut selection = Selection::default();
    selection.select(curve);
    document.select(selection, "Select");
    document.reset_history();
    harness.session = Session::new(document);
    harness.frame();
    (harness, [curve, nurbs, rectangle])
}

/// Selects `objects`, the last active, as a step.
pub(super) fn select(harness: &mut Harness, objects: &[NodeId]) {
    let mut selection = Selection::default();
    for &object in objects {
        selection.select(object);
    }
    harness
        .session
        .select(
            tools::owner(koebi_workspace::EditorId::from_saved(1)),
            selection,
        )
        .unwrap();
    harness.frame();
}

/// Tab, with the pointer over the canvas.
pub(super) fn tab(harness: &mut Harness) {
    harness.move_to(harness.area().center());
    harness.press(Key::Tab);
    harness.frame();
}

/// The point of the area at document point `point`.
pub(super) fn at(harness: &Harness, point: Point) -> koebi_core::Vec2 {
    harness.view.to_screen_f32(harness.area(), point)
}

pub(super) fn element(object: NodeId, anchor: u32, part: Part) -> Element {
    Element {
        object,
        subpath: 0,
        anchor,
        part,
    }
}

/// The anchors of `object`'s path.
pub(super) fn anchors(harness: &Harness, object: NodeId) -> Vec<Anchor> {
    let path = ops::path_of(harness.session.document(), object).expect("a path");
    path.subpaths[0].anchors.clone()
}

/// Clicks the primary button at document point `point`.
pub(super) fn click_on(harness: &mut Harness, point: Point) {
    let screen = at(harness, point);
    click_at(harness, screen, MouseButton::Left);
}

pub(super) fn release(harness: &mut Harness) {
    harness.button(MouseButton::Left, false);
    harness.frame();
}

/// Asserts `got` is `want`, within what the screen's f32 points leave of a drag.
#[track_caller]
fn assert_close(got: Vector, want: Vector) {
    assert!((got - want).length() < 1e-4, "{got:?} is not {want:?}");
}

#[test]
fn tab_edits_the_selected_paths_and_clicks_pick_their_points_and_handles() {
    let (mut harness, [curve, _, rectangle]) = edited(koebi_core::Vec2::new(800.0, 600.0));
    // An object with no points to edit: Tab leaves Object mode as it is.
    let group = (harness.session)
        .run("Group", |document| ops::group(document, &[rectangle]))
        .unwrap();
    select(&mut harness, &[group]);
    tab(&mut harness);
    assert_eq!(harness.session.mode(), Mode::Object);
    select(&mut harness, &[curve, rectangle]);
    tab(&mut harness);
    assert_eq!(harness.session.mode(), Mode::Edit);
    // The Select tool works in Edit mode too.
    let current = tools::current(&harness.session, harness.capabilities).map(tools::Tool::id);
    assert_eq!(current, Some("select"));
    // A click on the middle point selects it alone and active.
    click_on(&mut harness, POINTS[1]);
    let selection = harness.session.selection();
    let middle = element(curve, 1, Part::Point);
    assert_eq!(selection.elements(), [middle]);
    assert_eq!(selection.active_element(), Some(middle));
    // Its handles show: a click on the end of the out one selects that handle.
    let tip = POINTS[1] + Vector::new(15.0, 0.0);
    click_on(&mut harness, tip);
    assert_eq!(
        harness.session.selection().elements(),
        [element(curve, 1, Part::Out)]
    );
    // Shift+click adds the first point; the other points' handles never show untouched.
    harness.hold(Modifiers::LEFT_SHIFT);
    click_on(&mut harness, POINTS[0]);
    harness.hold(Modifiers::NONE);
    assert_eq!(
        harness.session.selection().elements(),
        [element(curve, 0, Part::Point), element(curve, 1, Part::Out)]
    );
    // A click over nothing deselects every element; the objects stay selected.
    click_on(&mut harness, Point::new(120.0, 130.0));
    let selection = harness.session.selection();
    assert_eq!(selection.elements(), []);
    assert_eq!(selection.objects(), [curve, rectangle]);
    // Tab goes back to Object mode; each click was a step.
    tab(&mut harness);
    assert_eq!(harness.session.mode(), Mode::Object);
    let labels: Vec<&str> = harness.session.document().undo_labels().collect();
    assert_eq!(labels.iter().filter(|label| **label == "Select").count(), 6);
}

/// A rectangle and an ellipse enter Edit mode, made paths in the step that enters it (issue
/// #468).
#[test]
fn tab_makes_a_rectangle_and_an_ellipse_paths_and_undo_brings_their_nodes_back() {
    let (mut harness, [_, _, rectangle]) = edited(koebi_core::Vec2::new(800.0, 600.0));
    let ellipse = (harness.session)
        .run("Add ellipse", |document| {
            let stack = transforms::stack_of(document.graph(), rectangle).expect("a stack");
            let shape = Shape::Ellipse(Vector::new(30.0, 20.0));
            let ellipse = ops::add_shape(document, stack, shape)?;
            ops::set_location(document, ellipse, Vector::new(220.0, 180.0))?;
            Ok::<_, ops::OpError>(ellipse)
        })
        .unwrap();
    // The rectangle's first corner, and the ellipse's lowest point.
    let points = [
        (rectangle, 0, Point::new(80.0, 145.0)),
        (ellipse, 1, Point::new(220.0, 200.0)),
    ];
    for (object, anchor, point) in points {
        select(&mut harness, &[object]);
        let before = harness.session.document().graph().clone();
        let steps = harness.session.document().undo_labels().count();
        tab(&mut harness);
        assert_eq!(harness.session.mode(), Mode::Edit);
        let labels: Vec<&str> = harness.session.document().undo_labels().collect();
        assert_eq!(labels[steps..], ["Edit Shape"]);
        click_on(&mut harness, point);
        assert_eq!(
            harness.session.selection().elements(),
            [element(object, anchor, Part::Point)]
        );
        // The click, then the step that entered: the node is back, and so is Object mode.
        for _ in 0..2 {
            assert!(harness.session.undo().unwrap());
        }
        assert_eq!(harness.session.mode(), Mode::Object);
        assert_eq!(*harness.session.document().graph(), before);
        harness.frame();
    }
    // Both at once are one step; back in Object mode, they are paths and entering converts
    // nothing more.
    select(&mut harness, &[rectangle, ellipse]);
    let steps = harness.session.document().undo_labels().count();
    for _ in 0..3 {
        tab(&mut harness);
    }
    assert_eq!(harness.session.mode(), Mode::Edit);
    let labels: Vec<&str> = harness.session.document().undo_labels().collect();
    assert_eq!(labels[steps..], ["Edit Shape", "Mode", "Mode"]);
}

#[test]
fn drags_move_points_with_their_handles_and_handles_as_their_anchor_kind_says() {
    let (mut harness, [curve, ..]) = edited(koebi_core::Vec2::new(800.0, 600.0));
    tab(&mut harness);
    let before = anchors(&harness, curve);
    let zoom = harness.view.camera.zoom;
    // Dragged from the middle point, not selected yet: selected, it moves with its handles.
    let from = at(&harness, POINTS[1]);
    drag_to(
        &mut harness,
        from,
        from + koebi_core::Vec2::new(24.0, 12.0),
        4,
    );
    assert!(
        harness.session.owner().is_some(),
        "a gesture is in progress"
    );
    release(&mut harness);
    let after = anchors(&harness, curve);
    assert_close(
        after[1].position - before[1].position,
        Vector::new(24.0, 12.0) * (1.0 / zoom),
    );
    assert_eq!(
        (after[1].handle_in, after[1].handle_out),
        (before[1].handle_in, before[1].handle_out)
    );
    assert_eq!((after[0], after[2]), (before[0], before[2]));
    assert_eq!(
        harness.session.document().undo_labels().last(),
        Some("Move")
    );
    // The symmetric point's out handle dragged up: the in handle mirrors it.
    click_on(&mut harness, POINTS[2]);
    let tip = at(&harness, POINTS[2] + Vector::new(20.0, 20.0));
    drag_to(
        &mut harness,
        tip,
        tip + koebi_core::Vec2::new(0.0, -30.0),
        3,
    );
    release(&mut harness);
    let symmetric = anchors(&harness, curve)[2];
    let out = Vector::new(20.0, 20.0 - 30.0 / zoom);
    assert_close(symmetric.handle_out.unwrap(), out);
    assert_close(symmetric.handle_in.unwrap(), -out);
    assert_eq!(symmetric.position, POINTS[2]);
    // The smooth point's in handle dragged down: the out handle stays opposite, at its length.
    let smooth = anchors(&harness, curve)[1];
    click_on(&mut harness, smooth.position);
    let tip = at(&harness, smooth.position + Vector::new(-25.0, 0.0));
    drag_to(&mut harness, tip, tip + koebi_core::Vec2::new(0.0, 40.0), 4);
    release(&mut harness);
    let turned = anchors(&harness, curve)[1];
    let handle_in = Vector::new(-25.0, 40.0 / zoom);
    assert_close(turned.handle_in.unwrap(), handle_in);
    let out = turned.handle_out.unwrap();
    assert!((out.length() - 15.0).abs() < 1e-9);
    assert!(
        (out.normalized().unwrap() + turned.handle_in.unwrap().normalized().unwrap()).length()
            < 1e-9
    );
    // Escape during a drag puts everything back.
    let kept = anchors(&harness, curve);
    let from = at(&harness, turned.position);
    drag_to(
        &mut harness,
        from,
        from + koebi_core::Vec2::new(30.0, 30.0),
        3,
    );
    harness.press(Key::Escape);
    harness.frame();
    release(&mut harness);
    assert_eq!(anchors(&harness, curve), kept);
    assert_eq!(harness.session.owner(), None);
}

#[test]
fn a_box_selects_the_points_and_the_handles_shown_inside_it_shift_adding() {
    let (mut harness, [curve, ..]) = edited(koebi_core::Vec2::new(800.0, 600.0));
    tab(&mut harness);
    // From nothing, around the first two points: they alone, though the corner's out handle
    // lies inside too, unshown.
    let (from, to) = (
        at(&harness, Point::new(40.0, 40.0)),
        at(&harness, Point::new(140.0, 120.0)),
    );
    drag_to(&mut harness, from, to, 3);
    release(&mut harness);
    assert_eq!(
        harness.session.selection().elements(),
        [
            element(curve, 0, Part::Point),
            element(curve, 1, Part::Point)
        ]
    );
    // Shift and a box round the third point and the smooth point's out handle, shown now.
    harness.hold(Modifiers::LEFT_SHIFT);
    let (from, to) = (
        at(&harness, Point::new(130.0, 50.0)),
        at(&harness, Point::new(200.0, 110.0)),
    );
    drag_to(&mut harness, from, to, 3);
    release(&mut harness);
    harness.hold(Modifiers::NONE);
    assert_eq!(
        harness.session.selection().elements(),
        [
            element(curve, 0, Part::Point),
            element(curve, 1, Part::Point),
            element(curve, 1, Part::Out),
            element(curve, 2, Part::Point)
        ]
    );
    // A box without Shift selects what is inside alone.
    let (from, to) = (
        at(&harness, Point::new(170.0, 90.0)),
        at(&harness, Point::new(190.0, 110.0)),
    );
    drag_to(&mut harness, from, to, 3);
    release(&mut harness);
    assert_eq!(
        harness.session.selection().elements(),
        [element(curve, 2, Part::Point)]
    );
}

/// Presses `key` with the pointer at the canvas's middle, types `typed` and confirms.
fn transform(harness: &mut Harness, key: Key, typed: &str) {
    harness.move_to(harness.area().center());
    harness.frame();
    harness.press(key);
    harness.frame();
    harness.input.typed(typed);
    harness.frame();
    harness.press(Key::Enter);
    harness.frame();
}

#[test]
fn g_r_and_s_transform_the_selected_points_and_handles_about_the_pivot() {
    let (mut harness, [curve, ..]) = edited(koebi_core::Vec2::new(800.0, 600.0));
    tab(&mut harness);
    let before = anchors(&harness, curve);
    let mut selection = harness.session.selection().clone();
    for anchor in 0..3 {
        selection.select_element(element(curve, anchor, Part::Point));
    }
    let owner = tools::owner(koebi_workspace::EditorId::from_saved(1));
    harness.session.select(owner, selection).unwrap();
    // A quarter turn about each point: the points stay, their handles turn.
    harness.session.context_mut().pivot = Pivot::IndividualOrigins;
    transform(&mut harness, Key::R, "90");
    let quarter = |v: Vector| Vector::new(-v.y, v.x);
    for (turned, was) in anchors(&harness, curve).iter().zip(&before) {
        assert_close(
            turned.position - Point::ORIGIN,
            was.position - Point::ORIGIN,
        );
        assert_close(turned.handle_out.unwrap(), quarter(was.handle_out.unwrap()));
        assert_close(turned.handle_in.unwrap(), quarter(was.handle_in.unwrap()));
    }
    assert_eq!(
        harness.session.document().undo_labels().last(),
        Some("Rotate")
    );
    // Twice as large about their median point, the handles twice as long.
    harness.session.context_mut().pivot = Pivot::MedianPoint;
    let turned = anchors(&harness, curve);
    transform(&mut harness, Key::S, "2");
    let median = Point::new(120.0, 260.0 / 3.0);
    for (scaled, was) in anchors(&harness, curve).iter().zip(&turned) {
        assert_close(scaled.position - median, (was.position - median) * 2.0);
        assert_close(scaled.handle_out.unwrap(), was.handle_out.unwrap() * 2.0);
    }
    // The symmetric point's out handle alone, moved 10 along x: the in handle mirrors it.
    let scaled = anchors(&harness, curve);
    let mut selection = harness.session.selection().clone();
    selection.clear_elements();
    selection.select_element(element(curve, 2, Part::Out));
    harness.session.select(owner, selection).unwrap();
    transform(&mut harness, Key::G, "10");
    let moved = anchors(&harness, curve);
    let out = scaled[2].handle_out.unwrap() + Vector::new(10.0, 0.0);
    assert_close(moved[2].handle_out.unwrap(), out);
    assert_close(moved[2].handle_in.unwrap(), -out);
    assert_eq!(moved[2].position, scaled[2].position);
    // Each transform is a step, as each selection: undone, the path is back as it was.
    for _ in 0..4 {
        assert_eq!(harness.session.undo(), Ok(true));
    }
    assert_eq!(anchors(&harness, curve), before);
}

#[test]
fn steady_frames_in_edit_mode_allocate_nothing() {
    let (mut harness, [curve, nurbs, _]) = edited(koebi_core::Vec2::new(800.0, 600.0));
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
    check(&mut harness, "the points of two paths shown");
    click_on(&mut harness, POINTS[1]);
    check(&mut harness, "a point selected, its handles shown");
    harness.move_to(at(&harness, POINTS[1] + Vector::new(15.0, 0.0)));
    check(&mut harness, "the pointer over a handle's end");
    let from = at(&harness, Point::new(40.0, 40.0));
    drag_to(
        &mut harness,
        from,
        from + koebi_core::Vec2::new(80.0, 60.0),
        3,
    );
    check(&mut harness, "a box drawn, held still");
    release(&mut harness);
    let from = at(&harness, POINTS[2]);
    drag_to(
        &mut harness,
        from,
        from + koebi_core::Vec2::new(20.0, 10.0),
        3,
    );
    check(&mut harness, "a point dragged, held still");
    release(&mut harness);
    harness.move_to(harness.area().center());
    harness.press(Key::R);
    harness.frame();
    harness.move_to(harness.area().center() + koebi_core::Vec2::new(40.0, 20.0));
    harness.frame();
    check(&mut harness, "a rotation of points, the pointer still");
    harness.press(Key::Escape);
    harness.frame();
    assert!(
        failures.is_empty(),
        "allocations in steady frames: {failures:#?}"
    );
}

#[test]
fn points_handles_and_their_colors_golden() {
    let Some(gpu) = koebi_testkit::gpu_or_skip("points_handles_and_their_colors_golden") else {
        return;
    };
    let mut offscreen = Offscreen::new(&gpu);
    let (mut harness, [curve, nurbs, _]) = edited(koebi_core::Vec2::new(480.0, 320.0));
    select(&mut harness, &[nurbs, curve]);
    tab(&mut harness);
    // The middle point active; Shift and a box over the whole curve select the other points
    // and the middle point's handles: every handle shows, in its anchor kind's color. The
    // NURBS triangle shows its control lines and points.
    click_on(&mut harness, POINTS[1]);
    harness.hold(Modifiers::LEFT_SHIFT);
    let (from, to) = (
        at(&harness, Point::new(30.0, 20.0)),
        at(&harness, Point::new(210.0, 135.0)),
    );
    drag_to(&mut harness, from, to, 3);
    release(&mut harness);
    harness.hold(Modifiers::NONE);
    harness.move_to(at(&harness, Point::new(150.0, 180.0)));
    let mut evaluator = koebi_doc::eval::Evaluator::new();
    offscreen.pages = evaluator.programs(harness.session.document()).to_vec();
    assert_golden(&offscreen.settled(&mut harness), "viewport_edit_mode");
    gpu.assert_no_validation_errors();
}
