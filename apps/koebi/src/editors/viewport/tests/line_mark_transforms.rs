//! G, R and S over a viewport in Line Mark mode (#310): they slide the selected marks along
//! their lines and turn and scale their objects, with the pointer or by values typed, as one
//! undo step; each object turns the way the pointer does, whichever side it lies on; Escape and
//! the right button put everything back; they start only on marks selected and while no other
//! gesture runs, and end when their gesture does; steady frames; a golden image of a scale.

use std::f64::consts::FRAC_PI_2;

use koebi_core::Vec2;
use koebi_core::input::{Key, Modifiers, MouseButton};
use koebi_doc::NodeId;
use koebi_doc::marks::{MarkSide, StrokeMark};
use koebi_doc::ops;
use koebi_doc::session::{NewMark, Owner, SnapTargets};
use koebi_geom::{Anchor, Point, Vector};
use koebi_workspace::EditorId;

use super::edit_mode::at;
use super::line_marks::{
    END, START, along, assert_at, click, mark, marked, marked_along, marks, shift_tab,
};
use super::{Harness, Offscreen, assert_golden};
use crate::tools;

/// Starts `key`'s transform with the pointer at document point `from`.
fn start(harness: &mut Harness, key: Key, from: Point) {
    harness.move_to(at(harness, from));
    harness.frame();
    harness.press(key);
    harness.frame();
}

/// Types `text` into the transform in progress.
fn typed(harness: &mut Harness, text: &str) {
    harness.input.typed(text);
    harness.frame();
}

/// Confirms the transform in progress with Enter.
fn enter(harness: &mut Harness) {
    harness.press(Key::Enter);
    harness.frame();
}

/// The size, width and turn of each mark's first object.
fn objects(harness: &Harness, stroke: NodeId) -> Vec<(f64, f64, f64)> {
    marks(harness, stroke)
        .iter()
        .map(|mark| {
            let object = &mark.objects[0];
            (object.size, object.width, object.rotation)
        })
        .collect()
}

#[track_caller]
fn assert_near(value: f64, expected: f64) {
    assert!((value - expected).abs() < 1e-6, "{value} is not {expected}");
}

/// A viewport in Line Mark mode over the stroked line, marks placed at `shares`, all selected.
fn selected(shares: &[f64]) -> (Harness, NodeId) {
    let (mut harness, _, stroke) = marked(Vec2::new(800.0, 600.0));
    shift_tab(&mut harness);
    for (index, &share) in shares.iter().enumerate() {
        let modifiers = if index == 0 {
            Modifiers::NONE
        } else {
            Modifiers::LEFT_SHIFT
        };
        click(&mut harness, along(share), modifiers);
    }
    (harness, stroke)
}

#[test]
fn g_slides_the_selected_marks_with_the_pointer_one_step_each() {
    let (mut harness, stroke) = selected(&[0.2, 0.4]);
    // The selected mark nearest the pointer follows it along the line, the other as far.
    start(&mut harness, Key::G, along(0.2) + Vector::new(0.0, 6.0));
    assert!(harness.view.modal.is_some());
    harness.move_to(at(&harness, along(0.3) + Vector::new(0.0, 6.0)));
    harness.frame();
    let slid = marks(&harness, stroke);
    assert_at(&slid[0], 0.3);
    assert_at(&slid[1], 0.5);
    assert!(harness.session.owner().is_some());
    // A click confirms, as one step, the selection kept.
    harness.button(MouseButton::Left, true);
    harness.frame();
    harness.button(MouseButton::Left, false);
    harness.frame();
    assert!(harness.view.modal.is_none());
    assert_eq!(harness.session.owner(), None);
    assert_eq!(
        harness.session.selection().marks(),
        [mark(stroke, 0), mark(stroke, 1)]
    );
    assert_eq!(harness.session.undo(), Ok(true));
    assert_at(&marks(&harness, stroke)[0], 0.2);
    assert_at(&marks(&harness, stroke)[1], 0.4);
    assert_eq!(harness.session.redo(), Ok(true));
    harness.frame();
    // Shift slows the pointer to a tenth: half the line's length goes a twentieth.
    start(&mut harness, Key::G, along(0.3));
    harness.hold(Modifiers::LEFT_SHIFT);
    harness.move_to(at(&harness, along(0.8)));
    harness.frame();
    harness.hold(Modifiers::NONE);
    assert_at(&marks(&harness, stroke)[0], 0.35);
    // Escape puts them back; the right button too.
    harness.press(Key::Escape);
    harness.frame();
    assert_eq!(marks(&harness, stroke), slid);
    assert!(harness.view.modal.is_none());
    assert_eq!(harness.session.owner(), None);
    start(&mut harness, Key::G, along(0.5));
    harness.move_to(at(&harness, along(0.9)));
    harness.frame();
    assert_at(&marks(&harness, stroke)[1], 0.9);
    harness.button(MouseButton::Right, true);
    harness.frame();
    harness.button(MouseButton::Right, false);
    harness.frame();
    assert_eq!(marks(&harness, stroke), slid);
    assert_eq!(harness.session.owner(), None);
}

#[test]
fn g_slides_the_selected_marks_by_the_distance_typed() {
    let (mut harness, stroke) = selected(&[0.2, 0.4]);
    // 18 mm, a tenth of the line, forward; what does not read yet keeps them there; then 36.
    start(&mut harness, Key::G, along(0.6));
    typed(&mut harness, "18");
    assert_at(&marks(&harness, stroke)[0], 0.3);
    typed(&mut harness, "+");
    assert_at(&marks(&harness, stroke)[0], 0.3);
    typed(&mut harness, "18");
    assert_at(&marks(&harness, stroke)[0], 0.4);
    enter(&mut harness);
    let slid = marks(&harness, stroke);
    assert_at(&slid[0], 0.4);
    assert_at(&slid[1], 0.6);
    // Back, by a negative distance.
    start(&mut harness, Key::G, along(0.6));
    typed(&mut harness, "-36");
    enter(&mut harness);
    assert_at(&marks(&harness, stroke)[0], 0.2);
    assert_at(&marks(&harness, stroke)[1], 0.4);
    // Each its step.
    assert_eq!(harness.session.undo(), Ok(true));
    assert_eq!(marks(&harness, stroke), slid);
    // Past the line's end, the marks stop there.
    start(&mut harness, Key::G, along(0.6));
    typed(&mut harness, "1000");
    enter(&mut harness);
    assert_at(&marks(&harness, stroke)[1], 1.0);
}

#[test]
fn g_confirmed_without_moving_leaves_the_marks_of_a_curve_exactly_as_they_were() {
    // A curve bulging up, its object scaled unevenly and turned: measured again in the world,
    // a mark's place would move by the error of measuring.
    let bulge = Vector::new(60.0, -90.0);
    let anchors = [
        Anchor {
            handle_out: Some(bulge),
            ..Anchor::corner(START)
        },
        Anchor {
            handle_in: Some(Vector::new(-bulge.x, bulge.y)),
            ..Anchor::corner(END)
        },
    ];
    let (mut harness, line, stroke) = marked_along(Vec2::new(800.0, 600.0), anchors);
    shift_tab(&mut harness);
    let placed = vec![
        NewMark::default().mark(0, 0.3137),
        NewMark::default().mark(0, 0.7023),
    ];
    harness
        .session
        .run("Set marks", |document| {
            let skewed = koebi_geom::Transform {
                scale: Vector::new(1.3, 0.7),
                rotation: 0.3,
                ..koebi_geom::Transform::IDENTITY
            };
            ops::set_transform(document, line, skewed)?;
            ops::set_marks(document, stroke, placed)?;
            let mut selection = document.selection().clone();
            selection.select_mark(mark(stroke, 0));
            selection.select_mark(mark(stroke, 1));
            document.select(selection, "Select");
            Ok::<_, ops::OpError>(())
        })
        .unwrap();
    harness.frame();
    let before = marks(&harness, stroke);
    let steps = harness.session.document().undo_labels().count();
    // From beside the line, G then Enter: the pointer never moved.
    let beside = Point::new(150.0, 160.0);
    start(&mut harness, Key::G, beside);
    assert!(harness.view.modal.is_some());
    harness.frame();
    enter(&mut harness);
    assert_eq!(marks(&harness, stroke), before, "bit for bit");
    assert_eq!(harness.session.document().undo_labels().count(), steps);
    assert!(harness.session.document().graph().node(line).is_some());
}

#[test]
fn r_turns_each_object_the_way_the_pointer_turns_whichever_side_it_lies_on() {
    let (mut harness, stroke) = selected(&[0.2, 0.5]);
    // The second mark's objects on the line's right; the first's on its center, which shows
    // mirrored as the left does: its rotation turns it the other way.
    harness
        .session
        .run("Side", |document| {
            ops::update_marks(document, &[mark(stroke, 1)], |_, mark| {
                mark.side = MarkSide::Right;
            })
        })
        .unwrap();
    harness.frame();
    let before = objects(&harness, stroke);
    // A quarter turn typed, from x toward y as the pointer turns on the canvas: each object
    // shows it, about its own point, one step.
    start(&mut harness, Key::R, along(0.8));
    typed(&mut harness, "90");
    enter(&mut harness);
    let turned = objects(&harness, stroke);
    assert_near(turned[0].2, before[0].2 - FRAC_PI_2);
    assert_near(turned[1].2, before[1].2 + FRAC_PI_2);
    // The marks stay where they were.
    assert_at(&marks(&harness, stroke)[1], 0.5);
    assert_eq!(harness.session.undo(), Ok(true));
    assert_eq!(objects(&harness, stroke), before);
    harness.frame();
    // One mark selected, the pointer turning a quarter about it, from its right to below it:
    // its object shows as much, on the right as on the center.
    for (index, way) in [(1, 1.0), (0, -1.0)] {
        let share = [0.2, 0.5][index];
        click(&mut harness, along(share), Modifiers::NONE);
        let pivot = at(&harness, along(share));
        harness.move_to(pivot + Vec2::new(60.0, 0.0));
        harness.frame();
        harness.press(Key::R);
        harness.frame();
        harness.move_to(pivot + Vec2::new(0.0, 60.0));
        harness.frame();
        let turned = objects(&harness, stroke);
        assert_eq!(turned[1 - index], before[1 - index], "the other stays");
        assert_near(turned[index].2, before[index].2 + way * FRAC_PI_2);
        harness.press(Key::Escape);
        harness.frame();
        assert_eq!(objects(&harness, stroke), before);
    }
}

#[test]
fn turns_with_the_magnet_round_to_the_increments_ctrl_inverting_shift_finer() {
    let (mut harness, stroke) = selected(&[0.5]);
    harness
        .session
        .run("Side", |document| {
            ops::update_marks(document, &[mark(stroke, 0)], |_, mark| {
                mark.side = MarkSide::Right;
            })
        })
        .unwrap();
    let snapping = &mut harness.session.context_mut().snapping;
    snapping.enabled = true;
    snapping.targets = SnapTargets::INCREMENT;
    snapping.rotate_increment = 15.0;
    snapping.rotate_precision = 1.0;
    harness.frame();
    let before = objects(&harness, stroke)[0].2;
    // About 20.6 degrees, the pointer from the mark's right a little down.
    let pivot = at(&harness, along(0.5));
    harness.move_to(pivot + Vec2::new(80.0, 0.0));
    harness.frame();
    harness.press(Key::R);
    harness.frame();
    harness.move_to(pivot + Vec2::new(80.0, 30.0));
    harness.frame();
    let turn = |harness: &Harness| (objects(harness, stroke)[0].2 - before).to_degrees();
    assert!((turn(&harness) - 15.0).abs() < 1e-6, "{}", turn(&harness));
    // Ctrl: the magnet off, the turn as it is.
    harness.hold(Modifiers::LEFT_CTRL);
    harness.frame();
    let exact = f64::from(30.0_f32.atan2(80.0)).to_degrees();
    assert!((turn(&harness) - exact).abs() < 1e-3, "{}", turn(&harness));
    // Shift: by single degrees.
    harness.hold(Modifiers::LEFT_SHIFT);
    harness.frame();
    assert!(
        (turn(&harness) - exact.round()).abs() < 1e-6,
        "{}",
        turn(&harness)
    );
    harness.hold(Modifiers::NONE);
    harness.press(Key::Escape);
    harness.frame();
}

#[test]
fn s_scales_the_objects_of_the_selected_marks_along_and_across_their_lines() {
    let (mut harness, stroke) = selected(&[0.5]);
    let [(size, width, _)] = objects(&harness, stroke)[..] else {
        panic!("one mark");
    };
    // Twice the pointer's distance to the mark: twice its size and width.
    let pivot = at(&harness, along(0.5));
    harness.move_to(pivot + Vec2::new(0.0, -40.0));
    harness.frame();
    harness.press(Key::S);
    harness.frame();
    harness.move_to(pivot + Vec2::new(0.0, -80.0));
    harness.frame();
    let [(scaled, across, _)] = objects(&harness, stroke)[..] else {
        panic!("one mark");
    };
    assert_near(scaled, size * 2.0);
    assert_near(across, width * 2.0);
    // X keeps to the length, Y then to the width.
    harness.press(Key::X);
    harness.frame();
    assert_eq!(objects(&harness, stroke)[0].1, width);
    harness.press(Key::Y);
    harness.frame();
    assert_eq!(objects(&harness, stroke)[0].0, size);
    assert_near(objects(&harness, stroke)[0].1, width * 2.0);
    harness.press(Key::Escape);
    harness.frame();
    // Typed: one factor for both, kept while what follows does not read; then one each with
    // Tab.
    start(&mut harness, Key::S, along(0.8));
    typed(&mut harness, "3");
    typed(&mut harness, "*");
    assert_near(objects(&harness, stroke)[0].0, size * 3.0);
    enter(&mut harness);
    assert_near(objects(&harness, stroke)[0].0, size * 3.0);
    assert_near(objects(&harness, stroke)[0].1, width * 3.0);
    assert_eq!(harness.session.undo(), Ok(true));
    start(&mut harness, Key::S, along(0.8));
    typed(&mut harness, "2");
    harness.press(Key::Tab);
    harness.frame();
    typed(&mut harness, "0.5");
    enter(&mut harness);
    assert_near(objects(&harness, stroke)[0].0, size * 2.0);
    assert_near(objects(&harness, stroke)[0].1, width * 0.5);
}

#[test]
fn g_r_and_s_start_only_on_marks_selected_and_no_other_gesture() {
    let (mut harness, stroke) = selected(&[0.5]);
    let placed: Vec<StrokeMark> = marks(&harness, stroke);
    // Another editor's gesture in progress: nothing starts.
    harness.session.begin(Owner(99), "Elsewhere").unwrap();
    for key in [Key::G, Key::R, Key::S] {
        start(&mut harness, key, along(0.8));
        assert!(harness.view.modal.is_none(), "{key:?} started");
    }
    assert!(harness.session.cancel(Owner(99)));
    // No mark selected: nothing either.
    click(&mut harness, Point::new(150.0, 40.0), Modifiers::NONE);
    assert_eq!(harness.session.selection().marks(), []);
    for key in [Key::G, Key::R, Key::S] {
        start(&mut harness, key, along(0.8));
        assert!(harness.view.modal.is_none(), "{key:?} started");
    }
    assert_eq!(marks(&harness, stroke), placed);
    assert_eq!(harness.session.owner(), None);
}

#[test]
fn a_transform_whose_gesture_ended_elsewhere_ends_with_it() {
    let (mut harness, stroke) = selected(&[0.3]);
    let placed = marks(&harness, stroke);
    start(&mut harness, Key::G, along(0.3));
    harness.move_to(at(&harness, along(0.6)));
    harness.frame();
    assert_at(&marks(&harness, stroke)[0], 0.6);
    // Something else ends the viewport's gesture: everything is back, the transform over.
    let owner = tools::owner(EditorId::from_saved(1));
    assert!(harness.session.cancel(owner));
    harness.frame();
    assert!(harness.view.modal.is_none());
    assert_eq!(marks(&harness, stroke), placed);
    assert_eq!(harness.session.owner(), None);
}

#[test]
fn a_transform_hides_what_the_tool_aimed_at() {
    let (mut harness, _) = selected(&[0.2]);
    // The pointer on the line, away from the mark: it shows highlighted, until G.
    harness.move_to(at(&harness, along(0.7)));
    harness.frame();
    assert!(harness.view.tools.aimed_mark.is_some());
    harness.press(Key::G);
    harness.frame();
    assert!(harness.view.modal.is_some());
    assert_eq!(harness.view.tools.aimed_mark, None);
    harness.frame();
    assert_eq!(harness.view.tools.aimed_mark, None);
    harness.press(Key::Escape);
    harness.frame();
}

#[test]
fn steady_frames_of_a_transform_of_marks_allocate_nothing() {
    let (mut harness, _) = selected(&[0.3, 0.6]);
    let mut scene = koebi_render::Scene::new();
    let mut failures = Vec::new();
    for key in [Key::G, Key::R, Key::S] {
        start(&mut harness, key, along(0.5) + Vector::new(0.0, 20.0));
        harness.move_to(at(&harness, along(0.7) + Vector::new(0.0, 30.0)));
        let mut check = |harness: &mut Harness, what: &str| {
            for _ in 0..5 {
                harness.frame_into(&mut scene);
            }
            let (count, ()) = koebi_testkit::allocations(|| harness.frame_into(&mut scene));
            if count > 0 {
                failures.push(format!("{key:?}, {what}: {count}"));
            }
        };
        check(&mut harness, "with the pointer");
        harness.input.typed("2");
        check(&mut harness, "a value typed");
        harness.press(Key::Escape);
        harness.frame();
    }
    assert!(
        failures.is_empty(),
        "allocations in steady frames: {failures:#?}"
    );
}

#[test]
fn line_marks_scale_golden() {
    let Some(gpu) = koebi_testkit::gpu_or_skip("line_marks_scale_golden") else {
        return;
    };
    let mut offscreen = Offscreen::new(&gpu);
    let (mut harness, _, stroke) = marked(Vec2::new(480.0, 320.0));
    shift_tab(&mut harness);
    click(&mut harness, along(0.3), Modifiers::NONE);
    click(&mut harness, along(0.6), Modifiers::LEFT_SHIFT);
    // Halfway through a scale: the cross at the marks' middle, the dashed guide to the
    // pointer, its glyph, and the factors typed at the canvas's bottom left.
    start(&mut harness, Key::S, along(0.45) + Vector::new(0.0, -20.0));
    harness.move_to(at(&harness, along(0.45) + Vector::new(30.0, -40.0)));
    harness.frame();
    typed(&mut harness, "3");
    assert_eq!(marks(&harness, stroke).len(), 2);
    let mut evaluator = koebi_doc::eval::Evaluator::new();
    offscreen.pages = evaluator.programs(harness.session.document()).to_vec();
    assert_golden(
        &offscreen.settled(&mut harness),
        "viewport_line_marks_scale",
    );
    gpu.assert_no_validation_errors();
}
