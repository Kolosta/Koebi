//! What the Node Graph's nodes show of their sockets (#421, ADR 0037): a Preview node what enters
//! it, a value on its lines or a picture in a square, from the frame after it is asked for; a
//! node showing its live preview, as Shift+H sets for the selected nodes through the
//! application's keymap; inside a node group, in the scope of the uses entered; what is asked
//! for at any zoom; steady frames.

use koebi_core::input::{Key, Modifiers};
use koebi_core::{Extent, Vec2};
use koebi_doc::eval::{Inspected, Inspection};
use koebi_doc::kinds::{float, preview, transform};
use koebi_doc::{
    Document, Edit, GroupId, Interface, KindRef, LinkId, NodeId, Quantity, SocketRef, Value, ops,
};
use koebi_render::ImageId;

use super::super::ZOOM_RANGE;
use super::super::rows::{Lines, Look, Row};
use super::linking::VALUE;
use super::{Harness, document};
use crate::canvas::previews;
use crate::editors::golden::assert_golden;
use crate::operations::Outcome;

/// A Preview's input.
const SHOWN: usize = preview::VALUE.index();

/// The size a value is asked for at.
const VALUE_EXTENT: Extent = Extent::new(1, 1);

/// What a socket asked for is: the uses it is read in, its node, the socket and the size.
type Asked = (Vec<NodeId>, NodeId, Inspected, Extent);

impl Harness {
    /// Presses Shift+H, runs what it triggered as the window does, then draws a frame. Returns
    /// what was said.
    fn shift_h(&mut self) -> Vec<Outcome> {
        self.hold(Modifiers::LEFT_SHIFT);
        let said = self.press_running(Key::H);
        self.hold(Modifiers::NONE);
        said
    }

    /// Gives the previews asked for on the last frame what the document gives, as the window
    /// does once its interface is built.
    pub(super) fn give(&mut self) {
        let mut previewer = self.evaluator.previewer(self.session.document());
        (self.previews).programs(|asked| previews::give(&mut previewer, asked));
    }

    /// The sockets the last frame asked for.
    fn asked(&self) -> Vec<Asked> {
        (self.previews.sockets_asked())
            .map(|(uses, node, socket, extent)| (uses.to_vec(), node, socket, extent))
            .collect()
    }

    /// What the last frame asked for of a socket of `node` shows.
    fn inspection(&self, node: NodeId) -> Option<Inspection> {
        self.previews.inspection_of(node).cloned()
    }

    /// The preview row `node` shows, if any.
    fn preview_row(&self, node: NodeId) -> Option<Row> {
        let rows = self.view.shapes.rows_shown(node).iter();
        rows.copied().find(|row| matches!(row, Row::Preview { .. }))
    }

    /// Whether `node` shows its live preview, as the document says.
    #[track_caller]
    fn is_previewed(&self, node: NodeId) -> bool {
        let graph = self.session.document().graph();
        graph.node(node).expect("a node").is_showing_preview
    }
}

/// A new document with a rectangle, a number set to 2.5 and a Preview the number is linked
/// into: the rectangle, the number, the Preview and the link.
pub(super) fn previewed_number() -> (Document, NodeId, NodeId, NodeId, LinkId) {
    let (mut document, rectangle, number, _) = document();
    let value = Value::Float(2.5);
    (document.apply(Edit::SetInput {
        node: number,
        index: VALUE,
        value,
    }))
    .expect("a number");
    let shown = document.add_node(preview::KIND).expect("a node");
    let from = SocketRef::new(number, 0);
    let link = ops::link_into(
        &mut document,
        &[],
        from,
        SocketRef::new(shown, SHOWN),
        usize::MAX,
    )
    .expect("a link");
    (document, rectangle, number, shown, link)
}

#[test]
fn a_preview_shows_what_enters_it_a_value_nothing_or_a_picture_from_the_frame_after() {
    let (document, rectangle, number, shown, link) = previewed_number();
    let mut harness = Harness::wiring(document);
    let socket = Inspected::Input(SHOWN);
    // A value on a line, asked for from the first frame, shown from the next one.
    let one_line = Look::Value {
        quantity: Quantity::Scalar,
        lines: Lines::One,
    };
    let row = Row::Preview {
        socket,
        look: one_line,
    };
    assert_eq!(harness.preview_row(shown), Some(row));
    assert_eq!(harness.asked(), [(Vec::new(), shown, socket, VALUE_EXTENT)]);
    assert_eq!(harness.inspection(shown), None, "not given yet");
    harness.give();
    assert!(harness.previews.take_changed(), "the window draws again");
    harness.frame();
    let value = Some(Inspection::Value(Value::Float(2.5)));
    assert_eq!(harness.inspection(shown), value);
    // As it is: nothing to draw again.
    harness.give();
    assert!(!harness.previews.take_changed());
    // Another value: the window draws again.
    harness.edit(|document| {
        let value = Value::Float(4.0);
        (document.apply(Edit::SetInput {
            node: number,
            index: VALUE,
            value,
        }))
        .expect("a number");
    });
    harness.frame();
    harness.give();
    assert!(harness.previews.take_changed());
    // Nothing enters it: nothing, on a line still.
    harness.edit(|document| {
        ops::remove_links(document, &[], &[link]).expect("unlinked");
    });
    harness.frame();
    assert_eq!(harness.preview_row(shown), Some(row));
    harness.give();
    assert_eq!(harness.inspection(shown), Some(Inspection::Nothing));
    // The rectangle's layer enters it: a square, a picture asked for at its size on screen.
    let output = harness.session.document().graph().node(rectangle);
    let output = (output.and_then(|node| node.kind().preview_output())).expect("a layer");
    harness.edit(|document| {
        let from = SocketRef::new(rectangle, output);
        let to = SocketRef::new(shown, SHOWN);
        ops::link_into(document, &[], from, to, usize::MAX).expect("a link");
    });
    harness.frame();
    let square = Row::Preview {
        socket,
        look: Look::Picture,
    };
    assert_eq!(harness.preview_row(shown), Some(square));
    harness.up_close(shown, Vec2::ZERO);
    let side = Extent::new(128, 128);
    assert_eq!(harness.asked(), [(Vec::new(), shown, socket, side)]);
    harness.give();
    let program = match harness.inspection(shown) {
        Some(Inspection::Picture(program)) => Some(program),
        _ => None,
    };
    let program = program.expect("a picture");
    assert_eq!(program.page(), shown);
    // Drawn, it shows from the next frame: an image over the checkerboard.
    harness.previews.pretend_drawn(ImageId::from_raw(7));
    harness.frame();
    assert_eq!(harness.scene.image_count(), 1);
    // Zoomed in past a power of two: asked for at the new size, the last picture showing
    // until the new one is drawn.
    harness.view.camera.zoom *= 1.1;
    harness.frame();
    let larger = Extent::new(256, 256);
    let both = [
        (Vec::new(), shown, socket, side),
        (Vec::new(), shown, socket, larger),
    ];
    assert_eq!(harness.asked(), both);
    assert_eq!(harness.scene.image_count(), 1);
    // Once the new one is drawn, the last one is given back.
    harness.give();
    harness.previews.pretend_drawn(ImageId::from_raw(7));
    harness.frame();
    assert_eq!(harness.asked(), [(Vec::new(), shown, socket, larger)]);
    assert_eq!(harness.scene.image_count(), 1);
}

#[test]
fn shift_h_shows_the_live_previews_of_the_selected_nodes_and_hides_them_once_every_one_does() {
    let (document, rectangle, number, _) = document();
    let mut harness = Harness::wiring(document);
    let rows = harness.view.shapes.rows_shown(rectangle).len();
    assert_eq!(harness.preview_row(rectangle), None);
    harness.click_on(harness.header(rectangle));
    let steps = harness.steps().len();
    assert_eq!(harness.shift_h(), [Outcome::Done(None)]);
    assert!(harness.is_previewed(rectangle));
    assert_eq!(harness.steps().len(), steps + 1);
    assert_eq!(harness.last_step().as_deref(), Some("Show Previews"));
    // What its first output of a picture gives, between its outputs and its inputs.
    let graph = harness.session.document().graph();
    let output = graph
        .node(rectangle)
        .and_then(|node| node.kind().preview_output());
    let socket = Inspected::Output(output.expect("a layer"));
    let shown = harness.view.shapes.rows_shown(rectangle);
    assert_eq!(shown.len(), rows + 1);
    let at = (shown.iter())
        .position(|row| matches!(row, Row::Preview { .. }))
        .expect("a preview");
    assert_eq!(
        shown[at],
        Row::Preview {
            socket,
            look: Look::Picture
        }
    );
    assert!(shown[..at].iter().all(|row| matches!(row, Row::Output(_))));
    assert!(
        shown[at + 1..]
            .iter()
            .all(|row| matches!(row, Row::Input { .. }))
    );
    let asked: Vec<_> = (harness.asked().into_iter())
        .map(|(uses, node, socket, _)| (uses, node, socket))
        .collect();
    assert_eq!(asked, [(Vec::new(), rectangle, socket)]);
    // Every one shows it: Shift+H hides it, and nothing is asked for.
    assert_eq!(harness.shift_h(), [Outcome::Done(None)]);
    assert!(!harness.is_previewed(rectangle));
    assert_eq!(harness.last_step().as_deref(), Some("Hide Previews"));
    assert_eq!(harness.view.shapes.rows_shown(rectangle).len(), rows);
    assert_eq!(harness.asked(), []);
    // A number has no picture to show: nothing changes, and no step.
    harness.click_on(harness.header(number));
    let steps = harness.steps().len();
    assert_eq!(harness.shift_h(), [Outcome::Nothing]);
    assert!(!harness.is_previewed(number));
    assert_eq!(harness.steps().len(), steps);
}

/// A node group holding a number set to 3 and a Preview it is linked into, used once: the
/// document, the group, the use and the Preview.
fn previewed_inside() -> (Document, GroupId, NodeId, NodeId) {
    let mut document = Document::new();
    let group = (document.add_group("Numbers", Interface::default())).expect("a group");
    let add = |document: &mut Document, kind| {
        (document.add_node_in(&[group], KindRef::Static(kind))).expect("a node")
    };
    let number = add(&mut document, float::KIND);
    let shown = add(&mut document, preview::KIND);
    let value = Value::Float(3.0);
    let set = Edit::SetInput {
        node: number,
        index: VALUE,
        value,
    };
    document
        .apply(Edit::within(&[group], set))
        .expect("a number");
    let (from, to) = (SocketRef::new(number, 0), SocketRef::new(shown, SHOWN));
    ops::link_into(&mut document, &[group], from, to, usize::MAX).expect("a link");
    let user = document.use_group(group).expect("a use");
    (document, group, user, shown)
}

#[test]
fn inside_a_group_what_a_socket_gives_is_read_in_the_scope_of_the_uses_entered() {
    let (document, _, user, shown) = previewed_inside();
    let mut harness = Harness::wiring(document);
    harness.click_on(harness.header(user));
    harness.tab(Modifiers::NONE);
    assert_eq!(harness.view.trail.len(), 1, "inside the group");
    let socket = Inspected::Input(SHOWN);
    assert_eq!(harness.asked(), [(vec![user], shown, socket, VALUE_EXTENT)]);
    harness.give();
    harness.frame();
    let value = Some(Inspection::Value(Value::Float(3.0)));
    assert_eq!(harness.inspection(shown), value);
    // Back in the top graph: the use's node asks for nothing, nor the Preview inside.
    harness.tab(Modifiers::NONE);
    assert_eq!(harness.view.trail.len(), 0, "in the top graph");
    assert_eq!(harness.asked(), []);
}

#[test]
fn nodes_ask_for_what_they_show_at_any_zoom() {
    let (document, rectangle, _, shown, _) = previewed_number();
    let mut harness = Harness::wiring(document);
    harness.edit(|document| {
        ops::show_previews(document, &[], &[rectangle], true).expect("shown");
    });
    harness.frame();
    let nodes = |harness: &Harness| {
        let asked = harness.asked().into_iter();
        let mut nodes: Vec<_> = asked.map(|(_, node, ..)| node).collect();
        nodes.sort_unstable();
        nodes
    };
    let mut both = vec![rectangle, shown];
    both.sort_unstable();
    assert_eq!(nodes(&harness), both);
    // Labels too small to read, then as far as the editor goes: the value and the picture still.
    let readable = harness.styles.zoom.readable_size / harness.styles.text.label.size;
    for zoom in [f64::from(readable * 0.9), ZOOM_RANGE.0] {
        harness.view.camera.zoom = zoom;
        harness.frame();
        assert_eq!(nodes(&harness), both, "at {zoom}");
    }
    harness.give();
    harness.frame();
    let value = Some(Inspection::Value(Value::Float(2.5)));
    assert_eq!(harness.inspection(shown), value);
}

#[test]
fn steady_frames_showing_values_and_pictures_allocate_nothing() {
    let (document, rectangle, _, _, _) = previewed_number();
    let mut harness = Harness::wiring(document);
    harness.edit(|document| {
        ops::show_previews(document, &[], &[rectangle], true).expect("shown");
    });
    for _ in 0..3 {
        harness.frame();
        harness.give();
        harness.previews.pretend_drawn(ImageId::from_raw(7));
    }
    let (count, ()) = koebi_testkit::allocations(|| {
        harness.frame();
        harness.give();
    });
    assert_eq!(count, 0, "a steady frame showing previews allocates");
}

#[test]
fn the_node_graph_preview_value_golden() {
    // A Preview of a number at its size: the value on the sunken background.
    let (document, _, _, shown, _) = previewed_number();
    let mut harness = Harness::new(document);
    harness.up_close(shown, Vec2::new(60.0, 40.0));
    assert_golden(&mut harness, "node_graph_preview_value");
}

/// Fills `rectangle` of `document` in red.
fn paint_red(document: &mut Document, rectangle: NodeId) {
    let paint = ops::paints(document, rectangle).next().expect("its fill");
    let red = Value::Color(koebi_core::LinearRgba::new(1.0, 0.0, 0.0, 1.0));
    let index = koebi_doc::kinds::fill::COLOR.index();
    (document.apply(Edit::SetInput {
        node: paint,
        index,
        value: red,
    }))
    .expect("a color");
}

#[test]
fn the_node_graph_preview_layer_golden() {
    // A Preview of a red rectangle's layer: its picture in the square below the header, over
    // the checkerboard.
    let (mut document, rectangle, _, shown, link) = previewed_number();
    ops::remove_links(&mut document, &[], &[link]).expect("unlinked");
    paint_red(&mut document, rectangle);
    let output = document.graph().node(rectangle);
    let output = (output.and_then(|node| node.kind().preview_output())).expect("a layer");
    let (from, to) = (
        SocketRef::new(rectangle, output),
        SocketRef::new(shown, SHOWN),
    );
    ops::link_into(&mut document, &[], from, to, usize::MAX).expect("a link");
    let mut harness = Harness::new(document);
    harness.up_close(shown, Vec2::new(60.0, 70.0));
    assert_golden(&mut harness, "node_graph_preview_layer");
}

#[test]
fn the_node_graph_live_preview_golden() {
    // A rectangle's object node showing its live preview: its picture between its outputs and
    // its inputs, over the checkerboard; its last outputs above, its first input below.
    let (mut document, rectangle, ..) = document();
    paint_red(&mut document, rectangle);
    ops::show_previews(&mut document, &[], &[rectangle], true).expect("shown");
    let mut harness = Harness::new(document);
    harness.up_close(rectangle, Vec2::new(100.0, 170.0));
    assert_golden(&mut harness, "node_graph_live_preview");
}

#[test]
fn a_transform_shows_its_parts_on_three_lines_cut_in_no_language() {
    // A transform's location, rotation and scale, each beside its label.
    let mut document = Document::new();
    let transform = document.add_node(transform::KIND).expect("a node");
    let shown = document.add_node(preview::KIND).expect("a node");
    let (from, to) = (SocketRef::new(transform, 0), SocketRef::new(shown, SHOWN));
    ops::link_into(&mut document, &[], from, to, usize::MAX).expect("a link");
    let location = Value::Vector(koebi_geom::Vector::new(-1234.5, 678.25));
    let index = transform::LOCATION.index();
    (document.apply(Edit::SetInput {
        node: transform,
        index,
        value: location,
    }))
    .expect("a location");
    let mut harness = Harness::wiring(document);
    let three = Look::Value {
        quantity: Quantity::Scalar,
        lines: Lines::Transform,
    };
    let row = Row::Preview {
        socket: Inspected::Input(SHOWN),
        look: three,
    };
    assert_eq!(harness.preview_row(shown), Some(row));
    for language in koebi_i18n::languages() {
        koebi_i18n::with_language(language, || {
            harness.frame();
            harness.give();
            harness.up_close(shown, Vec2::new(40.0, 40.0));
            assert!(matches!(
                harness.inspection(shown),
                Some(Inspection::Value(Value::Transform(_)))
            ));
            let cut: Vec<_> = harness.state.truncated_labels().collect();
            assert_eq!(cut, Vec::<&str>::new(), "{}", language.code());
        });
    }
}
