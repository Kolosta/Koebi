//! What a group clips, beside its own stack, and what becomes of it when the group is ungrouped.

use koebi_doc::eval::Evaluator;
use koebi_doc::kinds::{array, group_object, layer_coverage, merge, object_info, path_object};
use koebi_doc::ops::{self, Deviation, Held, OpError};
use koebi_doc::transforms::{self, close};
use koebi_doc::{Document, NodeId, SocketRef};
use koebi_geom::Vector;

use super::common::{self, along};
use super::{Scene, assert_near, content, linked, scene, shown, square, world};

#[test]
fn what_a_group_clips_draws_over_its_stack_inside_it_and_apart_from_it() {
    let Scene {
        mut doc,
        group,
        members: [low, high],
        others: [first, second],
        ..
    } = scene();
    let names = [
        (low, "low"),
        (high, "high"),
        (first, "first"),
        (second, "second"),
    ];
    assert_eq!(shown(&doc, &names), "[[low, high], first, second]");
    let before = content(&doc);
    let places = [first, second].map(|object| world(&doc, object));
    let steps = doc.undo_labels().count();
    ops::clip_inside(&mut doc, &[first, second], group).expect("clipped");
    assert_eq!(doc.undo_labels().count(), steps + 1, "one step");
    // Over what its stack draws, each inside where that covers.
    assert_eq!(
        shown(&doc, &names),
        "[[low, high], mask(first | [low, high]), mask(second | [low, high])]"
    );
    // Its members and what it clips lie in two stacks.
    assert_eq!(ops::held(&doc, high), Some(Held::Member(group)));
    assert_eq!(ops::held(&doc, first), Some(Held::Clipped(group)));
    let (inside, clip) = (ops::stack_in(&doc, group), ops::clip_stack(&doc, group));
    assert_ne!(inside, clip);
    let layers = |stack: Option<NodeId>| -> Vec<NodeId> {
        ops::layers(&doc, stack.expect("a stack"))
            .map(|(_, layer)| layer)
            .collect()
    };
    assert_eq!(layers(inside), [low, high]);
    assert_eq!(layers(clip), [first, second]);
    let mut held = vec![low, high, first, second];
    held.sort_unstable();
    assert_eq!(ops::holds(&doc, group), held);
    assert_eq!(ops::customization(&doc, group), []);
    // Each where it lay, and moving with the group.
    for (object, place) in [first, second].into_iter().zip(places) {
        assert!(close(world(&doc, object), place, 1e-9));
        assert_eq!(transforms::holder(doc.graph(), object), Some(group));
    }
    assert!(doc.undo());
    assert_eq!(content(&doc), before);
    // Clipping to its first child too, then masked: the first child's clip, what it clips, its
    // masks.
    ops::set_clip_to_first(&mut doc, group, true).expect("clips to it");
    ops::clip_inside(&mut doc, &[first], group).expect("clipped");
    ops::use_as_mask(&mut doc, &[second], group).expect("masked");
    let stack = "[low, mask(high | outline)]";
    assert_eq!(
        shown(&doc, &names),
        format!("mask([{stack}, mask(first | {stack})] | second)")
    );
}

#[test]
fn what_a_group_clips_is_released_above_it_and_its_emptied_clip_stack_goes() {
    let Scene {
        mut doc,
        stack,
        group,
        members: [low, high],
        others: [first, second],
    } = scene();
    ops::clip_inside(&mut doc, &[first], group).expect("clipped");
    let clip = ops::clip_stack(&doc, group).expect("a clip stack");
    let place = world(&doc, first);
    ops::release(&mut doc, &[first]).expect("released");
    let layers: Vec<NodeId> = ops::layers(&doc, stack).map(|(_, layer)| layer).collect();
    assert_eq!(layers, [group, first, second]);
    assert!(close(world(&doc, first), place, 1e-9));
    assert!(doc.graph().node(clip).is_none());
    // Its own stack stays, empty or not: a member released from it goes nowhere.
    let inside = ops::stack_in(&doc, group).expect("its stack");
    ops::release(&mut doc, &[low]).expect("nothing to release");
    ops::delete(&mut doc, low).expect("deleted");
    ops::delete(&mut doc, high).expect("deleted");
    assert_eq!(ops::stack_in(&doc, group), Some(inside));
    // A group clips neither itself nor what holds it.
    let outer = ops::group(&mut doc, &[group]).expect("a group");
    for (object, error) in [(group, OpError::WrongKind(group)), (outer, OpError::Cycle)] {
        assert_eq!(ops::clip_inside(&mut doc, &[object], group), Err(error));
    }
}

#[test]
fn members_and_clipped_objects_grouped_keep_the_order_they_drew_in() {
    let Scene {
        mut doc,
        group,
        members: [low, high],
        others: [first, second],
        ..
    } = scene();
    ops::clip_inside(&mut doc, &[first, second], group).expect("clipped");
    // What the group clips draws over its members, the lowest of the former included.
    let made = ops::group(&mut doc, &[first, high, low]).expect("a group");
    let inside = ops::stack_in(&doc, made).expect("its stack");
    let layers: Vec<NodeId> = ops::layers(&doc, inside).map(|(_, layer)| layer).collect();
    assert_eq!(layers, [low, high, first]);
}

#[test]
fn ungrouping_releases_what_the_group_clips_and_its_masks() {
    let Scene {
        mut doc,
        stack,
        group,
        members: [low, high],
        others: [clipped, mask],
    } = scene();
    ops::clip_inside(&mut doc, &[clipped], group).expect("clipped");
    ops::use_as_mask(&mut doc, &[mask], group).expect("masked");
    ops::set_location(&mut doc, group, Vector::new(20.0, 5.0)).expect("moved");
    let before = content(&doc);
    let held = [low, high, clipped, mask];
    let places = held.map(|object| world(&doc, object));
    let steps = doc.undo_labels().count();
    // Nothing it held is lost: its members, then the others above them as they drew.
    assert_eq!(ops::ungroup(&mut doc, group), Ok(held.to_vec()));
    assert_eq!(doc.undo_labels().count(), steps + 1, "one step");
    let layers: Vec<NodeId> = ops::layers(&doc, stack).map(|(_, layer)| layer).collect();
    assert_eq!(layers, held);
    for (object, place) in held.into_iter().zip(places) {
        assert!(close(world(&doc, object), place, 1e-9));
    }
    // Nothing of its clip stack nor of its coverage is left behind.
    let left = |id: &str| {
        (doc.graph().nodes())
            .filter(|node| node.kind().id() == id)
            .count()
    };
    assert_eq!(
        [left(merge::KIND.id), left(layer_coverage::KIND.id)],
        [1, 0]
    );
    assert!(doc.undo());
    assert_eq!(content(&doc), before);
}

/// Review of #517: an instance, an Along Path or a pattern showing the group went empty, with no
/// word of it.
#[test]
fn a_group_shown_or_referred_to_elsewhere_is_not_ungrouped() {
    let shows: [fn(&mut Document, &Scene) -> NodeId; 6] = [
        |doc, scene| linked(doc, scene.group),
        |doc, scene| {
            let line = common::path_through(doc, scene.stack, &[(0.0, 50.0), (60.0, 50.0)]);
            along(doc, line, scene.group, 3)
        },
        |doc, scene| ops::add_pattern_fill(doc, scene.others[0], scene.group).expect("a pattern"),
        |doc, scene| {
            let info = doc.add_node(object_info::KIND).expect("an Object Info");
            let input = object_info::OBJECT.index();
            ops::refer(doc, &[], info, input, Some(scene.group)).expect("referred");
            info
        },
        // Wired by hand: a coverage of its layer, a value read of its place.
        |doc, scene| {
            let coverage = doc.add_node(layer_coverage::KIND).expect("a coverage");
            let layer = SocketRef::new(scene.group, group_object::LAYER.index());
            let into = SocketRef::new(coverage, layer_coverage::LAYER.index());
            doc.link(layer, into).expect("linked");
            coverage
        },
        |doc, scene| {
            let copies = doc.add_node(array::KIND).expect("an Array");
            let place = SocketRef::new(scene.group, group_object::WORLD.index());
            let step = SocketRef::new(copies, array::STEP.index());
            doc.link(place, step).expect("linked");
            copies
        },
    ];
    for (at, show) in shows.into_iter().enumerate() {
        let scene = scene();
        let mut doc = scene.doc.clone();
        let by = show(&mut doc, &scene);
        let before = content(&doc);
        assert_eq!(
            ops::ungroup(&mut doc, scene.group),
            Err(OpError::Shared),
            "{at}"
        );
        assert_eq!(content(&doc), before, "{at}");
        // Once it shows nowhere else, it is.
        doc.apply(koebi_doc::Edit::RemoveNode(by)).expect("removed");
        let members = scene.members.to_vec();
        assert_eq!(ops::ungroup(&mut doc, scene.group), Ok(members), "{at}");
    }
}

/// Review of #517: what a layer cuts counted where that layer does not cover.
#[test]
fn a_groups_bounds_are_of_what_shows_of_what_it_clips() {
    let Scene {
        mut doc,
        group,
        members: [low, _],
        others: [clipped, mask],
        ..
    } = scene();
    let bounds = |doc: &Document, object: NodeId| Evaluator::new().bounds(doc, object);
    ops::set_location(&mut doc, clipped, Vector::new(7.0, 0.0)).expect("moved");
    ops::clip_inside(&mut doc, &[clipped], group).expect("clipped");
    // The clipped square goes from 4 to 10, the group's members end at 5: so does what shows.
    let all = square(0.0, 10.0, Vector::ZERO);
    assert_near(&[bounds(&doc, group).expect("shows")], &[all]);
    // So with a mask of several layers.
    let masks = ops::group(&mut doc, &[mask]).expect("a group");
    ops::set_opacity(&mut doc, mask, 0.5).expect("faded");
    ops::use_as_mask(&mut doc, &[masks], group).expect("masked");
    let found = bounds(&doc, group).expect("shows");
    assert_eq!((found.min.x, found.max.x), (-5.0, 0.0));
    assert_eq!((found.min.y, found.max.y), (-4.0, 4.0));
    // Clear of what it masks, nothing shows.
    ops::set_location(&mut doc, masks, Vector::new(50.0, 0.0)).expect("moved");
    assert_eq!(bounds(&doc, group), None);
    assert!(bounds(&doc, low).is_some());
}

/// Review of #517: the bounds of a mask cut away by its own mask being empty, it masked nothing,
/// and what it masked showed whole.
#[test]
fn a_mask_its_own_mask_cuts_away_hides_what_it_masks() {
    let Scene {
        mut doc,
        group,
        members: [low, high],
        others: [mask, over],
        ..
    } = scene();
    let names = [(low, "low"), (high, "high"), (mask, "mask"), (over, "over")];
    ops::use_as_mask(&mut doc, &[mask], group).expect("masked");
    ops::use_as_mask(&mut doc, &[over], mask).expect("masked");
    let masked = "mask([low, high] | mask(mask | over))";
    for x in [-4.0, 60.0] {
        ops::set_location(&mut doc, over, Vector::new(x, 0.0)).expect("moved");
        assert_eq!(shown(&doc, &names), masked, "its mask at {x}");
    }
    assert_eq!(Evaluator::new().bounds(&doc, group), None);
    // Turned off by its eye, a mask masks nothing.
    ops::set_visible(&mut doc, mask, false).expect("hidden");
    assert_eq!(shown(&doc, &names), "[low, high]");
}

#[test]
fn a_layer_wired_straight_into_what_a_group_clips_goes_back_in_a_stack() {
    let Scene {
        mut doc,
        group,
        others: [first, _],
        ..
    } = scene();
    let layer = SocketRef::new(first, path_object::LAYER.index());
    let entered = (doc.graph().links_from(layer).next())
        .expect("in a stack")
        .id;
    doc.apply(koebi_doc::Edit::Unlink(entered))
        .expect("unlinked");
    let clipped = SocketRef::new(group, group_object::CLIPPED.index());
    let link = doc.link(layer, clipped).expect("linked");
    assert_eq!(
        ops::customization(&doc, group),
        [Deviation::Unstacked(link)]
    );
    ops::reset_to_automatic(&mut doc, &[group]).expect("reset");
    assert_eq!(ops::customization(&doc, group), []);
    assert_eq!(ops::held(&doc, first), Some(Held::Clipped(group)));
}
