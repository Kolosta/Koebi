//! The Node Graph over a large graph (#405): 200 nodes laid out without overlapping, frames
//! that draw only what is in sight whatever holds the input (a node dragged, a cut, a move, a
//! menu), steady frames that allocate nothing far out, up close and during a move, and the rows
//! of the performance baseline (`cargo xtask bench`, [`bench`]).

use std::time::Instant;

use koebi_core::input::{Key, MouseButton};
use koebi_core::{Extent, Rect, Vec2};
use koebi_doc::kinds::{float, rectangle};
use koebi_doc::{Document, NodeId, SocketRef, ops};
use koebi_geom::{Point, Vector};
use koebi_render::Scene;
use koebi_tokens::component as c;

use super::super::select::to_graph;
use super::Harness;
use super::routed::MOTION;
use crate::bench::{FRAMES, WARM_UP, row};

/// The nodes of [`large`].
const COUNT: usize = 200;
/// The numbers among them, each linked into a rectangle's corner radius.
const NUMBERS: usize = 20;
/// The editor's size: a window's.
const SIZE: Vec2 = Vec2::new(1280.0, 720.0);

/// A document of [`COUNT`] nodes: rectangles on one page, each a path object with its
/// geometry and its fill, their layers merged by the page's stack, and [`NUMBERS`] numbers
/// linked into the corner radius of as many rectangles.
fn large() -> Document {
    let (mut document, page) = ops::new_document().expect("a document");
    let count = |document: &Document| document.graph().nodes().count();
    while count(&document) + 3 <= COUNT - NUMBERS {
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
    for &geometry in rectangles.iter().cycle().take(COUNT - count(&document)) {
        let number = document.add_node(float::KIND).expect("a node");
        let radius = SocketRef::new(geometry, rectangle::CORNER_RADIUS.index());
        (document.link(SocketRef::new(number, 0), radius)).expect("a link");
    }
    assert_eq!(count(&document), COUNT);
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

    /// Up close on the middle of the graph, where fields and labels show.
    fn up_close_on_the_middle(&mut self) {
        let zoom = self.styles.zoom.readable_size / self.style().header_height * 1.5;
        let center = self.view.shapes.bounds().expect("nodes").center();
        self.view.camera.zoom = f64::from(zoom);
        self.view.camera.center = Point::new(f64::from(center.x), f64::from(center.y));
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
        let (count, ()) = koebi_testkit::allocations(|| harness.frame());
        assert_eq!(count, 0, "a steady frame of 200 nodes {screen} allocates");
    }
}

/// Measures the Node Graph over [`large`]: a steady frame framed and up close, a frame while
/// every node moves, and a frame laying every node out anew. Prints the rows of the baseline,
/// and returns the framed scene for its offscreen frame.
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
