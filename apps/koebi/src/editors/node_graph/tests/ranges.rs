//! Map Range, Clamp, Mix and Random Value nodes in the Node Graph (#521): nothing is cut in any
//! language, their menus open; steady frames allocate nothing; and how a Map Range and a Mix of
//! colors look.

use koebi_core::input::Key;
use koebi_core::{LinearRgba, Vec2};
use koebi_doc::kinds::{clamp, fill, map_range, mix, path_object, random_value};
use koebi_doc::{BlendMode, KindRef, MapRangeMode, NodeId, SocketRef, SocketValue, Value, ops};
use koebi_ui::WidgetId;

use super::super::NODES;
use super::super::rows::TYPE_ROW;
use super::edit::field;
use super::{Harness, ID, document};
use crate::editors::golden::assert_golden;

/// The Type row of `node`.
fn type_row(node: NodeId) -> WidgetId {
    ID.with(NODES).with(node.0).with(TYPE_ROW)
}

/// [`document`]'s editor and its nodes.
struct Ranges {
    harness: Harness,
    random: NodeId,
    range: NodeId,
    bounds: NodeId,
    mix: NodeId,
}

/// [`document`]'s editor, its rectangle turned by a Random Value taken to another range and
/// clamped, and painted by a Mix of colors multiplying red by gray.
fn with_ranges() -> Ranges {
    let (document, rectangle, ..) = document();
    let mut harness = Harness::new(document);
    let [mut random, mut range, mut bounds, mut mix] = [NodeId(0); 4];
    harness.edit(|document| {
        random = document
            .add_node(random_value::float::KIND)
            .expect("a random value");
        range = document.add_node(map_range::KIND).expect("a map range");
        bounds = document.add_node(clamp::KIND).expect("a clamp");
        mix = document.add_node(mix::color::KIND).expect("a mix");
        let fill = (document.graph().nodes())
            .find(|node| matches!(node.kind(), KindRef::Static(kind) if kind.id == fill::KIND.id))
            .map(koebi_doc::Node::id)
            .expect("the rectangle's fill");
        for (node, input, value) in [
            (
                range,
                map_range::MODE.index(),
                MapRangeMode::Stepped.into_value(),
            ),
            (range, map_range::TO_MAX.index(), Value::Float(2.0)),
            (
                mix,
                mix::color::BLEND_MODE.index(),
                BlendMode::Multiply.into_value(),
            ),
            (
                mix,
                mix::color::A.index(),
                Value::Color(LinearRgba::new(1.0, 0.0, 0.0, 1.0)),
            ),
            (
                mix,
                mix::color::B.index(),
                Value::Color(LinearRgba::new(0.5, 0.5, 0.5, 1.0)),
            ),
        ] {
            ops::set_property(document, node, input, value).expect("set");
        }
        for (from, to) in [
            ((random, 0), (range, map_range::VALUE.index())),
            ((range, 0), (bounds, clamp::VALUE.index())),
            ((bounds, 0), (rectangle, path_object::ROTATION.index())),
            ((mix, 0), (fill, fill::COLOR.index())),
        ] {
            let (from, to) = (SocketRef::new(from.0, from.1), SocketRef::new(to.0, to.1));
            document.link(from, to).expect("a link");
        }
    });
    harness.frame();
    Ranges {
        harness,
        random,
        range,
        bounds,
        mix,
    }
}

#[test]
fn range_and_mix_nodes_and_their_menus_cut_no_label_in_any_language() {
    // Each menu open in turn, in every language: the modes, the blend modes, the types.
    let Ranges {
        mut harness,
        random,
        range,
        bounds,
        mix,
    } = with_ranges();
    let menus = [
        (random, type_row(random)),
        (range, field(range, map_range::MODE.index())),
        (bounds, field(bounds, clamp::MODE.index())),
        (mix, type_row(mix)),
        (mix, field(mix, mix::color::BLEND_MODE.index())),
    ];
    for language in koebi_i18n::languages() {
        koebi_i18n::with_language(language, || {
            let code = language.code();
            for (node, menu) in menus {
                harness.centered(node, 0);
                harness.frame();
                let cut: Vec<_> = harness.state.truncated_labels().collect();
                assert_eq!(cut, Vec::<&str>::new(), "{code}");
                harness.click_widget(menu);
                harness.frame();
                assert_eq!(harness.view.fields.open(), Some(menu), "{code}");
                let cut: Vec<_> = harness.state.truncated_labels().collect();
                assert_eq!(cut, Vec::<&str>::new(), "{code}, its menu open");
                harness.press(Key::Escape);
                harness.frame();
                assert_eq!(harness.view.fields.open(), None, "{code}");
            }
        });
    }
}

#[test]
fn steady_frames_of_range_and_mix_nodes_allocate_nothing() {
    let Ranges {
        mut harness, mix, ..
    } = with_ranges();
    for screen in ["range and mix nodes", "a blend mode menu"] {
        if screen == "a blend mode menu" {
            harness.centered(mix, 0);
            harness.click_widget(field(mix, mix::color::BLEND_MODE.index()));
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
fn the_node_graph_map_range_golden() {
    // A stepped Map Range: its mode, its Value linked, its ranges, its steps and its clamp.
    let Ranges {
        mut harness, range, ..
    } = with_ranges();
    let width = harness.width(range);
    harness.up_close(range, Vec2::new(width * 0.5, 110.0));
    assert_golden(&mut harness, "node_graph_map_range");
}

#[test]
fn the_node_graph_mix_color_golden() {
    // A Mix of colors: its Type, its blend mode, its factor, its two colors and clamps.
    let Ranges {
        mut harness, mix, ..
    } = with_ranges();
    let width = harness.width(mix);
    harness.up_close(mix, Vec2::new(width * 0.5, 100.0));
    assert_golden(&mut harness, "node_graph_mix_color");
}
