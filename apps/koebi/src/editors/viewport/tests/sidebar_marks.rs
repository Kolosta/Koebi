//! The Marks tab of the Viewport's sidebar (#311), in Line Mark mode: it shows the first
//! selected mark's values; a typed value, a choice of a dropdown, a button or a checkbox sets
//! its value on every selected mark, on two strokes, as one undo step, a drag as one gesture that
//! Escape puts back; the choice shown brings the other marks to it; an object's controls edit
//! the object at its place in each mark that has one and counts as the one shown; each mark keeps
//! the length it centers from its own stroke; no label cut in any language; steady frames
//! allocate nothing; a golden image.

use std::sync::Arc;

use koebi_core::input::{Key, MouseButton};
use koebi_core::{LinearRgba, Rect, Vec2};
use koebi_doc::instanced::StampMode;
use koebi_doc::marks::{MarkObject, MarkPhase, MarkShape, MarkSide, StrokeMark, StrokeSettings};
use koebi_doc::ops::{self, Shape};
use koebi_doc::session::DefaultStroke;
use koebi_doc::value::BlendMode;
use koebi_doc::{Edit, Mode, NodeId, Settings, transforms};
use koebi_geom::{Anchor, Dashes, Path, Point, Spline, Subpath};
use koebi_ui::{MENU_CHOOSE, MENU_NEXT, Sidebar, WidgetId};
use koebi_workspace::EditorId;

use super::line_marks::{mark, marked, marks};
use super::sidebar::{rest, toggle};
use super::{Harness, Offscreen, assert_golden, click_at};
use crate::tools;

/// The sidebar's id, under the viewport's.
const SIDEBAR: WidgetId = WidgetId::new("viewport").with(400);

/// The Marks tab's, under the sidebar's.
const TAB: WidgetId = SIDEBAR.with(2);

/// The mark's controls, in its panel.
const POSITION: WidgetId = TAB.with(2).with(0);
const SIDE: WidgetId = TAB.with(2).with(1);
const DISTANCE: WidgetId = TAB.with(2).with(2);
const PHASE: WidgetId = TAB.with(2).with(3);
const PATTERN: WidgetId = TAB.with(2).with(4);
const LENGTH: WidgetId = TAB.with(2).with(5);

/// The controls of the first selected mark's object `index`, in its panel: its shape (0),
/// mode (1), blend mode (2), place in front or behind (3), size (4), width (5), rotation (6),
/// shift along (7), bend (8).
const fn object(index: u64, control: u64) -> WidgetId {
    TAB.with(100 + index).with(0).with(control)
}

/// Where the last frame laid widget `id` out.
#[track_caller]
fn rect_of(harness: &Harness, id: WidgetId) -> Rect {
    let Some(rect) = harness.state.widget_rect(id) else {
        panic!("{id:?} was not laid out");
    };
    rect
}

/// Sets stroke `stroke`'s dashes to `pattern` and its marks to `placed`.
fn dress(harness: &mut Harness, stroke: NodeId, pattern: Vec<f64>, placed: Vec<StrokeMark>) {
    let settings = StrokeSettings {
        dashes: Dashes {
            pattern,
            ..Dashes::default()
        },
        repeats: Vec::new(),
        marks: placed,
    };
    harness
        .session
        .run("Marks", |document| {
            document.apply(Edit::SetSettings {
                node: stroke,
                settings: Box::new(Settings::Stroke(Arc::new(settings))),
            })
        })
        .unwrap();
}

/// A viewport in Line Mark mode over the line of [`marked`] and a stroked line under it, a mark
/// selected on each, the sidebar open on its Marks tab. The upper line's stroke is dashed 6
/// then 3, its mark centers a gap at a quarter and holds a rectangle then a triangle, in
/// percent; the lower line's is dashed 8 then 2, its mark centers a dash halfway and holds a
/// circle 2 mm wide. The upper mark is the first selected. The upper and the lower stroke.
fn marks_tab() -> (Harness, NodeId, NodeId) {
    let (mut harness, line, upper) = marked(Vec2::new(800.0, 600.0));
    let stack = transforms::stack_of(harness.session.document().graph(), line).unwrap();
    let path = Path {
        subpaths: vec![Subpath {
            anchors: [Point::new(60.0, 200.0), Point::new(240.0, 200.0)]
                .map(Anchor::corner)
                .to_vec(),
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
    let first = StrokeMark {
        at: 0.25,
        phase: MarkPhase::Gap,
        objects: vec![
            MarkObject::from_shape(MarkShape::Rectangle),
            MarkObject::from_shape(MarkShape::Triangle),
        ],
        ..StrokeMark::default()
    };
    dress(&mut harness, upper, vec![6.0, 3.0], vec![first]);
    let millimetres = MarkObject {
        percent: false,
        size: 2.0,
        ..MarkObject::from_shape(MarkShape::Circle)
    };
    let second = StrokeMark {
        at: 0.5,
        phase: MarkPhase::Dash,
        objects: vec![millimetres],
        ..StrokeMark::default()
    };
    dress(&mut harness, lower, vec![8.0, 2.0], vec![second]);
    harness.session.set_mode(Mode::LineMark).unwrap();
    let mut selection = harness.session.selection().clone();
    selection.select_mark(mark(upper, 0));
    selection.select_mark(mark(lower, 0));
    let owner = tools::owner(EditorId::from_saved(1));
    harness.session.select(owner, selection).unwrap();
    assert_eq!(
        harness.session.selection().marks(),
        [mark(upper, 0), mark(lower, 0)]
    );
    toggle(&mut harness);
    let tab = rect_of(&harness, Sidebar::tab_id(SIDEBAR.with(0), "marks"));
    click_at(&mut harness, tab.center(), MouseButton::Left);
    rest(&mut harness);
    assert_eq!(harness.view.sidebar.covered().shown, Some("marks"));
    (harness, upper, lower)
}

/// The upper and the lower mark.
fn both(harness: &Harness, upper: NodeId, lower: NodeId) -> [StrokeMark; 2] {
    [
        marks(harness, upper)[0].clone(),
        marks(harness, lower)[0].clone(),
    ]
}

/// Clicks field `id`, types `text` and confirms it with Enter, then draws a frame of what it
/// changed.
#[track_caller]
fn type_in(harness: &mut Harness, id: WidgetId, text: &str) {
    let field = rect_of(harness, id);
    click_at(harness, field.center(), MouseButton::Left);
    harness.input.typed(text);
    harness.frame();
    harness.press(Key::Enter);
    harness.frame();
    harness.frame();
}

/// Clicks control `id`, then draws a frame of what the click changed.
#[track_caller]
fn click(harness: &mut Harness, id: WidgetId) {
    let control = rect_of(harness, id);
    click_at(harness, control.center(), MouseButton::Left);
    harness.frame();
}

/// Opens dropdown `id` and chooses its item `index` with the keys.
#[track_caller]
fn choose(harness: &mut Harness, id: WidgetId, index: usize) {
    click(harness, id);
    for _ in 0..=index {
        harness.input.trigger(&MENU_NEXT);
        harness.frame();
    }
    harness.input.trigger(&MENU_CHOOSE);
    harness.frame();
    harness.frame();
}

/// The undo steps since `steps`.
fn steps_since(harness: &Harness, steps: usize) -> Vec<String> {
    harness
        .session
        .document()
        .undo_labels()
        .skip(steps)
        .map(str::to_owned)
        .collect()
}

#[track_caller]
fn assert_near(value: f64, expected: f64) {
    assert!((value - expected).abs() < 1e-9, "{value} != {expected}");
}

#[test]
fn the_marks_tab_shows_in_line_mark_mode_and_without_a_mark_says_so() {
    let (mut harness, upper, lower) = marks_tab();
    let tab = Sidebar::tab_id(SIDEBAR.with(0), "marks");
    // Out of Line Mark mode, the tab goes and the Item tab shows.
    harness.session.set_mode(Mode::Object).unwrap();
    harness.frame();
    harness.frame();
    assert_eq!(harness.view.sidebar.covered().shown, Some("item"));
    assert_eq!(harness.state.widget_rect(tab), None);
    // Back in it, the tab shown comes back.
    harness.session.set_mode(Mode::LineMark).unwrap();
    harness.frame();
    harness.frame();
    assert_eq!(harness.view.sidebar.covered().shown, Some("marks"));
    assert!(harness.state.widget_rect(POSITION).is_some());
    // Without a mark selected, no field: a sentence.
    let mut selection = harness.session.selection().clone();
    selection.clear_marks();
    let owner = tools::owner(EditorId::from_saved(1));
    harness.session.select(owner, selection).unwrap();
    harness.frame();
    harness.frame();
    assert_eq!(harness.state.widget_rect(POSITION), None);
    assert_eq!(
        marks(&harness, upper).len() + marks(&harness, lower).len(),
        2
    );
}

#[test]
fn a_typed_value_sets_every_selected_mark_as_one_undo_step() {
    let (mut harness, upper, lower) = marks_tab();
    let before = both(&harness, upper, lower);
    let steps = harness.session.document().undo_labels().count();
    // The position, in percent of the subpath: both strokes' marks, one step.
    type_in(&mut harness, POSITION, "40");
    for mark in both(&harness, upper, lower) {
        assert_near(mark.at, 0.4);
    }
    // The rectangle's half length in percent of the stroke's width: the circle below counts
    // in millimetres, and keeps its radius.
    type_in(&mut harness, object(0, 4), "40");
    let [first, second] = both(&harness, upper, lower);
    assert_near(first.objects[0].size, 40.0);
    assert_eq!(second.objects[0], before[1].objects[0]);
    // The triangle's height: the mark below has no second object.
    type_in(&mut harness, object(1, 5), "60");
    let [first, second] = both(&harness, upper, lower);
    assert_near(first.objects[1].width, 60.0);
    assert_eq!(second.objects, before[1].objects);
    assert_eq!(
        steps_since(&harness, steps),
        ["Slide Marks", "Change Marks", "Change Marks"]
    );
    for _ in 0..3 {
        harness.session.undo().unwrap();
    }
    assert_eq!(both(&harness, upper, lower), before);
}

#[test]
fn a_drag_of_a_field_is_one_gesture_that_escape_puts_back() {
    let (mut harness, upper, lower) = marks_tab();
    let before = both(&harness, upper, lower);
    let steps = harness.session.document().undo_labels().count();
    // The rectangle's turn, which every object reads alike.
    let field = rect_of(&harness, object(0, 6));
    let drag = |harness: &mut Harness| {
        harness.move_to(field.center());
        harness.frame();
        harness.button(MouseButton::Left, true);
        harness.frame();
        for step in 1..=6 {
            harness.move_to(field.center() + Vec2::new(10.0 * step as f32, 0.0));
            harness.frame();
        }
    };
    drag(&mut harness);
    // Every selected mark follows the drag; the gesture holds the session.
    let [first, second] = both(&harness, upper, lower);
    let turned = first.objects[0].rotation;
    assert!(turned > 0.0, "{turned}");
    assert_near(second.objects[0].rotation, turned);
    assert_eq!(harness.session.document().undo_labels().count(), steps);
    harness.button(MouseButton::Left, false);
    harness.frame();
    assert_eq!(steps_since(&harness, steps), ["Change Marks"]);
    harness.session.undo().unwrap();
    assert_eq!(both(&harness, upper, lower), before);
    // Escape during a drag puts everything back exactly, without a step.
    drag(&mut harness);
    assert_ne!(both(&harness, upper, lower), before);
    harness.press(Key::Escape);
    harness.frame();
    harness.button(MouseButton::Left, false);
    harness.frame();
    assert_eq!(both(&harness, upper, lower), before);
    assert_eq!(harness.session.document().undo_labels().count(), steps);
}

#[test]
fn dropdowns_buttons_and_checkboxes_set_every_selected_mark_one_step_each() {
    let (mut harness, upper, lower) = marks_tab();
    let before = both(&harness, upper, lower);
    let steps = harness.session.document().undo_labels().count();
    // The side, then the distance it allows: in percent, as the rectangle counts; the mark
    // below, whose circle counts in millimetres, keeps its own.
    choose(&mut harness, SIDE, 2);
    let sides = both(&harness, upper, lower).map(|mark| mark.side);
    assert_eq!(sides, [MarkSide::Right; 2]);
    type_in(&mut harness, DISTANCE, "30");
    let [first, second] = both(&harness, upper, lower);
    assert_near(first.offset, 30.0);
    assert_near(second.offset, before[1].offset);
    // Letting go of the pattern's length: each mark keeps what it centered, the gap of its
    // stroke above, the dash of its own below.
    click(&mut harness, PATTERN);
    let lengths = both(&harness, upper, lower).map(|mark| mark.anchor_size);
    assert_eq!(lengths, [Some(3.0), Some(8.0)]);
    type_in(&mut harness, LENGTH, "5");
    let lengths = both(&harness, upper, lower).map(|mark| mark.anchor_size);
    assert_eq!(lengths, [Some(5.0); 2]);
    // The phase shown, a gap, brings the mark centering a dash to it.
    click(&mut harness, PHASE.with(2));
    let phases = both(&harness, upper, lower).map(|mark| mark.phase);
    assert_eq!(phases, [MarkPhase::Gap; 2]);
    // The first objects blended, multiplied, behind the stroke; then gaps.
    click(&mut harness, object(0, 1).with(1));
    choose(&mut harness, object(0, 2), 1);
    click(&mut harness, object(0, 3).with(1));
    let blended = both(&harness, upper, lower);
    for mark in &blended {
        let first = &mark.objects[0];
        assert_eq!(
            (first.mode, first.blend, first.front),
            (StampMode::Blend, BlendMode::Multiply, false)
        );
    }
    assert_eq!(blended[0].objects[1].mode, StampMode::Fusion);
    choose(&mut harness, object(0, 0), 6);
    let cut = both(&harness, upper, lower);
    assert!(
        cut.iter()
            .all(|mark| mark.objects[0].shape == MarkShape::Gap)
    );
    assert_eq!(cut[0].objects[1].shape, MarkShape::Triangle);
    // A gap composites with nothing: its mode is not shown.
    assert_eq!(harness.state.widget_rect(object(0, 1).with(0)), None);
    let labels = steps_since(&harness, steps);
    assert_eq!(labels.len(), 9, "{labels:?}");
    assert!(labels.iter().all(|label| label == "Change Marks"));
}

#[test]
fn the_marks_tab_cuts_no_label_in_any_language() {
    for language in koebi_i18n::languages() {
        koebi_i18n::with_language(language, || {
            let (mut harness, upper, lower) = marks_tab();
            // Every row: a side and a distance, a gap centered, blended objects.
            harness
                .session
                .run("Marks", |document| {
                    ops::update_marks(document, &[mark(upper, 0), mark(lower, 0)], |_, mark| {
                        mark.side = MarkSide::Outside;
                        for object in &mut mark.objects {
                            object.mode = StampMode::Blend;
                            object.blend = BlendMode::ColorDodge;
                        }
                    })
                })
                .unwrap();
            harness.frame();
            harness.frame();
            let cut: Vec<_> = harness.state.truncated_labels().collect();
            assert!(cut.is_empty(), "{}: {cut:?}", language.code());
        });
    }
}

#[test]
fn steady_frames_of_the_marks_tab_allocate_nothing() {
    let (mut harness, _, _) = marks_tab();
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
    check(&mut harness, "two marks selected");
    let field = rect_of(&harness, object(0, 4));
    harness.move_to(field.center());
    check(&mut harness, "the pointer over a field");
    let side = rect_of(&harness, SIDE);
    harness.move_to(side.center());
    check(&mut harness, "the pointer over a dropdown");
    assert!(
        failures.is_empty(),
        "allocations in steady frames: {failures:#?}"
    );
}

#[test]
fn sidebar_marks_golden() {
    let Some(gpu) = koebi_testkit::gpu_or_skip("sidebar_marks_golden") else {
        return;
    };
    let mut offscreen = Offscreen::new(&gpu);
    let (mut harness, _, _) = marks_tab();
    harness.rect = Rect::from_origin_size(Vec2::ZERO, Vec2::new(640.0, 480.0));
    let mut evaluator = koebi_doc::eval::Evaluator::new();
    offscreen.pages = evaluator.programs(harness.session.document()).to_vec();
    harness.view.framed = false;
    rest(&mut harness);
    let left = harness.area().min + Vec2::splat(120.0);
    harness.move_to(left);
    assert_golden(&offscreen.settled(&mut harness), "viewport_sidebar_marks");
    gpu.assert_no_validation_errors();
}
