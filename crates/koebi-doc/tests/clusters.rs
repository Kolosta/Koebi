//! Customized clusters (ADR 0028, *Customized clusters*): what operations make stays
//! canonical; a cluster wired otherwise is found, input by input, and Reset to Automatic makes
//! it canonical again in one undo step, keeping what it shows where a canonical cluster can.

use koebi_doc::eval::Evaluator;
use koebi_doc::kinds::{
    blend, coverage, fill, group_object, instance_object, merge, path_object, transform_geometry,
};
use koebi_doc::ops::{self, Deviation, OpError, Shape, StackPlace};
use koebi_doc::{Collections, Document, Edit, Graph, LinkId, NodeId, SocketRef};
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
    let (graph, collections) = doc.content();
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
    assert_eq!(doc.undo_labels().last(), Some("Reset to automatic"));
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
fn a_layer_on_a_detour_or_in_two_holders_goes_back_to_one_stack() {
    let (mut doc, stack, objects) = document(&[(0.0, 10.0), (30.0, 4.0), (60.0, 4.0)]);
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
    // The group holds its object again, in a stack of its own.
    assert_eq!(ops::held(&doc, held), Some(ops::Held::Member(group)));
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
