//! Line Mark mode over a viewport (#310): Shift+Tab goes in and out; the Mark tool's clicks
//! place, select, cycle and delete marks, one step each; its drags slide them or box them; the
//! keys delete them and cycle their side and phase; the shape and Subtract placed; steady
//! frames; a golden image of the handles, the selection and the ghost.

use koebi_core::Vec2;
use koebi_core::input::{Key, Modifiers, MouseButton};
use koebi_doc::marks::{MarkPhase, MarkShape, MarkSide, StrokeMark};
use koebi_doc::ops::{self, Shape};
use koebi_doc::session::{DefaultStroke, MarkRef, NewMark, Owner};
use koebi_doc::{Mode, NodeId, Selection, Session};
use koebi_geom::{Anchor, Path, Point, Spline, Subpath, Vector};

use super::edit_mode::{at, release, select};
use super::edit_select::chord;
use super::{Harness, Offscreen, assert_golden, click_at, drag_to};
use crate::tools;
use koebi_doc::instanced::StampMode;

/// The line's ends: 180 units long, along x.
pub(super) const START: Point = Point::new(60.0, 100.0);
pub(super) const END: Point = Point::new(240.0, 100.0);

/// The point of the line at `share` of its length.
pub(super) fn along(share: f64) -> Point {
    START + (END - START) * share
}

/// A viewport over a stroked line from [`START`] to [`END`] and a rectangle without a stroke,
/// the line selected; the line and its stroke.
pub(super) fn marked(size: Vec2) -> (Harness, NodeId, NodeId) {
    marked_along(size, [Anchor::corner(START), Anchor::corner(END)])
}

/// As [`marked`], the line through `anchors`.
pub(super) fn marked_along(size: Vec2, anchors: [Anchor; 2]) -> (Harness, NodeId, NodeId) {
    let mut harness = Harness::sized(size);
    let (mut document, page) = ops::new_document().unwrap();
    let path = Path {
        subpaths: vec![Subpath {
            anchors: anchors.to_vec(),
            closed: false,
            spline: Spline::Bezier,
        }],
    };
    let line = ops::add_shape(&mut document, page.stack, Shape::Path(path)).unwrap();
    let stroke = DefaultStroke {
        color: koebi_core::LinearRgba::new(0.05, 0.05, 0.05, 1.0),
        width: 4.0,
    };
    ops::set_stroke(&mut document, line, Some(stroke)).unwrap();
    let rectangle = ops::add_shape(
        &mut document,
        page.stack,
        Shape::Rectangle(Vector::new(40.0, 30.0)),
    )
    .unwrap();
    ops::set_location(&mut document, rectangle, Vector::new(150.0, 160.0)).unwrap();
    let mut selection = Selection::default();
    selection.select(line);
    document.select(selection, "Select");
    document.reset_history();
    let stroke = ops::mark_strokes(&document, line).last().unwrap();
    harness.session = Session::new(document);
    harness.frame();
    (harness, line, stroke)
}

/// The marks of `stroke`.
pub(super) fn marks(harness: &Harness, stroke: NodeId) -> Vec<StrokeMark> {
    ops::stroke_settings(harness.session.document(), stroke)
        .map(|settings| settings.marks.clone())
        .unwrap_or_default()
}

/// Shift+Tab, with the pointer over the canvas, and a frame for the header, drawn before the
/// canvas changed the mode.
pub(super) fn shift_tab(harness: &mut Harness) {
    chord(harness, Modifiers::LEFT_SHIFT, Key::Tab);
    harness.frame();
}

/// Clicks at document point `point`, `modifiers` held.
pub(super) fn click(harness: &mut Harness, point: Point, modifiers: Modifiers) {
    let screen = at(harness, point);
    harness.hold(modifiers);
    click_at(harness, screen, MouseButton::Left);
    harness.hold(Modifiers::NONE);
    harness.frame();
}

pub(super) fn mark(stroke: NodeId, index: u32) -> MarkRef {
    MarkRef { stroke, index }
}

#[track_caller]
pub(super) fn assert_at(mark: &StrokeMark, share: f64) {
    assert!((mark.at - share).abs() < 1e-3, "{mark:?} is not at {share}");
}

#[test]
fn shift_tab_goes_into_line_mark_mode_with_the_mark_tool_and_back() {
    let (mut harness, _, _) = marked(Vec2::new(800.0, 600.0));
    shift_tab(&mut harness);
    assert_eq!(harness.session.mode(), Mode::LineMark);
    let current = tools::current(&harness.session).map(tools::Tool::id);
    assert_eq!(current, Some("mark"));
    shift_tab(&mut harness);
    assert_eq!(harness.session.mode(), Mode::Object);
    // From Line Mark mode, Tab edits the selected path; Shift+Tab comes back from Edit mode.
    shift_tab(&mut harness);
    chord(&mut harness, Modifiers::NONE, Key::Tab);
    assert_eq!(harness.session.mode(), Mode::Edit);
    shift_tab(&mut harness);
    assert_eq!(harness.session.mode(), Mode::LineMark);
}

#[test]
fn clicks_place_select_cycle_and_delete_marks_one_step_each() {
    let (mut harness, _, stroke) = marked(Vec2::new(800.0, 600.0));
    shift_tab(&mut harness);
    // A click on the line places a circle there, selected alone; undo takes it away.
    click(
        &mut harness,
        along(0.25) + Vector::new(0.0, 1.0),
        Modifiers::NONE,
    );
    let placed = marks(&harness, stroke);
    assert_eq!(placed.len(), 1);
    assert_at(&placed[0], 0.25);
    assert_eq!(placed[0].phase, MarkPhase::Neutral);
    assert_eq!(placed[0].objects.len(), 1);
    assert_eq!(placed[0].objects[0].mode, StampMode::Fusion);
    assert_eq!(harness.session.selection().marks(), [mark(stroke, 0)]);
    assert_eq!(harness.session.undo(), Ok(true));
    assert_eq!(marks(&harness, stroke), []);
    assert_eq!(harness.session.selection().marks(), []);
    assert_eq!(harness.session.redo(), Ok(true));
    harness.frame();
    // Shift+click places another and adds it.
    click(&mut harness, along(0.5), Modifiers::LEFT_SHIFT);
    assert_eq!(marks(&harness, stroke).len(), 2);
    assert_eq!(
        harness.session.selection().marks(),
        [mark(stroke, 0), mark(stroke, 1)]
    );
    // A click on the first one's handle selects it alone; Shift+click deselects it.
    click(&mut harness, along(0.25), Modifiers::NONE);
    assert_eq!(harness.session.selection().marks(), [mark(stroke, 0)]);
    assert_eq!(marks(&harness, stroke).len(), 2);
    click(&mut harness, along(0.25), Modifiers::LEFT_SHIFT);
    assert_eq!(harness.session.selection().marks(), []);
    // Ctrl+click cycles its phase; Ctrl+click on the line places a dash tick.
    click(&mut harness, along(0.25), Modifiers::LEFT_CTRL);
    assert_eq!(marks(&harness, stroke)[0].phase, MarkPhase::Dash);
    click(&mut harness, along(0.75), Modifiers::LEFT_CTRL);
    let ticked = marks(&harness, stroke);
    assert_eq!(ticked.len(), 3);
    assert_at(&ticked[2], 0.75);
    assert_eq!(ticked[2].phase, MarkPhase::Dash);
    assert_eq!(ticked[2].objects, []);
    assert_eq!(harness.session.selection().marks(), [mark(stroke, 2)]);
    // Alt+click deletes the middle mark: the tick after it moves down, still selected.
    click(&mut harness, along(0.5), Modifiers::LEFT_ALT);
    let left = marks(&harness, stroke);
    assert_eq!(left.len(), 2);
    assert_at(&left[1], 0.75);
    assert_eq!(harness.session.selection().marks(), [mark(stroke, 1)]);
    // Undone, the mark comes back and the selection with it; redone, it goes again.
    assert_eq!(harness.session.undo(), Ok(true));
    harness.frame();
    assert_eq!(marks(&harness, stroke).len(), 3);
    assert_eq!(harness.session.selection().marks(), [mark(stroke, 2)]);
    assert_eq!(harness.session.redo(), Ok(true));
    harness.frame();
    assert_eq!(marks(&harness, stroke), left);
    assert_eq!(harness.session.selection().marks(), [mark(stroke, 1)]);
    // A click away from every line deselects the marks, the line staying selected.
    click(&mut harness, Point::new(150.0, 40.0), Modifiers::NONE);
    assert_eq!(harness.session.selection().marks(), []);
    assert_eq!(harness.session.selection().objects().len(), 1);
}

#[test]
fn the_shape_and_subtract_of_the_header_make_the_marks_placed() {
    let (mut harness, line, stroke) = marked(Vec2::new(800.0, 600.0));
    shift_tab(&mut harness);
    // Subtract: the mark's object erases the stroke.
    harness.session.context_mut().mark.subtract = true;
    click(&mut harness, along(0.5), Modifiers::NONE);
    assert_eq!(
        marks(&harness, stroke)[0].objects[0].mode,
        StampMode::Subtract
    );
    // An empty mark has no object; a gap never erases, Subtract or not.
    harness.session.context_mut().mark.shape = None;
    click(&mut harness, along(0.2), Modifiers::NONE);
    assert_eq!(marks(&harness, stroke)[1].objects, []);
    harness.session.context_mut().mark = NewMark {
        shape: Some(MarkShape::Gap),
        subtract: true,
    };
    click(&mut harness, along(0.8), Modifiers::NONE);
    assert_eq!(
        marks(&harness, stroke)[2].objects[0].mode,
        StampMode::Fusion
    );
    assert_eq!(harness.session.selection().objects(), [line]);
}

#[test]
fn drags_from_a_mark_slide_the_selected_ones_along_the_line_one_step_each() {
    let (mut harness, _, stroke) = marked(Vec2::new(800.0, 600.0));
    shift_tab(&mut harness);
    click(&mut harness, along(0.2), Modifiers::NONE);
    click(&mut harness, along(0.4), Modifiers::LEFT_SHIFT);
    // From the first mark, off the line: both selected go as far as it, along the line.
    let from = at(&harness, along(0.2));
    let to = at(&harness, along(0.3) + Vector::new(0.0, 12.0));
    drag_to(&mut harness, from, to, 3);
    release(&mut harness);
    let slid = marks(&harness, stroke);
    assert_at(&slid[0], 0.3);
    assert_at(&slid[1], 0.5);
    assert_eq!(harness.session.owner(), None);
    // One step, undone and redone.
    assert_eq!(harness.session.undo(), Ok(true));
    assert_at(&marks(&harness, stroke)[1], 0.4);
    assert_eq!(harness.session.redo(), Ok(true));
    harness.frame();
    // From a mark not selected: it alone is selected first, and slides alone, stopping at the
    // line's end.
    click(&mut harness, along(0.8), Modifiers::LEFT_CTRL);
    let from = at(&harness, along(0.5));
    let past = at(&harness, along(1.0) + Vector::new(40.0, 0.0));
    drag_to(&mut harness, from, past, 3);
    release(&mut harness);
    let slid = marks(&harness, stroke);
    assert_eq!(harness.session.selection().marks(), [mark(stroke, 1)]);
    assert_at(&slid[0], 0.3);
    assert_at(&slid[1], 1.0);
    assert_at(&slid[2], 0.8);
    // That selection was part of the slide's step: one undo takes both back.
    assert_eq!(harness.session.undo(), Ok(true));
    assert_at(&marks(&harness, stroke)[1], 0.5);
    assert_eq!(harness.session.selection().marks(), [mark(stroke, 2)]);
    assert_eq!(harness.session.redo(), Ok(true));
    harness.frame();
    // Escape during a slide puts the marks back, and the selection; the right button too.
    let (from, to) = (at(&harness, along(0.3)), at(&harness, along(0.6)));
    drag_to(&mut harness, from, to, 3);
    assert_at(&marks(&harness, stroke)[0], 0.6);
    assert_eq!(harness.session.selection().marks(), [mark(stroke, 0)]);
    harness.press(Key::Escape);
    harness.frame();
    release(&mut harness);
    assert_eq!(marks(&harness, stroke), slid);
    assert_eq!(harness.session.selection().marks(), [mark(stroke, 1)]);
    assert_eq!(harness.session.owner(), None);
    drag_to(&mut harness, from, to, 3);
    harness.button(MouseButton::Right, true);
    harness.frame();
    harness.button(MouseButton::Right, false);
    release(&mut harness);
    assert_eq!(marks(&harness, stroke), slid);
    assert_eq!(harness.session.owner(), None);
    // While another editor's gesture runs, a drag slides nothing and selects nothing.
    harness.session.begin(Owner(99), "Elsewhere").unwrap();
    drag_to(&mut harness, from, to, 3);
    release(&mut harness);
    assert!(harness.session.cancel(Owner(99)));
    assert_eq!(marks(&harness, stroke), slid);
    assert_eq!(harness.session.selection().marks(), [mark(stroke, 1)]);
    assert_eq!(harness.session.owner(), None);
}

#[test]
fn boxes_select_the_marks_inside_alone_or_added_with_shift() {
    let (mut harness, line, stroke) = marked(Vec2::new(800.0, 600.0));
    shift_tab(&mut harness);
    for share in [0.2, 0.4, 0.8] {
        click(&mut harness, along(share), Modifiers::NONE);
    }
    // From above the line, around the first two marks: they alone.
    let (from, to) = (
        at(&harness, along(0.1) + Vector::new(0.0, -30.0)),
        at(&harness, along(0.5) + Vector::new(0.0, 30.0)),
    );
    drag_to(&mut harness, from, to, 3);
    release(&mut harness);
    assert_eq!(
        harness.session.selection().marks(),
        [mark(stroke, 0), mark(stroke, 1)]
    );
    // Shift adds the last one; the line stays selected.
    let (from, to) = (
        at(&harness, along(0.7) + Vector::new(0.0, -30.0)),
        at(&harness, along(0.9) + Vector::new(0.0, 30.0)),
    );
    harness.hold(Modifiers::LEFT_SHIFT);
    drag_to(&mut harness, from, to, 3);
    release(&mut harness);
    harness.hold(Modifiers::NONE);
    assert_eq!(harness.session.selection().marks().len(), 3);
    assert_eq!(harness.session.selection().objects(), [line]);
    // An empty box deselects them.
    let (from, to) = (
        at(&harness, Point::new(100.0, 20.0)),
        at(&harness, Point::new(200.0, 60.0)),
    );
    drag_to(&mut harness, from, to, 3);
    release(&mut harness);
    assert_eq!(harness.session.selection().marks(), []);
}

#[test]
fn keys_delete_the_selected_marks_and_cycle_their_side_and_phase() {
    let (mut harness, line, stroke) = marked(Vec2::new(800.0, 600.0));
    shift_tab(&mut harness);
    click(&mut harness, along(0.2), Modifiers::NONE);
    click(&mut harness, along(0.5), Modifiers::NONE);
    click(&mut harness, along(0.8), Modifiers::LEFT_SHIFT);
    // V: their objects go to the line's left, then its right.
    chord(&mut harness, Modifiers::NONE, Key::V);
    let sides: Vec<MarkSide> = marks(&harness, stroke).iter().map(|m| m.side).collect();
    assert_eq!(sides, [MarkSide::Center, MarkSide::Left, MarkSide::Left]);
    chord(&mut harness, Modifiers::NONE, Key::V);
    assert_eq!(marks(&harness, stroke)[2].side, MarkSide::Right);
    // P: they center a dash.
    chord(&mut harness, Modifiers::NONE, Key::P);
    let phases: Vec<MarkPhase> = marks(&harness, stroke).iter().map(|m| m.phase).collect();
    assert_eq!(
        phases,
        [MarkPhase::Neutral, MarkPhase::Dash, MarkPhase::Dash]
    );
    // X deletes them, Delete too; undone, they come back selected.
    chord(&mut harness, Modifiers::NONE, Key::X);
    assert_eq!(marks(&harness, stroke).len(), 1);
    assert_at(&marks(&harness, stroke)[0], 0.2);
    assert_eq!(harness.session.selection().marks(), []);
    assert_eq!(harness.session.undo(), Ok(true));
    assert_eq!(
        harness.session.selection().marks(),
        [mark(stroke, 1), mark(stroke, 2)]
    );
    chord(&mut harness, Modifiers::NONE, Key::Delete);
    assert_eq!(marks(&harness, stroke).len(), 1);
    // The line stays, selected: the keys deleted marks, not objects.
    assert!(harness.session.document().graph().node(line).is_some());
    assert_eq!(harness.session.selection().objects(), [line]);
}

#[test]
fn steady_frames_in_line_mark_mode_allocate_nothing() {
    let (mut harness, _, _) = marked(Vec2::new(800.0, 600.0));
    shift_tab(&mut harness);
    click(&mut harness, along(0.25), Modifiers::NONE);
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
    check(&mut harness, "a mark selected, the pointer over it");
    harness.move_to(at(&harness, along(0.6)));
    check(&mut harness, "the pointer over the line");
    harness.move_to(at(&harness, Point::new(150.0, 40.0)));
    check(&mut harness, "the pointer away from the lines");
    assert!(
        failures.is_empty(),
        "allocations in steady frames: {failures:#?}"
    );
}

#[test]
fn line_marks_golden() {
    let Some(gpu) = koebi_testkit::gpu_or_skip("line_marks_golden") else {
        return;
    };
    let mut offscreen = Offscreen::new(&gpu);
    let (mut harness, line, stroke) = marked(Vec2::new(480.0, 320.0));
    // A neutral circle, a dash tick and a gap, the tick selected.
    let gap = NewMark {
        shape: Some(MarkShape::Gap),
        subtract: false,
    };
    let placed = vec![
        NewMark::default().mark(0, 0.2),
        NewMark::tick(0, 0.45),
        StrokeMark {
            phase: MarkPhase::Gap,
            ..gap.mark(0, 0.7)
        },
    ];
    harness
        .session
        .run("Set marks", |document| {
            ops::set_marks(document, stroke, placed)
        })
        .unwrap();
    select(&mut harness, &[line]);
    shift_tab(&mut harness);
    click(&mut harness, along(0.45), Modifiers::NONE);
    let mut evaluator = koebi_doc::eval::Evaluator::new();
    offscreen.pages = evaluator.programs(harness.session.document()).to_vec();
    // The pointer over the line: it shows highlighted, with the ghost of a circle.
    harness.move_to(at(&harness, along(0.9) + Vector::new(0.0, 2.0)));
    assert_golden(&offscreen.settled(&mut harness), "viewport_line_marks");
    gpu.assert_no_validation_errors();
}

#[test]
fn line_marks_slide_golden() {
    let Some(gpu) = koebi_testkit::gpu_or_skip("line_marks_slide_golden") else {
        return;
    };
    let mut offscreen = Offscreen::new(&gpu);
    let (mut harness, line, stroke) = marked(Vec2::new(480.0, 320.0));
    // A dash tick and a triangle, both selected, halfway through a slide from the tick: where
    // they began shows see-through.
    let triangle = NewMark {
        shape: Some(MarkShape::Triangle),
        subtract: false,
    };
    let placed = vec![NewMark::tick(0, 0.3), triangle.mark(0, 0.5)];
    harness
        .session
        .run("Set marks", |document| {
            ops::set_marks(document, stroke, placed)
        })
        .unwrap();
    select(&mut harness, &[line]);
    shift_tab(&mut harness);
    click(&mut harness, along(0.3), Modifiers::NONE);
    click(&mut harness, along(0.5), Modifiers::LEFT_SHIFT);
    let (from, to) = (
        at(&harness, along(0.3)),
        at(&harness, along(0.45) + Vector::new(0.0, 10.0)),
    );
    drag_to(&mut harness, from, to, 3);
    let mut evaluator = koebi_doc::eval::Evaluator::new();
    offscreen.pages = evaluator.programs(harness.session.document()).to_vec();
    assert_golden(
        &offscreen.settled(&mut harness),
        "viewport_line_marks_slide",
    );
    release(&mut harness);
    gpu.assert_no_validation_errors();
}

#[test]
fn the_line_marks_menu_golden() {
    let Some(gpu) = koebi_testkit::gpu_or_skip("the_line_marks_menu_golden") else {
        return;
    };
    let mut offscreen = Offscreen::new(&gpu);
    let (mut harness, _, _) = marked(Vec2::new(480.0, 320.0));
    shift_tab(&mut harness);
    click(&mut harness, along(0.3), Modifiers::NONE);
    // The Line Marks menu below the line, its operations ready for the mark selected.
    let below = at(&harness, along(0.3) + Vector::new(0.0, 20.0));
    click_at(&mut harness, below, MouseButton::Right);
    let mut evaluator = koebi_doc::eval::Evaluator::new();
    offscreen.pages = evaluator.programs(harness.session.document()).to_vec();
    assert_golden(&offscreen.settled(&mut harness), "viewport_line_marks_menu");
    gpu.assert_no_validation_errors();
}
