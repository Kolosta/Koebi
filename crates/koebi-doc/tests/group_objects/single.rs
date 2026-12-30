//! An instance of a group made an object of its own (Make Single).

use koebi_doc::kinds::{constant, group_object, instance_object, merge, path_object};
use koebi_doc::ops::{self, OpError, Shape};
use koebi_doc::transforms::{self, close};
use koebi_doc::{BlendMode, Document, NodeId, SocketRef, Value};
use koebi_geom::{Rect, Transform, Vector};

use super::{SHIFT, Scene, assert_near, content, drawn_by, draws, linked, scene, world};

#[test]
fn an_instance_of_a_group_made_single_is_a_group_of_its_own() {
    let Scene {
        mut doc,
        group,
        members: [low, high],
        others: [clipped, mask],
        ..
    } = scene();
    ops::clip_inside(&mut doc, &[clipped], group).expect("clipped");
    ops::use_as_mask(&mut doc, &[mask], group).expect("masked");
    ops::set_clip_to_first(&mut doc, group, true).expect("clips to it");
    let collection = ops::add_collection(&mut doc, "Parts", None).expect("a collection");
    ops::link_to_collection(&mut doc, collection, low).expect("in it");
    ops::parent(&mut doc, low, high).expect("parented");
    let instance = linked(&mut doc, group);
    ops::set_opacity(&mut doc, instance, 0.5).expect("faded");
    let (place, before) = (world(&doc, instance), content(&doc));
    let covers =
        |doc: &Document| -> Vec<Rect> { draws(doc).into_iter().map(|(_, at)| at).collect() };
    let shows = covers(&doc);
    assert!(ops::can_make_single(&doc, instance));
    let steps = doc.undo_labels().count();
    ops::make_single(&mut doc, instance).expect("made single");
    assert_eq!(doc.undo_labels().count(), steps + 1, "one step");
    assert_eq!(ops::type_of(&doc, instance), Some(group_object::KIND.id));
    assert!(ops::clips_to_first(&doc, instance));
    assert_eq!(ops::opacity(&doc, instance).map(|it| it.value), Some(0.5));
    assert!(close(world(&doc, instance), place, 1e-9));
    assert_eq!(ops::customization(&doc, instance), []);
    // The same is drawn, by objects of its own.
    assert_near(&covers(&doc), &shows);
    assert_eq!(drawn_by(&doc, instance), []);
    let copies = ops::holds(&doc, instance);
    assert_eq!(copies.len(), 4);
    // Those lying where they should already keep their own values.
    let inside = |object: NodeId| ops::stack_in(&doc, object).expect("its stack");
    let member = |stack: NodeId| ops::layers(&doc, stack).next().expect("a member").1;
    let (of, copy) = (member(inside(group)), member(inside(instance)));
    let own = |object: NodeId| {
        let graph = doc.graph();
        (
            transforms::local(graph, object),
            transforms::parent_inverse(graph, object),
        )
    };
    assert_eq!(own(copy), own(of));
    assert_ne!(own(of).1, koebi_geom::Affine::IDENTITY);
    assert!(
        ![low, high, clipped, mask]
            .iter()
            .any(|held| copies.contains(held))
    );
    let members = &doc.collections().get(collection).expect("there").members;
    assert_eq!(members.len(), 2);
    // What becomes of the group no longer changes it.
    ops::delete(&mut doc, group).expect("deleted");
    assert_eq!(ops::holds(&doc, instance), copies);
    assert!(doc.undo() && doc.undo());
    assert_eq!(content(&doc), before);
}

#[test]
fn an_instance_made_single_takes_what_drives_its_groups_clip() {
    let Scene { mut doc, group, .. } = scene();
    let drives = doc.add_node(constant::boolean::KIND).expect("a value");
    ops::set_property(&mut doc, drives, 0, Value::Bool(true)).expect("set");
    let clip = |object: NodeId| SocketRef::new(object, group_object::CLIP.index());
    doc.link(SocketRef::new(drives, 0), clip(group))
        .expect("linked");
    let instance = linked(&mut doc, group);
    ops::make_single(&mut doc, instance).expect("made single");
    let source = transforms::source(doc.graph(), clip(instance)).expect("driven");
    assert_eq!(source.node, drives);
    assert_eq!(ops::customization(&doc, instance), []);
}

/// Review of #517: the copy of an object whose parent lies outside what is copied stayed where
/// the original lies, rather than where the instance showed it.
#[test]
fn an_instance_made_single_keeps_what_follows_other_objects_where_it_showed_it() {
    let turned = Transform {
        location: Vector::new(40.0, 30.0),
        rotation: core::f64::consts::FRAC_PI_2,
        ..Transform::IDENTITY
    };
    // A group, then a path object, clipping and masked.
    for is_group in [true, false] {
        let Scene {
            mut doc,
            stack,
            group,
            members: [low, high],
            others: [clipped, mask],
        } = scene();
        let source = if is_group { group } else { low };
        let shape = Shape::Rectangle(Vector::new(1.0, 1.0));
        let still = ops::add_shape(&mut doc, stack, shape).expect("a square");
        ops::set_location(&mut doc, still, Vector::new(-20.0, 6.0)).expect("placed");
        // A group among the members, its own following the other object, as what the source
        // clips does, which its mask follows.
        let inner = ops::group(&mut doc, &[high]).expect("a group");
        ops::set_transform(&mut doc, inner, turned).expect("placed");
        ops::clip_inside(&mut doc, &[clipped], source).expect("clipped");
        ops::use_as_mask(&mut doc, &[mask], source).expect("masked");
        for (object, parent) in [(high, still), (clipped, still), (mask, clipped)] {
            ops::parent(&mut doc, object, parent).expect("parented");
        }
        ops::set_location(&mut doc, group, Vector::new(3.0, 2.0)).expect("moved");
        let instance = linked(&mut doc, source);
        ops::set_transform(&mut doc, instance, turned).expect("placed");
        let covers =
            |doc: &Document| -> Vec<Rect> { draws(doc).into_iter().map(|(_, at)| at).collect() };
        let (before, shows) = (content(&doc), covers(&doc));
        ops::make_single(&mut doc, instance).expect("made single");
        assert_near(&covers(&doc), &shows);
        // The copies follow the object the originals do, or its copy.
        let clip = ops::clip_stack(&doc, instance).expect("a clip stack");
        let (_, cut) = ops::layers(&doc, clip).next().expect("what it clips");
        let (_, coverage) = ops::masks(&doc, instance).next().expect("its mask");
        let cover = ops::mask_object(&doc, coverage).expect("an object");
        let parent = |object: NodeId| transforms::parent(doc.graph(), object);
        assert_eq!((parent(cut), parent(cover)), (Some(still), Some(cut)));
        assert!(doc.undo());
        assert_eq!(content(&doc), before);
    }
}

/// Review of #517: both clip something, into one input: Make Single failed, saying nothing.
#[test]
fn an_instance_clipping_too_made_single_clips_what_its_source_does_below() {
    let Scene {
        mut doc,
        stack,
        group,
        others: [first, second],
        ..
    } = scene();
    ops::clip_inside(&mut doc, &[first, second], group).expect("clipped");
    ops::set_opacity(&mut doc, second, 0.5).expect("faded");
    ops::set_blend(&mut doc, first, BlendMode::Multiply).expect("blended");
    let instance = linked(&mut doc, group);
    let shape = Shape::Rectangle(Vector::new(2.0, 2.0));
    let own = ops::add_shape(&mut doc, stack, shape).expect("a square");
    ops::set_location(&mut doc, own, SHIFT).expect("placed");
    ops::clip_inside(&mut doc, &[own], instance).expect("clipped");
    let clipped = SocketRef::new(instance, instance_object::CLIPPED.index());
    let covers =
        |doc: &Document| -> Vec<Rect> { draws(doc).into_iter().map(|(_, at)| at).collect() };
    let (before, shows) = (content(&doc), covers(&doc));
    assert!(ops::can_make_single(&doc, instance));
    ops::make_single(&mut doc, instance).expect("made single");
    assert_near(&covers(&doc), &shows);
    let clip = ops::clip_stack(&doc, instance).expect("a clip stack");
    let layers: Vec<NodeId> = ops::layers(&doc, clip).map(|(_, layer)| layer).collect();
    let &[below, above, last] = layers.as_slice() else {
        panic!("three clipped objects, not {layers:?}");
    };
    assert_eq!(last, own);
    assert!(![first, second].contains(&below) && ![first, second].contains(&above));
    assert_eq!(ops::opacity(&doc, below).map(|it| it.value), Some(1.0));
    assert_eq!(ops::opacity(&doc, above).map(|it| it.value), Some(0.5));
    let blends = [below, above, last].map(|object| ops::entry_of(&doc, object).map(|it| it.blend));
    let [multiply, normal] = [BlendMode::Multiply, BlendMode::Normal].map(Some);
    assert_eq!(blends, [multiply, normal, normal]);
    assert_eq!(ops::customization(&doc, instance), []);
    assert!(doc.undo());
    assert_eq!(content(&doc), before);
    // Wired by hand, it cannot be told where the others go: its stack read by another object
    // too, both reading one stack, or none.
    let into = |doc: &Document| doc.graph().links_into(clipped)[0];
    let refused = |doc: &mut Document| {
        assert!(!ops::can_make_single(doc, instance));
        let made = ops::make_single(doc, instance);
        assert!(matches!(made, Err(OpError::Customized(_))), "{made:?}");
    };
    let other = ops::add_shape(&mut doc, stack, Shape::Rectangle(SHIFT)).expect("a shape");
    let own_layer = doc.graph().link_of(into(&doc)).expect("a link").from;
    let twice = SocketRef::new(other, path_object::CLIPPED.index());
    let twice = doc.link(own_layer, twice).expect("linked");
    refused(&mut doc);
    doc.apply(koebi_doc::Edit::Unlink(twice)).expect("unlinked");
    assert!(ops::can_make_single(&doc, instance));
    let shared = ops::clip_stack(&doc, group).expect("a clip stack");
    for from in [
        SocketRef::new(shared, merge::LAYER.index()),
        SocketRef::new(own, path_object::LAYER.index()),
    ] {
        let last = into(&doc);
        doc.apply(koebi_doc::Edit::Unlink(last)).expect("unlinked");
        doc.link(from, clipped).expect("linked");
        refused(&mut doc);
    }
}
