//! Value and conversion nodes in the Node Graph (#521): an Integer, a Boolean, an Angle, a
//! Length and a String, and Combine XY, Separate XY and Float to Integer. Nothing is cut in any
//! language, the rounding menu opens; a String's text field keeps a typed text as one step
//! named as its input, Escape gives it up, a press on another's or Tab keeps it; an edit
//! zoomed far out goes on, and a press on its field, too small to edit, keeps it; one with no
//! text shows empty; steady frames allocate nothing, one editing included; and how they look.

use std::sync::Arc;

use koebi_core::Vec2;
use koebi_core::input::Key;
use koebi_doc::kinds::{combine_xy, constant, float_to_int, separate_xy};
use koebi_doc::{NodeId, Rounding, SocketRef, SocketValue, Text, Value, ops, transforms};
use koebi_ui::{TEXT_CANCEL, TEXT_CONFIRM, TEXT_NEXT_FIELD};

use super::edit::field;
use super::{Harness, document};
use crate::editors::golden::assert_golden;
use crate::operations::{Operation, Undo};

/// [`document`]'s editor and its value and conversion nodes.
struct Conversions {
    harness: Harness,
    /// Integer, Boolean, Angle and Length nodes, the Integer's input linked.
    values: [NodeId; 4],
    /// A String holding "Title".
    string: NodeId,
    /// Another String, empty.
    other: NodeId,
    combine: NodeId,
    separate: NodeId,
    /// A Float to Integer flooring the X Separate XY takes from Combine XY's vector.
    rounded: NodeId,
}

/// [`document`]'s editor, every node shown, with value nodes and a Combine XY of 2.5 and -1
/// taken apart by a Separate XY whose X a Float to Integer floors into the Integer node.
fn with_conversions() -> Conversions {
    let (document, ..) = document();
    let mut harness = Harness::new(document);
    let mut values = [NodeId(0); 4];
    let [
        mut string,
        mut other,
        mut combine,
        mut separate,
        mut rounded,
    ] = [NodeId(0); 5];
    harness.edit(|document| {
        let kinds = [
            constant::integer::KIND,
            constant::boolean::KIND,
            constant::angle::KIND,
            constant::length::KIND,
        ];
        for (value, kind) in values.iter_mut().zip(kinds) {
            *value = document.add_node(kind).expect("a value");
        }
        string = document.add_node(constant::string::KIND).expect("a string");
        other = document.add_node(constant::string::KIND).expect("a string");
        combine = document.add_node(combine_xy::KIND).expect("a combine");
        separate = document.add_node(separate_xy::KIND).expect("a separate");
        rounded = document.add_node(float_to_int::KIND).expect("a rounding");
        for (node, input, value) in [
            (string, 0, Value::Text(Text(Arc::from("Title")))),
            (combine, combine_xy::X.index(), Value::Float(2.5)),
            (combine, combine_xy::Y.index(), Value::Float(-1.0)),
            (
                rounded,
                float_to_int::ROUNDING.index(),
                Rounding::Floor.into_value(),
            ),
        ] {
            ops::set_property(document, node, input, value).expect("set");
        }
        for (from, to) in [
            ((combine, 0), (separate, separate_xy::VECTOR.index())),
            (
                (separate, separate_xy::X.index()),
                (rounded, float_to_int::VALUE.index()),
            ),
            ((rounded, float_to_int::INTEGER.index()), (values[0], 0)),
        ] {
            let (from, to) = (SocketRef::new(from.0, from.1), SocketRef::new(to.0, to.1));
            document.link(from, to).expect("a link");
        }
    });
    harness.frame();
    Conversions {
        harness,
        values,
        string,
        other,
        combine,
        separate,
        rounded,
    }
}

/// The text the first input of `node` holds.
#[track_caller]
fn text_of(harness: &Harness, node: NodeId) -> String {
    match harness.value(node, 0) {
        Value::Text(text) => text.0.to_string(),
        value => panic!("no text: {value:?}"),
    }
}

#[test]
fn value_and_conversion_nodes_and_the_rounding_menu_cut_no_label_in_any_language() {
    let Conversions {
        mut harness,
        values,
        string,
        combine,
        separate,
        rounded,
        ..
    } = with_conversions();
    let rounding = field(rounded, float_to_int::ROUNDING.index());
    for language in koebi_i18n::languages() {
        koebi_i18n::with_language(language, || {
            let code = language.code();
            for node in values
                .into_iter()
                .chain([string, combine, separate, rounded])
            {
                harness.centered(node, 0);
                harness.frame();
                let cut: Vec<_> = harness.state.truncated_labels().collect();
                assert_eq!(cut, Vec::<&str>::new(), "{code}");
            }
            harness.click_widget(rounding);
            harness.frame();
            assert_eq!(harness.view.fields.open(), Some(rounding), "{code}");
            let cut: Vec<_> = harness.state.truncated_labels().collect();
            assert_eq!(cut, Vec::<&str>::new(), "{code}, its menu open");
            harness.press(Key::Escape);
            harness.frame();
            assert_eq!(harness.view.fields.open(), None, "{code}");
        });
    }
}

#[test]
fn the_inputs_conversion_nodes_drive_take_what_they_compute() {
    let Conversions {
        harness,
        values,
        rounded,
        ..
    } = with_conversions();
    let graph = harness.session.document().graph();
    let input = |node: NodeId, at: usize| transforms::input_value(graph, SocketRef::new(node, at));
    assert_eq!(
        input(rounded, float_to_int::VALUE.index()),
        Some(Value::Float(2.5))
    );
    assert_eq!(input(values[0], 0), Some(Value::Int(2)));
}

#[test]
fn a_string_s_field_keeps_a_typed_text_as_one_step_and_escape_gives_it_up() {
    let Conversions {
        mut harness,
        string,
        other,
        ..
    } = with_conversions();
    let steps = harness.steps().len();
    let (its, others) = (field(string, 0), field(other, 0));
    // Typed and kept with Enter: one step, named as the input.
    harness.centered(string, 0);
    harness.type_into(its, "Heading");
    assert_eq!(text_of(&harness, string), "Heading");
    // Typed, then given up.
    harness.click_widget(its);
    harness.input.typed("Lost");
    harness.frame();
    harness.input.trigger(&TEXT_CANCEL);
    harness.frame();
    harness.frame();
    assert_eq!(text_of(&harness, string), "Heading");
    // Typed, then another String's field pressed: the first text kept, the other edited.
    harness.click_widget(its);
    harness.input.typed("Kept");
    harness.frame();
    harness.centered(other, 0);
    harness.click_widget(others);
    harness.input.typed("Other");
    harness.frame();
    harness.input.trigger(&TEXT_CONFIRM);
    harness.frame();
    harness.frame();
    assert_eq!(text_of(&harness, string), "Kept");
    assert_eq!(text_of(&harness, other), "Other");
    // The other way round: the field drawn first takes over the one drawn after it.
    harness.click_widget(others);
    harness.input.typed("Taken over");
    harness.frame();
    harness.centered(string, 0);
    harness.click_widget(its);
    harness.input.typed("Last");
    harness.frame();
    harness.input.trigger(&TEXT_CONFIRM);
    harness.frame();
    harness.frame();
    assert_eq!(text_of(&harness, other), "Taken over");
    assert_eq!(text_of(&harness, string), "Last");
    // Tab keeps the text and edits the next field.
    harness.click_widget(its);
    harness.input.typed("Tabbed");
    harness.frame();
    harness.input.trigger(&TEXT_NEXT_FIELD);
    harness.frame();
    harness.frame();
    assert_eq!(text_of(&harness, string), "Tabbed");
    harness.input.trigger(&TEXT_CANCEL);
    harness.frame();
    // The same text kept again is no step.
    harness.type_into(its, "Tabbed");
    let labels = harness.steps();
    assert_eq!(&labels[steps..], ["String"; 6]);
    // One undo brings back the text before.
    Undo.run(&mut harness.session);
    harness.frame();
    assert_eq!(text_of(&harness, string), "Last");
}

#[test]
fn an_edit_zoomed_far_out_goes_on_and_a_press_on_its_field_keeps_it() {
    let Conversions {
        mut harness,
        string,
        ..
    } = with_conversions();
    let its = field(string, 0);
    let steps = harness.steps().len();
    harness.centered(string, 0);
    let on_field = harness.on_graph(its);
    harness.click_widget(its);
    harness.input.typed("Hid");
    harness.frame();
    // Too small to edit: the field takes no press, but the edit goes on from the keyboard.
    harness.centered_at(string, 0, 0.05);
    harness.input.typed("den");
    harness.frame();
    assert!(harness.state.is_editing_text());
    assert_eq!(harness.steps().len(), steps);
    // A press on the field ends the edit, kept as one step, as one outside it does.
    let on_field = harness.screen(on_field);
    harness.click_on(on_field);
    harness.frame();
    assert!(!harness.state.is_editing_text());
    assert_eq!(text_of(&harness, string), "Hidden");
    assert_eq!(harness.steps().len(), steps + 1);
    // The next reaches the node, which the field does not take.
    harness.click_on(on_field);
    assert!(!harness.state.is_editing_text());
    assert_eq!(harness.selection().nodes(), [string]);
    // Edited again up close from what the document holds, and kept once.
    harness.centered(string, 0);
    let steps = harness.steps().len();
    harness.type_into(its, "Shown");
    assert_eq!(text_of(&harness, string), "Shown");
    assert_eq!(harness.steps()[steps..], ["String"]);
}

#[test]
fn a_string_holding_no_text_shows_an_empty_field() {
    let Conversions {
        mut harness,
        string,
        ..
    } = with_conversions();
    harness.edit(|document| {
        ops::set_property(document, string, 0, Value::None).expect("no text");
    });
    harness.centered(string, 0);
    assert!(harness.state.widget_rect(field(string, 0)).is_some());
    harness.type_into(field(string, 0), "Typed");
    assert_eq!(text_of(&harness, string), "Typed");
}

#[test]
fn steady_frames_of_value_and_conversion_nodes_allocate_nothing() {
    let Conversions {
        mut harness,
        string,
        rounded,
        ..
    } = with_conversions();
    for screen in [
        "value and conversion nodes",
        "a string edited",
        "the rounding menu",
    ] {
        match screen {
            "a string edited" => {
                harness.centered(string, 0);
                harness.click_widget(field(string, 0));
                harness.input.typed("Edited");
            }
            "the rounding menu" => {
                harness.input.trigger(&TEXT_CONFIRM);
                harness.frame();
                harness.centered(rounded, float_to_int::ROUNDING.index());
                harness.click_widget(field(rounded, float_to_int::ROUNDING.index()));
            }
            _ => {}
        }
        for _ in 0..3 {
            harness.frame();
        }
        let (count, ()) = koebi_testkit::allocations(|| harness.frame());
        assert_eq!(count, 0, "a steady frame of {screen} allocates");
    }
    assert!(harness.view.fields.open().is_some());
}

#[test]
fn the_node_graph_conversions_golden() {
    // A Float to Integer flooring the X of Separate XY, its whole number into the Integer.
    let Conversions {
        mut harness,
        rounded,
        ..
    } = with_conversions();
    let width = harness.width(rounded);
    harness.up_close(rounded, Vec2::new(width * 0.5, 40.0));
    assert_golden(&mut harness, "node_graph_conversions");
}

#[test]
fn the_node_graph_string_golden() {
    // A String's text in its field, right of its label.
    let Conversions {
        mut harness,
        string,
        ..
    } = with_conversions();
    let width = harness.width(string);
    harness.up_close(string, Vec2::new(width * 0.5, 30.0));
    assert_golden(&mut harness, "node_graph_string");
}
