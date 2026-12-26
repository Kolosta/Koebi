//! What the Node Graph's nodes show (#405): the fields of the inputs no link enters, read-only
//! and as wide whatever their values; the unused sockets, hidden until the action or the bar's
//! switch shows them; detail by scale, from labels and fields to boxes and sockets, then
//! blocks; steady frames of each; labels in every language; and the editor's images.

use koebi_core::{Rect, Vec2};
use koebi_doc::kinds::{fill, float, path_object};
use koebi_doc::{Document, Edit, KindRef, NodeId, Quantity, SocketRef, Value};
use koebi_geom::Point;
use koebi_ui::{BarLayout, PointerButton};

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
            Row::Output(_) => None,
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
fn all_at(harness: &mut Harness, zoom: f64) {
    let center = harness.view.shapes.bounds().expect("nodes").center();
    harness.view.camera.zoom = zoom;
    harness.view.camera.center = Point::new(f64::from(center.x), f64::from(center.y));
    harness.frame();
}

#[test]
fn unused_sockets_show_from_the_action_and_the_bar_switch() {
    let (document, rectangle, ..) = document();
    let mut harness = Harness::with_bar(document);
    let shown = |harness: &Harness| harness.view.shapes.rows_shown(rectangle).to_vec();
    // Hidden: its parent, what it clips, its masks and what it arranges (no link enters them,
    // they have no field) and the outputs nothing reads. Its location has a field, its paints
    // take links.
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
    let kind = path_object::KIND;
    assert!(hidden.len() < kind.outputs.len() + kind.inputs.len());
    let height = harness
        .view
        .shapes
        .rect(rectangle)
        .expect("laid out")
        .height();
    // The action shows every socket, the node taller.
    harness.input.pointer_moved(harness.graph_rect().center());
    harness.input.trigger(&TOGGLE_UNUSED);
    harness.frame();
    assert_eq!(
        shown(&harness).len(),
        kind.outputs.len() + kind.inputs.len()
    );
    let taller = harness
        .view
        .shapes
        .rect(rectangle)
        .expect("laid out")
        .height();
    assert!(taller > height, "{taller} > {height}");
    // The bar's switch, pressed, hides them again.
    let button = BarLayout::new(harness.bar.expect("a bar"), BAR.1).right(BAR.0);
    harness.click(button.center());
    harness.frame();
    assert_eq!(shown(&harness), hidden);
}

#[test]
fn inputs_no_link_enters_show_their_values_read_only() {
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
    // Read-only: the pointer over its field, a press and a drag on it draw what a frame at rest
    // draws (no hover, no step buttons, no drag). The field holds the press, as a disabled
    // control does: the canvas under it does not take it.
    harness.up_close(number, Vec2::new(80.0, 40.0));
    let drawn = |harness: &Harness| (harness.scene.rect_count(), harness.scene.glyph_count());
    let at_rest = drawn(&harness);
    let style = harness.style();
    let socket = harness
        .view
        .shapes
        .input(number, 0, 0, &style)
        .expect("its input");
    let at = harness.screen(socket + Vec2::new(style.padding + 24.0, 0.0));
    assert!(harness.on_screen(number).contains(at), "{at:?}");
    harness.input.pointer_moved(at);
    harness.frame();
    assert_eq!(drawn(&harness), at_rest, "hovered");
    harness.input.button(PointerButton::Primary, true, at);
    harness.frame();
    let to = at + Vec2::new(40.0, 0.0);
    harness.input.pointer_moved(to);
    harness.frame();
    assert_eq!(drawn(&harness), at_rest, "dragged");
    let field = ID.with(NODES).with(number.0).with(0);
    assert_eq!(harness.state.active(), Some(field));
    harness.input.button(PointerButton::Primary, false, to);
    harness.frame();
    assert_eq!(drawn(&harness), at_rest, "released");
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
fn detail_follows_the_scale_labels_then_sockets_then_blocks() {
    let (document, ..) = document();
    let nodes = document.graph().nodes().count();
    let mut harness = Harness::sized(document, Vec2::new(2400.0, 1600.0));
    let style = harness.style();
    let (readable, label) = (
        harness.styles.zoom.readable_size,
        harness.styles.text.label.size,
    );
    // At their size: labels and fields.
    all_at(&mut harness, 1.0);
    assert!(harness.scene.glyph_count() > 0);
    // Where labels are too small to read but headers are not: boxes and sockets, no text.
    let boxes = f64::from(readable / style.header_height) * 1.2;
    assert!(boxes * f64::from(label) < f64::from(readable), "{boxes}");
    all_at(&mut harness, boxes);
    assert_eq!(harness.scene.glyph_count(), 0);
    // The canvas, then a body, a header and sockets for each node.
    assert!(harness.scene.rect_count() > 1 + 3 * nodes, "{nodes}");
    // Farther: a block for each node over the canvas.
    all_at(&mut harness, ZOOM_RANGE.0);
    assert!(f64::from(style.header_height) * ZOOM_RANGE.0 < f64::from(readable));
    assert_eq!(harness.scene.glyph_count(), 0);
    assert_eq!(harness.scene.rect_count(), 1 + nodes);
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
        "the unused sockets shown",
        "blocks far out",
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
            "the unused sockets shown" => {
                harness.input.pointer_moved(harness.graph_rect().center());
                harness.input.trigger(&TOGGLE_UNUSED);
                harness.frame();
                assert!(harness.view.is_showing_unused);
            }
            "blocks far out" => all_at(&mut harness, ZOOM_RANGE.0),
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
    // One editor large enough for every node at its size, through every language in turn, the
    // unused sockets shown: every label and field.
    let (document, ..) = document();
    let mut harness = Harness::sized(document, Vec2::new(2400.0, 1600.0));
    harness.view.is_showing_unused = true;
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
fn the_node_graph_editor_golden() {
    let (document, ..) = document();
    let mut harness = Harness::new(document);
    assert_golden(&mut harness, "node_graph_editor");
}

#[test]
fn the_node_graph_boxes_golden() {
    // Where labels are too small to read but headers are not: boxes and sockets.
    let (document, ..) = document();
    let mut harness = Harness::new(document);
    let zoom = harness.styles.zoom.readable_size / harness.style().header_height * 1.2;
    all_at(&mut harness, f64::from(zoom));
    assert_golden(&mut harness, "node_graph_boxes");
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
