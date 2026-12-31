//! The Marks tab of the Viewport's sidebar (#311), in Line Mark mode: it shows the first
//! selected mark's values; a typed value, a choice of a dropdown, a button or a checkbox sets
//! its value on every selected mark, on two strokes, as one undo step, a drag as one gesture that
//! Escape puts back; the choice shown brings the other marks to it; an object's controls edit
//! the object at its place in each mark that has one and counts as the one shown, at a gap's ends
//! too; each mark keeps the length it centers from its own stroke; no label cut in any language; steady frames
//! allocate nothing; a golden image.

use std::collections::BTreeSet;
use std::sync::Arc;

use koebi_core::input::{Key, MouseButton};
use koebi_core::{LinearRgba, Rect, Vec2};
use koebi_doc::instanced::StampMode;
use koebi_doc::marks::{
    Distribute, GapCap, MarkObject, MarkPhase, MarkShape, MarkSide, RepeatPhase, StrokeMark,
    StrokeRepeat, StrokeSettings,
};
use koebi_doc::ops::{self, Shape};
use koebi_doc::session::{DefaultStroke, Owner};
use koebi_doc::value::BlendMode;
use koebi_doc::{Edit, Mode, NodeId, Settings, transforms};
use koebi_geom::{Anchor, Dashes, Path, Point, Spline, Subpath};
use koebi_ui::{MENU_CHOOSE, MENU_CLOSE, MENU_NEXT, Sidebar, WidgetId};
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

const UNITS: WidgetId = TAB.with(2).with(6);

/// What the mark makes of its stroke's repeats, when it draws some.
const REPEATS: WidgetId = TAB.with(2).with(7);
const REPEATS_PITCH: WidgetId = TAB.with(2).with(8);
const PITCH: WidgetId = TAB.with(2).with(9);

/// The menu adding an object, below the objects' panels.
const ADD: WidgetId = TAB.with(3);

/// The controls of the first selected mark's object `index`, in its panel: its shape (0),
/// mode (1), blend mode (2), place in front or behind (3), size (4), width (5), rotation (6),
/// shift along (7), bend (8), the stroke's color (9), its own color (10), opacity (11), a side
/// of its own (12), that side (13) and distance (14), a gap's start cap (15) and end cap (16),
/// whether it cuts the other objects (17).
const fn object(index: u64, control: u64) -> WidgetId {
    TAB.with(100 + index).with(0).with(control)
}

/// The cross removing object `index`, in its panel's header.
const fn remove(index: u64) -> WidgetId {
    TAB.with(100 + index).with(1)
}

/// The list of objects at the start (0) or the end (1) of gap `gap`, in its panel.
const fn gap_end(gap: u64, end: u64) -> WidgetId {
    TAB.with(100 + gap).with(0).with(20 + end)
}

/// The menu adding an object to `list`.
const fn add_to(list: WidgetId) -> WidgetId {
    list.with(3)
}

/// The panel of the first object of `list`: its header, its cross ([`remove`]), its controls
/// ([`object`]).
const fn first_of(list: WidgetId) -> WidgetId {
    list.with(100)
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

/// Fence ticks laid out by `distribute`.
fn ticks(distribute: Distribute) -> StrokeRepeat {
    StrokeRepeat {
        distribute,
        ..StrokeRepeat::default()
    }
}

/// Gives stroke `stroke` its `repeats`, its dashes and marks staying.
fn repeat(harness: &mut Harness, stroke: NodeId, repeats: Vec<StrokeRepeat>) {
    let document = harness.session.document();
    let mut settings = ops::stroke_settings(document, stroke)
        .unwrap()
        .as_ref()
        .clone();
    settings.repeats = repeats;
    harness
        .session
        .run("Repeats", |document| {
            document.apply(Edit::SetSettings {
                node: stroke,
                settings: Box::new(Settings::Stroke(Arc::new(settings))),
            })
        })
        .unwrap();
    harness.frame();
    harness.frame();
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

/// Whether control `id` lay whole inside the tab's scroll area on the last frame.
fn whole(harness: &Harness, id: WidgetId) -> bool {
    let area = rect_of(harness, TAB.with(0));
    harness.state.widget_rect(id).is_some_and(|rect| {
        rect.height() > 0.0 && rect.min.y > area.min.y + 0.5 && rect.max.y < area.max.y - 0.5
    })
}

/// Scrolls the tab by `delta` notches of the wheel.
fn scroll(harness: &mut Harness, delta: f32) {
    let area = rect_of(harness, TAB.with(0));
    harness.move_to(area.center());
    harness.wheel(Vec2::new(0.0, delta));
    harness.frame();
    harness.frame();
}

/// Scrolls the tab to its top: until the mark's panel stops moving.
fn scroll_to_top(harness: &mut Harness) {
    for _ in 0..60 {
        let before = harness.state.widget_rect(TAB.with(1));
        scroll(harness, 1.0);
        let after = harness.state.widget_rect(TAB.with(1));
        if after == before && after.is_some_and(|rect| rect.height() > 0.0) {
            break;
        }
    }
}

/// Scrolls the tab with the wheel until control `id` shows whole: to its top, then down a notch
/// at a time.
#[track_caller]
fn reveal(harness: &mut Harness, id: WidgetId) {
    if whole(harness, id) {
        return;
    }
    scroll_to_top(harness);
    for _ in 0..60 {
        if whole(harness, id) {
            return;
        }
        let before = harness.state.widget_rect(id);
        scroll(harness, -1.0);
        // The bottom: it shows as whole as it can.
        if before.is_some_and(|rect| rect.height() > 0.0) && harness.state.widget_rect(id) == before
        {
            return;
        }
    }
    panic!("{id:?} never showed in the tab");
}

/// The labels cut short anywhere in the tab, scrolled from its top to its bottom, the scroll
/// bar taking its room as it does: only those that show are told cut.
fn cut_labels(harness: &mut Harness) -> BTreeSet<String> {
    let mut cut = BTreeSet::new();
    scroll_to_top(harness);
    for _ in 0..120 {
        cut.extend(harness.state.truncated_labels().map(str::to_owned));
        let before = harness.state.widget_rect(ADD);
        scroll(harness, -1.0);
        if before.is_some_and(|rect| rect.height() > 0.0)
            && harness.state.widget_rect(ADD) == before
        {
            return cut;
        }
    }
    panic!("the tab never showed its bottom");
}

/// Clicks field `id`, types `text` and confirms it with Enter, then draws a frame of what it
/// changed.
#[track_caller]
fn type_in(harness: &mut Harness, id: WidgetId, text: &str) {
    reveal(harness, id);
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
    reveal(harness, id);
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
    reveal(&mut harness, object(0, 6));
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
fn a_color_picked_is_one_gesture_on_every_selected_mark() {
    let (mut harness, upper, lower) = marks_tab();
    // The first objects blended, in a color of their own.
    click(&mut harness, object(0, 1).with(1));
    click(&mut harness, object(0, 9));
    let own = both(&harness, upper, lower).map(|mark| mark.objects[0].stroke_color);
    assert_eq!(own, [false; 2]);
    let before = both(&harness, upper, lower).map(|mark| mark.objects[0].color);
    let steps = harness.session.document().undo_labels().count();
    // The picker opened, a press then a drag in its area: each change shows at once, no step
    // yet.
    pick(&mut harness, Vec2::splat(0.25), Vec2::new(0.8, 0.3));
    let picked = both(&harness, upper, lower).map(|mark| mark.objects[0].color);
    assert_ne!(picked[0], before[0]);
    assert_eq!(picked[0], picked[1], "both marks take the color picked");
    assert_eq!(steps_since(&harness, steps), Vec::<String>::new());
    // Closed (Escape, as the keymap reads it), the picker's changes are one step, which undo
    // takes back whole.
    harness.input.trigger(&MENU_CLOSE);
    harness.frame();
    harness.frame();
    assert_eq!(harness.session.owner(), None);
    assert_eq!(steps_since(&harness, steps), ["Change Marks"]);
    assert!(harness.session.undo().unwrap());
    let undone = both(&harness, upper, lower).map(|mark| mark.objects[0].color);
    assert_eq!(undone, before);
    // Closed by a press beside it, on the tab: one step again.
    pick(&mut harness, Vec2::new(0.3, 0.6), Vec2::new(0.6, 0.2));
    let beside = rect_of(&harness, TAB.with(0)).min + Vec2::splat(4.0);
    click_at(&mut harness, beside, MouseButton::Left);
    harness.frame();
    assert_eq!(harness.session.owner(), None);
    assert_eq!(steps_since(&harness, steps), ["Change Marks"]);
    // Its field no longer drawn, the sidebar closed under it (N waits while the picker is
    // open; a command does it): the changes are kept, one step.
    pick(&mut harness, Vec2::new(0.9, 0.9), Vec2::new(0.1, 0.1));
    let kept = both(&harness, upper, lower).map(|mark| mark.objects[0].color);
    harness.view.sidebar.toggle();
    rest(&mut harness);
    assert_eq!(harness.view.sidebar.covered().shown, None);
    assert_eq!(harness.session.owner(), None);
    assert_eq!(
        steps_since(&harness, steps),
        ["Change Marks", "Change Marks"]
    );
    assert_eq!(
        both(&harness, upper, lower).map(|mark| mark.objects[0].color),
        kept
    );
}

/// Opens the first object's color picker and drags in its area from `from` to `to`, shares of
/// the area's size, then lets go: the picker stays open.
fn pick(harness: &mut Harness, from: Vec2, to: Vec2) {
    click(harness, object(0, 10));
    let area = rect_of(harness, object(0, 10).with(1).with(1));
    harness.move_to(area.min + area.size() * from);
    harness.frame();
    harness.button(MouseButton::Left, true);
    harness.frame();
    harness.move_to(area.min + area.size() * to);
    harness.frame();
    harness.button(MouseButton::Left, false);
    harness.frame();
    assert!(
        harness.session.owner().is_some(),
        "the picker holds its gesture"
    );
}

#[test]
fn an_object_takes_a_side_of_its_own_and_a_gap_its_caps_and_opacity() {
    let (mut harness, upper, lower) = marks_tab();
    let before = both(&harness, upper, lower);
    let steps = harness.session.document().undo_labels().count();
    // A side of its own, its mark's to start with, then turned left and moved off the line:
    // in percent, as the rectangle counts; the circle below, in millimetres, keeps its own.
    click(&mut harness, object(0, 12));
    let sides = both(&harness, upper, lower).map(|mark| mark.objects[0].side);
    assert_eq!(sides, [Some((MarkSide::Center, 0.0)); 2]);
    choose(&mut harness, object(0, 13), 1);
    type_in(&mut harness, object(0, 14), "50");
    let [first, second] = both(&harness, upper, lower);
    assert_eq!(first.objects[0].side, Some((MarkSide::Left, 50.0)));
    assert_eq!(second.objects[0].side, Some((MarkSide::Left, 0.0)));
    // The mark's own side stays as it was.
    assert_eq!(first.side, before[0].side);
    // The triangle turned into a gap: round at its start, cutting the other objects, then half
    // as deep; it cuts none then, and its checkbox waits.
    choose(&mut harness, object(1, 0), 6);
    click(&mut harness, object(1, 15).with(1));
    click(&mut harness, object(1, 17));
    type_in(&mut harness, object(1, 11), "50");
    click(&mut harness, object(1, 17));
    let [first, second] = both(&harness, upper, lower);
    let gap = &first.objects[1];
    assert!(gap.gap_cuts_objects);
    assert_eq!(gap.gap_caps, [GapCap::Round, GapCap::Butt]);
    assert_near(gap.opacity, 0.5);
    assert_eq!(
        second.objects.len(),
        1,
        "the mark below has no second object"
    );
    let labels = steps_since(&harness, steps);
    assert_eq!(labels.len(), 7, "{labels:?}");
    assert!(labels.iter().all(|label| label == "Change Marks"));
}

#[test]
fn units_count_every_selected_mark_one_way_each_from_its_own_stroke() {
    let (mut harness, upper, lower) = marks_tab();
    let before = both(&harness, upper, lower);
    let width = |harness: &Harness, stroke| {
        let graph = harness.session.document().graph();
        let paint = graph
            .typed::<koebi_doc::kinds::stroke::Stroke>(stroke)
            .unwrap();
        paint.get(koebi_doc::kinds::stroke::WIDTH)
    };
    let (above, below) = (width(&harness, upper), width(&harness, lower));
    let steps = harness.session.document().undo_labels().count();
    // In lengths: the mark above, in percent of its stroke's width, converts; the one below
    // counts so already.
    click(&mut harness, UNITS.with(1));
    let [first, second] = both(&harness, upper, lower);
    assert!(!first.in_percent());
    assert_near(first.objects[0].size, above);
    assert_near(first.objects[1].width, 1.5 * above);
    assert_eq!(second, before[1]);
    // Back in percent, both: the circle 2 mm wide on a stroke 4 wide is half of it.
    click(&mut harness, UNITS.with(0));
    let [first, second] = both(&harness, upper, lower);
    assert_near(first.objects[0].size, before[0].objects[0].size);
    assert!(second.in_percent());
    assert_near(second.objects[0].size, 2.0 / below * 100.0);
    assert_eq!(
        steps_since(&harness, steps),
        ["Change Marks", "Change Marks"]
    );
}

#[test]
fn marks_pin_their_strokes_repeats_where_the_first_one_s_draws_some() {
    let (mut harness, upper, lower) = marks_tab();
    // No repeat on the upper stroke: no row for them.
    let twelve = || vec![ticks(Distribute::Pitch(12.0))];
    repeat(&mut harness, lower, twelve());
    assert_eq!(harness.state.widget_rect(REPEATS.with(0)), None);
    repeat(&mut harness, upper, vec![ticks(Distribute::Density(20.0))]);
    let steps = harness.session.document().undo_labels().count();
    // A group centered on each mark.
    click(&mut harness, REPEATS.with(1));
    let phases = both(&harness, upper, lower).map(|mark| mark.repeat);
    assert_eq!(phases, [RepeatPhase::Group; 2]);
    // Letting go of the repeats' pitch: each mark keeps its own stroke's, 20 per 100 above.
    click(&mut harness, REPEATS_PITCH);
    let pitches = both(&harness, upper, lower).map(|mark| mark.repeat_pitch);
    assert_eq!(pitches, [Some(5.0), Some(12.0)]);
    type_in(&mut harness, PITCH, "7");
    let pitches = both(&harness, upper, lower).map(|mark| mark.repeat_pitch);
    assert_eq!(pitches, [Some(7.0); 2]);
    // Back to the repeats' own.
    click(&mut harness, REPEATS_PITCH);
    let pitches = both(&harness, upper, lower).map(|mark| mark.repeat_pitch);
    assert_eq!(pitches, [None; 2]);
    assert_eq!(steps_since(&harness, steps), ["Change Marks"; 4]);
    // A run told by a count shows a new repeat's pitch: its own depends on its line.
    repeat(&mut harness, upper, vec![ticks(Distribute::Count(5))]);
    click(&mut harness, REPEATS_PITCH);
    let [first, _] = both(&harness, upper, lower);
    assert_eq!(first.repeat_pitch, Some(8.0));
    click(&mut harness, REPEATS_PITCH);
    // Those that draw count, by the distance between their centers: a quarter of the stroke's
    // width either way of it, 2 apart. A stroke without has no pitch to keep.
    let hidden = StrokeRepeat {
        enabled: false,
        ..ticks(Distribute::Pitch(20.0))
    };
    let shown = ticks(Distribute::Gap(2.0));
    repeat(&mut harness, upper, vec![hidden.clone(), shown]);
    repeat(&mut harness, lower, Vec::new());
    click(&mut harness, REPEATS_PITCH);
    let [first, second] = both(&harness, upper, lower);
    let width = ops::stroke_width(harness.session.document(), upper).unwrap();
    assert_near(first.repeat_pitch.unwrap(), 2.0 + 0.5 * width);
    assert_eq!(second.repeat_pitch, None);
    repeat(&mut harness, upper, vec![hidden]);
    repeat(&mut harness, lower, twelve());
    assert_eq!(harness.state.widget_rect(REPEATS.with(0)), None);
}

#[test]
fn objects_are_added_and_removed_on_every_selected_mark_one_step_each() {
    let (mut harness, upper, lower) = marks_tab();
    let steps = harness.session.document().undo_labels().count();
    // A gap after the objects of both: in percent above, in millimetres below as its circle.
    choose(&mut harness, ADD, 6);
    let [first, second] = both(&harness, upper, lower);
    let shapes = |mark: &StrokeMark| -> Vec<MarkShape> {
        mark.objects.iter().map(|object| object.shape).collect()
    };
    assert_eq!(
        shapes(&first),
        [MarkShape::Rectangle, MarkShape::Triangle, MarkShape::Gap]
    );
    assert_eq!(shapes(&second), [MarkShape::Circle, MarkShape::Gap]);
    assert!(first.objects[2].percent && !second.objects[1].percent);
    // Its panel shows, titled by its shape.
    reveal(&mut harness, object(2, 0));
    // The first objects removed by the cross of their panel: the others move up, the triangle's
    // panel folded as it was.
    let shown = |harness: &Harness, id: WidgetId| {
        let rect = harness.state.widget_rect(id);
        rect.is_some_and(|rect| rect.height() > 0.0)
    };
    click(&mut harness, TAB.with(101));
    rest(&mut harness);
    click(&mut harness, remove(0));
    rest(&mut harness);
    assert!(!shown(&harness, object(0, 0)) && shown(&harness, object(1, 0)));
    let [first, second] = both(&harness, upper, lower);
    assert_eq!(shapes(&first), [MarkShape::Triangle, MarkShape::Gap]);
    assert_eq!(shapes(&second), [MarkShape::Gap]);
    assert_eq!(harness.state.widget_rect(object(2, 0)), None);
    assert_eq!(
        steps_since(&harness, steps),
        ["Add Mark Object", "Remove Mark Object"]
    );
    // A panel folded, its object taken back and another added there: it opens.
    choose(&mut harness, ADD, 0);
    click(&mut harness, TAB.with(102));
    rest(&mut harness);
    assert!(!shown(&harness, object(2, 0)));
    harness.session.undo().unwrap();
    rest(&mut harness);
    choose(&mut harness, ADD, 1);
    rest(&mut harness);
    reveal(&mut harness, object(2, 0));
    assert!(shown(&harness, object(2, 0)));
}

#[test]
fn objects_at_a_gap_s_ends_are_edited_on_every_selected_mark_with_a_gap_there() {
    let (mut harness, upper, lower) = marks_tab();
    // The first objects turned into gaps: in percent above, in millimetres below.
    choose(&mut harness, object(0, 0), 6);
    let before = both(&harness, upper, lower);
    let steps = harness.session.document().undo_labels().count();
    let (start, end) = (gap_end(0, 0), gap_end(0, 1));
    let held = |harness: &Harness| {
        both(harness, upper, lower).map(|mark| mark.objects[0].gap_objects.clone())
    };
    // A circle at each start, counted as its gap counts and as large as its stroke.
    choose(&mut harness, add_to(start), 0);
    let [first, second] = held(&harness);
    assert_eq!(first[0], [MarkObject::from_shape(MarkShape::Circle)]);
    assert_eq!((second[0][0].size, second[0][0].percent), (4.0, false));
    // A triangle at each end.
    choose(&mut harness, add_to(end), 3);
    let shapes = held(&harness).map(|[_, end]| end[0].shape);
    assert_eq!(shapes, [MarkShape::Triangle; 2]);
    // Its radius, in percent as the one shown: the circle below counts in millimetres.
    let circle = first_of(start).with(0);
    type_in(&mut harness, circle.with(4), "40");
    let [first, second] = held(&harness);
    assert_near(first[0][0].size, 40.0);
    assert_near(second[0][0].size, 4.0);
    // Blended, both; on the left and off the line, the side of its gap, its own then.
    click(&mut harness, circle.with(1).with(1));
    click(&mut harness, circle.with(12));
    choose(&mut harness, circle.with(13), 1);
    type_in(&mut harness, circle.with(14), "50");
    let [first, second] = held(&harness);
    assert_eq!(
        (first[0][0].mode, second[0][0].mode),
        (StampMode::Blend, StampMode::Blend)
    );
    assert_eq!(first[0][0].side, Some((MarkSide::Left, 50.0)));
    assert_eq!(second[0][0].side, Some((MarkSide::Left, 0.0)));
    // The circle removed from both by its panel's cross, the triangles staying.
    click(&mut harness, first_of(start).with(1));
    harness.frame();
    let lengths = held(&harness).map(|ends| ends.map(|end| end.len()));
    assert_eq!(lengths, [[0, 1]; 2]);
    assert_eq!(harness.state.widget_rect(circle.with(0)), None);
    let change = "Change Marks";
    let (add, remove) = ("Add Mark Object", "Remove Mark Object");
    assert_eq!(
        steps_since(&harness, steps),
        [add, add, change, change, change, change, change, remove]
    );
    for _ in 0..8 {
        harness.session.undo().unwrap();
    }
    assert_eq!(both(&harness, upper, lower), before);
}

#[test]
fn a_mark_without_a_gap_there_and_a_gap_at_a_gap_s_end_are_left_alone() {
    let (mut harness, upper, lower) = marks_tab();
    let before = both(&harness, upper, lower);
    // A gap as the upper mark's second object, the lower holding none there.
    choose(&mut harness, object(1, 0), 6);
    choose(&mut harness, add_to(gap_end(1, 0)), 1);
    let [first, second] = both(&harness, upper, lower);
    assert_eq!(
        first.objects[1].gap_objects[0][0].shape,
        MarkShape::Rectangle
    );
    assert_eq!(second, before[1]);
    // A gap at its end, as a file may hold: it draws nothing, its shape alone shows, which
    // turns it into an object that does.
    harness
        .session
        .run("Nest", |document| {
            ops::update_marks(document, &[mark(upper, 0)], |_, mark| {
                mark.objects[1].gap_objects[0][0] = MarkObject::from_shape(MarkShape::Gap);
            })
        })
        .unwrap();
    harness.frame();
    let nested = first_of(gap_end(1, 0)).with(0);
    reveal(&mut harness, nested.with(0));
    for control in [4, 7, 11, 12, 20] {
        assert_eq!(harness.state.widget_rect(nested.with(control)), None);
    }
    choose(&mut harness, nested.with(0), 2);
    let [first, _] = both(&harness, upper, lower);
    assert_eq!(first.objects[1].gap_objects[0][0].shape, MarkShape::Diamond);
    // The gap turned into a triangle again keeps what its ends hold, which no longer shows.
    choose(&mut harness, object(1, 0), 3);
    harness.frame();
    assert_eq!(harness.state.widget_rect(nested.with(0)), None);
    let [first, _] = both(&harness, upper, lower);
    assert_eq!(first.objects[1].gap_objects[0].len(), 1);
}

#[test]
fn removing_an_object_leaves_the_tab_scrolled_where_it_was() {
    let (mut harness, _, _) = marks_tab();
    // Two gaps more: the tab runs well past the first object.
    choose(&mut harness, ADD, 6);
    choose(&mut harness, ADD, 6);
    // Scrolled down as far as the first object's header still shows whole.
    reveal(&mut harness, remove(0));
    let area = rect_of(&harness, TAB.with(0));
    harness.move_to(area.center());
    for _ in 0..60 {
        harness.wheel(Vec2::new(0.0, -1.0));
        harness.frame();
        harness.frame();
        if !whole(&harness, remove(0)) {
            harness.wheel(Vec2::new(0.0, 1.0));
            harness.frame();
            harness.frame();
            break;
        }
    }
    let header = rect_of(&harness, TAB.with(100));
    assert!(header.min.y < area.center().y && whole(&harness, remove(0)));
    // Removed, the object leaves its place to the next one, the tab scrolled as it was.
    click(&mut harness, remove(0));
    rest(&mut harness);
    assert_eq!(rect_of(&harness, TAB.with(100)), header);
}

#[test]
fn the_marks_tab_cuts_no_label_in_any_language() {
    for language in koebi_i18n::languages() {
        koebi_i18n::with_language(language, || {
            let (mut harness, upper, lower) = marks_tab();
            repeat(&mut harness, upper, vec![ticks(Distribute::Pitch(8.0))]);
            // Every row: a side and a distance, a gap centered, repeats, blended objects on
            // their own side, a gap with its caps and such an object at each end.
            harness
                .session
                .run("Marks", |document| {
                    ops::update_marks(document, &[mark(upper, 0), mark(lower, 0)], |_, mark| {
                        mark.side = MarkSide::Outside;
                        for object in &mut mark.objects {
                            object.mode = StampMode::Blend;
                            object.blend = BlendMode::ColorDodge;
                            object.side = Some((MarkSide::Outside, 10.0));
                        }
                        let mut gap = MarkObject::from_shape(MarkShape::Gap);
                        gap.gap_objects = [MarkShape::Rectangle, MarkShape::Line].map(|shape| {
                            vec![MarkObject {
                                shape,
                                ..mark.objects[0].clone()
                            }]
                        });
                        mark.objects.push(gap);
                    })
                })
                .unwrap();
            rest(&mut harness);
            let cut = cut_labels(&mut harness);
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
    let stroke = harness.session.selection().marks()[0].stroke;
    repeat(&mut harness, stroke, vec![ticks(Distribute::Pitch(8.0))]);
    check(&mut harness, "repeats");
    // Blended objects in colors of their own, a gap, the end of the tab.
    let marks = harness.session.selection().marks().to_vec();
    harness
        .session
        .run("Marks", |document| {
            ops::update_marks(document, &marks, |_, mark| {
                for object in &mut mark.objects {
                    object.mode = StampMode::Blend;
                    object.stroke_color = false;
                }
                let mut gap = MarkObject::from_shape(MarkShape::Gap);
                gap.gap_objects = [vec![mark.objects[0].clone()], vec![mark.objects[0].clone()]];
                mark.objects.push(gap);
            })
        })
        .unwrap();
    reveal(&mut harness, add_to(gap_end(2, 1)));
    let add = rect_of(&harness, add_to(gap_end(2, 1)));
    harness.move_to(add.center());
    check(&mut harness, "a gap's ends");
    reveal(&mut harness, ADD);
    let add = rect_of(&harness, ADD);
    harness.move_to(add.center());
    check(&mut harness, "colors, a gap and the Add menu");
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
    let (mut harness, upper, _) = marks_tab();
    harness.rect = Rect::from_origin_size(Vec2::ZERO, Vec2::new(640.0, 480.0));
    let mut evaluator = koebi_doc::eval::Evaluator::new();
    offscreen.pages = evaluator.programs(harness.session.document()).to_vec();
    harness.view.framed = false;
    rest(&mut harness);
    let left = harness.area().min + Vec2::splat(120.0);
    harness.move_to(left);
    assert_golden(&offscreen.settled(&mut harness), "viewport_sidebar_marks");
    // Further down: a blended triangle of its own color, on its own side, and the Add menu.
    harness
        .session
        .run("Dress", |document| {
            ops::update_marks(document, &[mark(upper, 0)], |_, held| {
                let triangle = &mut held.objects[1];
                triangle.mode = StampMode::Blend;
                triangle.stroke_color = false;
                triangle.color = LinearRgba::new(0.8, 0.1, 0.05, 1.0);
                triangle.side = Some((MarkSide::Left, 150.0));
            })
        })
        .unwrap();
    offscreen.pages = evaluator.programs(harness.session.document()).to_vec();
    reveal(&mut harness, ADD);
    harness.move_to(left);
    assert_golden(
        &offscreen.settled(&mut harness),
        "viewport_sidebar_marks_objects",
    );
    // A gap in place of the rectangle, a blue circle at its start, folded, and a bar at its
    // end, blended behind.
    harness
        .session
        .run("Dress", |document| {
            ops::update_marks(document, &[mark(upper, 0)], |_, held| {
                let end = |shape: MarkShape| MarkObject {
                    mode: StampMode::Blend,
                    front: false,
                    stroke_color: false,
                    color: LinearRgba::new(0.05, 0.2, 0.8, 1.0),
                    ..MarkObject::from_shape(shape)
                };
                held.objects.truncate(1);
                held.objects[0] = MarkObject {
                    gap_objects: [vec![end(MarkShape::Circle)], vec![end(MarkShape::Line)]],
                    ..MarkObject::from_shape(MarkShape::Gap)
                };
            })
        })
        .unwrap();
    offscreen.pages = evaluator.programs(harness.session.document()).to_vec();
    harness.frame();
    let start = first_of(gap_end(0, 0));
    reveal(&mut harness, start);
    let header = rect_of(&harness, start);
    click_at(&mut harness, header.center(), MouseButton::Left);
    rest(&mut harness);
    reveal(&mut harness, first_of(gap_end(0, 1)).with(0).with(4));
    harness.move_to(left);
    assert_golden(
        &offscreen.settled(&mut harness),
        "viewport_sidebar_marks_gap_ends",
    );
    // Fence ticks, the space between two centered on the mark; the gap cuts those it meets.
    harness
        .session
        .run("Dress", |document| {
            ops::update_marks(document, &[mark(upper, 0)], |_, held| {
                held.repeat = RepeatPhase::Between;
                held.repeat_pitch = Some(16.0);
                held.objects[0].gap_cuts_objects = true;
                held.objects[0].gap_objects = [Vec::new(), Vec::new()];
            })
        })
        .unwrap();
    repeat(&mut harness, upper, vec![ticks(Distribute::Pitch(8.0))]);
    offscreen.pages = evaluator.programs(harness.session.document()).to_vec();
    rest(&mut harness);
    scroll_to_top(&mut harness);
    harness.move_to(left);
    assert_golden(
        &offscreen.settled(&mut harness),
        "viewport_sidebar_marks_repeats",
    );
    gpu.assert_no_validation_errors();
}

#[test]
fn the_controls_keep_their_look_during_another_gesture() {
    let (mut harness, ..) = marks_tab();
    rest(&mut harness);
    let at_rest = format!("{:?}", harness.frame());
    let other = Owner(99);
    harness.session.begin(other, "Hold").expect("none runs");
    rest(&mut harness);
    assert!(
        format!("{:?}", harness.frame()) == at_rest,
        "another gesture changes how the controls look"
    );
}
