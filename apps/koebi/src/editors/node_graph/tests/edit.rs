//! Editing the inputs of the Node Graph's nodes in their fields (#405): a drag of a number
//! field is one gesture kept as one step, which Escape puts back; a typed value, a switch and a
//! choice are one step each, named as the input, typed values read as their quantities; Ctrl
//! and the wheel step a number field, not the view; a picker's changes are one step; the fields
//! wait for another editor's gesture; one menu or picker is open at a time, closed with its
//! field; fields too small to edit take no press, which selects or moves their node (ADR
//! 0041); steady frames with one open allocate nothing.

use core::f64::consts::FRAC_PI_2;
use std::time::Duration;

use koebi_core::input::{Modifiers, MouseButton};
use koebi_core::{Color, Rect, Vec2};
use koebi_doc::kinds::{array, fill};
use koebi_doc::session::Owner;
use koebi_doc::{Edit, NodeId, Quantity, Value};
use koebi_geom::{Point, Vector};
use koebi_ui::{MENU_CHOOSE, MENU_CLOSE, MENU_NEXT, OPERATION_CANCEL, TEXT_CONFIRM, WidgetId};
use koebi_workspace::EditorId;

use super::super::{NODES, fields_owner};
use super::detail::fill_of;
use super::{Harness, ID, document};
use koebi_i18n::{fill, tr, trc};

use crate::editors::inputs::per_shown;
use crate::editors::lengths::Lengths;
use crate::operations::{Operation, Outcome, Undo};

/// The field of input `input` of `node`.
pub(super) fn field(node: NodeId, input: usize) -> WidgetId {
    ID.with(NODES).with(node.0).with(input as u64)
}

impl Harness {
    /// Where widget `id` lay on the last frame, in the window.
    #[track_caller]
    pub(super) fn rect_of(&self, id: WidgetId) -> Rect {
        self.state.widget_rect(id).expect("a widget shown")
    }

    /// Where the middle of widget `id` lay on the last frame, in graph units: there whatever
    /// the zoom, as long as its node stays.
    #[track_caller]
    pub(super) fn on_graph(&self, id: WidgetId) -> Vec2 {
        let point = self.graph(self.rect_of(id).center());
        #[allow(
            clippy::cast_possible_truncation,
            reason = "a point of the graph shown on screen"
        )]
        Vec2::new(point.x as f32, point.y as f32)
    }

    /// Shows the row of input `input` of `node` in the middle of the graph, at the nodes' size.
    #[track_caller]
    pub(super) fn centered(&mut self, node: NodeId, input: usize) {
        self.centered_at(node, input, 1.0);
    }

    /// Shows the row of input `input` of `node` in the middle of the graph, `zoom` times the
    /// nodes' size.
    #[track_caller]
    pub(super) fn centered_at(&mut self, node: NodeId, input: usize, zoom: f64) {
        let style = self.style();
        let socket = self.view.shapes.input(node, input, 0, &style);
        let socket = socket.expect("its input shows");
        let middle = socket.x + self.width(node) / 2.0;
        self.view.camera.zoom = zoom;
        self.view.camera.center = Point::new(f64::from(middle), f64::from(socket.y));
        self.frame();
    }

    /// Clicks widget `id` a second after the last click, so that it is no double click.
    pub(super) fn click_widget(&mut self, id: WidgetId) {
        self.input
            .set_time(self.input.time() + Duration::from_secs(1));
        self.click_on(self.rect_of(id).center());
    }

    /// Types `text` into number field `id` and confirms it.
    pub(super) fn type_into(&mut self, id: WidgetId, text: &str) {
        self.click_widget(id);
        self.input.typed(text);
        self.frame();
        self.input.trigger(&TEXT_CONFIRM);
        self.frame();
        self.frame();
    }

    /// Value `input` of `node`, a node of the graph shown, holds.
    #[track_caller]
    pub(super) fn value(&self, node: NodeId, input: usize) -> Value {
        let graph = self.shown_graph();
        let node = graph.node(node).expect("a node");
        node.input(input).cloned().expect("an input")
    }
}

#[test]
fn dragging_a_number_field_is_one_step_that_escape_puts_back() {
    let (document, _, number, _) = document();
    let mut harness = Harness::new(document);
    let value = field(number, 0);
    harness.centered(number, 0);
    let steps = harness.steps().len();
    let drag = |harness: &mut Harness| {
        let at = harness.rect_of(value).center();
        harness.move_to(at);
        harness.button(MouseButton::Left, true);
        for step in 1..=5_u8 {
            harness.move_to(at + Vec2::new(12.0 * f32::from(step), 0.0));
        }
    };
    drag(&mut harness);
    let Value::Float(dragged) = harness.value(number, 0) else {
        panic!("a number");
    };
    assert!(dragged > 0.0, "{dragged}");
    let editor = fields_owner(EditorId::from_saved(5));
    assert_eq!(harness.session.owner(), Some(editor));
    harness.button(MouseButton::Left, false);
    assert_eq!(harness.session.owner(), None);
    let labels = harness.steps();
    assert_eq!(labels.len(), steps + 1);
    assert_eq!(labels.last().map(String::as_str), Some("Value"));
    // The node stays as it was: not selected, not moved.
    assert_eq!(harness.selection().nodes(), []);
    assert_eq!(harness.placed(number), None);
    assert_eq!(harness.session.undo(), Ok(true));
    assert_eq!(harness.value(number, 0), Value::Float(0.0));
    // Escape while it drags: back as it was, no step.
    harness.frame();
    drag(&mut harness);
    harness.input.trigger(&OPERATION_CANCEL);
    harness.frame();
    harness.button(MouseButton::Left, false);
    assert_eq!(harness.value(number, 0), Value::Float(0.0));
    assert_eq!(harness.steps().len(), steps);
    assert_eq!(harness.session.owner(), None);
}

#[test]
fn a_typed_value_a_switch_and_a_choice_are_one_step_each() {
    let (document, rectangle, number, _) = document();
    let fill = fill_of(&document, rectangle);
    let mut harness = Harness::new(document);
    // A number typed.
    let value = field(number, 0);
    harness.centered(number, 0);
    harness.click_widget(value);
    harness.input.typed("2.5");
    harness.frame();
    harness.input.trigger(&TEXT_CONFIRM);
    harness.frame();
    harness.frame();
    assert_eq!(harness.value(number, 0), Value::Float(2.5));
    assert_eq!(harness.steps().last().map(String::as_str), Some("Value"));
    // A switch: an array's Align.
    let mut copies = NodeId(0);
    harness.edit(|document| copies = document.add_node(array::KIND).expect("a node"));
    harness.frame();
    let align = field(copies, array::ALIGN.index());
    harness.centered(copies, array::ALIGN.index());
    let steps = harness.steps().len();
    harness.click_widget(align);
    assert_eq!(
        harness.value(copies, array::ALIGN.index()),
        Value::Bool(false)
    );
    assert_eq!(harness.steps().len(), steps + 1);
    assert_eq!(harness.steps().last().map(String::as_str), Some("Align"));
    // A choice: the fill's blend mode, from its menu.
    let blend = field(fill, fill::BLEND.index());
    harness.centered(fill, fill::BLEND.index());
    let before = harness.value(fill, fill::BLEND.index());
    harness.click_widget(blend);
    assert_eq!(harness.view.fields.open(), Some(blend));
    // The second item, past the one chosen that the menu opens on.
    for _ in 0..2 {
        harness.input.trigger(&MENU_NEXT);
        harness.frame();
    }
    harness.input.trigger(&MENU_CHOOSE);
    harness.frame();
    harness.frame();
    assert_eq!(harness.view.fields.open(), None);
    assert_ne!(harness.value(fill, fill::BLEND.index()), before);
    assert_eq!(harness.steps().len(), steps + 2);
    assert_eq!(
        harness.steps().last().map(String::as_str),
        Some("Blend mode")
    );
}

#[test]
fn fields_edit_at_every_scale_their_menus_at_the_window_s() {
    let (document, rectangle, number, _) = document();
    let fill = fill_of(&document, rectangle);
    let mut harness = Harness::new(document);
    let value = field(number, 0);
    for zoom in [0.6, 1.0, 2.5] {
        harness.centered_at(number, 0, zoom);
        harness.click_widget(value);
        harness.input.typed(&format!("{zoom}"));
        harness.frame();
        harness.input.trigger(&TEXT_CONFIRM);
        harness.frame();
        harness.frame();
        assert_eq!(harness.value(number, 0), Value::Float(zoom), "at {zoom}");
    }
    // Up close, a choice from a menu drawn at the window's scale.
    let rule = field(fill, fill::RULE.index());
    harness.centered_at(fill, fill::RULE.index(), 2.5);
    let before = harness.value(fill, fill::RULE.index());
    harness.click_widget(rule);
    assert_eq!(harness.view.fields.open(), Some(rule));
    for _ in 0..2 {
        harness.input.trigger(&MENU_NEXT);
        harness.frame();
    }
    harness.input.trigger(&MENU_CHOOSE);
    harness.frame();
    assert_ne!(harness.value(fill, fill::RULE.index()), before);
}

#[test]
fn fields_too_small_to_edit_take_no_press_which_selects_or_moves_their_node() {
    let (document, rectangle, number, _) = document();
    let fill = fill_of(&document, rectangle);
    let mut harness = Harness::new(document);
    let styles = &harness.styles;
    let small = f64::from(styles.zoom.readable_size / styles.text.label.size) * 0.9;
    let (value, rule) = (field(number, 0), field(fill, fill::RULE.index()));
    harness.centered(number, 0);
    let on_value = harness.on_graph(value);
    harness.centered(fill, fill::RULE.index());
    let on_rule = harness.on_graph(rule);
    // A click on a number field selects its node, and nothing edits.
    harness.centered_at(number, 0, small);
    harness.click_on(harness.screen(on_value));
    assert_eq!(harness.selection().nodes(), [number]);
    assert!(!harness.state.is_editing_text());
    // A click on a dropdown opens no menu.
    harness.centered_at(fill, fill::RULE.index(), small);
    harness.click_on(harness.screen(on_rule));
    assert_eq!(harness.view.fields.open(), None);
    assert_eq!(harness.selection().nodes(), [fill]);
    // A drag from a number field moves its node, the value as it was.
    harness.centered_at(number, 0, small);
    let from = harness.screen(on_value);
    harness.drag_to(from, from + Vec2::new(0.0, -60.0));
    harness.release();
    assert_eq!(harness.value(number, 0), Value::Float(0.0));
    assert!(harness.placed(number).is_some());
    assert_eq!(harness.session.owner(), None);
}

#[test]
fn a_picker_s_changes_are_one_step_and_one_menu_opens_at_a_time() {
    let (document, rectangle, _, _) = document();
    let fill = fill_of(&document, rectangle);
    let mut harness = Harness::new(document);
    let color = field(fill, fill::COLOR.index());
    harness.centered(fill, fill::COLOR.index());
    let steps = harness.steps().len();
    harness.click_widget(color);
    // The picker shows the frame after it opens.
    harness.frame();
    assert_eq!(harness.view.fields.open(), Some(color));
    // Two colors typed in the picker's hex field (its sixth mode), then closed: one step.
    let picker = color.with(1);
    harness.click_widget(picker.with(25));
    harness.frame();
    let hex = picker.with(30);
    for typed in ["FF0000", "0000FF"] {
        harness.click_widget(hex);
        harness.input.typed(typed);
        harness.frame();
        harness.input.trigger(&TEXT_CONFIRM);
        harness.frame();
        harness.frame();
    }
    harness.input.trigger(&MENU_CLOSE);
    harness.frame();
    harness.frame();
    let blue = Color::from_hex(0x00_00_FF).to_linear();
    assert_eq!(harness.value(fill, fill::COLOR.index()), Value::Color(blue));
    assert_eq!(harness.steps().len(), steps + 1);
    assert_eq!(harness.steps().last().map(String::as_str), Some("Color"));
    assert_eq!(harness.session.owner(), None);
    // The fill rule's menu, then the blend mode's: one open at a time.
    let rule = field(fill, fill::RULE.index());
    let blend = field(fill, fill::BLEND.index());
    harness.click_widget(rule);
    assert_eq!(harness.view.fields.open(), Some(rule));
    harness.input.trigger(&MENU_CLOSE);
    harness.frame();
    harness.click_widget(blend);
    assert_eq!(harness.view.fields.open(), Some(blend));
    harness.input.trigger(&MENU_CLOSE);
    harness.frame();
    assert_eq!(harness.view.fields.open(), None);
}

#[test]
fn fields_wait_for_another_editor_s_gesture() {
    let (document, _, number, _) = document();
    let mut harness = Harness::new(document);
    let mut copies = NodeId(0);
    harness.edit(|document| copies = document.add_node(array::KIND).expect("a node"));
    // Laid out again with the array, then where each field lies, before the gesture.
    harness.frame();
    let align = field(copies, array::ALIGN.index());
    harness.centered(copies, array::ALIGN.index());
    let switch = harness.rect_of(align).center();
    let value = field(number, 0);
    harness.centered(number, 0);
    let at = harness.rect_of(value).center();
    harness.frame();
    let rest = format!("{:?}", harness.scene);
    harness
        .session
        .begin(Owner(1), "Another")
        .expect("no gesture runs");
    harness.frame();
    assert!(
        format!("{:?}", harness.scene) == rest,
        "another gesture changes how the fields look"
    );
    harness.move_to(at);
    harness.button(MouseButton::Left, true);
    harness.move_to(at + Vec2::new(60.0, 0.0));
    harness.button(MouseButton::Left, false);
    assert_eq!(harness.value(number, 0), Value::Float(0.0));
    harness.centered(copies, array::ALIGN.index());
    harness.click_on(switch);
    assert_eq!(
        harness.value(copies, array::ALIGN.index()),
        Value::Bool(true)
    );
    assert!(harness.session.cancel(Owner(1)));
}

#[test]
fn steady_frames_with_a_menu_or_a_picker_open_allocate_nothing() {
    let (document, rectangle, _, _) = document();
    let fill = fill_of(&document, rectangle);
    let mut harness = Harness::new(document);
    for (screen, input) in [
        ("a menu", fill::BLEND.index()),
        ("a picker", fill::COLOR.index()),
    ] {
        let id = field(fill, input);
        harness.centered(fill, input);
        harness.click_widget(id);
        for _ in 0..3 {
            harness.frame();
        }
        assert_eq!(harness.view.fields.open(), Some(id), "{screen}");
        let (count, ()) = koebi_testkit::allocations(|| harness.frame());
        assert_eq!(count, 0, "a steady frame with {screen} open allocates");
        harness.input.trigger(&MENU_CLOSE);
        harness.frame();
        harness.frame();
    }
}

#[test]
fn typed_values_are_read_as_their_inputs_quantities() {
    let (document, ..) = document();
    let mut harness = Harness::new(document);
    let mut copies = NodeId(0);
    harness.edit(|document| copies = document.add_node(array::KIND).expect("a node"));
    harness.frame();
    let steps = harness.steps().len();
    // An angle typed in degrees, kept in radians.
    let spin = array::SPIN.index();
    harness.centered(copies, spin);
    harness.type_into(field(copies, spin), "90");
    let Value::Float(turned) = harness.value(copies, spin) else {
        panic!("a number");
    };
    assert!((turned - FRAC_PI_2).abs() < 1e-9, "{turned}");
    // A length typed into a vector's Y, in the document's unit: X as it was.
    let offset = array::OFFSET.index();
    let Value::Vector(before) = harness.value(copies, offset) else {
        panic!("a vector");
    };
    harness.centered(copies, offset);
    harness.type_into(field(copies, offset).with(1), "5");
    let per = per_shown(
        Quantity::Length,
        Lengths::of_document(harness.session.document()),
    );
    assert_eq!(
        harness.value(copies, offset),
        Value::Vector(Vector::new(before.x, 5.0 * per))
    );
    // A whole number.
    let count = array::COUNT.index();
    harness.centered(copies, count);
    harness.type_into(field(copies, count), "7");
    assert_eq!(harness.value(copies, count), Value::Int(7));
    let labels = harness.steps();
    assert_eq!(&labels[steps..], ["Spin", "Offset", "Count"]);
}

#[test]
fn ctrl_and_the_wheel_over_a_number_field_change_it_not_the_view() {
    let (document, _, number, _) = document();
    let mut harness = Harness::new(document);
    let value = field(number, 0);
    harness.centered(number, 0);
    let steps = harness.steps().len();
    // Ctrl held over the field: it takes the wheel from the next frame on.
    harness.hold(Modifiers::LEFT_CTRL);
    harness.move_to(harness.rect_of(value).center());
    let camera = harness.view.camera;
    for _ in 0..2 {
        harness.wheel(Vec2::new(0.0, 1.0));
    }
    harness.hold(Modifiers::NONE);
    assert_eq!(harness.view.camera, camera);
    let Value::Float(turned) = harness.value(number, 0) else {
        panic!("a number");
    };
    assert!(turned > 0.0, "{turned}");
    let labels = harness.steps();
    assert_eq!(&labels[steps..], ["Value", "Value"]);
    // Away from the field, the same notch pans the view.
    harness.move_to(harness.nowhere(0));
    harness.hold(Modifiers::LEFT_CTRL);
    harness.wheel(Vec2::new(0.0, 1.0));
    harness.hold(Modifiers::NONE);
    assert_ne!(harness.view.camera, camera);
    assert_eq!(harness.steps().len(), steps + 2);
}

#[test]
fn a_press_on_another_dropdown_closes_the_open_menu_and_chooses_nothing() {
    let (document, ..) = document();
    let mut harness = Harness::new(document);
    let mut copies = NodeId(0);
    harness.edit(|document| copies = document.add_node(array::KIND).expect("a node"));
    harness.frame();
    let line = field(copies, array::LINE.index());
    harness.centered(copies, array::LINE.index());
    let other = harness.rect_of(field(copies, array::MODE.index())).center();
    let steps = harness.steps().len();
    harness.click_widget(line);
    assert_eq!(harness.view.fields.open(), Some(line));
    // On the other dropdown, above the open menu: the menu closes, nothing else opens.
    harness.click_on(other);
    harness.frame();
    assert_eq!(harness.view.fields.open(), None);
    assert_eq!(harness.steps().len(), steps);
    // A menu whose field is no longer drawn closes: its node removed elsewhere.
    harness.click_widget(line);
    assert_eq!(harness.view.fields.open(), Some(line));
    harness.edit(|document| {
        document
            .apply(Edit::RemoveNode(copies))
            .expect("a node removed");
    });
    harness.frame();
    assert_eq!(harness.view.fields.open(), None);
}

#[test]
fn a_field_s_menu_has_the_whole_window_not_the_editor_alone() {
    // Regression test for #480: a field's menu had the editor as its room. A press past the
    // editor's edge missed it, and reached what lies there.
    let (document, ..) = document();
    let mut harness = Harness::new(document);
    let mut copies = NodeId(0);
    harness.edit(|document| copies = document.add_node(array::KIND).expect("a node"));
    harness.graph = Some(Rect::from_origin_size(Vec2::ZERO, Vec2::new(320.0, 110.0)));
    harness.frame();
    let line = field(copies, array::LINE.index());
    harness.centered(copies, array::LINE.index());
    let dropdown = harness.rect_of(line);
    harness.click_widget(line);
    assert_eq!(harness.view.fields.open(), Some(line));
    // Below the editor, beside the menu, too near for the distance alone to close it.
    let past = Vec2::new(dropdown.max.x + 12.0, harness.graph_rect().max.y + 6.0);
    harness.click_on(past);
    harness.frame();
    assert_eq!(harness.view.fields.open(), None);
}

#[test]
fn another_document_closes_the_open_menu() {
    // Two documents alike: their arrays share their id.
    let with_array = || {
        let (mut document, ..) = document();
        let copies = document.add_node(array::KIND).expect("a node");
        (document, copies)
    };
    let (first, copies) = with_array();
    let mut harness = Harness::new(first);
    let mode = field(copies, array::MODE.index());
    harness.centered(copies, array::MODE.index());
    harness.click_widget(mode);
    assert_eq!(harness.view.fields.open(), Some(mode));
    let (second, same) = with_array();
    assert_eq!(same, copies);
    harness.open(second);
    harness.frame();
    harness.centered(copies, array::MODE.index());
    assert_eq!(harness.view.fields.open(), None);
}

#[test]
fn undoing_a_field_s_step_names_its_input_in_the_interface_s_language() {
    let (document, _, number, _) = document();
    let mut harness = Harness::new(document);
    harness.centered(number, 0);
    harness.type_into(field(number, 0), "3");
    assert_eq!(harness.value(number, 0), Value::Float(3.0));
    // The input's name as the nodes say it: "Value" has no other translation.
    let french = koebi_i18n::find("fr").expect("French");
    let (said, expected) = koebi_i18n::with_language(french, || {
        let said = Undo.run(&mut harness.session);
        let name = trc("node", "Value");
        assert_ne!(name, tr("Value"), "a French name");
        let expected = fill(tr("Undone: {step}."), &[("step", &name)]);
        (said, expected)
    });
    assert_eq!(said, Outcome::Done(Some(expected)));
}
