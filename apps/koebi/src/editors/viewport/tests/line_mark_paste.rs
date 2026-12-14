//! Copies and pastes of marks over a viewport in Line Mark mode (#310): Ctrl+C copies the
//! selected marks; Ctrl+V shows them on the line nearest the pointer, as far apart as they
//! were, until a click or Enter pastes them there as one undo step, selected alone; Escape and
//! the right button stop; what was copied stays for another document, each line's marks
//! spaced from their own first; a paste follows the lines changing under a still pointer, waits
//! for another editor's gesture, holds the canvas's menus and transforms, and ends with the
//! mode; steady frames; a golden image of a paste shown.

use koebi_core::input::{Key, Modifiers, MouseButton};
use koebi_core::{LinearRgba, Vec2};
use koebi_doc::marks::{MarkPhase, StrokeMark};
use koebi_doc::ops::{self, Shape};
use koebi_doc::session::{DefaultStroke, NewMark, Owner};
use koebi_doc::{Mode, NodeId, transforms};
use koebi_geom::{Anchor, Path, Point, Spline, Subpath, Vector};

use super::edit_mode::at;
use super::edit_select::chord;
use super::line_marks::{along, assert_at, click, mark, marked, marks, shift_tab};
use super::{Harness, Offscreen, PRIMARY, assert_golden, click_at};
use crate::line_marks::Aimed;
use crate::tools::Drag;

/// The ends of the line under the first one: as long, 100 lower.
const LOWER: [Point; 2] = [Point::new(60.0, 200.0), Point::new(240.0, 200.0)];

/// The point of the lower line at `share` of its length.
fn lower(share: f64) -> Point {
    LOWER[0] + (LOWER[1] - LOWER[0]) * share
}

/// A viewport of `size` in Line Mark mode over the line of [`marked`] and a stroked line under
/// it, marks placed on the first at `shares`, all selected; the strokes of the upper and the
/// lower line.
fn two_lines(size: Vec2, shares: &[f64]) -> (Harness, NodeId, NodeId) {
    let (mut harness, line, upper) = marked(size);
    let stack = transforms::stack_of(harness.session.document().graph(), line).unwrap();
    let path = Path {
        subpaths: vec![Subpath {
            anchors: LOWER.map(Anchor::corner).to_vec(),
            closed: false,
            spline: Spline::Bezier,
        }],
    };
    let stroke = DefaultStroke {
        color: LinearRgba::new(0.05, 0.05, 0.05, 1.0),
        width: 4.0,
    };
    let added = harness
        .session
        .run("Add Line", |document| {
            let added = ops::add_shape(document, stack, Shape::Path(path))?;
            ops::set_stroke(document, added, Some(stroke))?;
            Ok::<_, ops::OpError>(added)
        })
        .unwrap();
    let lower = ops::mark_strokes(harness.session.document(), added)
        .last()
        .unwrap();
    harness.frame();
    shift_tab(&mut harness);
    for (index, &share) in shares.iter().enumerate() {
        let modifiers = if index == 0 {
            Modifiers::NONE
        } else {
            Modifiers::LEFT_SHIFT
        };
        click(&mut harness, along(share), modifiers);
    }
    (harness, upper, lower)
}

/// Ctrl+V with the pointer at document point `point`.
fn paste_at(harness: &mut Harness, point: Point) {
    harness.move_to(at(harness, point));
    harness.frame();
    harness.hold(PRIMARY);
    harness.press(Key::V);
    harness.hold(Modifiers::NONE);
    harness.frame();
}

/// Clicks at document point `point` with `button`.
fn click_on(harness: &mut Harness, point: Point, button: MouseButton) {
    let screen = at(harness, point);
    click_at(harness, screen, button);
}

fn pasting(harness: &Harness) -> bool {
    matches!(harness.view.tools.drag, Some(Drag::Paste(_)))
}

/// `mark` wherever it lies.
fn anywhere(mark: &StrokeMark) -> StrokeMark {
    StrokeMark {
        at: 0.0,
        ..mark.clone()
    }
}

#[test]
fn ctrl_c_and_ctrl_v_paste_the_selected_marks_on_another_line_as_far_apart_one_step() {
    let (mut harness, upper, lower_stroke) = two_lines(Vec2::new(800.0, 600.0), &[0.2, 0.5]);
    let placed = marks(&harness, upper);
    chord(&mut harness, PRIMARY, Key::C);
    assert_eq!(harness.session.clipboard().marks().len(), 2);
    // Ctrl+V with the pointer 30 over the lower line, a tenth along it, 70 under the upper one:
    // the marks show on the lower line, highlighted; nothing changed yet, and no gesture runs.
    let near = lower(0.1) - Vector::new(0.0, 30.0);
    paste_at(&mut harness, near);
    assert!(pasting(&harness));
    assert!(matches!(
        harness.view.tools.aimed_mark,
        Some(Aimed::Line(aim)) if aim.stroke == lower_stroke
    ));
    assert_eq!(marks(&harness, lower_stroke), []);
    assert_eq!(harness.session.owner(), None);
    // A click pastes them there, as far apart as they were, selected alone, as one step.
    click_on(&mut harness, near, MouseButton::Left);
    assert!(!pasting(&harness));
    let pasted = marks(&harness, lower_stroke);
    assert_eq!(pasted.len(), 2);
    assert_at(&pasted[0], 0.1);
    assert_at(&pasted[1], 0.4);
    let kept: Vec<StrokeMark> = placed.iter().map(anywhere).collect();
    assert_eq!(pasted.iter().map(anywhere).collect::<Vec<_>>(), kept);
    assert_eq!(marks(&harness, upper), placed);
    assert_eq!(
        harness.session.selection().marks(),
        [mark(lower_stroke, 0), mark(lower_stroke, 1)]
    );
    let document = harness.session.document();
    assert_eq!(document.undo_labels().last(), Some("Paste Marks"));
    // Undone, they go and the selection comes back.
    assert_eq!(harness.session.undo(), Ok(true));
    harness.frame();
    assert_eq!(marks(&harness, lower_stroke), []);
    assert_eq!(
        harness.session.selection().marks(),
        [mark(upper, 0), mark(upper, 1)]
    );
    // What was copied stays: pasted again, after the marks already there.
    assert_eq!(harness.session.redo(), Ok(true));
    harness.frame();
    paste_at(&mut harness, lower(0.6));
    click_on(&mut harness, lower(0.6), MouseButton::Left);
    let again = marks(&harness, lower_stroke);
    assert_eq!(again.len(), 4);
    assert_at(&again[2], 0.6);
    assert_at(&again[3], 0.9);
    assert_eq!(
        harness.session.selection().marks(),
        [mark(lower_stroke, 2), mark(lower_stroke, 3)]
    );
}

#[test]
fn enter_pastes_escape_and_the_right_button_stop_and_nothing_copied_pastes_nothing() {
    let (mut harness, upper, lower_stroke) = two_lines(Vec2::new(800.0, 600.0), &[0.5]);
    // Nothing copied yet: Ctrl+V starts nothing.
    paste_at(&mut harness, lower(0.3));
    assert!(!pasting(&harness));
    chord(&mut harness, PRIMARY, Key::C);
    // Escape stops: nothing changes, the mark stays selected.
    paste_at(&mut harness, lower(0.3));
    assert!(pasting(&harness));
    harness.press(Key::Escape);
    harness.frame();
    assert!(!pasting(&harness));
    assert_eq!(harness.view.tools.aimed_mark, None);
    assert_eq!(marks(&harness, lower_stroke), []);
    assert_eq!(harness.session.selection().marks(), [mark(upper, 0)]);
    // The right button too, opening no menu.
    paste_at(&mut harness, lower(0.3));
    click_on(&mut harness, lower(0.3), MouseButton::Right);
    assert!(!pasting(&harness));
    assert!(!harness.view.context.is_open());
    assert_eq!(marks(&harness, lower_stroke), []);
    // Enter pastes where they show.
    paste_at(&mut harness, lower(0.3));
    harness.press(Key::Enter);
    harness.frame();
    assert!(!pasting(&harness));
    assert_at(&marks(&harness, lower_stroke)[0], 0.3);
    assert_eq!(harness.session.selection().marks(), [mark(lower_stroke, 0)]);
}

#[test]
fn what_was_copied_is_pasted_in_another_document() {
    let (mut harness, _, _) = two_lines(Vec2::new(800.0, 600.0), &[0.2, 0.5]);
    chord(&mut harness, PRIMARY, Key::C);
    // Another document, its line where the first one's was.
    let (mut other, _, stroke) = marked(Vec2::new(800.0, 600.0));
    let document = other.session.replace(ops::new_document().unwrap().0);
    harness.session.replace(document);
    harness.generation += 1;
    harness.frame();
    shift_tab(&mut harness);
    assert_eq!(harness.session.mode(), Mode::LineMark);
    paste_at(&mut harness, along(0.3));
    click_on(&mut harness, along(0.3), MouseButton::Left);
    let pasted = marks(&harness, stroke);
    assert_eq!(pasted.len(), 2);
    assert_at(&pasted[0], 0.3);
    assert_at(&pasted[1], 0.6);
}

#[test]
fn marks_copied_from_several_lines_keep_the_spacing_of_each_from_its_first() {
    let (mut harness, _, lower_stroke) = two_lines(Vec2::new(800.0, 600.0), &[0.2, 0.5]);
    // Shift+click on the lower line places a mark there, added to the selected ones.
    click(&mut harness, lower(0.7), Modifiers::LEFT_SHIFT);
    assert_eq!(harness.session.selection().marks().len(), 3);
    chord(&mut harness, PRIMARY, Key::C);
    // The first of each line lies 0 after it, the upper line's second 54 after its first (the
    // marks were placed by clicks, to a pixel).
    let after: Vec<f64> = harness
        .session
        .clipboard()
        .marks()
        .iter()
        .map(|copied| copied.after)
        .collect();
    assert_eq!(after.len(), 3);
    for (got, want) in after.iter().zip([0.0, 0.0, 54.0]) {
        assert!((got - want).abs() < 0.05, "{after:?}");
    }
    // Pasted, all of them go from the same point.
    paste_at(&mut harness, lower(0.1));
    click_on(&mut harness, lower(0.1), MouseButton::Left);
    let pasted = marks(&harness, lower_stroke);
    assert_eq!(pasted.len(), 4);
    for (mark, share) in pasted[1..].iter().zip([0.1, 0.1, 0.4]) {
        assert_at(mark, share);
    }
}

#[test]
fn a_paste_follows_the_lines_when_they_change_under_a_still_pointer() {
    let (mut harness, upper, lower_stroke) = two_lines(Vec2::new(800.0, 600.0), &[0.5]);
    chord(&mut harness, PRIMARY, Key::C);
    // Nearer the lower line, 30 along both.
    let near = lower(0.3) - Vector::new(0.0, 20.0);
    paste_at(&mut harness, near);
    let aimed = |harness: &Harness| match harness.view.tools.aimed_mark {
        Some(Aimed::Line(aim)) => Some((aim.object, aim.stroke)),
        _ => None,
    };
    let (lower_line, aimed_stroke) = aimed(&harness).unwrap();
    assert_eq!(aimed_stroke, lower_stroke);
    // The lower line moved away, the pointer still: the marks go on the upper line.
    let away = |document: &mut koebi_doc::Document| {
        ops::set_location(document, lower_line, Vector::new(0.0, 300.0))
    };
    harness.session.run("Move", away).unwrap();
    harness.frame();
    assert!(pasting(&harness));
    assert_eq!(aimed(&harness).map(|(_, stroke)| stroke), Some(upper));
    // Undone, back on the lower line; redone, on the upper one, where a click pastes them.
    assert_eq!(harness.session.undo(), Ok(true));
    harness.frame();
    assert_eq!(aimed(&harness), Some((lower_line, lower_stroke)));
    assert_eq!(harness.session.redo(), Ok(true));
    harness.frame();
    click_on(&mut harness, near, MouseButton::Left);
    assert!(!pasting(&harness));
    let pasted = marks(&harness, upper);
    assert_eq!(pasted.len(), 2);
    assert_at(&pasted[1], 0.3);
    assert_eq!(marks(&harness, lower_stroke), []);
}

#[test]
fn a_paste_waits_for_another_gesture_holds_the_canvas_and_ends_with_the_mode() {
    let (mut harness, upper, lower_stroke) = two_lines(Vec2::new(800.0, 600.0), &[0.5]);
    chord(&mut harness, PRIMARY, Key::C);
    paste_at(&mut harness, lower(0.3));
    // Another editor's gesture in progress: a click pastes nothing, the paste goes on.
    harness.session.begin(Owner(99), "Elsewhere").unwrap();
    click_on(&mut harness, lower(0.3), MouseButton::Left);
    assert!(pasting(&harness));
    assert_eq!(marks(&harness, lower_stroke), []);
    assert!(harness.session.cancel(Owner(99)));
    // Meanwhile, the canvas's transforms and menus wait: G slides no mark, Shift+A opens no menu.
    harness.press(Key::G);
    harness.frame();
    assert!(harness.view.modal.is_none());
    harness.hold(Modifiers::LEFT_SHIFT);
    harness.press(Key::A);
    harness.hold(Modifiers::NONE);
    harness.frame();
    assert!(!harness.view.adding.is_open());
    assert!(pasting(&harness));
    assert_eq!(harness.session.selection().marks(), [mark(upper, 0)]);
    // Once it ended, the click pastes.
    click_on(&mut harness, lower(0.3), MouseButton::Left);
    assert_at(&marks(&harness, lower_stroke)[0], 0.3);
    // Leaving the mode ends a paste; coming back, none goes on.
    paste_at(&mut harness, lower(0.7));
    assert!(pasting(&harness));
    shift_tab(&mut harness);
    assert_eq!(harness.session.mode(), Mode::Object);
    assert!(!pasting(&harness));
    shift_tab(&mut harness);
    assert!(!pasting(&harness));
    assert_eq!(marks(&harness, lower_stroke).len(), 1);
}

#[test]
fn steady_frames_of_a_paste_allocate_nothing() {
    let (mut harness, _, _) = two_lines(Vec2::new(800.0, 600.0), &[0.2, 0.5]);
    chord(&mut harness, PRIMARY, Key::C);
    paste_at(&mut harness, lower(0.3));
    assert!(pasting(&harness));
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
    check(&mut harness, "the pointer over the lower line");
    harness.move_to(at(&harness, Point::new(400.0, 400.0)));
    check(&mut harness, "the pointer away from the lines");
    assert!(pasting(&harness));
    assert!(
        failures.is_empty(),
        "allocations in steady frames: {failures:#?}"
    );
}

#[test]
fn line_marks_paste_golden() {
    let Some(gpu) = koebi_testkit::gpu_or_skip("line_marks_paste_golden") else {
        return;
    };
    let mut offscreen = Offscreen::new(&gpu);
    let (mut harness, upper, _) = two_lines(Vec2::new(480.0, 320.0), &[]);
    // A neutral circle and a dash tick on the upper line, both selected and copied.
    let placed = vec![NewMark::default().mark(0, 0.2), NewMark::tick(0, 0.45)];
    harness
        .session
        .run("Set marks", |document| {
            ops::set_marks(document, upper, placed)
        })
        .unwrap();
    click(&mut harness, along(0.2), Modifiers::NONE);
    click(&mut harness, along(0.45), Modifiers::LEFT_SHIFT);
    assert_eq!(marks(&harness, upper)[1].phase, MarkPhase::Dash);
    chord(&mut harness, PRIMARY, Key::C);
    let mut evaluator = koebi_doc::eval::Evaluator::new();
    offscreen.pages = evaluator.programs(harness.session.document()).to_vec();
    // Pasting, the pointer nearer the lower line: it shows highlighted, the marks see-through.
    paste_at(&mut harness, lower(0.4) - Vector::new(0.0, 24.0));
    assert!(pasting(&harness));
    assert_golden(
        &offscreen.settled(&mut harness),
        "viewport_line_marks_paste",
    );
    gpu.assert_no_validation_errors();
}
