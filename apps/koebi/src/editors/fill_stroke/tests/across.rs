//! Tests of the Fill and Stroke editors' edits across the selection (#399): a mixed field dragged,
//! kept or cancelled; a swatch every color follows, unlinked; a driven input's links removed; a
//! vector's part; lengths counted in different units; the rail's drag in every path object; the
//! New Objects panel's kept stroke; and the steady frames of the screens without a path object.

use koebi_doc::kinds::{float, instanced_fill};
use koebi_doc::session::DefaultStroke;
use koebi_doc::{EnumKind, SocketRef, StrokeUnits};

use super::*;

const TEAL: LinearRgba = LinearRgba::new(0.1, 0.6, 0.6, 1.0);

/// The first fill of each square of `document`, red's then blue's.
fn first_fills(document: &Document, [red, blue, _]: [NodeId; 3]) -> [NodeId; 2] {
    [red, blue].map(|object| ops::paints(document, object).next().expect("a fill"))
}

/// A Fill or Stroke editor of `document`, 320 by `height`, with `objects`' squares selected, the
/// red one active.
fn editing(document: Document, family: PaintFamily, height: f32, objects: [NodeId; 3]) -> Harness {
    let mut harness = Harness::new(document, family, height);
    harness.select(&objects[..2]);
    harness
}

/// Presses on the field `id` and drags 40 pixels to the left, the button held: the field locks
/// the pointer, which reports its motion. Returns where the pointer is.
fn drag_left(harness: &mut Harness, id: WidgetId) -> Vec2 {
    let at = harness.rect_of(id).center();
    harness
        .input
        .set_time(harness.input.time() + Duration::from_secs(1));
    harness.input.pointer_moved(at);
    harness.frame();
    harness.input.primary_button(true, at);
    harness.frame();
    harness.input.pointer_moved_by(Vec2::new(-40.0, 0.0));
    harness.frame();
    at
}

/// Releases the button at `at`.
fn release(harness: &mut Harness, at: Vec2) {
    harness.input.primary_button(false, at);
    harness.frame();
    harness.settle();
}

/// Drags from `from` to `to`, a second after the last.
fn drag(harness: &mut Harness, from: Vec2, to: Vec2) {
    harness
        .input
        .set_time(harness.input.time() + Duration::from_secs(1));
    harness.input.pointer_moved(from);
    harness.frame();
    harness.input.primary_button(true, from);
    harness.frame();
    harness.input.pointer_moved(to);
    harness.frame();
    harness.frame();
    release(harness, to);
}

#[test]
fn a_mixed_opacity_dragged_goes_to_both_fills_in_one_step_and_a_cancel_puts_each_back() {
    let (document, objects) = document();
    let fills = first_fills(&document, objects);
    let mut harness = editing(document, PaintFamily::Fills, 480.0, objects);
    let opacity = fill::OPACITY.index();
    let steps = harness.steps();
    let at = drag_left(&mut harness, setting(opacity));
    let dragged = harness.input_of(fills[0], opacity);
    assert_ne!(dragged, Some(Value::Float(1.0)));
    assert_eq!(harness.input_of(fills[1], opacity), dragged);
    // Cancelled, each fill has its own opacity back, and no step.
    harness.input.trigger(&koebi_ui::OPERATION_CANCEL);
    harness.frame();
    release(&mut harness, at);
    assert_eq!(harness.session.owner(), None);
    assert_eq!(harness.input_of(fills[0], opacity), Some(Value::Float(1.0)));
    assert_eq!(harness.input_of(fills[1], opacity), Some(Value::Float(0.5)));
    assert_eq!(harness.steps(), steps);
    // Released, the drag is kept, in one step.
    let at = drag_left(&mut harness, setting(opacity));
    release(&mut harness, at);
    let kept = harness.input_of(fills[0], opacity);
    assert_ne!(kept, Some(Value::Float(1.0)));
    assert_eq!(harness.input_of(fills[1], opacity), kept);
    assert_eq!(harness.steps(), steps + 1);
}

#[test]
fn a_swatch_every_selected_color_follows_is_unlinked_from_all_in_one_step() {
    let (mut document, objects) = document();
    let brand = ops::add_swatch(&mut document, "Brand", TEAL).unwrap();
    let color = fill::COLOR.index();
    let fills = first_fills(&document, objects);
    ops::follow_swatch(&mut document, fills[0], color, brand).unwrap();
    let mut harness = editing(document, PaintFamily::Fills, 480.0, objects);
    let unlink = setting(color).with(10);
    // The lead alone follows it: no swatch they all follow, no button.
    assert!(harness.state.widget_rect(unlink).is_none());
    harness
        .session
        .run("Follow", |document| {
            ops::follow_swatch(document, fills[1], color, brand)
        })
        .unwrap();
    harness.settle();
    let steps = harness.steps();
    harness.click(unlink);
    for paint in fills {
        assert_eq!(ops::followed_swatch(harness.document(), paint, color), None);
        assert_eq!(harness.input_of(paint, color), Some(Value::Color(TEAL)));
    }
    assert_eq!(harness.steps(), steps + 1);
}

#[test]
fn the_source_row_unlinks_every_selected_fill_s_driven_opacity_in_one_step() {
    let (mut document, objects) = document();
    let number = document.add_node(float::KIND).unwrap();
    ops::set_property(&mut document, number, 0, Value::Float(0.4)).unwrap();
    let opacity = fill::OPACITY.index();
    let fills = first_fills(&document, objects);
    for paint in fills {
        let into = SocketRef::new(paint, opacity);
        document.link(SocketRef::new(number, 0), into).unwrap();
    }
    let mut harness = editing(document, PaintFamily::Fills, 480.0, objects);
    let steps = harness.steps();
    // Driven, the field takes nothing typed.
    harness.type_in(setting(opacity), "0.9");
    assert_eq!(harness.steps(), steps);
    harness.click(setting(opacity).with(41));
    for paint in fills {
        let into = SocketRef::new(paint, opacity);
        assert_eq!(harness.document().graph().links_into(into), []);
        assert_eq!(harness.input_of(paint, opacity), Some(Value::Float(0.4)));
    }
    assert_eq!(harness.steps(), steps + 1);
}

#[test]
fn a_typed_x_spacing_keeps_each_instanced_fill_s_y() {
    let (mut document, objects) = document();
    let spacing = instanced_fill::SPACING.index();
    let dots = [objects[0], objects[1]]
        .map(|object| ops::add_instanced_fill(&mut document, object).unwrap());
    for (paint, y) in dots.into_iter().zip([10.0, 30.0]) {
        let value = Value::Vector(Vector::new(5.0, y));
        ops::set_property(&mut document, paint, spacing, value).unwrap();
    }
    // The instanced fills on top, chosen; their fields go far down.
    let mut harness = editing(document, PaintFamily::Fills, 900.0, objects);
    let steps = harness.steps();
    harness.type_in(setting(spacing).with(0), "8");
    let spaced = |y| Some(Value::Vector(Vector::new(8.0, y)));
    assert_eq!(harness.input_of(dots[0], spacing), spaced(10.0));
    assert_eq!(harness.input_of(dots[1], spacing), spaced(30.0));
    assert_eq!(harness.steps(), steps + 1);
}

#[test]
fn a_width_the_strokes_count_in_different_units_is_not_edited() {
    let (mut document, objects) = document();
    let strokes = [objects[0], objects[1]]
        .map(|object| ops::paints(&document, object).last().expect("a stroke"));
    let units = stroke::UNITS.index();
    let viewport = Value::Enum(EnumKind::StrokeUnits, StrokeUnits::Viewport as u32);
    ops::set_property(&mut document, strokes[1], units, viewport.clone()).unwrap();
    let mut harness = editing(document, PaintFamily::Strokes, 480.0, objects);
    let width = stroke::WIDTH.index();
    let widths = strokes.map(|paint| harness.input_of(paint, width));
    let steps = harness.steps();
    harness.type_in(setting(width), "3");
    assert_eq!(strokes.map(|paint| harness.input_of(paint, width)), widths);
    assert_eq!(harness.steps(), steps);
    // Both in the view's pixels, the width is edited again.
    harness
        .session
        .run("Units", |document| {
            ops::set_property(document, strokes[0], units, viewport)
        })
        .unwrap();
    harness.settle();
    harness.type_in(setting(width), "3");
    for paint in strokes {
        assert_eq!(harness.input_of(paint, width), Some(Value::Float(3.0)));
    }
}

#[test]
fn a_fill_dragged_in_the_rail_moves_at_its_place_in_every_selected_object() {
    let (mut document, objects) = document();
    let lower = first_fills(&document, objects);
    let tops = [objects[0], objects[1]].map(|object| ops::add_fill(&mut document, object).unwrap());
    let strokes = [objects[0], objects[1]].map(|object| ops::paints(&document, object).nth(1));
    let mut harness = editing(document, PaintFamily::Fills, 480.0, objects);
    let steps = harness.steps();
    // The lead's top fill, dragged under its first: each square's top fill goes under its first.
    let eye_at = harness.rect_of(eye(tops[0]));
    let from = Vec2::new(eye_at.min.x - 60.0, eye_at.center().y);
    let under = harness.rect_of(eye(lower[0]));
    drag(&mut harness, from, Vec2::new(from.x, under.max.y - 2.0));
    for (index, object) in [objects[0], objects[1]].into_iter().enumerate() {
        let stroke = strokes[index].expect("a stroke");
        assert_eq!(harness.paints(object), [tops[index], stroke, lower[index]]);
    }
    assert_eq!(harness.steps(), steps + 1);
}

#[test]
fn a_stroke_editor_opened_while_new_objects_take_no_stroke_strokes_again_in_black() {
    let (document, _) = document();
    let mut harness = Harness::new(document, PaintFamily::Strokes, 480.0);
    harness.select(&[]);
    // New objects take a red fill and no stroke; a Stroke editor opens.
    let style = &mut harness.session.context_mut().style;
    (style.fill, style.stroke) = (Some(RED), None);
    harness.view = View::default();
    harness.settle();
    harness.click(ID.with(ids::NEW_OBJECTS).with(new_ids::NONE));
    let black = LinearRgba::new(0.0, 0.0, 0.0, 1.0);
    let stroke = harness.session.context().style.stroke;
    assert_eq!(
        stroke,
        Some(DefaultStroke {
            color: black,
            width: 1.0
        })
    );
}

#[test]
fn steady_frames_without_a_path_object_allocate_nothing() {
    for family in [PaintFamily::Fills, PaintFamily::Strokes] {
        let (document, [_, _, group]) = document();
        let mut harness = Harness::new(document, family, 480.0);
        // New Objects, then the line saying no path object is selected.
        for (objects, screen) in [(&[][..], "New Objects"), (&[group][..], "no path object")] {
            harness.select(objects);
            for _ in 0..3 {
                harness.frame();
            }
            let (count, ()) = koebi_testkit::allocations(|| harness.frame());
            assert_eq!(
                count, 0,
                "a steady frame of {screen} in the {family:?} editor allocates"
            );
        }
    }
}
