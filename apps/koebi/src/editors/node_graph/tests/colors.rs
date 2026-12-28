//! Combine and Separate RGB, HSV and OKLCH nodes in the Node Graph (#521): nothing is cut in
//! any language; the inputs they drive take the colors and channels they compute; steady frames
//! allocate nothing; and how a Combine HSV and a Separate OKLCH look.

use core::f64::consts::TAU;

use koebi_core::{LinearRgba, Vec2};
use koebi_doc::kinds::{combine_color, fill, float, separate_color};
use koebi_doc::{KindRef, NodeId, SocketRef, Value, ops, transforms};

use super::{Harness, document};
use crate::editors::golden::assert_golden;

/// [`document`]'s editor and its color nodes.
struct Colors {
    harness: Harness,
    /// The rectangle's fill, its color from the Combine HSV.
    fill: NodeId,
    /// A Combine HSV of a green, 80 % saturated, 90 % bright.
    combine: NodeId,
    /// A Separate OKLCH of that green, its lightness into a Float.
    separate: NodeId,
    /// The Float its lightness goes into.
    lightness: NodeId,
    /// The other kinds, unlinked.
    others: [NodeId; 4],
}

/// [`document`]'s editor, every node shown, its rectangle painted by a Combine HSV taken apart
/// by a Separate OKLCH too.
fn with_colors() -> Colors {
    let (document, ..) = document();
    let mut harness = Harness::new(document);
    let [mut fill, mut combine, mut separate, mut lightness] = [NodeId(0); 4];
    let mut others = [NodeId(0); 4];
    harness.edit(|document| {
        combine = document
            .add_node(combine_color::hsv::KIND)
            .expect("a combine");
        separate = document
            .add_node(separate_color::oklch::KIND)
            .expect("a separate");
        lightness = document.add_node(float::KIND).expect("a float");
        let kinds = [
            combine_color::rgb::KIND,
            separate_color::rgb::KIND,
            combine_color::oklch::KIND,
            separate_color::hsv::KIND,
        ];
        for (other, kind) in others.iter_mut().zip(kinds) {
            *other = document.add_node(kind).expect("a color node");
        }
        fill = (document.graph().nodes())
            .find(|node| matches!(node.kind(), KindRef::Static(kind) if kind.id == fill::KIND.id))
            .map(koebi_doc::Node::id)
            .expect("the rectangle's fill");
        for (input, value) in [
            (combine_color::hsv::HUE.index(), TAU / 3.0),
            (combine_color::hsv::SATURATION.index(), 0.8),
            (combine_color::hsv::BRIGHTNESS.index(), 0.9),
        ] {
            ops::set_property(document, combine, input, Value::Float(value)).expect("set");
        }
        for (from, to) in [
            ((combine, 0), (fill, fill::COLOR.index())),
            (
                (combine, 0),
                (separate, separate_color::oklch::COLOR.index()),
            ),
            (
                (separate, separate_color::oklch::LIGHTNESS.index()),
                (lightness, 0),
            ),
        ] {
            let (from, to) = (SocketRef::new(from.0, from.1), SocketRef::new(to.0, to.1));
            document.link(from, to).expect("a link");
        }
    });
    harness.view.is_showing_unused = true;
    harness.frame();
    Colors {
        harness,
        fill,
        combine,
        separate,
        lightness,
        others,
    }
}

#[test]
fn color_nodes_cut_no_label_in_any_language() {
    let Colors {
        mut harness,
        combine,
        separate,
        others,
        ..
    } = with_colors();
    for language in koebi_i18n::languages() {
        koebi_i18n::with_language(language, || {
            let code = language.code();
            for node in others.into_iter().chain([combine, separate]) {
                harness.centered(node, 0);
                harness.frame();
                let cut: Vec<_> = harness.state.truncated_labels().collect();
                assert_eq!(cut, Vec::<&str>::new(), "{code}");
            }
        });
    }
}

#[test]
fn the_inputs_color_nodes_drive_take_what_they_compute() {
    let Colors {
        harness,
        fill,
        lightness,
        ..
    } = with_colors();
    let graph = harness.session.document().graph();
    let input = |node: NodeId, at: usize| transforms::input_value(graph, SocketRef::new(node, at));
    let expected = combine_color::hsv([TAU / 3.0, 0.8, 0.9, 1.0]);
    assert_eq!(
        input(fill, fill::COLOR.index()),
        Some(Value::Color(expected))
    );
    let Some(Value::Float(light)) = input(lightness, 0) else {
        panic!("a lightness");
    };
    assert_eq!(light, separate_color::oklch(expected)[0]);
    // A green, lighter than its half.
    assert!(
        expected.g > expected.r && light > 0.5,
        "{expected:?} {light}"
    );
    assert_ne!(expected, LinearRgba::default());
}

#[test]
fn steady_frames_of_color_nodes_allocate_nothing() {
    let Colors {
        mut harness,
        combine,
        ..
    } = with_colors();
    harness.centered(combine, 0);
    for _ in 0..3 {
        harness.frame();
    }
    let (count, ()) = koebi_testkit::allocations(|| harness.frame());
    assert_eq!(count, 0, "a steady frame of color nodes allocates");
}

#[test]
fn the_node_graph_combine_hsv_golden() {
    // Its hue in degrees, its saturation and brightness as shares, its opacity.
    let Colors {
        mut harness,
        combine,
        ..
    } = with_colors();
    let width = harness.width(combine);
    harness.up_close(combine, Vec2::new(width * 0.5, 60.0));
    assert_golden(&mut harness, "node_graph_combine_hsv");
}

#[test]
fn the_node_graph_separate_oklch_golden() {
    // Its color linked from the Combine HSV, its four channels, its lightness into a Float.
    let Colors {
        mut harness,
        separate,
        ..
    } = with_colors();
    let width = harness.width(separate);
    harness.up_close(separate, Vec2::new(width * 0.5, 60.0));
    assert_golden(&mut harness, "node_graph_separate_oklch");
}
