//! Groups as objects in the Properties editor (#517): how a group composites, a group picked as
//! an instance's source and as what an Along Path copies, an instance of one made single, each
//! change one step.

use koebi_doc::kinds::{along_path, group_object};

use super::modifiers::{modified, picked};
use super::*;

/// The id of the Instance panel's part `part`.
fn instance(part: u64) -> WidgetId {
    ID.with(ids::INSTANCE).with(part)
}

/// The group of `document`.
fn group_of(document: &Document) -> NodeId {
    let is_group = |id: &NodeId| {
        let graph = document.graph();
        graph.typed::<group_object::GroupObject>(*id).is_some()
    };
    let mut ids = document.graph().nodes().map(koebi_doc::Node::id);
    ids.find(is_group).expect("a group")
}

/// A linked duplicate of `object`, 30 to its right, active.
fn linked(document: &mut Document, object: NodeId) -> NodeId {
    let shift = Vector::new(30.0, 0.0);
    let copy = ops::duplicate_linked(document, &[object], shift).unwrap()[0].copy;
    let mut selection = Selection::default();
    selection.select(copy);
    document.select(selection, "Select");
    copy
}

#[test]
fn a_group_s_opacity_and_blend_mode_are_set_in_one_step_each() {
    let (document, [_, group]) = document(1);
    let mut harness = Harness::new(document);
    let steps = harness.steps();
    harness.type_in(compositing(compositing_ids::OPACITY), "0.25");
    let opacity = ops::opacity(harness.document(), group).map(|opacity| opacity.value);
    assert_eq!(opacity, Some(0.25));
    assert_eq!(harness.last_step(), Some("Opacity"));
    harness.choose(compositing(compositing_ids::BLEND), 1);
    let blend = ops::entry_of(harness.document(), group).map(|entry| entry.blend);
    assert_eq!(blend, Some(BlendMode::Multiply));
    assert_eq!(harness.last_step(), Some("Blend Mode"));
    assert_eq!(harness.steps(), steps + 2);
}

#[test]
fn an_instance_takes_a_group_listed_or_eyedropped_as_its_source() {
    let (mut document, [square, group]) = document(0);
    ops::rename(&mut document, group, "Pair").unwrap();
    let copy = linked(&mut document, square);
    let mut harness = Harness::new(document);
    let steps = harness.steps();
    let row = instance(instance_ids::SOURCE);
    harness.pick(row.with(0), "pair");
    assert_eq!(ops::source_of(harness.document(), copy), Some(group));
    assert_eq!(harness.last_step(), Some("Set Source"));
    assert!(harness.eyedrop(row.with(1), square));
    assert_eq!(ops::source_of(harness.document(), copy), Some(square));
    assert!(harness.eyedrop(row.with(1), group));
    assert_eq!(ops::source_of(harness.document(), copy), Some(group));
    assert_eq!(harness.steps(), steps + 3);
}

#[test]
fn an_instance_of_a_group_made_single_is_a_group_in_the_panel() {
    let (mut document, [_, group]) = document(1);
    let copy = linked(&mut document, group);
    let mut harness = Harness::new(document);
    let steps = harness.steps();
    assert_eq!(ops::source_of(harness.document(), copy), Some(group));
    harness.click(instance(instance_ids::SINGLE));
    assert_eq!(harness.last_step(), Some("Make Single"));
    assert_eq!(harness.steps(), steps + 1);
    let graph = harness.document().graph();
    assert!(graph.typed::<group_object::GroupObject>(copy).is_some());
    // The Instance panel gives way to the group's Clip to First Child.
    harness.settle();
    let shown = |harness: &Harness, id| harness.state.widget_rect(id).is_some();
    assert!(!shown(&harness, instance(instance_ids::SOURCE)));
    assert!(shown(&harness, compositing(compositing_ids::CLIP)));
}

#[test]
fn an_along_path_takes_a_group_as_its_content() {
    let (mut harness, _, _, added) = modified(&[along_path::KIND], 600.0);
    let copies = added[0];
    let group = group_of(harness.document());
    let name = harness.name(group);
    let steps = harness.steps();
    harness.pick(picked(copies, 0), &name);
    assert_eq!(ops::copied_by(harness.document(), copies), Some(group));
    assert_eq!(harness.last_step(), Some("Set Content"));
    assert_eq!(harness.steps(), steps + 1);
}
