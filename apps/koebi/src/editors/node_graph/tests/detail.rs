//! What the Node Graph's nodes show (#405): the fields of the inputs no link enters, as wide
//! whatever their values; the unused sockets, shown until the action or the bar's
//! switch hides them; the nodes drawn whole at any scale, their fields inert where too small to
//! edit (ADR 0041); the fields right of their labels in one column; steady frames of each;
//! labels in every language; and the editor's images.

use koebi_core::{Rect, Vec2};
use koebi_doc::kinds::{fill, float, path_object};
use koebi_doc::{Document, Edit, KindRef, NodeId, Quantity, SocketRef, Value};
use koebi_geom::Point;
use koebi_ui::BarLayout;

use super::super::fields::Field;
use super::super::rows::Row;
use super::super::{NODES, TOGGLE_UNUSED, ZOOM_RANGE};
use super::{BAR, Harness, ID, document};
use crate::editors::golden::assert_golden;

/// The inputs `rows` show, in order.
fn inputs(rows: &[Row]) -> Vec<usize> {
    rows.iter()
        .filter_map(|row| match *row {
            Row::Input { input, .. } => Some(input),
            Row::Output(_) | Row::Type | Row::Preview { .. } => None,
        })
        .collect()
}

/// Sets input `index` of `node` to `value`.
fn set(document: &mut Document, node: NodeId, index: usize, value: Value) {
    let edit = Edit::SetInput { node, index, value };
    document.apply(edit).expect("a value of the input's type");
}

/// The fill among the paints of `rectangle`.
pub(super) fn fill_of(document: &Document, rectangle: NodeId) -> NodeId {
    let graph = document.graph();
    let paints = SocketRef::new(rectangle, path_object::PAINTS.index());
    graph
        .links_into(paints)
        .iter()
        .filter_map(|&link| graph.link_of(link))
        .map(|link| link.from.node)
        .find(|&node| {
            graph.node(node).is_some_and(
                |node| matches!(node.kind(), KindRef::Static(kind) if kind.id == fill::KIND.id),
            )
        })
        .expect("a fill")
}

/// Shows every node of the harness's document, `zoom` times their size.
pub(super) fn all_at(harness: &mut Harness, zoom: f64) {
    let center = harness.view.shapes.bounds().expect("nodes").center();
    harness.view.camera.zoom = zoom;
    harness.view.camera.center = Point::new(f64::from(center.x), f64::from(center.y));
    harness.frame();
}

#[test]
fn unused_sockets_hide_from_the_action_and_the_bar_switch() {
    let (document, rectangle, ..) = document();
    let mut harness = Harness::with_bar(document);
    let shown = |harness: &Harness| harness.view.shapes.rows_shown(rectangle).to_vec();
    let height = |harness: &Harness| {
        let shapes = &harness.view.shapes;
        shapes.rect(rectangle).expect("laid out").height()
    };
    // Every socket, as a node starts.
    let all = shown(&harness);
    let kind = path_object::KIND;
    assert_eq!(all.len(), kind.outputs.len() + kind.inputs.len());
    let tall = height(&harness);
    // The action hides the unused ones, the node shorter: its parent, what it clips, its masks
    // and what it arranges (no link enters them, they have no field) and the outputs nothing
    // reads. Its location has a field, its paints take links.
    harness.input.pointer_moved(harness.graph_rect().center());
    harness.input.trigger(&TOGGLE_UNUSED);
    harness.frame();
    let hidden = shown(&harness);
    let unused = [
        path_object::PARENT.index(),
        path_object::CLIPPED.index(),
        path_object::MASKS.index(),
        path_object::ARRANGED.index(),
    ];
    for input in unused {
        assert!(!inputs(&hidden).contains(&input), "{input}: {hidden:?}");
    }
    assert!(inputs(&hidden).contains(&path_object::LOCATION.index()));
    assert!(inputs(&hidden).contains(&path_object::PAINTS.index()));
    assert!(hidden.len() < all.len());
    let short = height(&harness);
    assert!(short < tall, "{short} < {tall}");
    // The bar's switch, pressed, shows them again.
    let button = BarLayout::new(harness.bar.expect("a bar"), BAR.1).right(BAR.0);
    harness.click(button.center());
    harness.frame();
    assert_eq!(shown(&harness), all);
}

#[test]
fn inputs_no_link_enters_show_their_values_in_fields() {
    let (document, _, number, _) = document();
    let mut harness = Harness::new(document);
    harness.edit(|document| set(document, number, 0, Value::Float(2.5)));
    harness.frame();
    let rows = harness.view.shapes.rows_shown(number).to_vec();
    let is_field = |row: &Row| {
        matches!(
            row,
            Row::Input {
                input: 0,
                ends: 0,
                field: Some(Field::Number(Quantity::Scalar)),
                ..
            }
        )
    };
    assert!(rows.iter().any(is_field), "{rows:?}");
    // Linked, the input shows no field: its socket takes the link.
    harness.edit(|document| {
        let other = document.add_node(float::KIND).expect("a node");
        document
            .link(SocketRef::new(other, 0), SocketRef::new(number, 0))
            .expect("a link");
    });
    harness.frame();
    let rows = harness.view.shapes.rows_shown(number);
    let linked = Row::Input {
        input: 0,
        through: Some(0),
        ends: 1,
        field: None,
    };
    assert!(rows.contains(&linked), "{rows:?}");
}

#[test]
fn a_node_keeps_its_width_as_its_values_change() {
    let (document, rectangle, number, _) = document();
    let mut harness = Harness::new(document);
    let widths = |harness: &Harness| (harness.width(number), harness.width(rectangle));
    let before = widths(&harness);
    harness.edit(|document| {
        set(document, number, 0, Value::Float(-12.345));
        let location = Value::Vector(koebi_geom::Vector::new(-987.65, 432.1));
        set(document, rectangle, path_object::LOCATION.index(), location);
    });
    harness.frame();
    assert_eq!(widths(&harness), before);
    // Up close, each value whole.
    harness.up_close(rectangle, Vec2::new(150.0, 160.0));
    let cut: Vec<_> = harness.state.truncated_labels().collect();
    assert_eq!(cut, Vec::<&str>::new());
}

#[test]
fn nodes_are_drawn_whole_at_any_scale() {
    let (document, ..) = document();
    let nodes = document.graph().nodes().count();
    let mut harness = Harness::sized(document, Vec2::new(2400.0, 1600.0));
    let (readable, label) = (
        harness.styles.zoom.readable_size,
        harness.styles.text.label.size,
    );
    let drawn = |harness: &mut Harness, zoom: f64| {
        all_at(harness, zoom);
        (harness.scene.rect_count(), harness.scene.glyph_count())
    };
    // At their size, every label and field.
    let (rects, glyphs) = drawn(&mut harness, 1.0);
    assert!(glyphs > 0);
    // Labels too small to read, then a twentieth of their size: the same boxes and text, the
    // fields inert.
    for zoom in [f64::from(readable / label) * 0.9, 0.05] {
        assert_eq!(drawn(&mut harness, zoom), (rects, glyphs), "at {zoom}");
    }
    // As far as the editor goes, a body and a header for each node at least over the canvas;
    // text smaller than the scene keeps is left out.
    let least = f64::from(koebi_render::LEAST_TEXT_SIZE);
    assert!(ZOOM_RANGE.0 * f64::from(label) < least);
    let (far, none) = drawn(&mut harness, ZOOM_RANGE.0);
    assert!(far > 1 + 2 * nodes, "{far} for {nodes} nodes");
    assert_eq!(none, 0);
}

#[test]
fn steady_frames_allocate_nothing() {
    let (document, rectangle, _, invalid) = document();
    let mut harness = Harness::with_bar(document);
    let fill = fill_of(harness.session.document(), rectangle);
    let screens = [
        "the graph",
        "an invalid link's tooltip",
        "fields up close",
        "a color field and dropdowns",
        "the unused sockets hidden",
        "the nodes far out",
    ];
    for screen in screens {
        match screen {
            "an invalid link's tooltip" => {
                let at = harness.end_of(rectangle, invalid);
                harness.input.pointer_moved(at);
                harness.frame();
                harness.later(harness.styles.input.tooltip_delay);
            }
            "fields up close" => harness.up_close(rectangle, Vec2::new(150.0, 160.0)),
            "a color field and dropdowns" => {
                let width = harness.width(fill);
                harness.up_close(fill, Vec2::new(width * 0.5, 100.0));
            }
            "the unused sockets hidden" => {
                harness.input.pointer_moved(harness.graph_rect().center());
                harness.input.trigger(&TOGGLE_UNUSED);
                harness.frame();
                assert!(harness.view.is_hiding_unused);
            }
            "the nodes far out" => all_at(&mut harness, ZOOM_RANGE.0),
            _ => {}
        }
        for _ in 0..3 {
            harness.frame();
        }
        let (count, ()) = koebi_testkit::allocations(|| harness.frame());
        assert_eq!(count, 0, "a steady frame of {screen} allocates");
    }
}

#[test]
fn nodes_cut_no_label_in_any_language() {
    // One editor large enough for every node at its size, through every language in turn, every
    // socket shown: every label and field.
    let (document, ..) = document();
    let mut harness = Harness::sized(document, Vec2::new(2400.0, 1600.0));
    for language in koebi_i18n::languages() {
        koebi_i18n::with_language(language, || {
            harness.frame();
            let all = harness.view.shapes.bounds().expect("nodes");
            all_at(&mut harness, 1.0);
            let shown = Rect::from_min_max(harness.screen(all.min), harness.screen(all.max));
            let code = language.code();
            assert!(
                harness.rect.contains(shown.min) && harness.rect.contains(shown.max),
                "{code}"
            );
            let cut: Vec<_> = harness.state.truncated_labels().collect();
            assert_eq!(cut, Vec::<&str>::new(), "{code}");
        });
    }
}

#[test]
fn fields_beside_their_labels_line_up_in_one_column() {
    // A fill's color, fill rule and blend mode, right of labels of their own widths, in every
    // language: each field starts where the others do, and nothing is cut.
    let (document, rectangle, ..) = document();
    let fill = fill_of(&document, rectangle);
    let mut harness = Harness::new(document);
    let beside = [fill::COLOR.index(), fill::RULE.index(), fill::BLEND.index()];
    for language in koebi_i18n::languages() {
        koebi_i18n::with_language(language, || {
            harness.frame();
            harness.up_close(fill, Vec2::new(8.0, 40.0));
            let code = language.code();
            let starts = beside.map(|input| {
                let field = ID.with(NODES).with(fill.0).with(input as u64);
                let rect = harness.state.widget_rect(field).expect("a field shown");
                rect.min.x
            });
            for start in starts {
                assert!((start - starts[0]).abs() < 0.01, "{code}: {starts:?}");
            }
            let cut: Vec<_> = harness.state.truncated_labels().collect();
            assert_eq!(cut, Vec::<&str>::new(), "{code}");
        });
    }
}

#[test]
fn the_node_graph_editor_golden() {
    let (document, ..) = document();
    let mut harness = Harness::new(document);
    assert_golden(&mut harness, "node_graph_editor");
}

#[test]
fn the_node_graph_small_and_far_goldens() {
    // Drawn whole at half their size, the labels too small to read, then at a tenth.
    let (document, ..) = document();
    let mut harness = Harness::new(document);
    all_at(&mut harness, 0.5);
    assert_golden(&mut harness, "node_graph_small");
    all_at(&mut harness, 0.1);
    assert_golden(&mut harness, "node_graph_far");
}

#[test]
fn the_node_graph_up_close_golden() {
    let (document, rectangle, ..) = document();
    let mut harness = Harness::new(document);
    // The rectangle's object node at its size, its top-left corner in view.
    harness.up_close(rectangle, Vec2::new(100.0, 80.0));
    assert_golden(&mut harness, "node_graph_up_close");
}

#[test]
fn the_node_graph_fields_golden() {
    // A fill's fields: its color, its opacity on a bar, its fill rule and blend mode.
    let (document, rectangle, ..) = document();
    let fill = fill_of(&document, rectangle);
    let mut harness = Harness::new(document);
    let width = harness.width(fill);
    harness.up_close(fill, Vec2::new(width * 0.5, 100.0));
    assert_golden(&mut harness, "node_graph_fields");
}
