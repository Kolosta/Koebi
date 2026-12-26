//! The Node Graph's Add menu (#421): Shift+A, or the Node Graph menu's *Add*, opens it where
//! the pointer is; a kind chosen in its section or found by its name lands under the pointer
//! and follows it until a click, one step; Escape and the right button remove it; the node is
//! selected alone, its object too in Object mode; another editor's gesture adds nothing;
//! steady frames; its look.

use std::time::Duration;

use koebi_core::Vec2;
use koebi_core::input::{Key, Modifiers, MouseButton};
use koebi_doc::kinds::{boolean, float, path_object};
use koebi_doc::session::Owner;
use koebi_doc::{Mode, Node, NodeId};
use koebi_geom::Point;

use super::routed::MOTION;
use super::{Harness, document};
use crate::editors::golden::assert_golden;

/// The Node Graph menu's *Add*.
const GRAPH_ADD: usize = 1;
/// The Add menu's *Modifiers*.
const MODIFIERS: usize = 2;
/// *Boolean* among the modifiers.
const MODIFIERS_BOOLEAN: usize = 1;

impl Harness {
    /// Opens the Add menu at `at` with Shift+A, through the keymap.
    fn shift_a(&mut self, at: Vec2) {
        self.move_to(at);
        self.hold(Modifiers::LEFT_SHIFT);
        self.press(Key::A);
        self.hold(Modifiers::NONE);
    }

    /// Types `text` into the open Add menu's search field, then draws the frame that lists what
    /// it finds.
    fn search(&mut self, text: &str) {
        self.input.typed(text);
        self.frame();
        self.frame();
    }

    /// Every node of the document, in id order.
    fn nodes(&self) -> Vec<NodeId> {
        let graph = self.session.document().graph();
        graph.nodes().map(Node::id).collect()
    }

    /// The nodes of the document that `before` did not hold.
    fn added(&self, before: &[NodeId]) -> Vec<NodeId> {
        let nodes = self.nodes().into_iter();
        nodes.filter(|node| !before.contains(node)).collect()
    }

    /// Where the pointer lies over a node just added: the middle of its header, as wide as the
    /// narrowest node.
    fn grip(&self, pointer: Vec2) -> Point {
        let at = self.graph(pointer);
        let style = self.style();
        Point::new(
            at.x - f64::from(style.min_width * 0.5),
            at.y - f64::from(style.header_height * 0.5),
        )
    }
}

/// Whether `a` and `b` lie within a thousandth of a unit.
#[track_caller]
fn assert_near(a: Option<Point>, b: Point) {
    let a = a.expect("placed");
    assert!(
        (a.x - b.x).abs() < 1e-3 && (a.y - b.y).abs() < 1e-3,
        "{a:?} != {b:?}"
    );
}

#[test]
fn a_kind_found_by_its_name_lands_under_the_pointer_and_follows_it_until_a_click() {
    let (document, rectangle, ..) = document();
    let mut harness = Harness::wiring(document);
    harness.click_on(harness.header(rectangle));
    let (before, steps) = (harness.nodes(), harness.steps());
    let start = harness.nowhere(0) + Vec2::new(40.0, 30.0);
    harness.shift_a(start);
    assert!(harness.view.adding.is_open());
    // Typed at once: the Values section's title, then the number.
    harness.search(float::KIND.name);
    assert_eq!(harness.view.adding.menu().highlighted(), Some(1));
    harness.press(Key::Enter);
    assert!(!harness.view.adding.is_open());
    let [added] = harness.added(&before)[..] else {
        panic!("one node added");
    };
    assert_eq!(
        harness
            .session
            .document()
            .graph()
            .node(added)
            .map(|node| node.kind().id()),
        Some(float::KIND.id)
    );
    // Selected alone and active, under the pointer.
    assert_eq!(harness.selection().nodes(), [added]);
    assert_eq!(harness.selection().active_node(), Some(added));
    assert_near(harness.placed(added), harness.grip(start));
    // It follows the pointer, until a click puts it down: one step.
    harness.move_to(start + MOTION);
    let motion = harness.graph_motion(MOTION);
    let grip = harness.grip(start);
    assert_near(
        harness.placed(added),
        Point::new(grip.x + motion.x, grip.y + motion.y),
    );
    assert!(harness.view.selecting.is_dragging());
    harness.button(MouseButton::Left, true);
    harness.button(MouseButton::Left, false);
    assert!(!harness.view.selecting.is_dragging());
    assert_eq!(harness.session.owner(), None);
    assert_eq!(harness.steps()[steps.len()..], ["Add Node"]);
    // Undone, it goes, and the selection comes back.
    assert_eq!(harness.session.undo(), Ok(true));
    harness.frame();
    assert_eq!(harness.nodes(), before);
    assert_eq!(harness.selection().nodes(), [rectangle]);
}

#[test]
fn escape_or_the_right_button_removes_the_node_being_added() {
    let (document, ..) = document();
    let mut harness = Harness::wiring(document);
    let (before, steps) = (harness.nodes(), harness.steps());
    for is_escape in [true, false] {
        harness.shift_a(harness.nowhere(3) - Vec2::new(60.0, 40.0));
        harness.search(float::KIND.name);
        harness.press(Key::Enter);
        assert_eq!(harness.added(&before).len(), 1);
        harness.move_to(harness.pointer + MOTION);
        if is_escape {
            harness.press(Key::Escape);
        } else {
            harness.button(MouseButton::Right, true);
            harness.button(MouseButton::Right, false);
        }
        assert!(!harness.view.selecting.is_dragging());
        // The right button ends the adding, and opens no menu.
        assert!(!harness.view.context.is_open());
        assert_eq!(harness.nodes(), before);
        assert_eq!(harness.steps(), steps);
        assert_eq!(harness.session.owner(), None);
    }
}

#[test]
fn a_kind_chosen_in_its_section_from_the_node_graph_menu_is_added() {
    let (document, ..) = document();
    let mut harness = Harness::wiring(document);
    let (before, steps) = (harness.nodes(), harness.steps());
    harness.right_click(harness.nowhere(0) + Vec2::new(20.0, 20.0));
    assert!(harness.view.context.is_open());
    // Add ▸ Modifiers ▸ Boolean, with the keys.
    while harness.view.context.highlighted() != Some(GRAPH_ADD) {
        harness.press(Key::Down);
    }
    harness.press(Key::Right);
    for _ in 0..MODIFIERS {
        harness.press(Key::Down);
    }
    harness.press(Key::Right);
    for _ in 0..MODIFIERS_BOOLEAN {
        harness.press(Key::Down);
    }
    harness.press(Key::Enter);
    assert!(!harness.view.context.is_open());
    let [added] = harness.added(&before)[..] else {
        panic!("one node added");
    };
    let graph = harness.session.document().graph();
    assert_eq!(
        graph.node(added).map(|node| node.kind().id()),
        Some(boolean::KIND.id)
    );
    harness.click_on(harness.pointer);
    assert_eq!(harness.steps()[steps.len()..], ["Add Node"]);
}

#[test]
fn shift_a_opens_the_sections_and_a_node_of_an_object_selects_its_object_in_object_mode() {
    let (document, rectangle, ..) = document();
    let mut harness = Harness::wiring(document);
    assert_eq!(harness.session.mode(), Mode::Object);
    harness.click_on(harness.header(rectangle));
    assert_eq!(
        harness.session.document().selection().objects(),
        [rectangle]
    );
    let (before, steps) = (harness.nodes(), harness.steps());
    harness.shift_a(harness.nowhere(2) + Vec2::new(30.0, -60.0));
    // The sections first, Objects highlighted; Enter opens it, Path Object first.
    assert_eq!(harness.view.adding.menu().highlighted(), Some(0));
    harness.press(Key::Enter);
    assert_eq!(harness.view.adding.menu().depth(), 2);
    harness.frame();
    harness.press(Key::Enter);
    let [added] = harness.added(&before)[..] else {
        panic!("one node added");
    };
    let graph = harness.session.document().graph();
    assert_eq!(
        graph.node(added).map(|node| node.kind().id()),
        Some(path_object::KIND.id)
    );
    assert_eq!(harness.selection().nodes(), [added]);
    assert_eq!(harness.session.document().selection().objects(), [added]);
    harness.press(Key::Enter);
    assert_eq!(harness.steps()[steps.len()..], ["Add Node"]);
}

#[test]
fn another_editors_gesture_dims_every_kind_and_adds_nothing() {
    let (document, ..) = document();
    let mut harness = Harness::wiring(document);
    let before = harness.nodes();
    harness.session.begin(Owner(99), "Elsewhere").unwrap();
    harness.shift_a(harness.nowhere(0) + Vec2::new(20.0, 20.0));
    assert!(harness.view.adding.is_open());
    harness.search(float::KIND.name);
    // Nothing can be chosen: Enter closes nothing and adds nothing.
    harness.press(Key::Enter);
    assert_eq!(harness.nodes(), before);
    harness.press(Key::Escape);
    assert!(!harness.view.adding.is_open());
    harness.session.cancel(Owner(99));
    assert_eq!(harness.nodes(), before);
}

#[test]
fn nothing_found_says_so_and_escape_closes_the_menu() {
    let (document, ..) = document();
    let mut harness = Harness::wiring(document);
    let (before, steps) = (harness.nodes(), harness.steps());
    harness.shift_a(harness.nowhere(0) + Vec2::new(20.0, 20.0));
    harness.search("qqqq");
    assert!(harness.view.adding.is_open());
    harness.press(Key::Enter);
    assert_eq!(harness.nodes(), before);
    harness.press(Key::Escape);
    assert!(!harness.view.adding.is_open());
    assert_eq!(harness.nodes(), before);
    assert_eq!(harness.steps(), steps);
}

#[test]
fn steady_frames_with_the_add_menu_open_or_a_node_being_added_allocate_nothing() {
    let (document, ..) = document();
    let mut harness = Harness::wiring(document);
    let at = harness.nowhere(0) + Vec2::new(20.0, 20.0);
    harness.shift_a(at);
    harness.press(Key::Enter);
    for _ in 0..3 {
        harness.frame();
    }
    let (count, ()) = koebi_testkit::allocations(|| harness.frame());
    assert_eq!(count, 0, "a steady frame with the Add menu open allocates");
    harness.press(Key::Escape);
    harness.shift_a(at);
    harness.search(float::KIND.name);
    for _ in 0..3 {
        harness.frame();
    }
    let (count, ()) = koebi_testkit::allocations(|| harness.frame());
    assert_eq!(count, 0, "a steady frame of a search allocates");
    harness.press(Key::Enter);
    harness.move_to(harness.pointer + MOTION);
    for _ in 0..3 {
        harness.frame();
    }
    let (count, ()) = koebi_testkit::allocations(|| harness.frame());
    assert_eq!(count, 0, "a steady frame of a node being added allocates");
}

#[test]
fn the_node_graph_add_menu_golden() {
    // The sections, the Modifiers' submenu open beside them.
    let (document, ..) = document();
    let mut harness = Harness::new(document);
    harness.shift_a(harness.nowhere(0));
    for _ in 0..MODIFIERS {
        harness.press(Key::Down);
    }
    harness.press(Key::Enter);
    harness.later(Duration::from_secs(1));
    harness.later(Duration::from_secs(1));
    assert!(harness.view.adding.is_open());
    assert_golden(&mut harness, "node_graph_add_menu");
}
