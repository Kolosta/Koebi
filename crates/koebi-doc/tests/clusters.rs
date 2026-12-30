//! Customized clusters (ADR 0028, *Customized clusters*): what operations make stays
//! canonical; a cluster wired otherwise is found, input by input, and Reset to Automatic makes
//! it canonical again in one undo step, keeping what it shows where a canonical cluster can.

use koebi_doc::eval::Evaluator;
use koebi_doc::kinds::{
    blend, boolean, coverage, fill, geometry_info, group_object, instance_object, merge,
    paint_to_geometry, path_object, transform, transform_geometry,
};
use koebi_doc::ops::{self, Deviation, OpError, Shape, StackPlace};
use koebi_doc::{Collections, Document, Edit, Graph, LinkId, NodeId, SocketRef, Value};
use koebi_geom::{Rect, Vector};

/// A document of one page holding squares of `sides`, each at its place, bottom first.
fn document(squares: &[(f64, f64)]) -> (Document, NodeId, Vec<NodeId>) {
    let (mut doc, page) = ops::new_document().expect("a document");
    let objects = squares
        .iter()
        .map(|&(x, side)| {
            let shape = Shape::Rectangle(Vector::new(side, side));
            let object = ops::add_shape(&mut doc, page.stack, shape).expect("a shape");
            ops::set_location(&mut doc, object, Vector::new(x, 0.0)).expect("placed");
            object
        })
        .collect();
    (doc, page.stack, objects)
}

fn content(doc: &Document) -> (Graph, Collections) {
    let (graph, collections, ..) = doc.content();
    (graph.clone(), collections.clone())
}

/// The collections `object` is in.
fn collections(doc: &Document, object: NodeId) -> Vec<String> {
    doc.collections()
        .of(object)
        .map(|c| c.name.clone())
        .collect()
}

/// Asserts every object of `doc` is canonical.
fn all_canonical(doc: &Document) {
    for node in doc.graph().nodes() {
        assert_eq!(ops::customization(doc, node.id()), [], "{:?}", node.id());
    }
}

fn bounds(doc: &Document, object: NodeId) -> Option<Rect> {
    Evaluator::new().bounds(doc, object)
}

/// The first link into input `index` of `node`.
fn into(doc: &Document, node: NodeId, index: usize) -> LinkId {
    doc.graph().links_into(SocketRef::new(node, index))[0]
}

/// The first link out of output `index` of `node`.
fn out(doc: &Document, node: NodeId, index: usize) -> LinkId {
    doc.graph()
        .links_from(SocketRef::new(node, index))
        .next()
        .expect("a link")
        .id
}

fn unlink(doc: &mut Document, link: LinkId) {
    doc.apply(Edit::Unlink(link)).expect("unlinked");
}

/// Unlinks the first link into input `index` of `node`.
fn cut(doc: &mut Document, node: NodeId, index: usize) {
    let link = into(doc, node, index);
    unlink(doc, link);
}

fn from_of(doc: &Document, link: LinkId) -> SocketRef {
    doc.graph().link_of(link).expect("a link").from
}

/// Resets `objects`: one undo step, after which each is canonical; undoing it gives `before`.
fn reset(doc: &mut Document, objects: &[NodeId]) {
    let before = content(doc);
    ops::reset_to_automatic(doc, objects).expect("reset");
    for &object in objects {
        assert_eq!(
            ops::customization(doc, object),
            [],
            "{object:?} after reset"
        );
    }
    assert_eq!(doc.undo_labels().last(), Some("Reset to Automatic"));
    assert!(doc.undo());
    assert_eq!(content(doc), before);
    assert!(doc.redo());
}

#[test]
fn what_operations_make_is_canonical() {
    let (mut doc, stack, objects) = document(&[(0.0, 10.0), (20.0, 4.0), (40.0, 4.0), (60.0, 6.0)]);
    let [host, clipped, mask, motif] = objects[..] else {
        unreachable!()
    };
    ops::add_stroke(&mut doc, host).expect("a stroke");
    ops::add_pattern_fill(&mut doc, host, motif).expect("a pattern");
    ops::clip_inside(&mut doc, &[clipped], host).expect("clipped");
    ops::use_as_mask(&mut doc, &[mask], host).expect("masked");
    let group = ops::group(&mut doc, &[host]).expect("grouped");
    let instance = ops::duplicate_linked(&mut doc, &[motif], Vector::ZERO).expect("linked")[0].copy;
    let other = ops::duplicate_linked(&mut doc, &[motif], Vector::ZERO).expect("linked")[0].copy;
    ops::move_to_stack(&mut doc, &[other], StackPlace::Top(stack)).expect("moved");
    for object in [host, clipped, mask, motif, group, instance, other] {
        assert_eq!(ops::customization(&doc, object), [], "{object:?}");
        assert!(!ops::is_customized(&doc, object));
    }
    // Review of part 4: an instance of an object that clips and masks, made single, copies
    // those objects too, in their collections, each in one holder.
    let shelf = ops::add_collection(&mut doc, "Shelf", None).expect("a collection");
    for object in [clipped, mask] {
        ops::move_to_collection(&mut doc, object, Some(shelf)).expect("moved");
    }
    let shown = ops::duplicate_linked(&mut doc, &[host], Vector::ZERO).expect("linked")[0].copy;
    ops::make_single(&mut doc, shown).expect("made single");
    all_canonical(&doc);
    let clip = from_of(&doc, into(&doc, shown, path_object::CLIPPED.index())).node;
    let copies: Vec<NodeId> = ops::layers(&doc, clip).map(|(_, layer)| layer).collect();
    assert_eq!(copies.len(), 1);
    assert_ne!(copies[0], clipped);
    assert_eq!(collections(&doc, copies[0]), ["Shelf"]);
    let masks: Vec<NodeId> = ops::masks(&doc, shown)
        .filter_map(|(_, coverage)| ops::mask_object(&doc, coverage))
        .collect();
    assert_eq!(masks.len(), 1);
    assert_ne!(masks[0], mask);
    assert_eq!(collections(&doc, masks[0]), ["Shelf"]);
    // Nothing to reset: no step.
    let steps = doc.undo_labels().count();
    ops::reset_to_automatic(&mut doc, &[host, group]).expect("nothing to do");
    assert_eq!(doc.undo_labels().count(), steps);
    assert_eq!(
        ops::reset_to_automatic(&mut doc, &[stack]),
        Err(OpError::WrongKind(stack))
    );
    let gone = doc.add_node(blend::KIND).expect("a node");
    doc.apply(Edit::RemoveNode(gone)).expect("removed");
    assert_eq!(
        ops::reset_to_automatic(&mut doc, &[host, gone]),
        Err(OpError::NoNode(gone))
    );
}

/// Review of part 4: what a paint passes through, driving another's color, is no sharing.
#[test]
fn a_value_a_paint_passes_through_drives_others_and_shares_nothing() {
    let (mut doc, _, objects) = document(&[(0.0, 10.0), (30.0, 4.0)]);
    let [first, second] = objects[..] else {
        unreachable!()
    };
    let paints = path_object::PAINTS.index();
    let first_fill = from_of(&doc, into(&doc, first, paints)).node;
    let second_fill = from_of(&doc, into(&doc, second, paints)).node;
    // The fill's color, passed through: its output after its paint.
    let color = SocketRef::new(first_fill, fill::PAINT.index() + 1);
    let color_in = SocketRef::new(second_fill, fill::COLOR.index());
    doc.link(color, color_in).expect("linked");
    assert_eq!(ops::customization(&doc, first), []);
    assert_eq!(ops::customization(&doc, second), []);
}

/// Review of part 4: a geometry chain looping, its last link kept invalid, is reset.
#[test]
fn a_looping_geometry_chain_is_reset() {
    let (mut doc, _, objects) = document(&[(0.0, 10.0)]);
    let [object] = objects[..] else {
        unreachable!()
    };
    let geometry = path_object::GEOMETRY.index();
    cut(&mut doc, object, geometry);
    let [one, two] = [(); 2].map(|()| doc.add_node(transform_geometry::KIND).expect("a node"));
    let result = |node| SocketRef::new(node, transform_geometry::RESULT.index());
    let source = |node| SocketRef::new(node, transform_geometry::GEOMETRY.index());
    doc.link(result(one), SocketRef::new(object, geometry))
        .expect("linked");
    doc.link(result(two), source(one)).expect("linked");
    let closing = doc.link(result(one), source(two)).expect("linked");
    assert!(ops::customization(&doc, object).contains(&Deviation::Foreign(closing)));
    reset(&mut doc, &[object]);
    assert_eq!(doc.graph().link_of(closing), None);
}

#[test]
fn a_shared_geometry_or_paint_gives_way_to_a_copy_of_its_own() {
    let (mut doc, _, objects) = document(&[(0.0, 10.0), (30.0, 4.0)]);
    let [first, second] = objects[..] else {
        unreachable!()
    };
    // The second object draws the first one's rectangle and fill.
    let geometry = path_object::GEOMETRY.index();
    let paints = path_object::PAINTS.index();
    let rectangle = from_of(&doc, into(&doc, first, geometry));
    let fill = from_of(&doc, into(&doc, first, paints));
    cut(&mut doc, second, geometry);
    cut(&mut doc, second, paints);
    doc.link(rectangle, SocketRef::new(second, geometry))
        .expect("linked");
    doc.link(fill, SocketRef::new(second, paints))
        .expect("linked");
    let shared = [
        Deviation::Shared(into(&doc, second, geometry)),
        Deviation::Shared(into(&doc, second, paints)),
    ];
    assert_eq!(ops::customization(&doc, second), shared);
    assert!(ops::is_customized(&doc, first));
    let drawn = bounds(&doc, second);
    reset(&mut doc, &[second]);
    // Its own copies draw what it drew, and the first object has its nodes to itself again.
    assert_eq!(bounds(&doc, second), drawn);
    assert_ne!(from_of(&doc, into(&doc, second, geometry)), rectangle);
    assert_ne!(from_of(&doc, into(&doc, second, paints)), fill);
    assert_eq!(ops::customization(&doc, first), []);
}

#[test]
fn what_measures_an_objects_paint_or_geometry_shares_neither() {
    let (mut doc, _, objects) = document(&[(0.0, 10.0)]);
    let object = objects[0];
    let shape = from_of(&doc, into(&doc, object, path_object::GEOMETRY.index()));
    let paint = from_of(&doc, into(&doc, object, path_object::PAINTS.index()));
    let region = doc.add_node(paint_to_geometry::KIND).expect("a region");
    let info = doc.add_node(geometry_info::KIND).expect("a Geometry Info");
    for (from, node, input) in [
        (shape, region, paint_to_geometry::GEOMETRY.index()),
        (paint, region, paint_to_geometry::PAINT.index()),
        (shape, info, geometry_info::GEOMETRY.index()),
    ] {
        doc.link(from, SocketRef::new(node, input)).expect("linked");
    }
    all_canonical(&doc);
    // Removed from the object, the paint stays for the region.
    ops::remove_paint(&mut doc, object, paint.node).expect("removed");
    assert!(doc.graph().node(paint.node).is_some());
    let covered = SocketRef::new(region, paint_to_geometry::PAINT.index());
    assert_eq!(doc.graph().links_into(covered).len(), 1);
    // A second object it paints shares it.
    let page = ops::add_page(&mut doc).expect("a page");
    let other = Shape::Rectangle(Vector::new(4.0, 4.0));
    let other = ops::add_shape(&mut doc, page.stack, other).expect("a square");
    let paints = path_object::PAINTS.index();
    for painted in [object, other] {
        doc.link(paint, SocketRef::new(painted, paints))
            .expect("linked");
    }
    let shared = Deviation::Shared(into(&doc, object, paints));
    assert_eq!(ops::customization(&doc, object), [shared]);
}

#[test]
fn a_layer_on_a_detour_or_in_two_holders_goes_back_to_one_stack() {
    // Review of part 4: the group lies off the origin, so that a layer out of it would move.
    let (mut doc, stack, objects) = document(&[(20.0, 10.0), (30.0, 4.0), (60.0, 4.0)]);
    let [below, through, twice] = objects[..] else {
        unreachable!()
    };
    // One reaches its stack through a Blend node, in place of its own entry.
    let layer = path_object::LAYER.index();
    let entered = out(&doc, through, layer);
    unlink(&mut doc, entered);
    let node = doc.add_node(blend::KIND).expect("a blend");
    let detour = doc
        .link(
            SocketRef::new(through, layer),
            SocketRef::new(node, blend::SOURCE.index()),
        )
        .expect("linked");
    doc.link(
        SocketRef::new(node, blend::LAYER.index()),
        SocketRef::new(stack, merge::LAYERS.index()),
    )
    .expect("linked");
    assert_eq!(
        ops::customization(&doc, through),
        [Deviation::Detour(detour)]
    );
    // Another enters its stack and a group's.
    let group = ops::group(&mut doc, &[below]).expect("grouped");
    let content = from_of(&doc, into(&doc, group, group_object::CONTENT.index()));
    doc.link(
        SocketRef::new(twice, layer),
        SocketRef::new(content.node, merge::LAYERS.index()),
    )
    .expect("linked");
    assert_eq!(ops::customization(&doc, twice), [Deviation::Holders]);
    let drawn = [bounds(&doc, through), bounds(&doc, twice)];
    reset(&mut doc, &[through, twice]);
    // Each lies in the page's stack alone, the detoured one just above where the Blend enters.
    let order: Vec<NodeId> = ops::layers(&doc, stack).map(|(_, layer)| layer).collect();
    assert_eq!(order, [group, twice, node, through]);
    assert_eq!(ops::layers(&doc, content.node).count(), 1);
    // Where they were in the world.
    assert_eq!([bounds(&doc, through), bounds(&doc, twice)], drawn);
}

#[test]
fn missing_unstacked_and_foreign_inputs_are_filled_wrapped_or_dropped() {
    let (mut doc, stack, objects) = document(&[(0.0, 10.0), (30.0, 4.0), (60.0, 4.0)]);
    let [bare, held, target] = objects[..] else {
        unreachable!()
    };
    // No geometry: an empty path takes its place.
    cut(&mut doc, bare, path_object::GEOMETRY.index());
    let missing = SocketRef::new(bare, path_object::GEOMETRY.index());
    assert_eq!(
        ops::customization(&doc, bare),
        [Deviation::Missing(missing)]
    );
    // A group whose content is an object's layer, no stack.
    let group = ops::group(&mut doc, &[held]).expect("grouped");
    let content = into(&doc, group, group_object::CONTENT.index());
    let stack_of_group = from_of(&doc, content).node;
    unlink(&mut doc, content);
    let entered = out(&doc, held, path_object::LAYER.index());
    unlink(&mut doc, entered);
    let unstacked = doc
        .link(
            SocketRef::new(held, path_object::LAYER.index()),
            SocketRef::new(group, group_object::CONTENT.index()),
        )
        .expect("linked");
    doc.apply(Edit::RemoveNode(stack_of_group))
        .expect("removed");
    assert_eq!(
        ops::customization(&doc, group),
        [Deviation::Unstacked(unstacked)]
    );
    // Review of part 4: its layer is held there, by the group itself.
    assert_eq!(ops::customization(&doc, held), []);
    let drawn = bounds(&doc, held);
    // A mask through a geometry's coverage, no object's layer.
    let outline = doc.add_node(coverage::KIND).expect("a coverage");
    let rectangle = from_of(&doc, into(&doc, target, path_object::GEOMETRY.index()));
    let shape = doc
        .add_node(koebi_doc::kinds::rectangle::KIND)
        .expect("a rectangle");
    doc.link(
        SocketRef::new(shape, rectangle.index),
        SocketRef::new(outline, coverage::GEOMETRY.index()),
    )
    .expect("linked");
    let foreign = doc
        .link(
            SocketRef::new(outline, coverage::COVERAGE.index()),
            SocketRef::new(target, path_object::MASKS.index()),
        )
        .expect("linked");
    assert_eq!(
        ops::customization(&doc, target),
        [Deviation::Foreign(foreign)]
    );
    // An instance of an object's placed layer, not its local one.
    let instance =
        ops::duplicate_linked(&mut doc, &[target], Vector::ZERO).expect("linked")[0].copy;
    let source = instance_object::SOURCE.index();
    cut(&mut doc, instance, source);
    let placed = doc
        .link(
            SocketRef::new(target, path_object::LAYER.index()),
            SocketRef::new(instance, source),
        )
        .expect("linked");
    assert_eq!(
        ops::customization(&doc, instance),
        [Deviation::Foreign(placed)]
    );
    // The target's layer feeds the instance too: a detour.
    assert_eq!(
        ops::customization(&doc, target)[0],
        Deviation::Detour(placed)
    );
    reset(&mut doc, &[bare, held, group, target, instance]);
    assert_eq!(bounds(&doc, bare), None);
    // The group holds its object again, in a stack of its own, where it was drawn.
    assert_eq!(ops::held(&doc, held), Some(ops::Held::Member(group)));
    assert_eq!(bounds(&doc, held), drawn);
    assert_eq!(ops::masks(&doc, target).count(), 0);
    assert_eq!(doc.graph().links_into(SocketRef::new(instance, source)), []);
    assert!(ops::layers(&doc, stack).any(|(_, layer)| layer == group));
}

#[test]
fn a_shared_modifier_is_copied_with_what_feeds_it() {
    let (mut doc, _, objects) = document(&[(0.0, 10.0), (30.0, 4.0)]);
    let [first, second] = objects[..] else {
        unreachable!()
    };
    // The first object's rectangle goes through a modifier, which the second draws too.
    let geometry = path_object::GEOMETRY.index();
    let rectangle = from_of(&doc, into(&doc, first, geometry));
    cut(&mut doc, first, geometry);
    cut(&mut doc, second, geometry);
    let modifier = doc.add_node(transform_geometry::KIND).expect("a modifier");
    doc.link(
        rectangle,
        SocketRef::new(modifier, transform_geometry::GEOMETRY.index()),
    )
    .expect("linked");
    let result = SocketRef::new(modifier, transform_geometry::RESULT.index());
    doc.link(result, SocketRef::new(first, geometry))
        .expect("linked");
    doc.link(result, SocketRef::new(second, geometry))
        .expect("linked");
    assert_eq!(
        ops::customization(&doc, first),
        [Deviation::Shared(into(&doc, first, geometry))]
    );
    let drawn = bounds(&doc, second);
    reset(&mut doc, &[second]);
    // A chain of its own: a copy of the modifier, then one of the rectangle.
    let own = from_of(&doc, into(&doc, second, geometry)).node;
    assert_ne!(own, modifier);
    let source = from_of(&doc, into(&doc, own, transform_geometry::GEOMETRY.index()));
    assert_ne!(source, rectangle);
    assert_eq!(bounds(&doc, second), drawn);
    assert_eq!(ops::customization(&doc, first), []);
}

#[test]
fn a_shared_stack_or_mask_is_copied_and_what_it_holds_enters_both() {
    let (mut doc, _, objects) = document(&[(0.0, 10.0), (0.0, 10.0), (0.0, 4.0), (2.0, 4.0)]);
    let [host, other, inside, mask] = objects[..] else {
        unreachable!()
    };
    ops::clip_inside(&mut doc, &[inside], host).expect("clipped");
    ops::use_as_mask(&mut doc, &[mask], host).expect("masked");
    // The other object clips and masks through the host's own nodes.
    let clipped = path_object::CLIPPED.index();
    let masks = path_object::MASKS.index();
    doc.link(
        from_of(&doc, into(&doc, host, clipped)),
        SocketRef::new(other, clipped),
    )
    .expect("linked");
    doc.link(
        from_of(&doc, into(&doc, host, masks)),
        SocketRef::new(other, masks),
    )
    .expect("linked");
    let shared = [
        Deviation::Shared(into(&doc, other, clipped)),
        Deviation::Shared(into(&doc, other, masks)),
    ];
    assert_eq!(ops::customization(&doc, other), shared);
    reset(&mut doc, &[other]);
    // What they hold now enters two holders, which their own reset leaves to the first.
    assert_eq!(ops::customization(&doc, host), []);
    assert_eq!(ops::customization(&doc, inside), [Deviation::Holders]);
    assert_eq!(ops::customization(&doc, mask), [Deviation::Holders]);
    reset(&mut doc, &[inside, mask]);
    let held = |doc: &Document| {
        assert_eq!(ops::held(doc, inside), Some(ops::Held::Clipped(host)));
        assert_eq!(ops::held(doc, mask), Some(ops::Held::Mask(host)));
        // The other object's clip stack, left empty, is gone; its mask's coverage too.
        assert_eq!(doc.graph().links_into(SocketRef::new(other, clipped)), []);
        assert_eq!(ops::masks(doc, other).count(), 0);
    };
    held(&doc);
    // Review of part 4: reset at once, those the first repair customizes are repaired too.
    assert!(doc.undo() && doc.undo());
    assert_eq!(ops::customization(&doc, inside), []);
    reset(&mut doc, &[other, inside, mask]);
    held(&doc);
}

/// Review of part 4: what an object clips, linked straight into it, and a way reaching a
/// group's content straight are put in Merges, each object where it was in the world.
#[test]
fn layers_held_straight_by_a_stack_input_are_stacked_where_they_are() {
    let (mut doc, _, objects) = document(&[(20.0, 10.0), (24.0, 4.0), (60.0, 10.0), (90.0, 4.0)]);
    let [host, inside, member, through] = objects[..] else {
        unreachable!()
    };
    let layer = path_object::LAYER.index();
    let clipped = path_object::CLIPPED.index();
    // The host clips an object linked straight into it, no Merge.
    let entered = out(&doc, inside, layer);
    unlink(&mut doc, entered);
    let straight = doc
        .link(SocketRef::new(inside, layer), SocketRef::new(host, clipped))
        .expect("linked");
    assert_eq!(ops::customization(&doc, inside), []);
    assert_eq!(
        ops::customization(&doc, host),
        [Deviation::Unstacked(straight)]
    );
    // A group's content is a Blend node, the way of an object in no stack else.
    let group = ops::group(&mut doc, &[member]).expect("grouped");
    let content = SocketRef::new(group, group_object::CONTENT.index());
    let merge = from_of(&doc, into(&doc, group, group_object::CONTENT.index())).node;
    doc.apply(Edit::RemoveNode(merge)).expect("removed");
    let entered = out(&doc, through, layer);
    unlink(&mut doc, entered);
    let node = doc.add_node(blend::KIND).expect("a blend");
    let detour = doc
        .link(
            SocketRef::new(through, layer),
            SocketRef::new(node, blend::SOURCE.index()),
        )
        .expect("linked");
    let into_content = doc
        .link(SocketRef::new(node, blend::LAYER.index()), content)
        .expect("linked");
    assert_eq!(
        ops::customization(&doc, through),
        [Deviation::Detour(detour)]
    );
    assert_eq!(
        ops::customization(&doc, group),
        [Deviation::Unstacked(into_content)]
    );
    let drawn = [bounds(&doc, inside), bounds(&doc, through)];
    // In either order, the same: the object enters the group's new Merge above the Blend.
    for objects in [[host, through, group], [group, host, through]] {
        reset(&mut doc, &objects);
        assert_eq!(ops::held(&doc, inside), Some(ops::Held::Clipped(host)));
        assert_eq!(ops::held(&doc, through), Some(ops::Held::Member(group)));
        let merge = from_of(&doc, into(&doc, group, group_object::CONTENT.index())).node;
        let order: Vec<NodeId> = ops::layers(&doc, merge).map(|(_, layer)| layer).collect();
        assert_eq!(order, [node, through]);
        assert_eq!([bounds(&doc, inside), bounds(&doc, through)], drawn);
        assert!(doc.undo());
    }
    // A group of no extent: its new member cannot keep its place, and the reset goes on.
    let flat = Value::Vector(Vector::new(0.0, 1.0));
    ops::set_property(&mut doc, group, group_object::SCALE.index(), flat).expect("scaled");
    reset(&mut doc, &[through]);
    assert_eq!(ops::held(&doc, through), Some(ops::Held::Member(group)));
}

/// Review of part 4: a layer whose way meets an object (an instance it is the source of) lies
/// in no stack once reset, as a source kept aside does.
#[test]
fn a_way_meeting_an_object_leaves_the_layer_aside() {
    let (mut doc, _, objects) = document(&[(0.0, 10.0), (30.0, 4.0)]);
    let [shown, other] = objects[..] else {
        unreachable!()
    };
    let instance = ops::duplicate_linked(&mut doc, &[other], Vector::ZERO).expect("linked")[0].copy;
    let layer = path_object::LAYER.index();
    let entered = out(&doc, shown, layer);
    unlink(&mut doc, entered);
    let source = SocketRef::new(instance, instance_object::SOURCE.index());
    cut(&mut doc, instance, source.index);
    let detour = doc
        .link(SocketRef::new(shown, layer), source)
        .expect("linked");
    assert_eq!(ops::customization(&doc, shown), [Deviation::Detour(detour)]);
    reset(&mut doc, &[shown, instance]);
    let layer = SocketRef::new(shown, layer);
    assert_eq!(doc.graph().links_from(layer).count(), 0);
    assert_eq!(doc.graph().links_into(source), []);
}

/// Review of part 4: a loop through a shared modifier keeps its link kept invalid once the
/// modifier is copied, so that the object keeps its geometry.
#[test]
fn a_loop_through_a_shared_node_keeps_the_same_link_invalid() {
    let (mut doc, _, objects) = document(&[(0.0, 10.0), (30.0, 4.0)]);
    let [object, other] = objects[..] else {
        unreachable!()
    };
    let geometry = path_object::GEOMETRY.index();
    let rectangle = from_of(&doc, into(&doc, object, geometry));
    cut(&mut doc, object, geometry);
    cut(&mut doc, other, geometry);
    let modifier = doc.add_node(boolean::KIND).expect("a modifier");
    doc.link(
        rectangle,
        SocketRef::new(modifier, boolean::GEOMETRY.index()),
    )
    .expect("linked");
    let result = SocketRef::new(modifier, boolean::RESULT.index());
    doc.link(result, SocketRef::new(object, geometry))
        .expect("linked");
    doc.link(result, SocketRef::new(other, geometry))
        .expect("linked");
    // The object's world transform drives its own geometry: read in its space, no loop.
    let space = doc
        .link(
            SocketRef::new(object, path_object::WORLD.index()),
            SocketRef::new(modifier, boolean::SPACE.index()),
        )
        .expect("linked");
    assert!(matches!(
        doc.graph().status(space),
        Some(koebi_doc::LinkStatus::Valid(_))
    ));
    // Its geometry cut by itself: a loop, this link kept invalid.
    let closing = doc
        .link(
            SocketRef::new(object, path_object::WORLD_GEOMETRY.index()),
            SocketRef::new(modifier, boolean::OPERAND.index()),
        )
        .expect("linked");
    assert!(matches!(
        doc.graph().status(closing),
        Some(koebi_doc::LinkStatus::Invalid(_))
    ));
    let drawn = bounds(&doc, object);
    assert!(drawn.is_some());
    reset(&mut doc, &[object]);
    assert_eq!(bounds(&doc, object), drawn);
}

/// Review of part 4: Make Single copies a group the source clips with its members, each in its
/// original's collections, and leaves an object driving the source's geometry the one it is.
#[test]
fn make_single_copies_what_is_clipped_and_leaves_what_drives() {
    let (mut doc, _, objects) = document(&[(0.0, 10.0), (2.0, 4.0), (60.0, 4.0)]);
    let [host, member, driver] = objects[..] else {
        unreachable!()
    };
    let shelf = ops::add_collection(&mut doc, "Shelf", None).expect("a collection");
    ops::move_to_collection(&mut doc, member, Some(shelf)).expect("moved");
    let group = ops::group(&mut doc, &[member]).expect("grouped");
    ops::clip_inside(&mut doc, &[group], host).expect("clipped");
    // The host draws the driver's geometry.
    let geometry = path_object::GEOMETRY.index();
    cut(&mut doc, host, geometry);
    doc.link(
        SocketRef::new(driver, path_object::LOCAL_GEOMETRY.index()),
        SocketRef::new(host, geometry),
    )
    .expect("linked");
    let shown = ops::duplicate_linked(&mut doc, &[host], Vector::ZERO).expect("linked")[0].copy;
    let kinds = [
        path_object::KIND.id,
        group_object::KIND.id,
        instance_object::KIND.id,
    ];
    let objects = |doc: &Document| {
        doc.graph()
            .nodes()
            .filter(|node| kinds.contains(&node.kind().id()))
            .count()
    };
    let before = objects(&doc);
    ops::make_single(&mut doc, shown).expect("made single");
    all_canonical(&doc);
    assert_eq!(from_of(&doc, into(&doc, shown, geometry)).node, driver);
    // A copy of the group and one of its member, nothing else.
    assert_eq!(objects(&doc), before + 2);
    let clip = from_of(&doc, into(&doc, shown, path_object::CLIPPED.index())).node;
    let copies: Vec<NodeId> = ops::layers(&doc, clip).map(|(_, layer)| layer).collect();
    let [copy] = copies[..] else {
        panic!("one object clipped: {copies:?}")
    };
    assert_ne!(copy, group);
    let content = from_of(&doc, into(&doc, copy, group_object::CONTENT.index())).node;
    let members: Vec<NodeId> = ops::layers(&doc, content).map(|(_, layer)| layer).collect();
    let [inner] = members[..] else {
        panic!("one member: {members:?}")
    };
    assert_ne!(inner, member);
    assert_eq!(collections(&doc, inner), ["Shelf"]);
}

/// Review of part 4: an object whose world reads another's through a parent is placed back
/// after it, whatever their holders: the group carried by an object a reset moves into a
/// nested group stays where it was, and its member with it.
#[test]
fn objects_are_placed_back_after_what_they_lie_under() {
    let (mut doc, _, objects) = document(&[(40.0, 4.0), (0.0, 4.0), (80.0, 4.0)]);
    let [inner, member, driver] = objects[..] else {
        unreachable!()
    };
    // Group K, off the origin, inside group J.
    let k = ops::group(&mut doc, &[inner]).expect("grouped");
    ops::group(&mut doc, &[k]).expect("grouped");
    let content = from_of(&doc, into(&doc, k, group_object::CONTENT.index())).node;
    // The driver, in no stack, reaches K's stack through a Blend.
    let layer = path_object::LAYER.index();
    let entered = out(&doc, driver, layer);
    unlink(&mut doc, entered);
    let node = doc.add_node(blend::KIND).expect("a blend");
    doc.link(
        SocketRef::new(driver, layer),
        SocketRef::new(node, blend::SOURCE.index()),
    )
    .expect("linked");
    doc.link(
        SocketRef::new(node, blend::LAYER.index()),
        SocketRef::new(content, merge::LAYERS.index()),
    )
    .expect("linked");
    // A group of the member, parented to the driver.
    let carried = ops::group(&mut doc, &[member]).expect("grouped");
    ops::parent(&mut doc, carried, driver).expect("parented");
    let drawn = [bounds(&doc, member), bounds(&doc, driver)];
    reset(&mut doc, &[driver]);
    assert_eq!(ops::held(&doc, driver), Some(ops::Held::Member(k)));
    assert_eq!([bounds(&doc, member), bounds(&doc, driver)], drawn);
}

/// Review of part 4: a layer straight in a page's content goes into a Merge there, drawn where
/// it was.
#[test]
fn a_layer_straight_in_a_page_s_content_goes_into_a_stack_there() {
    let (mut doc, stack, objects) = document(&[(20.0, 10.0)]);
    let [object] = objects[..] else {
        unreachable!()
    };
    let content = doc
        .graph()
        .links_from(SocketRef::new(stack, merge::LAYER.index()))
        .next()
        .expect("the page's content")
        .to;
    let drawn = bounds(&doc, object);
    doc.apply(Edit::RemoveNode(stack)).expect("removed");
    let straight = doc
        .link(SocketRef::new(object, path_object::LAYER.index()), content)
        .expect("linked");
    assert_eq!(
        ops::customization(&doc, object),
        [Deviation::Detour(straight)]
    );
    reset(&mut doc, &[object]);
    let merge = from_of(&doc, doc.graph().links_into(content)[0]).node;
    let layers: Vec<NodeId> = ops::layers(&doc, merge).map(|(_, layer)| layer).collect();
    assert_eq!(layers, [object]);
    assert_eq!(bounds(&doc, object), drawn);
}

/// Review of part 4: an object whose parent is driven by a value node has that node's space,
/// whatever holds it: a reset leaves it where it is.
#[test]
fn an_object_whose_parent_a_value_drives_stays_where_it_is() {
    let (mut doc, _, objects) = document(&[(30.0, 4.0), (60.0, 4.0)]);
    let [held, _] = objects[..] else {
        unreachable!()
    };
    let group = ops::group(&mut doc, &[held]).expect("grouped");
    let value = doc.add_node(transform::KIND).expect("a transform");
    let shift = Value::Vector(Vector::new(5.0, 5.0));
    doc.apply(Edit::SetInput {
        node: value,
        index: transform::LOCATION.index(),
        value: shift,
    })
    .expect("set");
    doc.link(
        SocketRef::new(value, transform::TRANSFORM.index()),
        SocketRef::new(held, path_object::PARENT.index()),
    )
    .expect("linked");
    // The group's content straight its member's layer.
    let content = into(&doc, group, group_object::CONTENT.index());
    let stack = from_of(&doc, content).node;
    doc.apply(Edit::RemoveNode(stack)).expect("removed");
    doc.link(
        SocketRef::new(held, path_object::LAYER.index()),
        SocketRef::new(group, group_object::CONTENT.index()),
    )
    .expect("linked");
    let drawn = bounds(&doc, held);
    reset(&mut doc, &[group]);
    assert_eq!(ops::held(&doc, held), Some(ops::Held::Member(group)));
    assert_eq!(bounds(&doc, held), drawn);
}
