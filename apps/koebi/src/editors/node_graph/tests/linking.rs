//! Linking the Node Graph's sockets (#405), through the application's keymap: a drag from an
//! output dropped on an input's row, from an unlinked input dropped on an output, from a linked
//! input's end moving or removing its link; a single input's link replaced, a multi-input taking
//! a link between its ends; what takes no link (the node it leaves, far out, a field, another
//! editor's gesture), Escape and the right button, steady frames and the editor's image.

use koebi_core::Vec2;
use koebi_core::input::{Key, MouseButton};
use koebi_doc::kinds::{float, merge};
use koebi_doc::session::Owner;
use koebi_doc::{Document, Edit, LinkId, NodeId, SocketRef, Value, ops};
use koebi_geom::Point;

use super::super::linking::Wiring;
use super::Harness;
use super::edit::field;
use super::routed::MOTION;
use crate::editors::golden::assert_golden;

/// A number's input, and its output.
pub(super) const VALUE: usize = float::VALUE.index();

/// A Merge's layers.
pub(super) const LAYERS: usize = merge::LAYERS.index();

/// Three numbers, `a` left, `b` and `c` right of it one above the other, and a Merge right of
/// them that `a` and `b` are linked into, in that order: those links.
pub(super) fn numbers() -> (Document, [NodeId; 3], NodeId, [LinkId; 2]) {
    let mut document = Document::new();
    let [a, b, c] = [(); 3].map(|()| document.add_node(float::KIND).expect("a node"));
    let merge = document.add_node(merge::KIND).expect("a node");
    let places = [
        (a, Point::new(0.0, 0.0)),
        (b, Point::new(240.0, -90.0)),
        (c, Point::new(240.0, 90.0)),
        (merge, Point::new(480.0, 0.0)),
    ];
    let places = places.map(|(node, at)| (node, Some(at)));
    ops::place_nodes(&mut document, &[], &places).expect("placed");
    let links = [a, b].map(|node| {
        let layers = SocketRef::new(merge, LAYERS);
        ops::link_into(
            &mut document,
            &[],
            SocketRef::new(node, 0),
            layers,
            usize::MAX,
        )
        .expect("a link")
    });
    (document, [a, b, c], merge, links)
}

impl Harness {
    /// A Node Graph of `document` showing every socket, wide enough for its nodes at their size.
    pub(super) fn wiring(document: Document) -> Self {
        let mut harness = Self::sized(document, Vec2::new(800.0, 440.0));
        harness.view.is_showing_unused = true;
        harness.frame();
        harness
    }

    /// Where output `output` of `node` lies, on screen.
    #[track_caller]
    pub(super) fn output_at(&self, node: NodeId, output: usize) -> Vec2 {
        let at = self.view.shapes.output(node, output, &self.style());
        self.screen(at.expect("its output shows"))
    }

    /// Where input `input` of `node` takes its link `order`, on screen.
    #[track_caller]
    pub(super) fn input_at(&self, node: NodeId, input: usize, order: usize) -> Vec2 {
        let at = self.view.shapes.input(node, input, order, &self.style());
        self.screen(at.expect("its input shows"))
    }

    /// The middle of the row of input `input` of `node`, its first line, on screen.
    #[track_caller]
    pub(super) fn row_of(&self, node: NodeId, input: usize) -> Vec2 {
        let at = self.input_at(node, input, 0);
        Vec2::new(self.on_screen(node).center().x, at.y)
    }

    /// The nodes whose outputs input `input` of `node` takes, in order, in the graph shown.
    pub(super) fn sources(&self, node: NodeId, input: usize) -> Vec<NodeId> {
        let graph = self.shown_graph();
        let links = graph.links_into(SocketRef::new(node, input)).iter();
        links
            .filter_map(|&id| graph.link_of(id))
            .map(|link| link.from.node)
            .collect()
    }

    /// The last undo step's name, in English.
    pub(super) fn last_step(&self) -> Option<String> {
        self.steps().pop()
    }

    /// Releases the left button.
    pub(super) fn release(&mut self) {
        self.button(MouseButton::Left, false);
    }
}

#[test]
fn a_drag_from_an_output_to_an_input_s_row_links_them_in_one_step() {
    // The output's link into the Merge is invalid: the socket comes before its tooltip.
    let (document, [a, _, c], ..) = numbers();
    let mut harness = Harness::wiring(document);
    let steps = harness.steps().len();
    harness.drag_to(harness.output_at(a, 0), harness.row_of(c, VALUE));
    // The loose end on the socket a drop would link.
    let wiring = harness.view.selecting.wiring().expect("a link dragged");
    let end = harness.screen(wiring.end());
    assert!(
        (end - harness.input_at(c, VALUE, 0)).length() < 1e-3,
        "{end:?}"
    );
    harness.release();
    assert_eq!(harness.sources(c, VALUE), [a]);
    assert_eq!(harness.steps().len(), steps + 1);
    assert_eq!(harness.last_step().as_deref(), Some("Add Link"));
    // The nodes stay as they were: not selected, not moved.
    assert_eq!(harness.selection().nodes(), []);
    assert_eq!(harness.placed(c), Some(Point::new(240.0, 90.0)));
    assert_eq!(harness.session.undo(), Ok(true));
    assert_eq!(harness.sources(c, VALUE), []);
}

#[test]
fn a_click_on_a_socket_selects_its_node() {
    let (document, [_, b, c], ..) = numbers();
    let mut harness = Harness::wiring(document);
    let steps = harness.steps().len();
    harness.click_on(harness.input_at(c, VALUE, 0) + Vec2::new(2.0, 0.0));
    assert_eq!(harness.selection().nodes(), [c]);
    harness.click_on(harness.output_at(b, 0) - Vec2::new(2.0, 0.0));
    assert_eq!(harness.selection().nodes(), [b]);
    // Where the socket stands out of its node, its node all the same.
    harness.click_on(harness.input_at(c, VALUE, 0) - Vec2::new(2.0, 0.0));
    assert_eq!(harness.selection().nodes(), [c]);
    harness.click_on(harness.output_at(b, 0) + Vec2::new(2.0, 0.0));
    assert_eq!(harness.selection().nodes(), [b]);
    assert!(harness.view.selecting.wiring().is_none());
    assert_eq!(harness.sources(c, VALUE), []);
    // Selections only: no link made.
    let named = harness.steps();
    assert!(
        named[steps..].iter().all(|step| step != "Add Link"),
        "{named:?}"
    );
}

#[test]
fn a_single_input_s_link_is_replaced_and_an_unlinked_input_links_an_output() {
    let (document, [a, b, c], ..) = numbers();
    let mut harness = Harness::wiring(document);
    // From an input no link enters, dropped on an output's row.
    let row = harness.output_at(a, 0) - Vec2::new(harness.on_screen(a).width() * 0.5, 0.0);
    harness.drag_to(harness.input_at(c, VALUE, 0), row);
    harness.release();
    assert_eq!(harness.sources(c, VALUE), [a]);
    assert_eq!(harness.last_step().as_deref(), Some("Add Link"));
    // Another output into it: its link replaced, in one step undone as one.
    let steps = harness.steps().len();
    harness.drag_to(harness.output_at(b, 0), harness.row_of(c, VALUE));
    harness.release();
    assert_eq!(harness.sources(c, VALUE), [b]);
    assert_eq!(harness.steps().len(), steps + 1);
    assert_eq!(harness.session.undo(), Ok(true));
    assert_eq!(harness.sources(c, VALUE), [a]);
}

#[test]
fn a_linked_input_s_end_moves_its_link_and_dropped_on_nothing_removes_it() {
    let (document, [a, b, c], merge, links) = numbers();
    let mut harness = Harness::wiring(document);
    // The first end of the Merge's layers, onto a number's input: the same link.
    harness.drag_to(harness.input_at(merge, LAYERS, 0), harness.row_of(c, VALUE));
    assert_eq!(
        harness.view.selecting.wiring().and_then(Wiring::detached),
        Some(links[0])
    );
    harness.release();
    assert_eq!(harness.sources(merge, LAYERS), [b]);
    assert_eq!(harness.sources(c, VALUE), [a]);
    let graph = harness.session.document().graph();
    assert_eq!(graph.links_into(SocketRef::new(c, VALUE)), [links[0]]);
    assert_eq!(harness.last_step().as_deref(), Some("Move Link"));
    // Dropped on nothing, it goes; the input keeps its own value.
    let steps = harness.steps().len();
    harness.drag_to(harness.input_at(c, VALUE, 0), harness.nowhere(3));
    harness.release();
    assert_eq!(harness.sources(c, VALUE), []);
    assert_eq!(harness.value(c, VALUE), Value::Float(0.0));
    assert_eq!(harness.steps().len(), steps + 1);
    assert_eq!(harness.last_step().as_deref(), Some("Remove Link"));
    assert_eq!(harness.session.undo(), Ok(true));
    let graph = harness.session.document().graph();
    assert_eq!(graph.links_into(SocketRef::new(c, VALUE)), [links[0]]);
}

#[test]
fn a_multi_input_takes_a_link_between_the_ends_around_the_pointer() {
    let (document, [a, b, c], merge, links) = numbers();
    let mut harness = Harness::wiring(document);
    // Between the two ends: second of three.
    let (first, second) = (
        harness.input_at(merge, LAYERS, 0),
        harness.input_at(merge, LAYERS, 1),
    );
    let between = Vec2::new(
        harness.row_of(merge, LAYERS).x,
        f32::midpoint(first.y, second.y),
    );
    harness.drag_to(harness.output_at(c, 0), between);
    harness.release();
    assert_eq!(harness.sources(merge, LAYERS), [a, c, b]);
    // Its first end below the last: the same link, last.
    let below = harness.input_at(merge, LAYERS, 2) + Vec2::new(0.0, 4.0);
    harness.drag_to(harness.input_at(merge, LAYERS, 0), below);
    harness.release();
    assert_eq!(harness.sources(merge, LAYERS), [c, b, a]);
    let graph = harness.session.document().graph();
    assert_eq!(graph.links_into(SocketRef::new(merge, LAYERS))[2], links[0]);
    assert_eq!(harness.last_step().as_deref(), Some("Move Link"));
    // Dropped back where it lies, across its row: nothing changes, no step.
    let steps = harness.steps().len();
    let last = harness.input_at(merge, LAYERS, 2);
    harness.drag_to(
        last,
        Vec2::new(harness.row_of(merge, LAYERS).x, last.y + 2.0),
    );
    harness.release();
    assert_eq!(harness.sources(merge, LAYERS), [c, b, a]);
    assert_eq!(harness.steps().len(), steps);
}

#[test]
fn escape_and_the_right_button_end_a_drag_with_nothing_changed() {
    let (document, [a, _, c], merge, _) = numbers();
    let mut harness = Harness::wiring(document);
    let steps = harness.steps().len();
    for is_escape in [true, false] {
        for from in [harness.output_at(a, 0), harness.input_at(merge, LAYERS, 0)] {
            harness.drag_to(from, harness.row_of(c, VALUE));
            assert!(harness.view.selecting.wiring().is_some());
            if is_escape {
                harness.press(Key::Escape);
            } else {
                harness.button(MouseButton::Right, true);
                harness.button(MouseButton::Right, false);
            }
            assert!(harness.view.selecting.wiring().is_none());
            assert!(!harness.view.context.is_open());
            harness.release();
            assert_eq!(harness.sources(c, VALUE), []);
            assert_eq!(harness.sources(merge, LAYERS).len(), 2);
        }
    }
    assert_eq!(harness.steps().len(), steps);
}

#[test]
fn the_node_a_link_leaves_far_out_and_another_editor_s_gesture_take_none() {
    let (document, [a, _, c], ..) = numbers();
    let mut harness = Harness::wiring(document);
    let steps = harness.steps().len();
    // Its own node's input: nothing to link.
    harness.drag_to(harness.output_at(a, 0), harness.row_of(a, VALUE));
    let wiring = harness.view.selecting.wiring().expect("a link dragged");
    assert_eq!(harness.screen(wiring.end()), harness.row_of(a, VALUE));
    harness.release();
    assert_eq!(harness.sources(a, VALUE), []);
    // Another editor's gesture: no link drawn.
    harness
        .session
        .begin(Owner(1), "Other")
        .expect("no gesture runs");
    harness.drag_to(harness.output_at(a, 0), harness.row_of(c, VALUE));
    assert!(harness.view.selecting.wiring().is_none());
    harness.release();
    harness.session.cancel(Owner(1));
    assert_eq!(harness.sources(c, VALUE), []);
    // Far out, where nodes are blocks: sockets take no press.
    harness.view.camera.zoom = 0.05;
    harness.frame();
    harness.drag_to(harness.output_at(a, 0), harness.row_of(c, VALUE));
    assert!(harness.view.selecting.wiring().is_none());
    harness.release();
    assert_eq!(harness.sources(c, VALUE), []);
    let named = harness.steps();
    assert!(
        named[steps..].iter().all(|step| step != "Add Link"),
        "{named:?}"
    );
}

#[test]
fn what_a_drag_holds_taken_away_or_a_gesture_at_the_drop_changes_nothing() {
    let (document, [a, _, c], merge, links) = numbers();
    let mut harness = Harness::wiring(document);
    let steps = harness.steps().len();
    // The link it moves unlinked meanwhile, as another editor would: the drag ends.
    harness.drag_to(harness.input_at(merge, LAYERS, 0), harness.row_of(c, VALUE));
    harness.edit(|document| {
        document.apply(Edit::Unlink(links[0])).expect("unlinked");
    });
    harness.move_to(harness.row_of(c, VALUE) + Vec2::new(4.0, 0.0));
    assert!(harness.view.selecting.wiring().is_none());
    harness.release();
    assert_eq!(harness.sources(c, VALUE), []);
    // The node it leaves removed meanwhile: the same.
    harness.drag_to(harness.output_at(a, 0), harness.row_of(c, VALUE));
    harness.edit(|document| {
        document.apply(Edit::RemoveNode(a)).expect("removed");
    });
    harness.move_to(harness.row_of(c, VALUE) + Vec2::new(4.0, 0.0));
    assert!(harness.view.selecting.wiring().is_none());
    harness.release();
    assert_eq!(harness.sources(c, VALUE), []);
    // Another editor's gesture begun before the drop: it waits, nothing linked.
    let b = harness.sources(merge, LAYERS)[0];
    harness.drag_to(harness.output_at(b, 0), harness.row_of(c, VALUE));
    harness
        .session
        .begin(Owner(1), "Other")
        .expect("no gesture runs");
    harness.release();
    assert!(harness.view.selecting.wiring().is_none());
    harness.session.cancel(Owner(1));
    assert_eq!(harness.sources(c, VALUE), []);
    // The other editors' edits only.
    let named = harness.steps();
    assert!(
        named[steps..].iter().all(|step| !step.ends_with(" Link")),
        "{named:?}"
    );
}

#[test]
fn a_node_over_another_hides_its_sockets_and_takes_the_drop() {
    // `c` over `b`, level with it and a little left: `b`'s input lies under `c`.
    let (mut document, [a, b, c], ..) = numbers();
    let over = Some(Point::new(200.0, -90.0));
    ops::place_nodes(&mut document, &[], &[(c, over)]).expect("placed");
    let mut harness = Harness::wiring(document);
    let hidden = harness.input_at(b, VALUE, 0);
    assert!(harness.on_screen(c).contains(hidden));
    let steps = harness.steps().len();
    harness.drag_to(hidden, harness.nowhere(0));
    assert!(harness.view.selecting.wiring().is_none());
    harness.release();
    // It reached `c`, the node on top (its number field there), and linked nothing.
    assert_eq!(harness.sources(b, VALUE), []);
    let named = harness.steps();
    assert!(
        named[steps..].iter().all(|step| !step.ends_with(" Link")),
        "{named:?}"
    );
    // Dropped where both lie: the one on top takes it.
    let both = harness.input_at(b, VALUE, 0) + Vec2::new(10.0, 0.0);
    harness.drag_to(harness.output_at(a, 0), both);
    harness.release();
    assert_eq!(harness.sources(c, VALUE), [a]);
    assert_eq!(harness.sources(b, VALUE), []);
}

#[test]
fn a_field_beside_a_socket_keeps_its_drags() {
    let (document, [_, _, c], ..) = numbers();
    let mut harness = Harness::wiring(document);
    let at = harness.rect_of(field(c, VALUE)).min + Vec2::new(2.0, 4.0);
    harness.drag_to(at, at + MOTION);
    assert!(harness.view.selecting.wiring().is_none());
    harness.release();
    let Value::Float(dragged) = harness.value(c, VALUE) else {
        panic!("a number");
    };
    assert!(dragged > 0.0, "{dragged}");
    assert_eq!(harness.sources(c, VALUE), []);
}

#[test]
fn steady_frames_of_a_link_dragged_allocate_nothing() {
    let (document, [a, _, c], merge, _) = numbers();
    let mut harness = Harness::wiring(document);
    for (from, to) in [
        (harness.output_at(a, 0), harness.nowhere(3)),
        (harness.output_at(c, 0), harness.row_of(merge, LAYERS)),
        (harness.input_at(merge, LAYERS, 1), harness.row_of(c, VALUE)),
    ] {
        harness.drag_to(from, to);
        for _ in 0..3 {
            harness.frame();
        }
        let (count, ()) = koebi_testkit::allocations(|| harness.frame());
        assert_eq!(
            count, 0,
            "a steady frame of a link dragged to {to:?} allocates"
        );
        harness.press(Key::Escape);
        harness.release();
    }
}

#[test]
fn the_node_graph_linking_golden() {
    // A link's end taken from the Merge and dragged over the canvas: drawn from its output over
    // the nodes, no longer where it lay.
    let (mut document, [a, b, c], merge, _) = numbers();
    let places = [
        (a, Point::new(0.0, 0.0)),
        (b, Point::new(180.0, -75.0)),
        (c, Point::new(180.0, 75.0)),
        (merge, Point::new(360.0, 0.0)),
    ];
    ops::place_nodes(
        &mut document,
        &[],
        &places.map(|(node, at)| (node, Some(at))),
    )
    .expect("placed");
    let mut harness = Harness::new(document);
    harness.view.is_showing_unused = true;
    harness.view.is_framed = false;
    harness.frame();
    let from = harness.input_at(merge, LAYERS, 1);
    harness.drag_to(from, from + Vec2::new(30.0, 60.0));
    assert!(harness.view.selecting.wiring().is_some());
    assert_golden(&mut harness, "node_graph_linking");
}
