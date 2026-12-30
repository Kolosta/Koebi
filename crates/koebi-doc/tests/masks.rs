//! Masks and clips (ADR 0028, *Masks and clips*): objects clipped inside another, used as masks
//! of another, released, a group clipping to its first child. What shows is checked through
//! evaluation, before and after each operation and after undoing it; what an object holds moves
//! with it, goes when it goes and comes along when it is copied, and is found from it.

use koebi_doc::eval::{Evaluator, Program, Step, StepCoverage, StepId};
use koebi_doc::kinds::{merge, path_object};
use koebi_doc::ops::{self, Held, OpError, Shape};
use koebi_doc::transforms::{self, close};
use koebi_doc::{Collections, Document, Graph, MergeEntry, NodeId, SocketRef};
use koebi_geom::{Affine, Vector};

/// A document of one page holding the rectangles of `sizes`, each centered on its place, bottom
/// first.
fn document(rectangles: &[(f64, f64, f64)]) -> (Document, NodeId, Vec<NodeId>) {
    let (mut doc, page) = ops::new_document().expect("a document");
    let objects = rectangles
        .iter()
        .map(|&(x, y, side)| {
            let shape = Shape::Rectangle(Vector::new(side, side));
            let object = ops::add_shape(&mut doc, page.stack, shape).expect("a shape");
            ops::set_location(&mut doc, object, Vector::new(x, y)).expect("placed");
            object
        })
        .collect();
    (doc, page.stack, objects)
}

/// What a document holds, to compare after undoing.
fn content(doc: &Document) -> (Graph, Collections) {
    let (graph, collections, ..) = doc.content();
    (graph.clone(), collections.clone())
}

/// What the first page draws, as a tree: an object's name for what it draws, `[…]` for a
/// merge, `mask(content | coverage)` for a mask, `outline` for an outline's coverage.
fn shown(doc: &Document, names: &[(NodeId, &str)]) -> String {
    let mut evaluator = Evaluator::new();
    let program = evaluator.programs(doc)[0].clone();
    program
        .root()
        .map_or_else(String::new, |root| tree(&program, root, names))
}

fn tree(program: &Program, id: StepId, names: &[(NodeId, &str)]) -> String {
    let name = |object: Option<NodeId>| {
        names
            .iter()
            .find(|(named, _)| Some(*named) == object)
            .map_or("?", |(_, name)| name)
            .to_owned()
    };
    let again = |id: StepId| tree(program, id, names);
    match &program.steps()[id.0] {
        Step::Draw(draw) => name(draw.object),
        Step::ViewStroke(stroke) => name(stroke.object),
        Step::Pattern { object, .. } => name(*object),
        Step::Merge(inputs) => {
            let inner: Vec<String> = inputs.iter().map(|input| again(input.step)).collect();
            format!("[{}]", inner.join(", "))
        }
        Step::Blend {
            backdrop, source, ..
        } => format!("blend({} | {})", again(*backdrop), again(*source)),
        Step::Mask {
            content, coverage, ..
        } => {
            let coverage = match coverage {
                StepCoverage::Outline { .. } => "outline".to_owned(),
                StepCoverage::Layer(layer) => again(*layer),
            };
            format!("mask({} | {coverage})", again(*content))
        }
    }
}

fn world(doc: &Document, object: NodeId) -> Affine {
    transforms::world(doc.graph(), object)
}

#[test]
fn objects_clipped_inside_another_show_inside_what_it_draws_over_it() {
    let (mut doc, stack, objects) =
        document(&[(0.0, 0.0, 10.0), (2.0, 0.0, 20.0), (0.0, 30.0, 4.0)]);
    let [host, wide, aside] = objects[..] else {
        unreachable!()
    };
    let names = [(host, "host"), (wide, "wide"), (aside, "aside")];
    assert_eq!(shown(&doc, &names), "[host, wide, aside]");
    let before = content(&doc);
    let worlds = [world(&doc, wide), world(&doc, aside)];
    ops::clip_inside(&mut doc, &[wide, aside], host).expect("clipped");
    // Each clipped layer, inside the host's outline, over it: blending onto it as it would.
    assert_eq!(
        shown(&doc, &names),
        "[host, mask(wide | outline), mask(aside | outline)]"
    );
    assert_eq!(ops::held(&doc, wide), Some(Held::Clipped(host)));
    let clip = ops::clip_stack(&doc, host).expect("a clip stack");
    let clipped: Vec<NodeId> = ops::layers(&doc, clip).map(|(_, layer)| layer).collect();
    assert_eq!(clipped, [wide, aside]);
    assert_eq!(
        ops::layers(&doc, stack).map(|(_, l)| l).collect::<Vec<_>>(),
        [host]
    );
    // Where they were in the world, and under the host from then on: they move with it.
    assert!(close(world(&doc, wide), worlds[0], 1e-9));
    assert!(close(world(&doc, aside), worlds[1], 1e-9));
    assert_eq!(transforms::above(doc.graph(), wide), Some(host));
    ops::set_location(&mut doc, host, Vector::new(5.0, 0.0)).expect("moved");
    let moved = Affine::translate(Vector::new(5.0, 0.0)) * worlds[0];
    assert!(close(world(&doc, wide), moved, 1e-9));
    assert!(doc.undo());
    // One undo step.
    assert!(doc.undo());
    assert_eq!(content(&doc), before);
    assert_eq!(shown(&doc, &names), "[host, wide, aside]");
}

#[test]
fn a_mask_shows_what_it_masks_where_it_draws_and_draws_nothing_itself() {
    let (mut doc, _, objects) = document(&[(0.0, 0.0, 10.0), (3.0, 0.0, 4.0)]);
    let [target, mask] = objects[..] else {
        unreachable!()
    };
    let names = [(target, "target"), (mask, "mask")];
    let before = content(&doc);
    ops::use_as_mask(&mut doc, &[mask], target).expect("masked");
    assert_eq!(shown(&doc, &names), "mask(target | mask)");
    assert_eq!(ops::held(&doc, mask), Some(Held::Mask(target)));
    let coverages: Vec<NodeId> = ops::masks(&doc, target).map(|(_, from)| from).collect();
    assert_eq!(coverages.len(), 1);
    assert_eq!(ops::mask_object(&doc, coverages[0]), Some(mask));
    // Hidden, a mask masks nothing.
    ops::set_visible(&mut doc, mask, false).expect("hidden");
    assert_eq!(shown(&doc, &names), "target");
    assert!(doc.undo());
    assert!(doc.undo());
    assert_eq!(content(&doc), before);
}

#[test]
fn masks_apply_in_order_after_what_an_object_clips() {
    let (mut doc, _, objects) = document(&[
        (0.0, 0.0, 10.0),
        (0.0, 0.0, 6.0),
        (1.0, 0.0, 8.0),
        (2.0, 0.0, 8.0),
    ]);
    let [host, inside, first, second] = objects[..] else {
        unreachable!()
    };
    let names = [
        (host, "host"),
        (inside, "inside"),
        (first, "first"),
        (second, "second"),
    ];
    ops::clip_inside(&mut doc, &[inside], host).expect("clipped");
    ops::use_as_mask(&mut doc, &[first, second], host).expect("masked");
    assert_eq!(
        shown(&doc, &names),
        "mask(mask([host, mask(inside | outline)] | first) | second)"
    );
}

#[test]
fn released_objects_go_back_above_what_held_them_and_an_empty_clip_stack_goes() {
    let (mut doc, stack, objects) = document(&[
        (0.0, 0.0, 10.0),
        (0.0, 0.0, 4.0),
        (5.0, 0.0, 4.0),
        (9.0, 9.0, 2.0),
    ]);
    let [host, clipped, mask, top] = objects[..] else {
        unreachable!()
    };
    ops::clip_inside(&mut doc, &[clipped], host).expect("clipped");
    ops::use_as_mask(&mut doc, &[mask], host).expect("masked");
    let worlds = [world(&doc, clipped), world(&doc, mask)];
    let before = content(&doc);
    ops::release(&mut doc, &[clipped, mask, top]).expect("released");
    // Top first as they drew: its masks, then what it clipped.
    let order: Vec<NodeId> = ops::layers(&doc, stack).map(|(_, layer)| layer).collect();
    assert_eq!(order, [host, clipped, mask, top]);
    assert_eq!(ops::clip_stack(&doc, host), None);
    assert_eq!(ops::masks(&doc, host).count(), 0);
    assert!(close(world(&doc, clipped), worlds[0], 1e-9));
    assert!(close(world(&doc, mask), worlds[1], 1e-9));
    assert_eq!(ops::held(&doc, clipped), None);
    // One undo step; what is held by nothing releases nothing.
    assert!(doc.undo());
    assert_eq!(content(&doc), before);
    let unchanged = content(&doc);
    ops::release(&mut doc, &[top]).expect("nothing to release");
    assert_eq!(content(&doc), unchanged);
}

#[test]
fn a_group_clipping_to_its_first_child_clips_those_above_its_bottom_one() {
    let (mut doc, _, objects) = document(&[(0.0, 0.0, 10.0), (0.0, 0.0, 6.0), (4.0, 0.0, 6.0)]);
    let [frame, a, b] = objects[..] else {
        unreachable!()
    };
    let group = ops::group(&mut doc, &[frame, a, b]).expect("grouped");
    let names = [(frame, "frame"), (a, "a"), (b, "b")];
    assert_eq!(shown(&doc, &names), "[frame, a, b]");
    let before = content(&doc);
    ops::set_clip_to_first(&mut doc, group, true).expect("clipping");
    assert!(ops::clips_to_first(&doc, group));
    assert_eq!(
        shown(&doc, &names),
        "[frame, mask(a | outline), mask(b | outline)]"
    );
    // Objects added later are clipped too.
    let inside = ops::stack_in(&doc, group).expect("its stack");
    let later =
        ops::add_shape(&mut doc, inside, Shape::Rectangle(Vector::new(2.0, 2.0))).expect("a shape");
    let names = [(frame, "frame"), (a, "a"), (b, "b"), (later, "later")];
    assert_eq!(
        shown(&doc, &names),
        "[frame, mask(a | outline), mask(b | outline), mask(later | outline)]"
    );
    assert!(doc.undo());
    assert!(doc.undo());
    assert_eq!(content(&doc), before);
    // Setting it as it is changes nothing; a path object has no such setting.
    ops::set_clip_to_first(&mut doc, group, false).expect("as it is");
    assert_eq!(content(&doc), before);
    assert_eq!(
        ops::set_clip_to_first(&mut doc, frame, true),
        Err(OpError::WrongKind(frame))
    );
}

#[test]
fn what_an_object_holds_goes_with_it_and_comes_along_when_it_is_copied() {
    let (mut doc, stack, objects) = document(&[(0.0, 0.0, 10.0), (0.0, 0.0, 4.0), (3.0, 0.0, 4.0)]);
    let [host, clipped, mask] = objects[..] else {
        unreachable!()
    };
    ops::clip_inside(&mut doc, &[clipped], host).expect("clipped");
    ops::use_as_mask(&mut doc, &[mask], host).expect("masked");
    let nodes = doc.graph().nodes().count();
    let copies = ops::duplicate(&mut doc, &[host], ops::COPY_STEP).expect("duplicated");
    let copy = copies[0].copy;
    let copied = ops::layers(&doc, ops::clip_stack(&doc, copy).expect("a clip stack"))
        .map(|(_, layer)| layer)
        .collect::<Vec<_>>();
    assert_eq!(copied.len(), 1);
    assert_ne!(copied[0], clipped);
    let mask_copy = ops::masks(&doc, copy)
        .find_map(|(_, from)| ops::mask_object(&doc, from))
        .expect("a mask");
    assert_ne!(mask_copy, mask);
    // The host, what it clips and its mask, each with its rectangle and fill, its clip stack
    // and the mask's coverage.
    assert_eq!(doc.graph().nodes().count(), nodes + 11);
    // Deleted, the copy takes what it holds along.
    ops::delete(&mut doc, copy).expect("deleted");
    assert_eq!(doc.graph().nodes().count(), nodes);
    // Deleting a mask leaves what it masked unmasked; deleting the last clipped drops the stack.
    ops::delete(&mut doc, mask).expect("deleted");
    assert_eq!(ops::masks(&doc, host).count(), 0);
    ops::delete(&mut doc, clipped).expect("deleted");
    assert_eq!(ops::clip_stack(&doc, host), None);
    assert_eq!(
        ops::layers(&doc, stack).map(|(_, l)| l).collect::<Vec<_>>(),
        [host]
    );
}

#[test]
fn an_instance_of_an_object_shows_what_it_clips_and_its_masks() {
    let (mut doc, _, objects) = document(&[(0.0, 0.0, 10.0), (0.0, 0.0, 4.0), (3.0, 0.0, 4.0)]);
    let [host, clipped, mask] = objects[..] else {
        unreachable!()
    };
    ops::clip_inside(&mut doc, &[clipped], host).expect("clipped");
    ops::use_as_mask(&mut doc, &[mask], host).expect("masked");
    let linked =
        ops::duplicate_linked(&mut doc, &[host], ops::COPY_STEP).expect("an instance")[0].copy;
    // The instance takes nothing of its own: what it shows is its source's.
    assert_eq!(ops::clip_stack(&doc, linked), None);
    assert_eq!(ops::masks(&doc, linked).count(), 0);
    let names = [
        (host, "host"),
        (clipped, "clipped"),
        (mask, "mask"),
        (linked, "linked"),
    ];
    assert_eq!(
        shown(&doc, &names),
        "[mask([host, mask(clipped | outline)] | mask), \
         mask([linked, mask(linked | outline)] | linked)]"
    );
}

#[test]
fn what_an_object_holds_is_every_object_held_by_it_and_no_other() {
    let sides = [
        (0.0, 0.0, 10.0),
        (0.0, 0.0, 4.0),
        (3.0, 0.0, 4.0),
        (6.0, 0.0, 2.0),
    ];
    let (mut doc, _, objects) = document(&[sides[0], sides[1], sides[2], sides[3], sides[3]]);
    let [host, clipped, mask, a, b] = objects[..] else {
        unreachable!()
    };
    // A host clipping one object and masked by another, groups nested, and the mask's layer
    // entering the inner group's stack as well, after the coverage that masks the host.
    ops::clip_inside(&mut doc, &[clipped], host).expect("clipped");
    ops::use_as_mask(&mut doc, &[mask], host).expect("masked");
    let inner = ops::group(&mut doc, &[a, b]).expect("grouped");
    let outer = ops::group(&mut doc, &[inner, host]).expect("grouped");
    let stack = ops::stack_in(&doc, inner).expect("the group's stack");
    let layer = SocketRef::new(mask, path_object::LAYER.index());
    doc.link(layer, SocketRef::new(stack, merge::LAYERS.index()))
        .expect("a second place");
    // Issue #422: what every node holds, as a scan of every node finds it, nodes that are no
    // object holding nothing.
    let graph = doc.graph();
    let every: Vec<NodeId> = graph.nodes().map(koebi_doc::Node::id).collect();
    for &node in &every {
        let held_by_it: Vec<NodeId> = (every.iter().copied())
            .filter(|&other| transforms::holder(graph, other) == Some(node))
            .collect();
        assert_eq!(ops::holds(&doc, node), held_by_it, "{node:?}");
        let how = |other| ops::held(&doc, other).map(Held::holder);
        assert!(held_by_it.iter().all(|&other| how(other) == Some(node)));
    }
    assert_eq!(ops::holds(&doc, host), [clipped, mask]);
    assert_eq!(ops::holds(&doc, inner), [a, b]);
    assert_eq!(ops::holds(&doc, outer), [host, inner]);
    // Deleting the inner group takes its members, not the mask its stack shows as well.
    let exists = |doc: &Document, node: NodeId| doc.graph().node(node).is_some();
    let before = content(&doc);
    ops::delete(&mut doc, inner).expect("deleted");
    assert!(![inner, a, b].iter().any(|&node| exists(&doc, node)));
    assert!(
        [outer, host, clipped, mask]
            .iter()
            .all(|&node| exists(&doc, node))
    );
    assert!(doc.undo());
    assert_eq!(content(&doc), before);
    // Deleting the outer group takes everything it holds, down to the host's clip and mask.
    ops::delete(&mut doc, outer).expect("deleted");
    let objects = [outer, inner, host, clipped, mask, a, b];
    assert!(!objects.iter().any(|&node| exists(&doc, node)));
}

/// Links the layer of `object` into the clip stack of `holder`, as a Node Graph does: a link
/// that closes a cycle is kept (ADR 0028).
fn into_clip_stack(doc: &mut Document, object: NodeId, holder: NodeId) {
    let stack = ops::clip_stack(doc, holder).expect("a clip stack");
    let layer = SocketRef::new(object, path_object::LAYER.index());
    doc.link(layer, SocketRef::new(stack, merge::LAYERS.index()))
        .expect("linked");
}

#[test]
fn deleting_objects_that_hold_one_another_ends() {
    // Issue #424. One object holding itself: linked into its own clip stack.
    let sides = [(0.0, 0.0, 10.0), (0.0, 0.0, 4.0), (8.0, 0.0, 2.0)];
    let (mut doc, _, objects) = document(&sides);
    let [a, b, c] = objects[..] else {
        unreachable!()
    };
    ops::clip_inside(&mut doc, &[b], a).expect("clipped");
    into_clip_stack(&mut doc, a, a);
    assert_eq!(transforms::holder(doc.graph(), a), Some(a));
    let before = content(&doc);
    ops::delete(&mut doc, a).expect("deleted");
    assert!(doc.graph().node(a).is_none() && doc.graph().node(b).is_none());
    assert!(doc.graph().node(c).is_some());
    assert!(doc.undo());
    assert_eq!(content(&doc), before);
    // Two objects holding each other: a clips b, and a lies in b's clip stack too.
    let (mut doc, _, objects) = document(&sides);
    let [a, b, c] = objects[..] else {
        unreachable!()
    };
    ops::clip_inside(&mut doc, &[b], a).expect("clipped");
    ops::clip_inside(&mut doc, &[c], b).expect("clipped");
    into_clip_stack(&mut doc, a, b);
    let graph = doc.graph();
    assert_eq!(transforms::holder(graph, b), Some(a));
    assert_eq!(transforms::holder(graph, a), Some(b));
    let before = content(&doc);
    ops::delete(&mut doc, a).expect("deleted");
    assert!(
        [a, b, c]
            .iter()
            .all(|&object| doc.graph().node(object).is_none())
    );
    assert!(doc.undo());
    assert_eq!(content(&doc), before);
}

#[test]
fn an_object_never_clips_or_masks_what_holds_it() {
    let (mut doc, stack, objects) = document(&[(0.0, 0.0, 10.0), (0.0, 0.0, 4.0)]);
    let [host, inner] = objects[..] else {
        unreachable!()
    };
    ops::clip_inside(&mut doc, &[inner], host).expect("clipped");
    let before = content(&doc);
    assert_eq!(
        ops::clip_inside(&mut doc, &[host], inner),
        Err(OpError::Cycle)
    );
    assert_eq!(
        ops::use_as_mask(&mut doc, &[host], inner),
        Err(OpError::Cycle)
    );
    assert_eq!(
        ops::clip_inside(&mut doc, &[host], host),
        Err(OpError::WrongKind(host))
    );
    assert_eq!(content(&doc), before);
    // What a drag asks before it drops: what the host draws from, where it may not go.
    let feeding = ops::feeding(&doc, &[host]);
    assert!(feeding.contains(&inner) && feeding.contains(&host));
    assert!(!ops::feeding(&doc, &[inner]).contains(&host));
    // Nor does a group clip what holds it, or a node that is no object clip anything.
    let group = ops::group(&mut doc, &[host]).expect("grouped");
    assert_eq!(
        ops::clip_inside(&mut doc, &[group], inner),
        Err(OpError::Cycle)
    );
    assert_eq!(
        ops::clip_inside(&mut doc, &[inner], stack),
        Err(OpError::WrongKind(stack))
    );
}

#[test]
fn released_together_objects_keep_the_order_they_drew_in() {
    let (mut doc, stack, objects) = document(&[
        (0.0, 0.0, 10.0),
        (0.0, 0.0, 6.0),
        (2.0, 0.0, 6.0),
        (1.0, 0.0, 8.0),
        (3.0, 0.0, 8.0),
    ]);
    let [host, low, high, first, second] = objects[..] else {
        unreachable!()
    };
    ops::clip_inside(&mut doc, &[low, high], host).expect("clipped");
    ops::use_as_mask(&mut doc, &[first, second], host).expect("masked");
    // Asked in any order, they keep theirs: what was clipped bottom first, the masks over it,
    // the first applied on top, as the Outliner lists them.
    ops::release(&mut doc, &[high, second, low, first, high]).expect("released");
    let order: Vec<NodeId> = ops::layers(&doc, stack).map(|(_, layer)| layer).collect();
    assert_eq!(order, [host, low, high, second, first]);
}

#[test]
fn what_a_mask_holds_releases_above_the_nearest_holder_in_a_stack() {
    let (mut doc, stack, objects) = document(&[
        (0.0, 0.0, 10.0),
        (2.0, 0.0, 6.0),
        (2.0, 0.0, 3.0),
        (3.0, 0.0, 2.0),
        (30.0, 0.0, 10.0),
    ]);
    let [target, mask, clipped, inner, other] = objects[..] else {
        unreachable!()
    };
    // A mask clipping an object and masked itself, which no stack holds.
    ops::use_as_mask(&mut doc, &[mask], target).expect("masked");
    ops::clip_inside(&mut doc, &[clipped], mask).expect("clipped");
    ops::use_as_mask(&mut doc, &[inner], mask).expect("masked");
    assert_eq!(ops::held(&doc, clipped), Some(Held::Clipped(mask)));
    assert_eq!(ops::held(&doc, inner), Some(Held::Mask(mask)));
    let worlds = [world(&doc, clipped), world(&doc, inner)];
    let before = content(&doc);
    ops::release(&mut doc, &[clipped, inner]).expect("released");
    let order: Vec<NodeId> = ops::layers(&doc, stack).map(|(_, layer)| layer).collect();
    assert_eq!(order, [target, clipped, inner, other]);
    assert_eq!(ops::held(&doc, mask), Some(Held::Mask(target)));
    assert_eq!(ops::clip_stack(&doc, mask), None);
    assert!(close(world(&doc, clipped), worlds[0], 1e-9));
    assert!(close(world(&doc, inner), worlds[1], 1e-9));
    assert!(doc.undo());
    assert_eq!(content(&doc), before);
    // Moved to another object, the mask of a mask leaves it as well.
    ops::use_as_mask(&mut doc, &[inner], other).expect("masked");
    assert_eq!(ops::held(&doc, inner), Some(Held::Mask(other)));
    assert_eq!(ops::masks(&doc, mask).count(), 0);
    ops::clip_inside(&mut doc, &[clipped], other).expect("clipped");
    assert_eq!(ops::held(&doc, clipped), Some(Held::Clipped(other)));
}

#[test]
fn a_duplicated_mask_masks_the_same_object_and_a_grouped_one_leaves_it() {
    let (mut doc, stack, objects) = document(&[(0.0, 0.0, 10.0), (3.0, 0.0, 4.0)]);
    let [target, mask] = objects[..] else {
        unreachable!()
    };
    ops::use_as_mask(&mut doc, &[mask], target).expect("masked");
    let before = content(&doc);
    let copy = ops::duplicate(&mut doc, &[mask], Vector::ZERO).expect("duplicated")[0].copy;
    assert_eq!(ops::held(&doc, copy), Some(Held::Mask(target)));
    let masking: Vec<Option<NodeId>> = ops::masks(&doc, target)
        .map(|(_, coverage)| ops::mask_object(&doc, coverage))
        .collect();
    assert_eq!(masking, [Some(mask), Some(copy)]);
    assert!(close(world(&doc, copy), world(&doc, mask), 1e-9));
    let names = [(target, "target"), (mask, "mask"), (copy, "copy")];
    assert_eq!(shown(&doc, &names), "mask(mask(target | mask) | copy)");
    assert!(doc.undo());
    assert_eq!(content(&doc), before);
    // Grouped with what it masks, it goes with it; alone, it is released first: one step.
    let group = ops::group(&mut doc, &[target, mask]).expect("grouped");
    assert_eq!(ops::held(&doc, mask), Some(Held::Mask(target)));
    assert_eq!(ops::held(&doc, target), Some(Held::Member(group)));
    assert!(doc.undo());
    let place = world(&doc, mask);
    let group = ops::group(&mut doc, &[mask]).expect("grouped");
    assert_eq!(ops::held(&doc, mask), Some(Held::Member(group)));
    assert_eq!(ops::masks(&doc, target).count(), 0);
    assert!(close(world(&doc, mask), place, 1e-9));
    let order: Vec<NodeId> = ops::layers(&doc, stack).map(|(_, layer)| layer).collect();
    assert_eq!(order, [target, group]);
    assert!(doc.undo());
    assert_eq!(content(&doc), before);
    // Moved in a stack, it is released as well.
    ops::move_to_stack(&mut doc, &[mask], ops::StackPlace::Top(stack)).expect("moved");
    assert_eq!(ops::held(&doc, mask), None);
    assert!(doc.undo());
    assert_eq!(content(&doc), before);
    // Nothing to clip or mask with: nothing changes.
    ops::clip_inside(&mut doc, &[], target).expect("nothing");
    ops::use_as_mask(&mut doc, &[], target).expect("nothing");
    assert_eq!(content(&doc), before);
}

#[test]
fn layers_clipped_to_a_hidden_first_child_hide_with_it() {
    let (mut doc, _, objects) = document(&[(0.0, 0.0, 10.0), (4.0, 0.0, 6.0)]);
    let [frame, inside] = objects[..] else {
        unreachable!()
    };
    let group = ops::group(&mut doc, &[frame, inside]).expect("grouped");
    ops::set_clip_to_first(&mut doc, group, true).expect("clipping");
    let names = [(frame, "frame"), (inside, "inside")];
    assert_eq!(shown(&doc, &names), "[frame, mask(inside | outline)]");
    let hidden = MergeEntry {
        visible: false,
        ..MergeEntry::default()
    };
    ops::set_entry(&mut doc, frame, hidden).expect("hidden");
    assert_eq!(shown(&doc, &names), "");
}

#[test]
fn a_holder_released_with_what_it_holds_leaves_first() {
    let (mut doc, stack, objects) = document(&[(0.0, 0.0, 10.0), (0.0, 0.0, 6.0), (1.0, 0.0, 4.0)]);
    let [host, clipped, mask] = objects[..] else {
        unreachable!()
    };
    ops::clip_inside(&mut doc, &[clipped], host).expect("clipped");
    ops::use_as_mask(&mut doc, &[mask], clipped).expect("masked");
    // Asked first, the mask held by what host clips still leaves after it, and lies above it.
    ops::release(&mut doc, &[mask, clipped]).expect("released");
    assert_eq!(ops::held(&doc, clipped), None);
    assert_eq!(ops::held(&doc, mask), None);
    let order: Vec<NodeId> = ops::layers(&doc, stack).map(|(_, layer)| layer).collect();
    assert_eq!(order, [host, clipped, mask]);
}
