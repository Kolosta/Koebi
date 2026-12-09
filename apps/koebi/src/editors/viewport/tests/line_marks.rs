//! Line Mark mode over a viewport (#310): Shift+Tab goes in and out; the Mark tool's clicks
//! place, select, cycle and delete marks, one step each; the shape and Subtract placed;
//! steady frames; a golden image of the handles, the selection and the ghost.

use koebi_core::Vec2;
use koebi_core::input::{Key, Modifiers, MouseButton};
use koebi_doc::marks::{MarkPhase, MarkShape, StrokeMark};
use koebi_doc::ops::{self, Shape};
use koebi_doc::session::{DefaultStroke, MarkRef, NewMark};
use koebi_doc::{Mode, NodeId, Selection, Session};
use koebi_geom::{Anchor, Path, Point, Spline, Subpath, Vector};

use super::edit_mode::{at, select};
use super::edit_select::chord;
use super::{Harness, Offscreen, assert_golden, click_at};
use crate::tools;
use koebi_doc::instanced::StampMode;

/// The line's ends: 180 units long, along x.
const START: Point = Point::new(60.0, 100.0);
const END: Point = Point::new(240.0, 100.0);

/// The point of the line at `share` of its length.
fn along(share: f64) -> Point {
    START + (END - START) * share
}

/// A viewport over a stroked line from [`START`] to [`END`] and a rectangle without a stroke,
/// the line selected; the line and its stroke.
fn marked(size: Vec2) -> (Harness, NodeId, NodeId) {
    let mut harness = Harness::sized(size);
    let (mut document, page) = ops::new_document().unwrap();
    let path = Path {
        subpaths: vec![Subpath {
            anchors: vec![Anchor::corner(START), Anchor::corner(END)],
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
fn marks(harness: &Harness, stroke: NodeId) -> Vec<StrokeMark> {
    ops::stroke_settings(harness.session.document(), stroke)
        .map(|settings| settings.marks.clone())
        .unwrap_or_default()
}

/// Shift+Tab, with the pointer over the canvas, and a frame for the header, drawn before the
/// canvas changed the mode.
fn shift_tab(harness: &mut Harness) {
    chord(harness, Modifiers::LEFT_SHIFT, Key::Tab);
    harness.frame();
}

/// Clicks at document point `point`, `modifiers` held.
fn click(harness: &mut Harness, point: Point, modifiers: Modifiers) {
    let screen = at(harness, point);
    harness.hold(modifiers);
    click_at(harness, screen, MouseButton::Left);
    harness.hold(Modifiers::NONE);
    harness.frame();
}

fn mark(stroke: NodeId, index: u32) -> MarkRef {
    MarkRef { stroke, index }
}

#[track_caller]
fn assert_at(mark: &StrokeMark, share: f64) {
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
