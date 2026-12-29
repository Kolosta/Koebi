//! The Node Graph over a large graph (#405, #421): 200 nodes, among them uses of node groups,
//! live previews and Preview nodes, laid out without overlapping, frames that draw only what is
//! in sight whatever holds the input (a node dragged, a cut, a move, a menu), steady frames that
//! allocate nothing far out, up close, their pictures shown, and during a move, and the rows of
//! the performance baseline (`cargo xtask bench`, [`bench`]).

use std::time::Instant;

use koebi_core::input::{Key, MouseButton};
use koebi_core::{Extent, Rect, Vec2};
use koebi_doc::kinds::{float, path_object, preview, rectangle};
use koebi_doc::{Document, NodeId, Selection, SocketRef, ops};
use koebi_geom::{Point, Vector};
use koebi_render::{ImageId, Scene};
use koebi_tokens::component as c;

use super::super::select::to_graph;
use super::Harness;
use super::routed::MOTION;
use crate::bench::{FRAMES, WARM_UP, row};

/// How many nodes of each sort a large graph holds ([`graph_of`]).
#[derive(Clone, Copy, Debug)]
pub(super) struct Mix {
    /// Every node.
    count: usize,
    /// The numbers among them, each linked into a rectangle's corner radius.
    numbers: usize,
    /// The numbers among them grouped each alone: a use of a node group of its own in its place.
    grouped: usize,
    /// The objects among them showing their live previews.
    previewed: usize,
    /// The Preview nodes among them, each showing an object's layer.
    previews: usize,
}

/// The graph of [`large`] and of the baseline's rows of 200 nodes.
const TWO_HUNDRED: Mix = Mix {
    count: 200,
    numbers: 20,
    grouped: 5,
    previewed: 10,
    previews: 5,
};

/// Ten times as many of each: the far zooms' graph ([`super::far`]).
pub(super) const TWO_THOUSAND: Mix = Mix {
    count: 2_000,
    numbers: 200,
    grouped: 50,
    previewed: 100,
    previews: 50,
};

/// The nodes of [`large`].
const COUNT: usize = TWO_HUNDRED.count;
/// The editor's size: a window's.
pub(super) const SIZE: Vec2 = Vec2::new(1280.0, 720.0);

/// A document of [`TWO_HUNDRED`] nodes.
fn large() -> Document {
    graph_of(TWO_HUNDRED)
}

/// A document of `mix.count` nodes: rectangles on one page, each a path object with its
/// geometry and its fill, their layers merged by the page's stack, `mix.numbers` numbers linked
/// into the corner radius of as many rectangles, `mix.grouped` of them each in a node group of
/// its own, `mix.previewed` objects showing their live previews and `mix.previews` Preview nodes
/// each showing an object's layer.
pub(super) fn graph_of(mix: Mix) -> Document {
    let (mut document, page) = ops::new_document().expect("a document");
    let count = |document: &Document| document.graph().nodes().count();
    while count(&document) + 3 <= mix.count - mix.numbers - mix.previews {
        ops::add_shape(
            &mut document,
            page.stack,
            ops::Shape::Rectangle(Vector::new(40.0, 20.0)),
        )
        .expect("a shape");
    }
    let rectangles: Vec<NodeId> = (document.graph().nodes())
        .filter(|node| node.kind().id() == rectangle::KIND.id)
        .map(koebi_doc::Node::id)
        .collect();
    let mut numbers = Vec::with_capacity(mix.numbers);
    for &geometry in rectangles
        .iter()
        .cycle()
        .take(mix.count - mix.previews - count(&document))
    {
        let number = document.add_node(float::KIND).expect("a node");
        let radius = SocketRef::new(geometry, rectangle::CORNER_RADIUS.index());
        (document.link(SocketRef::new(number, 0), radius)).expect("a link");
        numbers.push(number);
    }
    for (index, &number) in numbers.iter().take(mix.grouped).enumerate() {
        let name = format!("Radius {index}");
        ops::group_nodes(&mut document, &[], &[number], &name).expect("a group");
    }
    let objects: Vec<NodeId> = (document.graph().nodes())
        .filter(|node| node.kind().id() == path_object::KIND.id)
        .map(koebi_doc::Node::id)
        .collect();
    // Spread over the objects, as the numbers are over the rectangles.
    let previewed: Vec<NodeId> = (objects.iter().copied())
        .step_by(objects.len() / mix.previewed)
        .take(mix.previewed)
        .collect();
    ops::show_previews(&mut document, &[], &previewed, true).expect("shown");
    for &object in objects
        .iter()
        .skip(1)
        .step_by(objects.len() / mix.previews)
        .take(mix.previews)
    {
        let shown = document.add_node(preview::KIND).expect("a node");
        let layer = document.graph().node(object);
        let layer = (layer.and_then(|node| node.kind().preview_output())).expect("a layer");
        let from = SocketRef::new(object, layer);
        let to = SocketRef::new(shown, preview::VALUE.index());
        ops::link_into(&mut document, &[], from, to, usize::MAX).expect("a link");
    }
    document.select(Selection::default(), "Deselect All");
    assert_eq!(count(&document), mix.count);
    assert_eq!(document.graph().groups().count(), mix.grouped);
    document.reset_history();
    document
}

/// The Node Graph of [`large`], framed, every node laid out.
fn harness() -> Harness {
    let harness = Harness::sized(large(), SIZE);
    assert_eq!(harness.view.shapes.wires().len(), harness.links());
    harness
}

impl Harness {
    /// How many nodes and links lie in sight in the editor, their sockets standing out of the
    /// nodes.
    fn in_sight(&self) -> (usize, usize) {
        let rect = self.graph_rect();
        let corners = (
            to_graph(&self.view, rect, rect.min),
            to_graph(&self.view, rect, rect.max),
        );
        let seen = Rect::from_min_max(corners.0.min(corners.1), corners.0.max(corners.1));
        let style = self.style();
        let overhang = style.socket_size * 0.5 + style.socket_border_width;
        let shapes = &self.view.shapes;
        let nodes = (self.session.document().graph().nodes())
            .filter_map(|node| shapes.rect(node.id()))
            .filter(|rect| rect.inset(-overhang).intersection(&seen).is_some())
            .count();
        let links = (shapes.wires().iter())
            .filter(|wire| wire.bounds.intersection(&seen).is_some())
            .count();
        (nodes, links)
    }

    /// The links of the document.
    fn links(&self) -> usize {
        self.session.document().graph().links().count()
    }

    /// A node lying wholly in sight, on screen.
    fn wholly_in_sight(&self) -> NodeId {
        let rect = self.graph_rect();
        (self.session.document().graph().nodes())
            .map(koebi_doc::Node::id)
            .find(|&node| {
                let on_screen = self.on_screen(node);
                rect.contains(on_screen.min) && rect.contains(on_screen.max)
            })
            .expect("a node in sight")
    }

    /// Up close on the live preview nearest the middle of the graph, where fields and labels
    /// show, the pictures of the previews in sight given and drawn.
    fn up_close_on_the_middle(&mut self) {
        let zoom = self.styles.zoom.readable_size / self.style().header_height * 1.5;
        let middle = self.view.shapes.bounds().expect("nodes").center();
        let shapes = &self.view.shapes;
        let center = (self.session.document().graph().nodes())
            .filter(|node| node.is_showing_preview)
            .filter_map(|node| Some(shapes.rect(node.id())?.center()))
            .min_by(|a, b| (*a - middle).length().total_cmp(&(*b - middle).length()))
            .expect("a live preview");
        self.view.camera.zoom = f64::from(zoom);
        self.view.camera.center = Point::new(f64::from(center.x), f64::from(center.y));
        self.frame();
        self.give();
        self.previews.pretend_drawn(ImageId::from_raw(7));
        self.frame();
    }

    /// Selects every node, then moves them with G by `motion`, pointer motion by pointer
    /// motion.
    fn move_everything(&mut self) {
        self.move_to(self.graph_rect().center());
        self.press_running(Key::A);
        assert_eq!(self.selection().nodes().len(), COUNT);
        self.press(Key::G);
        self.move_to(self.pointer + MOTION);
    }
}

#[test]
fn two_hundred_nodes_lie_apart() {
    let harness = harness();
    let graph = harness.session.document().graph();
    let rects: Vec<_> = (graph.nodes())
        .map(|node| harness.view.shapes.rect(node.id()).expect("laid out"))
        .collect();
    assert_eq!(rects.len(), COUNT);
    for (i, a) in rects.iter().enumerate() {
        for b in &rects[i + 1..] {
            assert!(a.intersection(b).is_none(), "{a:?} over {b:?}");
        }
    }
}

#[test]
fn two_hundred_nodes_are_framed_whole_however_tall_their_columns() {
    let harness = harness();
    let all = harness.view.shapes.bounds().expect("nodes");
    assert!(
        all.height() > 10.0 * all.width(),
        "a column far taller than wide: {all:?}"
    );
    assert_eq!(harness.in_sight(), (COUNT, harness.links()));
}

#[test]
fn a_frame_draws_the_nodes_and_links_in_sight_alone_whatever_holds_the_input() {
    let mut harness = harness();
    harness.up_close_on_the_middle();
    let screens = [
        "still",
        "a node dragged",
        "a cut",
        "every node moving",
        "the context menu",
    ];
    for screen in screens {
        match screen {
            "a node dragged" => {
                let from = harness.header(harness.wholly_in_sight());
                harness.drag_to(from, from + MOTION);
            }
            "a cut" => {
                harness.button(MouseButton::Left, false);
                let line = harness.down_at(harness.graph_rect().min.x + 8.0);
                harness.start_cut(&line);
            }
            "every node moving" => {
                harness.end_cut();
                harness.move_everything();
            }
            "the context menu" => {
                harness.press(Key::Escape);
                harness.right_click(harness.graph_rect().center());
                assert!(harness.view.context.is_open());
            }
            _ => {}
        }
        harness.view.shapes.take_drawn();
        harness.frame();
        let drawn = harness.view.shapes.take_drawn();
        let in_sight = harness.in_sight();
        assert_eq!(drawn, in_sight, "{screen}");
        assert!(in_sight.0 > 0 && in_sight.1 > 0, "{in_sight:?} {screen}");
        assert!(in_sight.0 < COUNT / 2, "{in_sight:?} {screen}");
    }
}

#[test]
fn steady_frames_of_two_hundred_nodes_allocate_nothing() {
    let mut harness = harness();
    for screen in ["framed", "up close", "during a move"] {
        match screen {
            "up close" => harness.up_close_on_the_middle(),
            "during a move" => harness.move_everything(),
            _ => {}
        }
        for _ in 0..3 {
            harness.frame();
        }
        if screen == "up close" {
            assert!(harness.scene.image_count() > 0, "previews in sight");
            // Given what the document gives each frame, as the window does: nothing more.
            let given = |harness: &mut Harness| {
                harness.frame();
                harness.give();
            };
            for _ in 0..3 {
                given(&mut harness);
            }
            let (count, ()) = koebi_testkit::allocations(|| given(&mut harness));
            assert_eq!(
                count, 0,
                "a steady frame up close, its previews given, allocates"
            );
        }
        let (count, ()) = koebi_testkit::allocations(|| harness.frame());
        assert_eq!(count, 0, "a steady frame of 200 nodes {screen} allocates");
    }
}

/// Measures the Node Graph over [`large`]: a steady frame framed and up close, the pictures of
/// the previews in sight shown, then given what the document gives as the window does each
/// frame, a frame while every node moves, and a frame laying every node out anew. Prints the
/// rows of the baseline, and returns the framed scene for its offscreen frame.
pub(crate) fn bench() -> (Scene, Extent) {
    let mut harness = harness();
    let measure = |harness: &mut Harness, name: &str, what: &str, each: fn(&mut Harness)| {
        for _ in 0..WARM_UP {
            each(harness);
        }
        let mut times = Vec::with_capacity(FRAMES);
        for _ in 0..FRAMES {
            let start = Instant::now();
            each(harness);
            times.push(start.elapsed());
        }
        row(name, what, &mut times, Some(&harness.scene));
    };
    measure(
        &mut harness,
        "Node Graph, 200 nodes",
        "CPU scene",
        Harness::frame,
    );
    let mut framed = harness.scene.clone();
    framed.set_clear_color(harness.design.get(c::WINDOW_BACKGROUND_COLOR_DEFAULT));
    // Another document each frame: every node measured and laid out again.
    measure(
        &mut harness,
        "Node Graph, 200 nodes laid out anew",
        "CPU scene",
        |harness| {
            harness.generation += 1;
            harness.frame();
        },
    );
    harness.up_close_on_the_middle();
    measure(
        &mut harness,
        "Node Graph, 200 nodes up close",
        "CPU scene",
        Harness::frame,
    );
    measure(
        &mut harness,
        "Node Graph, 200 nodes up close, previews given",
        "CPU scene",
        |harness| {
            harness.frame();
            harness.give();
        },
    );
    harness.move_everything();
    measure(
        &mut harness,
        "Node Graph, 200 nodes moved",
        "CPU scene",
        |harness| {
            // Back and forth, a frame each.
            let motion = if harness.pointer.x > harness.graph_rect().center().x {
                -MOTION
            } else {
                MOTION
            };
            harness.move_to(harness.pointer + motion);
        },
    );
    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "a window's size"
    )]
    let extent = Extent::new(SIZE.x as u32, SIZE.y as u32);
    (framed, extent)
}
