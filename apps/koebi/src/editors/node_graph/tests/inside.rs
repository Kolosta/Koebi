//! Editing inside a node group (ADR 0036), through the application's keymap: in the graph a
//! Node Graph entered, links are drawn, moved, removed and cut, nodes move by a drag and with
//! G, a number is typed into a field, a Float comes from the Add menu, where objects are
//! dimmed, and the Link menu removes a link; the document's top graph stays as it was.

use koebi_core::Vec2;
use koebi_core::input::{Key, Modifiers, MouseButton};
use koebi_doc::kinds::{float, merge, path_object};
use koebi_doc::{Document, GroupId, Interface, KindRef, LinkId, NodeId, SocketRef, Value, ops};
use koebi_geom::Point;

use super::Harness;
use super::edit::field;
use super::linking::{LAYERS, VALUE};
use super::menus::LINK_REMOVE;
use super::routed::{MOTION, assert_near};

/// The nodes of [`super::linking::numbers`] inside a node group, placed as they are there: three
/// numbers, `a` left, `b` and `c` right of it one above the other, and a Merge `a` and `b` are
/// linked into; the top graph holds one use of the group.
struct Inside {
    document: Document,
    /// The use, the top graph's only node.
    user: NodeId,
    group: GroupId,
    numbers: [NodeId; 3],
    merge: NodeId,
    links: [LinkId; 2],
}

/// A node of `kind` added to the graph of `group`.
fn add(document: &mut Document, group: GroupId, kind: &'static koebi_doc::NodeKind) -> NodeId {
    (document.add_node_in(&[group], KindRef::Static(kind))).expect("a node")
}

/// [`Inside`]'s document. The group's input and output lie apart, below the numbers.
fn numbers_inside() -> Inside {
    let mut document = Document::new();
    let group = (document.add_group("Numbers", Interface::default())).expect("a group");
    let [a, b, c] = [(); 3].map(|()| add(&mut document, group, float::KIND));
    let merge = add(&mut document, group, merge::KIND);
    let graph = document.graph_at(&[group]).expect("its graph");
    let ends: Vec<NodeId> = (graph.nodes())
        .filter(|node| {
            matches!(
                node.kind(),
                KindRef::GroupInput(_) | KindRef::GroupOutput(_)
            )
        })
        .map(koebi_doc::Node::id)
        .collect();
    let mut places = vec![
        (a, Some(Point::new(0.0, 0.0))),
        (b, Some(Point::new(240.0, -90.0))),
        (c, Some(Point::new(240.0, 90.0))),
        (merge, Some(Point::new(480.0, 0.0))),
    ];
    for (index, end) in (0..).zip(ends) {
        places.push((end, Some(Point::new(480.0 * f64::from(index), 260.0))));
    }
    ops::place_nodes(&mut document, &[group], &places).expect("placed");
    let links = [a, b].map(|node| {
        let layers = SocketRef::new(merge, LAYERS);
        let from = SocketRef::new(node, 0);
        ops::link_into(&mut document, &[group], from, layers, usize::MAX).expect("a link")
    });
    let user = document.use_group(group).expect("a use");
    Inside {
        document,
        user,
        group,
        numbers: [a, b, c],
        merge,
        links,
    }
}

impl Harness {
    /// A Node Graph of `document` showing every socket, inside the group `user` uses, entered
    /// with Tab.
    #[track_caller]
    pub(super) fn entered(document: Document, user: NodeId) -> Self {
        let mut harness = Self::wiring(document);
        harness.click_on(harness.header(user));
        harness.tab(Modifiers::NONE);
        assert_eq!(harness.view.trail.len(), 1, "inside the group");
        harness
    }

    /// Whether the top graph still holds the use `user` alone, without links.
    #[track_caller]
    fn assert_top_alone(&self, user: NodeId) {
        let graph = self.session.document().graph();
        assert_eq!(graph.node_count(), 1);
        assert!(graph.node(user).is_some());
        assert_eq!(graph.links().count(), 0);
    }
}

#[test]
fn links_are_drawn_moved_removed_and_cut_inside_a_group() {
    let Inside {
        document,
        user,
        numbers: [a, b, c],
        merge,
        links,
        ..
    } = numbers_inside();
    let mut harness = Harness::entered(document, user);
    // A drag from an output to an input's row links them there, in one step.
    harness.drag_to(harness.output_at(a, 0), harness.row_of(c, VALUE));
    harness.release();
    assert_eq!(harness.sources(c, VALUE), [a]);
    assert_eq!(harness.last_step().as_deref(), Some("Add Link"));
    // The Merge's first end, onto b's input: the same link, moved.
    harness.drag_to(harness.input_at(merge, LAYERS, 0), harness.row_of(b, VALUE));
    harness.release();
    assert_eq!(harness.sources(b, VALUE), [a]);
    let into_b = harness.shown_graph().links_into(SocketRef::new(b, VALUE));
    assert_eq!(into_b, [links[0]]);
    assert_eq!(harness.sources(merge, LAYERS), [b]);
    assert_eq!(harness.last_step().as_deref(), Some("Move Link"));
    // Dropped on nothing, c's link goes.
    harness.drag_to(harness.input_at(c, VALUE, 0), harness.nowhere(3));
    harness.release();
    assert_eq!(harness.sources(c, VALUE), []);
    assert_eq!(harness.last_step().as_deref(), Some("Remove Link"));
    // A line between b and the Merge cuts b's link into it.
    let line = harness.down_at(harness.between(b, merge));
    harness.cut_through(&line);
    assert_eq!(harness.sources(merge, LAYERS), []);
    assert_eq!(harness.sources(b, VALUE), [a]);
    assert_eq!(harness.last_step().as_deref(), Some("Cut Links"));
    harness.assert_top_alone(user);
}

#[test]
fn nodes_move_inside_a_group_by_a_drag_and_with_g() {
    let Inside {
        document,
        user,
        numbers: [_, b, _],
        ..
    } = numbers_inside();
    let mut harness = Harness::entered(document, user);
    let began = harness.placed(b).expect("placed");
    let from = harness.header(b);
    harness.drag_to(from, from + MOTION);
    harness.release();
    let motion = harness.graph_motion(MOTION);
    let moved = Point::new(began.x + motion.x, began.y + motion.y);
    assert_near(harness.placed(b), moved);
    assert_eq!(harness.selection().nodes(), [b]);
    assert_eq!(harness.last_step().as_deref(), Some("Move Nodes"));
    // G moves it with the pointer until a click.
    let start = harness.header(b);
    harness.move_to(start);
    harness.press(Key::G);
    assert!(harness.view.selecting.is_dragging());
    harness.move_to(start + MOTION);
    harness.button(MouseButton::Left, true);
    harness.button(MouseButton::Left, false);
    assert!(!harness.view.selecting.is_dragging());
    let again = Point::new(moved.x + motion.x, moved.y + motion.y);
    assert_near(harness.placed(b), again);
    assert_eq!(
        harness.steps()[harness.steps().len() - 2..],
        ["Move Nodes", "Move Nodes"]
    );
    harness.assert_top_alone(user);
}

#[test]
fn a_number_typed_into_a_field_inside_a_group_is_one_step() {
    let Inside {
        document,
        user,
        numbers: [_, _, c],
        ..
    } = numbers_inside();
    let mut harness = Harness::entered(document, user);
    harness.centered(c, VALUE);
    let steps = harness.steps().len();
    harness.type_into(field(c, VALUE), "2.5");
    assert_eq!(harness.value(c, VALUE), Value::Float(2.5));
    assert_eq!(harness.steps().len(), steps + 1);
    assert_eq!(harness.last_step().as_deref(), Some("Value"));
    harness.assert_top_alone(user);
}

#[test]
fn shift_a_adds_a_float_inside_a_group_where_objects_are_dimmed() {
    let Inside {
        document,
        user,
        group,
        ..
    } = numbers_inside();
    let mut harness = Harness::entered(document, user);
    let before = harness.nodes();
    let at = harness.nowhere(0) + Vec2::new(20.0, 20.0);
    // An object cannot lie in a group: found dimmed, Enter adds nothing.
    harness.shift_a(at);
    harness.search(path_object::KIND.name);
    harness.press(Key::Enter);
    assert_eq!(harness.nodes(), before);
    harness.press(Key::Escape);
    assert!(!harness.view.adding.is_open());
    // A number lands there, selected alone in the group's graph, one step.
    harness.shift_a(at);
    harness.search(float::KIND.name);
    harness.press(Key::Enter);
    let [added] = harness.added(&before)[..] else {
        panic!("one node added");
    };
    harness.button(MouseButton::Left, true);
    harness.button(MouseButton::Left, false);
    let kind = harness
        .shown_graph()
        .node(added)
        .map(|node| node.kind().id());
    assert_eq!(kind, Some(float::KIND.id));
    assert_eq!(harness.selection().node_graph(), [group]);
    assert_eq!(harness.selection().nodes(), [added]);
    assert_eq!(harness.last_step().as_deref(), Some("Add Node"));
    harness.assert_top_alone(user);
}

#[test]
fn the_link_menu_removes_a_link_inside_a_group() {
    let Inside {
        document,
        user,
        links,
        ..
    } = numbers_inside();
    let mut harness = Harness::entered(document, user);
    let middle = harness.on_link(links[0]);
    assert_eq!(harness.node_under(middle), None);
    harness.right_click(middle);
    assert!(harness.view.context.is_open());
    assert_eq!(harness.choose(LINK_REMOVE), []);
    assert!(harness.shown_graph().link_of(links[0]).is_none());
    assert!(harness.shown_graph().link_of(links[1]).is_some());
    assert_eq!(harness.last_step().as_deref(), Some("Remove Link"));
    harness.assert_top_alone(user);
}
