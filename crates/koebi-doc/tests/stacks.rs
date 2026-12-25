//! Stacks as the graph holds them: their layers listed from the Merges' links, objects moved
//! above and below layers of their stack and of others, with their entries, their places in
//! the world and their parents kept, loops refused, each move one undo step.

use koebi_doc::kinds::{group_object as g, instance_object, merge};
use koebi_doc::ops::{self, OpError, Shape, StackPlace};
use koebi_doc::transforms::{self, close};
use koebi_doc::{
    BlendMode, Collections, Document, Graph, LinkId, MergeEntry, NodeId, SocketRef, Value,
};
use koebi_geom::{Affine, Vector};

/// A square `side` wide in `stack`, its center at (`x`, `y`).
fn square(doc: &mut Document, stack: NodeId, side: f64, (x, y): (f64, f64)) -> NodeId {
    let shape = Shape::Rectangle(Vector::new(side, side));
    let square = ops::add_shape(doc, stack, shape).expect("a square");
    ops::set_location(doc, square, Vector::new(x, y)).expect("placed");
    square
}

/// What a document holds, to compare after undoing.
fn content(doc: &Document) -> (Graph, Collections) {
    let (graph, collections, ..) = doc.content();
    (graph.clone(), collections.clone())
}

/// The layers of `stack`, bottom first.
fn layers(doc: &Document, stack: NodeId) -> Vec<NodeId> {
    ops::layers(doc, stack).map(|(_, layer)| layer).collect()
}

/// The links into `stack`, bottom first.
fn links(doc: &Document, stack: NodeId) -> Vec<LinkId> {
    ops::layers(doc, stack).map(|(link, _)| link).collect()
}

/// The stack `group` holds its members in.
fn stack_of(doc: &Document, group: NodeId) -> NodeId {
    ops::stack_in(doc, group).expect("a stack")
}

fn worlds(doc: &Document, objects: &[NodeId]) -> Vec<Affine> {
    let graph = doc.graph();
    objects
        .iter()
        .map(|&object| transforms::world(graph, object))
        .collect()
}

/// Asserts that each of `objects` lies at its world of `expected`.
fn assert_at(doc: &Document, objects: &[NodeId], expected: &[Affine]) {
    for ((object, world), expected) in objects.iter().zip(worlds(doc, objects)).zip(expected) {
        assert!(
            close(world, *expected, 1e-9),
            "{object:?}: {world:?} is not {expected:?}"
        );
    }
}

/// A group of two squares, turned and stretched, beside a lone square on a page: the page's
/// stack, the lone square, the group and its squares.
fn scene(doc: &mut Document) -> (NodeId, NodeId, NodeId, [NodeId; 2]) {
    let stack = ops::add_page(doc).expect("a page").stack;
    let lone = square(doc, stack, 10.0, (20.0, 20.0));
    let x = square(doc, stack, 10.0, (60.0, 40.0));
    let y = square(doc, stack, 6.0, (80.0, 40.0));
    let group = ops::group(doc, &[x, y]).expect("a group");
    let set = |doc: &mut Document, index: usize, value: Value| {
        ops::set_property(doc, group, index, value).expect("an input of the group");
    };
    set(doc, g::ROTATION.index(), Value::Float(0.4));
    set(doc, g::SCALE.index(), Value::Vector(Vector::new(2.0, 1.0)));
    (stack, lone, group, [x, y])
}

#[test]
fn layers_and_contents_are_the_merges_links() {
    let mut doc = Document::new();
    let page = ops::add_page(&mut doc).expect("a page");
    assert_eq!(ops::stack_in(&doc, page.page), Some(page.stack));
    let (content, from) = ops::content_of(&doc, page.page).expect("a content");
    assert_eq!(from, page.stack);
    let link = doc.graph().link_of(content).expect("its link");
    assert_eq!(link.to.node, page.page);
    assert_eq!(transforms::stack_holder(doc.graph(), page.stack), None);
    assert!(ops::is_stack(&doc, page.stack));
    let a = square(&mut doc, page.stack, 10.0, (0.0, 0.0));
    let b = square(&mut doc, page.stack, 10.0, (20.0, 0.0));
    let group = ops::group(&mut doc, &[b]).expect("a group");
    assert_eq!(layers(&doc, page.stack), [a, group]);
    assert_eq!(layers(&doc, stack_of(&doc, group)), [b]);
    let inside = stack_of(&doc, group);
    assert_eq!(transforms::stack_holder(doc.graph(), inside), Some(group));
    // Neither a page nor a group holds a content; a node that is no Merge lists no layers, and
    // nothing draws it as a stack.
    assert_eq!(ops::content_of(&doc, a), None);
    assert_eq!(ops::stack_in(&doc, a), None);
    assert_eq!(ops::layers(&doc, a).count(), 0);
    assert_eq!(transforms::stack_holder(doc.graph(), a), None);
    assert!(!ops::is_stack(&doc, a));
}

#[test]
fn objects_move_above_and_below_a_layer_of_their_stack_with_their_entries() {
    let mut doc = Document::new();
    let stack = ops::add_page(&mut doc).expect("a page").stack;
    let [a, b, c] = [0.0, 20.0, 40.0].map(|x| square(&mut doc, stack, 10.0, (x, 0.0)));
    ops::set_blend(&mut doc, a, BlendMode::Multiply).expect("blended");
    let (before, ids) = (content(&doc), links(&doc, stack));
    let steps = doc.undo_labels().count();
    ops::move_to_stack(&mut doc, &[a], StackPlace::Above { stack, layer: c }).expect("moved");
    assert_eq!(layers(&doc, stack), [b, c, a]);
    // The link of the square moved is the same one, its blend mode with it.
    assert_eq!(links(&doc, stack), [ids[1], ids[2], ids[0]]);
    assert_eq!(
        doc.graph().merge_entry(ids[0]).map(|entry| entry.blend),
        Some(BlendMode::Multiply)
    );
    assert_eq!(doc.undo_labels().count(), steps + 1);
    ops::move_to_stack(&mut doc, &[a], StackPlace::Below { stack, layer: b }).expect("moved");
    assert_eq!(layers(&doc, stack), [a, b, c]);
    assert!(doc.undo() && doc.undo());
    assert_eq!(content(&doc), before);
}

#[test]
fn a_move_that_leaves_every_layer_where_it_lies_takes_no_step() {
    let mut doc = Document::new();
    let stack = ops::add_page(&mut doc).expect("a page").stack;
    let [a, b] = [0.0, 20.0].map(|x| square(&mut doc, stack, 10.0, (x, 0.0)));
    let (before, steps) = (content(&doc), doc.undo_labels().count());
    let places = [
        StackPlace::Above { stack, layer: a },
        StackPlace::Top(stack),
    ];
    for place in places {
        ops::move_to_stack(&mut doc, &[b], place).expect("nothing to move");
    }
    ops::move_to_stack(&mut doc, &[a, b], StackPlace::Top(stack)).expect("nothing to move");
    assert_eq!(content(&doc), before);
    assert_eq!(doc.undo_labels().count(), steps);
}

#[test]
fn objects_move_into_another_stack_where_they_lay_in_the_world() {
    let mut doc = Document::new();
    let (stack, lone, group, [x, y]) = scene(&mut doc);
    let inside = stack_of(&doc, group);
    // How it composites goes with it: its entry is its link's.
    let entry = MergeEntry {
        blend: BlendMode::Screen,
        opacity: 0.25,
        visible: false,
    };
    ops::set_entry(&mut doc, lone, entry).expect("its entry");
    let placed = worlds(&doc, &[lone, x]);
    let before = content(&doc);
    // Into the group, between its squares: its space turns and stretches the square, which
    // stays where it was.
    let place = StackPlace::Below {
        stack: inside,
        layer: y,
    };
    ops::move_to_stack(&mut doc, &[lone], place).expect("moved in");
    assert_eq!(layers(&doc, stack), [group]);
    assert_eq!(layers(&doc, inside), [x, lone, y]);
    assert_eq!(transforms::holder(doc.graph(), lone), Some(group));
    assert_at(&doc, &[lone], &placed[..1]);
    assert_eq!(ops::entry_of(&doc, lone), Some(entry));
    // Out of it, to the top of the page.
    ops::move_to_stack(&mut doc, &[x], StackPlace::Top(stack)).expect("moved out");
    assert_eq!(layers(&doc, stack), [group, x]);
    assert_eq!(layers(&doc, inside), [lone, y]);
    assert_at(&doc, &[lone, x], &placed);
    assert!(doc.undo() && doc.undo());
    assert_eq!(content(&doc), before);
}

#[test]
fn several_objects_go_together_in_the_order_given_with_what_their_groups_hold() {
    let mut doc = Document::new();
    let (stack, lone, group, [x, y]) = scene(&mut doc);
    let other = ops::add_page(&mut doc).expect("another page").stack;
    let far = square(&mut doc, other, 8.0, (300.0, 0.0));
    let placed = worlds(&doc, &[lone, group, x, y]);
    // The group's square goes with the group, once; the lone one goes above it.
    let place = StackPlace::Below {
        stack: other,
        layer: far,
    };
    ops::move_to_stack(&mut doc, &[group, x, lone, group], place).expect("moved");
    assert_eq!(layers(&doc, stack), []);
    assert_eq!(layers(&doc, other), [group, lone, far]);
    assert_eq!(layers(&doc, stack_of(&doc, group)), [x, y]);
    assert_eq!(
        transforms::page_of(doc.graph(), x),
        transforms::page_of(doc.graph(), far)
    );
    assert_at(&doc, &[lone, group, x, y], &placed);
    assert!(doc.undo());
    assert_eq!(layers(&doc, stack), [lone, group]);
}

#[test]
fn an_object_with_a_parent_of_its_own_follows_it_into_another_stack() {
    let mut doc = Document::new();
    let (stack, lone, group, [x, _]) = scene(&mut doc);
    ops::parent(&mut doc, lone, x).expect("parented");
    let placed = worlds(&doc, &[lone]);
    let inside = stack_of(&doc, group);
    ops::move_to_stack(&mut doc, &[lone], StackPlace::Top(inside)).expect("moved in");
    assert_eq!(layers(&doc, stack), [group]);
    assert_eq!(transforms::parent(doc.graph(), lone), Some(x));
    assert_at(&doc, &[lone], &placed);
    // The parent moves it still.
    let by = Vector::new(0.0, 15.0);
    let at = transforms::local(doc.graph(), x)
        .expect("an object")
        .location;
    ops::set_location(&mut doc, x, at + by).expect("moved");
    let moved = transforms::world(doc.graph(), lone);
    assert!(!close(moved, placed[0], 1e-9));
}

#[test]
fn a_group_going_inside_itself_or_into_what_its_instance_feeds_is_refused() {
    let mut doc = Document::new();
    let (stack, _, group, [x, _]) = scene(&mut doc);
    let inner = ops::group(&mut doc, &[x]).expect("a group in the group");
    // An instance showing the group, on the page.
    let instance = doc.add_node(instance_object::KIND).expect("an instance");
    doc.link(
        SocketRef::new(group, g::LAYER.index()),
        SocketRef::new(instance, instance_object::SOURCE.index()),
    )
    .expect("its source");
    doc.link(
        SocketRef::new(instance, instance_object::LAYER.index()),
        SocketRef::new(stack, merge::LAYERS.index()),
    )
    .expect("on the page");
    let (before, steps) = (content(&doc), doc.undo_labels().count());
    let refused = [
        (group, StackPlace::Top(stack_of(&doc, group))),
        (group, StackPlace::Top(stack_of(&doc, inner))),
        (instance, StackPlace::Top(stack_of(&doc, inner))),
    ];
    for (object, place) in refused {
        let moved = ops::move_to_stack(&mut doc, &[object], place);
        assert_eq!(moved, Err(OpError::Cycle), "{object:?} to {place:?}");
        assert_eq!(content(&doc), before);
        assert_eq!(doc.undo_labels().count(), steps);
    }
    // What a drag asks before it drops: what each draws from, where it may not go.
    let feeding = |object| ops::feeding(&doc, &[object]);
    for (object, place) in refused {
        assert!(feeding(object).contains(&place.stack()), "{object:?}");
    }
    assert!(!feeding(instance).contains(&stack));
    assert!(feeding(x).contains(&x));
    assert!(!feeding(x).iter().any(|&node| ops::is_stack(&doc, node)));
    let all = ops::feeding(&doc, &[x, instance]);
    assert!(all.is_sorted() && all.contains(&stack_of(&doc, inner)));
}

#[test]
fn a_place_among_the_objects_moved_or_outside_the_stack_is_refused() {
    let mut doc = Document::new();
    let (stack, lone, group, [x, _]) = scene(&mut doc);
    let (before, steps) = (content(&doc), doc.undo_labels().count());
    let refused = [
        (
            StackPlace::Above { stack, layer: lone },
            OpError::WrongKind(lone),
        ),
        (StackPlace::Below { stack, layer: x }, OpError::WrongKind(x)),
        (StackPlace::Top(group), OpError::WrongKind(group)),
    ];
    for (place, error) in refused {
        assert_eq!(ops::move_to_stack(&mut doc, &[lone], place), Err(error));
    }
    let stack_less = doc.add_node(merge::KIND).expect("a stack");
    let aside = StackPlace::Top(stack_less);
    assert_eq!(
        ops::move_to_stack(&mut doc, &[stack_less], aside),
        Err(OpError::WrongKind(stack_less))
    );
    assert!(doc.undo(), "the stack added");
    assert_eq!(content(&doc), before);
    assert_eq!(doc.undo_labels().count(), steps);
}
