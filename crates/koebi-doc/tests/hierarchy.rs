//! Groups and parents: objects grouped from any stack and ungrouped, parented and cleared, their
//! places in the world kept, on nested groups, each step undone to the document it changed.

use koebi_doc::eval::Evaluator;
use koebi_doc::kinds::{
    float, group_object as g, instance_object, merge, path_object as o, transform, vector,
};
use koebi_doc::ops::{self, ClearParent, OpError, Shape};
use koebi_doc::transforms::{self, close};
use koebi_doc::{Collections, Document, Edit, Graph, NodeId, SocketRef, Value};
use koebi_geom::{Affine, Point, Transform, Vector};

/// A square `side` wide in `stack`, its center at (`x`, `y`).
fn square(doc: &mut Document, stack: NodeId, side: f64, (x, y): (f64, f64)) -> NodeId {
    let shape = Shape::Rectangle(Vector::new(side, side));
    let square = ops::add_shape(doc, stack, shape).expect("a square");
    ops::set_location(doc, square, Vector::new(x, y)).expect("placed");
    square
}

fn set(doc: &mut Document, node: NodeId, index: usize, value: Value) {
    ops::set_property(doc, node, index, value).expect("an input of the node");
}

/// What a document holds, to compare after undoing.
fn content(doc: &Document) -> (Graph, Collections) {
    let (graph, collections, ..) = doc.content();
    (graph.clone(), collections.clone())
}

/// The layers of `stack`, bottom first.
fn layers(doc: &Document, stack: NodeId) -> Vec<NodeId> {
    let graph = doc.graph();
    let links = graph.links_into(SocketRef::new(stack, merge::LAYERS.index()));
    links
        .iter()
        .map(|&id| graph.link_of(id).expect("a link").from.node)
        .collect()
}

/// The stack `group` holds its members in.
fn content_of(doc: &Document, group: NodeId) -> NodeId {
    let graph = doc.graph();
    let links = graph.links_into(SocketRef::new(group, g::CONTENT.index()));
    graph.link_of(links[0]).expect("a content").from.node
}

fn world(doc: &Document, object: NodeId) -> Affine {
    transforms::world(doc.graph(), object)
}

/// Asserts that each of `objects` lies at its world of `worlds`.
fn assert_at(doc: &Document, objects: &[NodeId], worlds: &[Affine]) {
    for (&object, &expected) in objects.iter().zip(worlds) {
        let world = world(doc, object);
        assert!(
            close(world, expected, 1e-9),
            "{object:?}: {world:?} is not {expected:?}"
        );
    }
}

fn worlds(doc: &Document, objects: &[NodeId]) -> Vec<Affine> {
    objects.iter().map(|&object| world(doc, object)).collect()
}

/// Where `object`'s origin lies in the world.
fn origin(doc: &Document, object: NodeId) -> Point {
    world(doc, object) * Point::ORIGIN
}

/// Undoes `steps` steps, which must all undo.
fn undo(doc: &mut Document, steps: usize) {
    for _ in 0..steps {
        assert!(doc.undo(), "a step to undo");
    }
}

#[test]
fn a_group_lies_where_its_topmost_member_lay_its_origin_at_the_center_of_their_bounds() {
    let mut doc = Document::new();
    let stack = ops::add_page(&mut doc).expect("a page").stack;
    let a = square(&mut doc, stack, 10.0, (20.0, 20.0));
    let low = square(&mut doc, stack, 10.0, (40.0, 40.0));
    let b = square(&mut doc, stack, 10.0, (60.0, 20.0));
    let high = square(&mut doc, stack, 4.0, (80.0, 60.0));
    let c = square(&mut doc, stack, 10.0, (100.0, 20.0));
    set(&mut doc, low, o::ROTATION.index(), Value::Float(0.3));
    let before = content(&doc);
    let placed = worlds(&doc, &[low, high]);
    let group = ops::group(&mut doc, &[high, low]).expect("a group");
    assert_eq!(layers(&doc, stack), [a, b, group, c]);
    assert_eq!(layers(&doc, content_of(&doc, group)), [low, high]);
    assert_at(&doc, &[low, high], &placed);
    // The center of their bounds: the turned square's corners, and the small one's.
    let reach = 5.0 * (0.3_f64.cos() + 0.3_f64.sin());
    let center = Point::new(
        f64::midpoint(40.0 - reach, 82.0),
        f64::midpoint(40.0 - reach, 62.0),
    );
    assert!((origin(&doc, group) - center).length() < 1e-9);
    // The group carries them.
    ops::set_location(&mut doc, group, center.to_vector() + Vector::new(10.0, 0.0)).expect("moved");
    let by = Affine::translate(Vector::new(10.0, 0.0));
    assert_at(&doc, &[low, high], &[by * placed[0], by * placed[1]]);
    undo(&mut doc, 2);
    assert_eq!(content(&doc), before);
}

#[test]
fn objects_of_two_stacks_are_grouped_in_the_topmost_ones() {
    let mut doc = Document::new();
    let stack = ops::add_page(&mut doc).expect("a page").stack;
    let lone = square(&mut doc, stack, 10.0, (20.0, 20.0));
    let x = square(&mut doc, stack, 10.0, (60.0, 40.0));
    let y = square(&mut doc, stack, 6.0, (80.0, 40.0));
    let outer = ops::group(&mut doc, &[x, y]).expect("a group");
    set(&mut doc, outer, g::ROTATION.index(), Value::Float(0.4));
    set(
        &mut doc,
        outer,
        g::SCALE.index(),
        Value::Vector(Vector::new(2.0, 1.0)),
    );
    let before = content(&doc);
    let placed = worlds(&doc, &[lone, y]);
    // The member of the group lies higher: the new group goes in the group, where it lay.
    let group = ops::group(&mut doc, &[lone, y]).expect("a group");
    assert_eq!(layers(&doc, stack), [outer]);
    assert_eq!(layers(&doc, content_of(&doc, outer)), [x, group]);
    assert_eq!(layers(&doc, content_of(&doc, group)), [lone, y]);
    assert_at(&doc, &[lone, y], &placed);
    undo(&mut doc, 1);
    assert_eq!(content(&doc), before);
    // The lone square on top: the new group goes on the page, where it lay.
    ops::move_in_stack(&mut doc, lone, 1).expect("moved up");
    let group = ops::group(&mut doc, &[lone, y]).expect("a group");
    assert_eq!(layers(&doc, stack), [outer, group]);
    assert_eq!(layers(&doc, content_of(&doc, outer)), [x]);
    assert_eq!(layers(&doc, content_of(&doc, group)), [y, lone]);
    assert_at(&doc, &[lone, y], &placed);
}

#[test]
fn a_group_and_what_it_holds_group_as_the_group() {
    let mut doc = Document::new();
    let stack = ops::add_page(&mut doc).expect("a page").stack;
    let x = square(&mut doc, stack, 10.0, (60.0, 40.0));
    let y = square(&mut doc, stack, 6.0, (80.0, 40.0));
    let inner = ops::group(&mut doc, &[y]).expect("a group");
    let outer = ops::group(&mut doc, &[x, inner]).expect("a group");
    let group = ops::group(&mut doc, &[y, outer, x]).expect("a group");
    assert_eq!(layers(&doc, stack), [group]);
    assert_eq!(layers(&doc, content_of(&doc, group)), [outer]);
    assert_eq!(layers(&doc, content_of(&doc, outer)), [x, inner]);
    assert_eq!(layers(&doc, content_of(&doc, inner)), [y]);
}

#[test]
fn a_group_that_would_feed_one_of_its_members_is_refused() {
    let mut doc = Document::new();
    let stack = ops::add_page(&mut doc).expect("a page").stack;
    let t = square(&mut doc, stack, 10.0, (60.0, 40.0));
    let u = square(&mut doc, stack, 6.0, (80.0, 40.0));
    let holder = ops::group(&mut doc, &[t, u]).expect("a group");
    // An instance showing the group, below it on the page.
    let instance = doc.add_node(instance_object::KIND).expect("an instance");
    doc.link(
        SocketRef::new(holder, g::LAYER.index()),
        SocketRef::new(instance, instance_object::SOURCE.index()),
    )
    .expect("its source");
    doc.link(
        SocketRef::new(instance, instance_object::LAYER.index()),
        SocketRef::new(stack, merge::LAYERS.index()),
    )
    .expect("on the page");
    ops::move_in_stack(&mut doc, instance, 0).expect("moved down");
    let before = content(&doc);
    let steps = doc.undo_labels().count();
    // The member lies higher: the group would go in the group the instance shows.
    assert_eq!(ops::group(&mut doc, &[instance, t]), Err(OpError::Cycle));
    assert_eq!(content(&doc), before);
    assert_eq!(doc.undo_labels().count(), steps);
}

#[test]
fn a_member_with_a_parent_of_its_own_follows_it_still() {
    let mut doc = Document::new();
    let stack = ops::add_page(&mut doc).expect("a page").stack;
    let parent = square(&mut doc, stack, 10.0, (20.0, 20.0));
    let child = square(&mut doc, stack, 10.0, (60.0, 40.0));
    let other = square(&mut doc, stack, 6.0, (80.0, 40.0));
    set(&mut doc, parent, o::ROTATION.index(), Value::Float(0.2));
    ops::parent(&mut doc, child, parent).expect("parented");
    let placed = worlds(&doc, &[child, other]);
    let group = ops::group(&mut doc, &[child, other]).expect("a group");
    assert_eq!(transforms::parent(doc.graph(), child), Some(parent));
    assert_at(&doc, &[child, other], &placed);
    // The group moves the other alone; the parent moves the child.
    let by = Vector::new(0.0, 15.0);
    let at = origin(&doc, group).to_vector();
    ops::set_location(&mut doc, group, at + by).expect("moved");
    let moved = Affine::translate(by);
    assert_at(&doc, &[child, other], &[placed[0], moved * placed[1]]);
    ops::set_location(&mut doc, parent, Vector::new(20.0, 20.0) + by).expect("moved");
    assert_at(&doc, &[child], &[moved * placed[0]]);
}

#[test]
fn ungrouping_keeps_the_group_s_children_where_they_are() {
    let mut doc = Document::new();
    let stack = ops::add_page(&mut doc).expect("a page").stack;
    let below = square(&mut doc, stack, 10.0, (10.0, 10.0));
    let x = square(&mut doc, stack, 10.0, (60.0, 40.0));
    let y = square(&mut doc, stack, 6.0, (80.0, 40.0));
    let z = square(&mut doc, stack, 4.0, (70.0, 70.0));
    let inner = ops::group(&mut doc, &[y]).expect("a group");
    let outer = ops::group(&mut doc, &[x, inner, z]).expect("a group");
    let outside = square(&mut doc, stack, 8.0, (120.0, 40.0));
    set(&mut doc, outer, g::ROTATION.index(), Value::Float(0.4));
    set(
        &mut doc,
        outer,
        g::SCALE.index(),
        Value::Vector(Vector::new(2.0, 1.0)),
    );
    // One outside the group parented to it, one member parented to another.
    ops::parent(&mut doc, outside, outer).expect("parented");
    ops::parent(&mut doc, z, x).expect("parented");
    // Its own group is a member's space already: no parent.
    assert_eq!(ops::parent(&mut doc, x, outer), Err(OpError::Cycle));
    let held = [x, inner, y, z, outside];
    let placed = worlds(&doc, &held);
    let before = content(&doc);
    let members = ops::ungroup(&mut doc, outer).expect("ungrouped");
    assert_eq!(members, [x, inner, z]);
    assert_eq!(layers(&doc, stack), [below, x, inner, z, outside]);
    assert_eq!(layers(&doc, content_of(&doc, inner)), [y]);
    assert_at(&doc, &held, &placed);
    assert_eq!(transforms::parent(doc.graph(), outside), None);
    assert_eq!(transforms::parent(doc.graph(), z), Some(x));
    undo(&mut doc, 1);
    assert_eq!(content(&doc), before);
}

#[test]
fn a_parent_lying_under_the_child_or_holding_it_is_refused() {
    let mut doc = Document::new();
    let stack = ops::add_page(&mut doc).expect("a page").stack;
    let member = square(&mut doc, stack, 10.0, (60.0, 40.0));
    let group = ops::group(&mut doc, &[member]).expect("a group");
    let source = square(&mut doc, stack, 6.0, (20.0, 20.0));
    let instance = ops::duplicate_linked(&mut doc, &[source], Vector::new(0.0, 30.0))
        .expect("an instance")[0]
        .copy;
    let before = content(&doc);
    let steps = doc.undo_labels().count();
    for (child, parent) in [(member, member), (group, member), (member, group)] {
        assert_eq!(
            ops::parent(&mut doc, child, parent),
            Err(OpError::Cycle),
            "{child:?} to {parent:?}"
        );
        assert_eq!(content(&doc), before);
    }
    assert_eq!(doc.undo_labels().count(), steps);
    // A parent showing the child: the instance's world reads its placement alone, no loop.
    let placed = world(&doc, source);
    ops::parent(&mut doc, source, instance).expect("parented");
    assert_at(&doc, &[source], &[placed]);
    let at = origin(&doc, instance).to_vector();
    ops::set_location(&mut doc, instance, at + Vector::new(5.0, 0.0)).expect("moved");
    assert_at(
        &doc,
        &[source],
        &[Affine::translate(Vector::new(5.0, 0.0)) * placed],
    );
}

#[test]
fn parents_across_groups_carry_their_children_until_cleared() {
    let mut doc = Document::new();
    let stack = ops::add_page(&mut doc).expect("a page").stack;
    let child = square(&mut doc, stack, 10.0, (60.0, 40.0));
    let a = square(&mut doc, stack, 6.0, (80.0, 40.0));
    let parent = square(&mut doc, stack, 10.0, (20.0, 90.0));
    let b = square(&mut doc, stack, 6.0, (40.0, 90.0));
    let first = ops::group(&mut doc, &[child, a]).expect("a group");
    let second = ops::group(&mut doc, &[parent, b]).expect("a group");
    set(&mut doc, first, g::ROTATION.index(), Value::Float(0.5));
    set(
        &mut doc,
        first,
        g::SCALE.index(),
        Value::Vector(Vector::new(2.0, 1.0)),
    );
    set(&mut doc, second, g::ROTATION.index(), Value::Float(-0.3));
    let before = content(&doc);
    let placed = world(&doc, child);
    let local = transforms::local(doc.graph(), child).expect("an object");
    ops::parent(&mut doc, child, parent).expect("parented");
    assert_at(&doc, &[child], &[placed]);
    assert_eq!(transforms::local(doc.graph(), child), Some(local));
    // Its parent's group turned, the child goes round with the parent.
    let parent_before = world(&doc, parent);
    set(&mut doc, second, g::ROTATION.index(), Value::Float(0.6));
    let carried = world(&doc, parent) * parent_before.inverse().expect("placed") * placed;
    assert_at(&doc, &[child], &[carried]);
    // Cleared, it takes its own transform in its group's space.
    ops::clear_parent(&mut doc, child, ClearParent::Clear).expect("cleared");
    assert_eq!(transforms::parent(doc.graph(), child), None);
    let own = world(&doc, first) * local.to_affine();
    assert_at(&doc, &[child], &[own]);
    undo(&mut doc, 3);
    assert_eq!(content(&doc), before);
}

/// Regression (#312): a group lying under one of its members, through the parent of the group
/// it would go in, is refused.
#[test]
fn a_group_that_would_lie_under_one_of_its_members_is_refused() {
    let mut doc = Document::new();
    let stack = ops::add_page(&mut doc).expect("a page").stack;
    let p = square(&mut doc, stack, 10.0, (20.0, 20.0));
    let t = square(&mut doc, stack, 6.0, (60.0, 40.0));
    let holder = ops::group(&mut doc, &[t]).expect("a group");
    ops::parent(&mut doc, holder, p).expect("parented");
    let before = content(&doc);
    let steps = doc.undo_labels().count();
    // The group would go in the holder, under p: p would lie under it, and it under p.
    assert_eq!(ops::group(&mut doc, &[p, t]), Err(OpError::Cycle));
    assert_eq!(content(&doc), before);
    assert_eq!(doc.undo_labels().count(), steps);
}

/// Regression (#312): ungrouping a group that has a parent keeps its members where they are,
/// in the stack they go to.
#[test]
fn ungrouping_a_parented_group_keeps_its_members_where_they_are() {
    let mut doc = Document::new();
    let stack = ops::add_page(&mut doc).expect("a page").stack;
    let p = square(&mut doc, stack, 10.0, (100.0, 0.0));
    set(&mut doc, p, o::ROTATION.index(), Value::Float(0.3));
    let a = square(&mut doc, stack, 10.0, (60.0, 40.0));
    let b = square(&mut doc, stack, 6.0, (80.0, 40.0));
    let c = square(&mut doc, stack, 4.0, (70.0, 70.0));
    let inner = ops::group(&mut doc, &[a, b]).expect("a group");
    let outer = ops::group(&mut doc, &[inner, c]).expect("a group");
    set(&mut doc, outer, g::ROTATION.index(), Value::Float(-0.2));
    ops::parent(&mut doc, inner, p).expect("parented");
    let placed = worlds(&doc, &[a, b, c]);
    // Into the outer group's stack: its members' space is the outer group's.
    assert_eq!(ops::ungroup(&mut doc, inner), Ok(vec![a, b]));
    assert_at(&doc, &[a, b, c], &placed);
    // Onto the page.
    ops::parent(&mut doc, outer, p).expect("parented");
    let placed = worlds(&doc, &[a, b, c]);
    assert_eq!(ops::ungroup(&mut doc, outer), Ok(vec![a, b, c]));
    assert_at(&doc, &[a, b, c], &placed);
}

/// Asserts that evaluation draws path object `object` where [`transforms::world`] places it:
/// the center of what it draws is its geometry's center placed by its world.
fn assert_drawn_at_its_world(doc: &Document, object: NodeId) {
    let mut evaluator = Evaluator::new();
    let drawn = evaluator.bounds(doc, object).expect("drawn").center();
    let own = evaluator.geometry_bounds(doc, object).expect("a geometry");
    let placed = world(doc, object) * own.center();
    assert!(
        (drawn - placed).length() < 1e-9,
        "{object:?} is drawn at {drawn:?}, placed at {placed:?}"
    );
}

/// A Transform node driving `object`'s Parent input, its location from a Vector node: the
/// transform it gives.
fn drive_parent(doc: &mut Document, object: NodeId) -> Affine {
    let value = doc.add_node(transform::KIND).expect("a transform");
    let location = doc.add_node(vector::KIND).expect("a vector");
    let (at, scale) = (Vector::new(5.0, -5.0), Vector::new(2.0, 2.0));
    set(doc, location, vector::VALUE.index(), Value::Vector(at));
    set(doc, value, transform::SCALE.index(), Value::Vector(scale));
    // The Vector node's value, passed through.
    doc.link(
        SocketRef::new(location, 0),
        SocketRef::new(value, transform::LOCATION.index()),
    )
    .expect("its location");
    doc.link(
        SocketRef::new(value, transform::TRANSFORM.index()),
        SocketRef::new(object, g::PARENT.index()),
    )
    .expect("its parent");
    Transform {
        location: at,
        rotation: 0.0,
        scale,
    }
    .to_affine()
}

/// Regression (#376): an object whose Parent input another node drives lies in that node's
/// space, as evaluation draws it, whatever holds it; what lies under it follows it.
#[test]
fn an_object_whose_parent_another_node_drives_lies_in_that_node_s_space() {
    let mut doc = Document::new();
    let stack = ops::add_page(&mut doc).expect("a page").stack;
    let x = square(&mut doc, stack, 10.0, (60.0, 40.0));
    let y = square(&mut doc, stack, 6.0, (80.0, 40.0));
    let inner = ops::group(&mut doc, &[y]).expect("a group");
    let outer = ops::group(&mut doc, &[x, inner]).expect("a group");
    let at = origin(&doc, outer).to_vector();
    ops::set_location(&mut doc, outer, at + Vector::new(30.0, 10.0)).expect("moved");
    let space = drive_parent(&mut doc, inner);
    let graph = doc.graph();
    assert_eq!(transforms::parent(graph, inner), None);
    assert_eq!(transforms::above(graph, inner), None);
    assert_eq!(transforms::above(graph, y), Some(inner));
    assert!(close(transforms::space(graph, inner), space, 1e-9));
    assert_drawn_at_its_world(&doc, x);
    assert_drawn_at_its_world(&doc, y);
    // The outer group carries its own member alone.
    let placed = worlds(&doc, &[inner, y]);
    ops::set_location(&mut doc, outer, at).expect("moved back");
    assert_at(&doc, &[inner, y], &placed);
    assert_drawn_at_its_world(&doc, y);
}

/// Regression (#376): a reset places objects back where they lie; the members of an object
/// whose Parent another node drives stay where they are drawn, whatever holds that object.
#[test]
fn members_of_an_object_whose_parent_a_node_drives_keep_their_place_through_a_reset() {
    let mut doc = Document::new();
    let stack = ops::add_page(&mut doc).expect("a page").stack;
    let y = square(&mut doc, stack, 6.0, (80.0, 40.0));
    let inner = ops::group(&mut doc, &[y]).expect("a group");
    let outer = ops::group(&mut doc, &[inner]).expect("a group");
    let at = origin(&doc, outer).to_vector();
    ops::set_location(&mut doc, outer, at + Vector::new(30.0, 10.0)).expect("moved");
    drive_parent(&mut doc, inner);
    // The outer group's content straight the inner group's layer: no stack holds it.
    let content = content_of(&doc, outer);
    doc.apply(Edit::RemoveNode(content)).expect("removed");
    doc.link(
        SocketRef::new(inner, g::LAYER.index()),
        SocketRef::new(outer, g::CONTENT.index()),
    )
    .expect("its content");
    assert_drawn_at_its_world(&doc, y);
    let drawn = Evaluator::new().bounds(&doc, y);
    ops::reset_to_automatic(&mut doc, &[outer]).expect("reset");
    assert_eq!(transforms::holder(doc.graph(), inner), Some(outer));
    assert_eq!(Evaluator::new().bounds(&doc, y), drawn);
    assert_drawn_at_its_world(&doc, y);
}

/// Regression (#379): an object whose location, rotation and scale other nodes drive lies where
/// evaluation draws it, and so does what lies under it.
#[test]
fn an_object_whose_placement_other_nodes_drive_lies_where_it_is_drawn() {
    let mut doc = Document::new();
    let stack = ops::add_page(&mut doc).expect("a page").stack;
    let parent = square(&mut doc, stack, 10.0, (60.0, 40.0));
    let child = square(&mut doc, stack, 4.0, (80.0, 40.0));
    ops::parent(&mut doc, child, parent).expect("parented");
    let location = doc.add_node(vector::KIND).expect("a vector");
    let rotation = doc.add_node(float::KIND).expect("a number");
    let scale = doc.add_node(vector::KIND).expect("a vector");
    let driven = Transform {
        location: Vector::new(20.0, 30.0),
        rotation: 0.5,
        scale: Vector::new(2.0, 1.5),
    };
    set(
        &mut doc,
        location,
        vector::VALUE.index(),
        Value::Vector(driven.location),
    );
    set(
        &mut doc,
        rotation,
        float::VALUE.index(),
        Value::Float(driven.rotation),
    );
    set(
        &mut doc,
        scale,
        vector::VALUE.index(),
        Value::Vector(driven.scale),
    );
    // Each node's value, passed through.
    for (from, input) in [
        (location, o::LOCATION.index()),
        (rotation, o::ROTATION.index()),
        (scale, o::SCALE.index()),
    ] {
        doc.link(SocketRef::new(from, 0), SocketRef::new(parent, input))
            .expect("linked");
    }
    assert_eq!(transforms::local(doc.graph(), parent), Some(driven));
    assert_drawn_at_its_world(&doc, parent);
    assert_drawn_at_its_world(&doc, child);
}

/// The own value of `object`'s input `index`, whatever a link into it gives.
fn own(doc: &Document, object: NodeId, index: usize) -> Option<Value> {
    doc.graph().node(object)?.input(index).cloned()
}

/// A Vector node driving `object`'s location, at `at`.
fn drive_location(doc: &mut Document, object: NodeId, at: Vector) {
    let value = doc.add_node(vector::KIND).expect("a vector");
    set(doc, value, vector::VALUE.index(), Value::Vector(at));
    doc.link(
        SocketRef::new(value, 0),
        SocketRef::new(object, o::LOCATION.index()),
    )
    .expect("linked");
}

/// Setting the placement of an object whose location a node drives keeps the location's own
/// value, by a move, a transform or a move of its page; its other parts still change.
#[test]
fn setting_a_placement_keeps_the_own_value_of_a_part_a_link_drives() {
    let mut doc = Document::new();
    let page = ops::add_page(&mut doc).expect("a page");
    let object = square(&mut doc, page.stack, 10.0, (60.0, 40.0));
    let location = o::LOCATION.index();
    let before = own(&doc, object, location);
    let driven = Vector::new(5.0, 5.0);
    drive_location(&mut doc, object, driven);
    ops::set_location(&mut doc, object, Vector::new(1.0, 2.0)).expect("set");
    let turned = Transform {
        location: Vector::new(3.0, 4.0),
        rotation: 0.5,
        scale: Vector::new(2.0, 2.0),
    };
    ops::set_transform(&mut doc, object, turned).expect("set");
    ops::move_page(&mut doc, page.page, Vector::new(100.0, 0.0)).expect("moved");
    assert_eq!(own(&doc, object, location), before);
    let local = transforms::local(doc.graph(), object).expect("an object");
    assert_eq!(
        local,
        Transform {
            location: driven,
            ..turned
        }
    );
    assert_drawn_at_its_world(&doc, object);
}

/// Regression (#379): an object whose rotation a node drives stays where it lies when its parent
/// is cleared, keeping its transform: its parent inverse makes up for the turn it cannot take.
#[test]
fn clearing_the_parent_of_an_object_whose_rotation_a_node_drives_keeps_it_in_place() {
    let mut doc = Document::new();
    let stack = ops::add_page(&mut doc).expect("a page").stack;
    let parent = square(&mut doc, stack, 10.0, (60.0, 40.0));
    let child = square(&mut doc, stack, 4.0, (80.0, 40.0));
    ops::parent(&mut doc, child, parent).expect("parented");
    let turn = doc.add_node(float::KIND).expect("a number");
    set(&mut doc, turn, float::VALUE.index(), Value::Float(0.3));
    doc.link(
        SocketRef::new(turn, 0),
        SocketRef::new(child, o::ROTATION.index()),
    )
    .expect("linked");
    let mut local = transforms::local(doc.graph(), parent).expect("an object");
    local.rotation = 0.5;
    ops::set_transform(&mut doc, parent, local).expect("turned");
    let before = world(&doc, child);
    ops::clear_parent(&mut doc, child, ClearParent::KeepTransform).expect("cleared");
    assert!(close(world(&doc, child), before, 1e-9));
    assert_drawn_at_its_world(&doc, child);
}

/// A link kept when invalid (ADR 0028), here of a transform into a location, drives nothing:
/// the object's own location places it, and setting it sets that.
#[test]
fn a_location_an_invalid_link_feeds_is_the_object_s_own() {
    let mut doc = Document::new();
    let stack = ops::add_page(&mut doc).expect("a page").stack;
    let object = square(&mut doc, stack, 10.0, (60.0, 40.0));
    let node = doc.add_node(transform::KIND).expect("a transform");
    doc.link(
        SocketRef::new(node, transform::TRANSFORM.index()),
        SocketRef::new(object, o::LOCATION.index()),
    )
    .expect("linked");
    assert!(!transforms::driven(doc.graph(), object).location);
    let local = |doc: &Document| transforms::local(doc.graph(), object).expect("an object");
    assert_eq!(local(&doc).location, Vector::new(60.0, 40.0));
    ops::set_location(&mut doc, object, Vector::new(10.0, 20.0)).expect("set");
    assert_eq!(local(&doc).location, Vector::new(10.0, 20.0));
    assert_drawn_at_its_world(&doc, object);
}
