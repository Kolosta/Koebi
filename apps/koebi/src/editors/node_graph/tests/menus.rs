//! The Node Graph's context menu (#405): the right button opens the Node menu while nodes are
//! selected, the Node Graph menu while none is, and the Link menu on a link beside the nodes,
//! at any zoom; what each chooses, through the keys or a click over a node, as its key would or
//! as the editor's own; what opens none (Ctrl, which cuts links instead, the right button
//! ending a box); a link under a node or gone; Escape; steady frames; its look.

use std::time::Duration;

use koebi_core::Vec2;
use koebi_core::input::{Key, Modifiers, MouseButton};

use koebi_doc::kinds::float;
use koebi_doc::{LinkId, ops};
use koebi_geom::Point;

use super::super::framing;
use super::{Harness, document};
use crate::editors::golden::assert_golden;
use crate::operations::{self, Outcome};

/// The Node menu's *Select All*.
const NODE_SELECT_ALL: usize = 1;
/// Its *Deselect All*.
const NODE_DESELECT_ALL: usize = 2;
/// Its *Toggle Hidden Sockets*.
const NODE_HIDDEN_SOCKETS: usize = 6;
/// The Node Graph menu's *Frame All*.
const GRAPH_FRAME_ALL: usize = 6;
/// Its switch hiding every node's unused sockets.
const GRAPH_HIDE_ALL: usize = 7;
/// The Link menu's *Remove Link*.
pub(super) const LINK_REMOVE: usize = 1;

impl Harness {
    /// Clicks at `at` with the right button, through the keymap.
    pub(super) fn right_click(&mut self, at: Vec2) {
        self.move_to(at);
        self.button(MouseButton::Right, true);
        self.button(MouseButton::Right, false);
    }

    /// Chooses item `item` of the open context menu with the keys, then runs the operation it
    /// chose as the window does and draws a frame. Returns what it said.
    #[track_caller]
    pub(super) fn choose(&mut self, item: usize) -> Vec<Outcome> {
        for _ in 0..16 {
            if self.view.context.highlighted() == Some(item) {
                break;
            }
            self.press(Key::Down);
        }
        assert_eq!(self.view.context.highlighted(), Some(item));
        self.press(Key::Enter);
        if item == GRAPH_HIDE_ALL && self.view.context.is_open() {
            // An option leaves its menu open.
            self.press(Key::Escape);
        }
        self.run_chosen()
    }

    /// Runs the operation the menu, closed this frame, chose as the window does, then draws a
    /// frame. Returns what it said.
    #[track_caller]
    fn run_chosen(&mut self) -> Vec<Outcome> {
        assert!(!self.view.context.is_open());
        let operation = self.chosen.and_then(operations::find);
        let said = operation
            .filter(|operation| operation.poll(&self.session))
            .map(|operation| operation.run(&mut self.session));
        self.frame();
        said.into_iter().collect()
    }

    /// The middle of the curve of `link`, on screen.
    #[track_caller]
    pub(super) fn on_link(&self, link: LinkId) -> Vec2 {
        let wires = self.view.shapes.wires();
        let wire = wires
            .iter()
            .find(|wire| wire.link == link)
            .expect("laid out");
        let [a, b, c, d] = wire.curve;
        self.screen((a + b * 3.0 + c * 3.0 + d) * 0.125)
    }
}

#[test]
fn the_node_menu_runs_its_operations_on_the_selected_nodes() {
    let (document, rectangle, number, _) = document();
    let mut harness = Harness::wiring(document);
    harness.click_on(harness.header(rectangle));
    let steps = harness.steps().len();
    harness.right_click(harness.nowhere(3));
    assert!(harness.view.context.is_open());
    assert_eq!(harness.choose(NODE_HIDDEN_SOCKETS), [Outcome::Done(None)]);
    let graph = harness.session.document().graph();
    assert!(graph.node(rectangle).expect("a node").is_hiding_unused);
    assert_eq!(harness.steps().len(), steps + 1);
    // Every node, then none: the Node Graph menu once none is selected.
    harness.right_click(harness.nowhere(3));
    assert_eq!(harness.choose(NODE_SELECT_ALL), [Outcome::Done(None)]);
    let count = harness.session.document().graph().nodes().count();
    assert_eq!(harness.selection().nodes().len(), count);
    assert!(harness.selection().contains_node(number));
    harness.right_click(harness.nowhere(3));
    assert_eq!(harness.choose(NODE_DESELECT_ALL), [Outcome::Done(None)]);
    assert_eq!(harness.selection().nodes(), []);
    harness.right_click(harness.nowhere(3));
    assert_eq!(harness.choose(GRAPH_HIDE_ALL), []);
}

#[test]
fn the_graph_menu_hides_every_node_s_sockets_and_frames_them_without_editing_the_document() {
    let (document, ..) = document();
    let mut harness = Harness::wiring(document);
    let (steps, revision) = (harness.steps(), harness.session.document().revision());
    harness.right_click(harness.nowhere(0));
    assert_eq!(harness.choose(GRAPH_HIDE_ALL), []);
    assert!(harness.view.is_hiding_unused);
    harness.right_click(harness.nowhere(0));
    assert_eq!(harness.choose(GRAPH_HIDE_ALL), []);
    assert!(!harness.view.is_hiding_unused);
    // Far away, then every node framed again, eased.
    let framed = framing(harness.graph_rect(), &harness.view.shapes).expect("nodes");
    harness.view.camera.center.x += 5_000.0;
    harness.frame();
    harness.right_click(harness.nowhere(0));
    assert_eq!(harness.choose(GRAPH_FRAME_ALL), []);
    harness.later(Duration::from_secs(2));
    harness.later(Duration::from_secs(2));
    assert_eq!(harness.view.camera, framed);
    assert_eq!(harness.steps(), steps);
    assert_eq!(harness.session.document().revision(), revision);
}

#[test]
fn the_link_menu_removes_the_link_under_the_pointer_in_one_step() {
    let (document, _, _, link) = document();
    let mut harness = Harness::wiring(document);
    let middle = harness.on_link(link);
    assert_eq!(harness.node_under(middle), None);
    harness.right_click(middle);
    assert!(harness.view.context.is_open());
    assert_eq!(harness.choose(LINK_REMOVE), []);
    let graph = harness.session.document().graph();
    assert!(graph.link_of(link).is_none());
    assert_eq!(harness.last_step().as_deref(), Some("Remove Link"));
    assert_eq!(harness.session.undo(), Ok(true));
    assert!(harness.session.document().graph().link_of(link).is_some());
}

#[test]
fn a_click_on_an_item_over_a_node_chooses_it_and_leaves_the_node_alone() {
    let (document, rectangle, number, _) = document();
    let mut harness = Harness::wiring(document);
    harness.click_on(harness.header(rectangle));
    // Up close on the number, the menu opened over it.
    harness.view.camera.center = harness.graph(harness.on_screen(number).center());
    harness.view.camera.zoom = 3.0;
    harness.frame();
    harness.right_click(harness.on_screen(number).min + Vec2::new(4.0, 4.0));
    let menu = harness.view.context.rect().expect("an open menu");
    let over = (menu.intersection(&harness.on_screen(number))).expect("a menu over the number");
    let mut at = Vec2::new(over.center().x, menu.min.y);
    while harness.view.context.highlighted() != Some(NODE_HIDDEN_SOCKETS) {
        assert!(at.y < menu.max.y, "no item under the pointer");
        at.y += 2.0;
        harness.move_to(at);
    }
    assert_eq!(harness.node_under(at), Some(number));
    harness.button(MouseButton::Left, true);
    assert_eq!(harness.run_chosen(), [Outcome::Done(None)]);
    // The menu gone, the press still down drags nothing there.
    harness.move_to(at + Vec2::new(30.0, 0.0));
    harness.button(MouseButton::Left, false);
    assert_eq!(harness.selection().nodes(), [rectangle]);
    let graph = harness.session.document().graph();
    assert!(graph.node(rectangle).expect("a node").is_hiding_unused);
    assert!(!graph.node(number).expect("a node").is_hiding_unused);
}

#[test]
fn the_link_menu_opens_beside_the_link_at_any_zoom() {
    let (document, _, _, link) = document();
    let mut harness = Harness::wiring(document);
    let middle = harness.graph(harness.on_link(link));
    for zoom in [0.5, 1.5] {
        harness.view.camera.zoom = zoom;
        harness.view.camera.center = middle;
        harness.frame();
        // A few pixels off the curve.
        harness.right_click(harness.on_link(link) + Vec2::new(0.0, 3.0));
        assert_eq!(harness.choose(LINK_REMOVE), [], "at {zoom}");
        let graph = harness.session.document().graph();
        assert!(graph.link_of(link).is_none(), "at {zoom}");
        assert_eq!(harness.session.undo(), Ok(true));
        harness.frame();
    }
}

#[test]
fn a_link_under_a_node_opens_the_node_graph_menu() {
    let (mut document, rectangle, number, link) = document();
    let other = document.add_node(float::KIND).expect("a node");
    let mut harness = Harness::wiring(document);
    // Every node kept where it lies, the other over the middle of the link.
    let middle = harness.graph(harness.on_link(link));
    let places = [
        (rectangle, Some(harness.laid(rectangle))),
        (number, Some(harness.laid(number))),
        (other, Some(Point::new(middle.x - 10.0, middle.y - 10.0))),
    ];
    harness.edit(|document| {
        ops::place_nodes(document, &[], &places).expect("nodes");
    });
    harness.frame();
    let middle = harness.on_link(link);
    assert_eq!(harness.node_under(middle), Some(other));
    harness.right_click(middle);
    assert_eq!(harness.choose(GRAPH_HIDE_ALL), []);
    assert!(harness.view.is_hiding_unused);
    assert!(harness.session.document().graph().link_of(link).is_some());
}

#[test]
fn a_link_gone_while_its_menu_is_open_removes_nothing() {
    let (document, _, _, link) = document();
    let mut harness = Harness::wiring(document);
    harness.right_click(harness.on_link(link));
    harness.edit(|document| {
        ops::remove_links(document, &[], &[link]).expect("a link");
    });
    harness.frame();
    assert!(harness.view.context.is_open());
    let steps = harness.steps();
    for _ in 0..4 {
        harness.press(Key::Down);
        assert_ne!(harness.view.context.highlighted(), Some(LINK_REMOVE));
    }
    harness.press(Key::Enter);
    harness.press(Key::Escape);
    assert!(!harness.view.context.is_open());
    assert_eq!(harness.steps(), steps);
}

#[test]
fn the_right_button_ending_a_box_opens_no_menu() {
    let (document, ..) = document();
    let mut harness = Harness::wiring(document);
    let before = harness.selection().clone();
    harness.drag_to(harness.nowhere(0), harness.nowhere(3));
    assert!(harness.view.selecting.selection_box().is_some());
    harness.button(MouseButton::Right, true);
    harness.button(MouseButton::Right, false);
    assert_eq!(harness.view.selecting.selection_box(), None);
    assert!(!harness.view.context.is_open());
    harness.button(MouseButton::Left, false);
    assert_eq!(harness.selection(), &before);
}

#[test]
fn ctrl_opens_no_menu_and_escape_closes_it_choosing_nothing() {
    let (document, ..) = document();
    let mut harness = Harness::wiring(document);
    harness.hold(Modifiers::LEFT_CTRL);
    harness.right_click(harness.nowhere(0));
    harness.hold(Modifiers::NONE);
    assert!(!harness.view.context.is_open());
    let steps = harness.steps();
    harness.right_click(harness.nowhere(0));
    assert!(harness.view.context.is_open());
    harness.press(Key::Escape);
    assert!(!harness.view.context.is_open());
    assert_eq!(harness.chosen, None);
    assert_eq!(harness.steps(), steps);
    assert!(!harness.view.is_hiding_unused);
}

#[test]
fn steady_frames_with_the_menu_open_allocate_nothing() {
    let (document, rectangle, ..) = document();
    let mut harness = Harness::wiring(document);
    harness.click_on(harness.header(rectangle));
    harness.right_click(harness.nowhere(3));
    for _ in 0..3 {
        harness.frame();
    }
    let (count, ()) = koebi_testkit::allocations(|| harness.frame());
    assert_eq!(
        count, 0,
        "a steady frame with the context menu open allocates"
    );
}

#[test]
fn the_node_graph_menu_golden() {
    // The Node Graph menu, no node selected, opened near the top left: Add and its submenu's
    // arrow, Select All, Arrange dimmed (no node has a place), Frame All and the switch, off,
    // each group between lines. The Node menu, with every operation, is taller than the image.
    let (document, ..) = document();
    let mut harness = Harness::new(document);
    harness.right_click(harness.nowhere(0));
    // The menu as it settles once it has opened.
    harness.later(Duration::from_secs(1));
    harness.later(Duration::from_secs(1));
    assert!(harness.view.context.is_open());
    assert_golden(&mut harness, "node_graph_menu");
}
