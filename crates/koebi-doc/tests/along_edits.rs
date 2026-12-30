//! Along Paths (`kinds::along_path`) as the document's operations change them: the content
//! set, the cluster mended, muted, removed and copied, applied, given another origin and saved.

mod common;

use common::*;
use koebi_doc::eval::Evaluator;
use koebi_doc::file::{self, DocumentFile, Meta, PreviewZone};
use koebi_doc::kinds::{along_path, float, path_object};
use koebi_doc::ops::{self, Apply, Deviation, OpError, SetOrigin};
use koebi_doc::{AlongDistribution, AlongSide, SocketRef, SocketValue, Value};
use koebi_geom::{Point, Vector};

#[test]
fn content_is_another_path_object_whose_layer_does_not_show_the_copies() {
    let (mut doc, stack) = document();
    let object = path_through(&mut doc, stack, &[(0.0, 0.0), (40.0, 0.0)]);
    let content = motif(
        &mut doc,
        stack,
        Vector::new(2.0, 2.0),
        Vector::new(500.0, 0.0),
    );
    let copies = along(&mut doc, object, content, 2);
    let labels = doc.undo_labels().count();
    // Its own copies would copy themselves; so would those of what it copies.
    assert_eq!(
        ops::set_copied(&mut doc, copies, Some(object)),
        Err(OpError::Cycle)
    );
    let back = ops::add_modifier(&mut doc, content, along_path::KIND).expect("added");
    assert_eq!(
        ops::set_copied(&mut doc, back, Some(object)),
        Err(OpError::Cycle)
    );
    // An instance has no own layer to copy, and only an Along Path copies.
    let shift = Vector::new(0.0, 80.0);
    let instance = ops::duplicate_linked(&mut doc, &[content], shift).expect("linked")[0].copy;
    assert_eq!(
        ops::set_copied(&mut doc, copies, Some(instance)),
        Err(OpError::WrongKind(instance))
    );
    assert!(matches!(
        ops::set_copied(&mut doc, object, Some(content)),
        Err(OpError::WrongKind(_))
    ));
    assert_eq!(ops::copied_by(&doc, copies), Some(content));
    assert_eq!(doc.undo_labels().count(), labels + 2);
}

#[test]
fn the_cluster_of_an_object_along_a_path_is_canonical_and_reset_mends_it() {
    let (mut doc, stack) = document();
    let object = path_through(&mut doc, stack, &[(0.0, 0.0), (40.0, 0.0)]);
    let other = path_through(&mut doc, stack, &[(0.0, 0.0), (0.0, 40.0)]);
    let content = motif(
        &mut doc,
        stack,
        Vector::new(2.0, 2.0),
        Vector::new(500.0, 0.0),
    );
    let copies = along(&mut doc, object, content, 2);
    // Its path unlinked: Reset follows the object's own again.
    let path = SocketRef::new(copies, along_path::PATH.index());
    let id = doc.graph().links_into(path)[0];
    doc.apply(koebi_doc::Edit::Unlink(id)).expect("unlinked");
    assert_eq!(ops::customization(&doc, object), [Deviation::Missing(path)]);
    ops::reset_to_automatic(&mut doc, &[object]).expect("reset");
    assert_eq!(feeding(&doc, path), Some(local_geometry(object)));
    // Another object's path: dropped for its own.
    let id = doc.graph().links_into(path)[0];
    doc.apply(koebi_doc::Edit::Unlink(id)).expect("unlinked");
    doc.link(local_geometry(other), path).expect("linked");
    assert!(matches!(
        ops::customization(&doc, object)[..],
        [Deviation::Foreign(_)]
    ));
    ops::reset_to_automatic(&mut doc, &[object]).expect("reset");
    assert_eq!(feeding(&doc, path), Some(local_geometry(object)));
    assert_eq!(ops::customization(&doc, object), []);
    // What another object shows in the world is no content: Reset leaves the content out.
    let content_input = SocketRef::new(copies, along_path::CONTENT.index());
    let id = doc.graph().links_into(content_input)[0];
    doc.apply(koebi_doc::Edit::Unlink(id)).expect("unlinked");
    let world = SocketRef::new(other, path_object::LAYER.index());
    doc.link(world, content_input).expect("linked");
    assert!(matches!(
        ops::customization(&doc, object)[..],
        [Deviation::Foreign(_)]
    ));
    ops::reset_to_automatic(&mut doc, &[object]).expect("reset");
    assert_eq!(ops::customization(&doc, object), []);
    assert_eq!(ops::copied_by(&doc, copies), None);
}

#[test]
fn a_muted_removed_or_emptied_along_path_shows_the_drawing_alone() {
    let (mut doc, stack) = document();
    let object = path_through(&mut doc, stack, &[(0.0, 0.0), (40.0, 0.0)]);
    let content = motif(
        &mut doc,
        stack,
        Vector::new(2.0, 2.0),
        Vector::new(500.0, 0.0),
    );
    let alone = draws(&doc);
    let copies = along(&mut doc, object, content, 4);
    assert_eq!(draws(&doc), alone + 4);
    ops::set_muted(&mut doc, copies, true).expect("muted");
    assert_eq!(draws(&doc), alone);
    ops::set_muted(&mut doc, copies, false).expect("unmuted");
    // Its content deleted, it copies nothing.
    ops::delete(&mut doc, content).expect("deleted");
    assert_eq!(ops::copied_by(&doc, copies), None);
    assert_eq!(draws(&doc), alone - 1);
    assert!(doc.undo());
    assert_eq!(ops::copied_by(&doc, copies), Some(content));
    ops::remove_modifier(&mut doc, object, copies).expect("removed");
    assert_eq!(modifiers(&doc, object).len(), 0);
    assert!(
        doc.graph()
            .links_from(local_layer(content))
            .next()
            .is_none()
    );
    assert!(
        doc.graph()
            .links_from(local_geometry(object))
            .next()
            .is_none()
    );
    assert_eq!(ops::customization(&doc, object), []);
    assert_eq!(draws(&doc), alone);
}

#[test]
fn a_copy_follows_its_own_path_and_an_instance_shows_the_copies() {
    let (mut doc, stack) = document();
    let object = path_through(&mut doc, stack, &[(0.0, 0.0), (40.0, 0.0)]);
    let content = motif(
        &mut doc,
        stack,
        Vector::new(2.0, 2.0),
        Vector::new(500.0, 0.0),
    );
    let copies = along(&mut doc, object, content, 3);
    let shift = Vector::new(0.0, 100.0);
    let copy = ops::duplicate(&mut doc, &[object], shift).expect("duplicated")[0].copy;
    let [own] = modifiers(&doc, copy)[..] else {
        panic!("one along path")
    };
    assert_ne!(own, copies);
    assert_eq!(
        feeding(&doc, SocketRef::new(own, along_path::PATH.index())),
        Some(local_geometry(copy))
    );
    assert_eq!(ops::copied_by(&doc, own), Some(content));
    assert_eq!(ops::customization(&doc, copy), []);
    assert!(near(drawn(&doc, copy), rect(-1.0, 99.0, 41.0, 101.0), 1e-9));
    // Copied together, the copy copies the motif's copy.
    let both = ops::duplicate(&mut doc, &[object, content], shift).expect("duplicated");
    let (copy, motif) = (both[0].copy, both[1].copy);
    let [own] = modifiers(&doc, copy)[..] else {
        panic!("one along path")
    };
    assert_eq!(ops::copied_by(&doc, own), Some(motif));
    // Linked, the instance shows its source's copies.
    let linked = ops::duplicate_linked(&mut doc, &[object], shift).expect("linked")[0].copy;
    assert!(near(
        drawn(&doc, linked),
        rect(-1.0, 99.0, 41.0, 101.0),
        1e-9
    ));
    assert_eq!(ops::customization(&doc, linked), []);
}

#[test]
fn applying_a_transform_keeps_the_copies_where_they_lie() {
    for is_aligned in [true, false] {
        let (mut doc, stack) = document();
        let object = path_through(&mut doc, stack, &[(0.0, 0.0), (40.0, 0.0), (40.0, 20.0)]);
        let content = motif(
            &mut doc,
            stack,
            Vector::new(4.0, 2.0),
            Vector::new(500.0, 0.0),
        );
        let copies = along(&mut doc, object, content, 4);
        set(
            &mut doc,
            copies,
            along_path::ALIGN.index(),
            Value::Bool(is_aligned),
        );
        set(
            &mut doc,
            copies,
            along_path::SIDE.index(),
            AlongSide::Left.into_value(),
        );
        set(
            &mut doc,
            copies,
            along_path::OFFSET.index(),
            Value::Float(2.0),
        );
        set(
            &mut doc,
            copies,
            along_path::GROUP_COUNT.index(),
            Value::Int(2),
        );
        set(
            &mut doc,
            copies,
            along_path::START_TRIM.index(),
            Value::Float(3.0),
        );
        let scale = Value::Vector(Vector::new(2.0, 2.0));
        set(&mut doc, object, path_object::SCALE.index(), scale);
        set(
            &mut doc,
            object,
            path_object::ROTATION.index(),
            Value::Float(0.4),
        );
        let before = outlines(&mut Evaluator::new(), &doc);
        let unkept = ops::apply_transform(&mut doc, object, Apply::All).expect("applied");
        assert_eq!(unkept.copies, 0, "aligned: {is_aligned}");
        let after = outlines(&mut Evaluator::new(), &doc);
        assert_eq!(before.len(), after.len());
        for (before, after) in before.iter().zip(&after) {
            let (before, after) = (before.bounds(), after.bounds());
            assert!(near(Some(after), before, 1e-6), "aligned: {is_aligned}");
        }
        // Spacing by density, its lengths grown: as many.
        distribute(&mut doc, copies, AlongDistribution::Density);
        let count = draws(&doc);
        let scale = Value::Vector(Vector::new(0.5, 0.5));
        set(&mut doc, object, path_object::SCALE.index(), scale);
        ops::apply_transform(&mut doc, object, Apply::Scale).expect("applied");
        assert_eq!(draws(&doc), count);
    }
    // Mirrored or stretched, the copies' lengths take its mean scale: they change, and it is
    // told. A new origin moves the path alone: they stay.
    let (mut doc, stack) = document();
    let object = path_through(&mut doc, stack, &[(0.0, 0.0), (40.0, 0.0)]);
    let content = motif(
        &mut doc,
        stack,
        Vector::new(2.0, 2.0),
        Vector::new(500.0, 0.0),
    );
    along(&mut doc, object, content, 3);
    let stretched = Value::Vector(Vector::new(2.0, 1.0));
    set(&mut doc, object, path_object::SCALE.index(), stretched);
    let unkept = ops::apply_transform(&mut doc, object, Apply::Scale).expect("applied");
    assert_eq!(unkept.copies, 1);
    let before = drawn(&doc, object).expect("drawn");
    let mut evaluator = Evaluator::new();
    let to = SetOrigin::ToPoint(Point::new(30.0, 10.0));
    let left = ops::set_origin(&mut doc, &mut evaluator, object, to).expect("set");
    assert_eq!(left.copies, 0);
    assert!(near(drawn(&doc, object), before, 1e-6));
}

#[test]
fn applying_leaves_an_object_as_it_was_when_links_drive_its_copies_or_others_read_its_path() {
    let (mut doc, stack) = document();
    let object = path_through(&mut doc, stack, &[(0.0, 0.0), (40.0, 0.0)]);
    let other = path_through(&mut doc, stack, &[(0.0, 0.0), (0.0, 40.0)]);
    let content = motif(
        &mut doc,
        stack,
        Vector::new(2.0, 2.0),
        Vector::new(500.0, 0.0),
    );
    let copies = along(&mut doc, object, content, 3);
    let scale = Value::Vector(Vector::new(2.0, 2.0));
    set(&mut doc, object, path_object::SCALE.index(), scale.clone());
    // A link drives their spacing: its stored value tells nothing.
    let number = doc.add_node(float::KIND).expect("a float");
    let spacing = SocketRef::new(copies, along_path::SPACING.index());
    doc.link(SocketRef::new(number, float::VALUE.index()), spacing)
        .expect("linked");
    assert_eq!(
        ops::apply_transform(&mut doc, object, Apply::Scale),
        Err(OpError::Driven)
    );
    let id = doc.graph().links_into(spacing)[0];
    doc.apply(koebi_doc::Edit::Unlink(id)).expect("unlinked");
    // Following another's path, they would not move with it.
    let path = SocketRef::new(copies, along_path::PATH.index());
    let id = doc.graph().links_into(path)[0];
    doc.apply(koebi_doc::Edit::Unlink(id)).expect("unlinked");
    doc.link(local_geometry(other), path).expect("linked");
    assert_eq!(
        ops::apply_transform(&mut doc, object, Apply::Scale),
        Err(OpError::Shared)
    );
    // Nor can the other: what follows its path is not its own.
    set(&mut doc, other, path_object::SCALE.index(), scale.clone());
    assert_eq!(
        ops::apply_transform(&mut doc, other, Apply::Scale),
        Err(OpError::Shared)
    );
    ops::reset_to_automatic(&mut doc, &[object]).expect("reset");
    // Copied by an Along Path, the motif's own layer would change its copies.
    set(&mut doc, content, path_object::SCALE.index(), scale);
    assert_eq!(
        ops::apply_transform(&mut doc, content, Apply::Scale),
        Err(OpError::Shared)
    );
    assert!(ops::apply_transform(&mut doc, object, Apply::Scale).is_ok());
}

#[test]
fn along_paths_are_saved_with_the_document() {
    let (mut doc, stack) = document();
    let object = path_through(&mut doc, stack, &[(0.0, 0.0), (40.0, 0.0)]);
    let content = motif(
        &mut doc,
        stack,
        Vector::new(2.0, 2.0),
        Vector::new(500.0, 0.0),
    );
    let copies = along(&mut doc, object, content, 3);
    distribute(&mut doc, copies, AlongDistribution::Gap);
    set(
        &mut doc,
        copies,
        along_path::SIDE.index(),
        AlongSide::Right.into_value(),
    );
    let saved = DocumentFile {
        document: doc,
        meta: Meta::default(),
        zone: PreviewZone::FirstPage,
        preview: None,
        kept: Vec::new(),
    };
    let (opened, issues) = file::read(&file::write(&saved)).expect("opened");
    assert_eq!(issues, []);
    assert_eq!(opened.document.content(), saved.document.content());
    assert_eq!(
        drawn(&opened.document, object),
        drawn(&saved.document, object)
    );
}

#[test]
fn applying_keeps_copies_a_gap_apart_aligned_or_not() {
    // Spaced by the gap between their edges, unaligned copies keep the document's axes: what
    // spaces them changes with no turn.
    for is_aligned in [true, false] {
        let (mut doc, stack) = document();
        let object = path_through(&mut doc, stack, &[(0.0, 0.0), (0.0, 60.0)]);
        let content = motif(
            &mut doc,
            stack,
            Vector::new(10.0, 2.0),
            Vector::new(500.0, 0.0),
        );
        let copies = along(&mut doc, object, content, 3);
        distribute(&mut doc, copies, AlongDistribution::Gap);
        set(&mut doc, copies, along_path::GAP.index(), Value::Float(1.0));
        set(
            &mut doc,
            copies,
            along_path::ALIGN.index(),
            Value::Bool(is_aligned),
        );
        set(
            &mut doc,
            object,
            path_object::ROTATION.index(),
            Value::Float(0.7),
        );
        let scale = Value::Vector(Vector::new(1.5, 1.5));
        set(&mut doc, object, path_object::SCALE.index(), scale);
        let before = outlines(&mut Evaluator::new(), &doc);
        let unkept = ops::apply_transform(&mut doc, object, Apply::All).expect("applied");
        assert_eq!(unkept.copies, 0, "aligned: {is_aligned}");
        let after = outlines(&mut Evaluator::new(), &doc);
        assert_eq!(before.len(), after.len(), "aligned: {is_aligned}");
        for (before, after) in before.iter().zip(&after) {
            let (before, after) = (before.bounds(), after.bounds());
            assert!(near(Some(after), before, 1e-6), "aligned: {is_aligned}");
        }
    }
}

#[test]
fn applying_the_scale_of_a_mirrored_object_keeps_its_copies_beside_its_path() {
    // Apply keeps the mirror in the transform and bakes the rest: the copies stay on their side.
    let (mut doc, stack) = document();
    let object = path_through(&mut doc, stack, &[(0.0, 0.0), (40.0, 0.0)]);
    let content = motif(
        &mut doc,
        stack,
        Vector::new(4.0, 2.0),
        Vector::new(500.0, 0.0),
    );
    let copies = along(&mut doc, object, content, 3);
    set(
        &mut doc,
        copies,
        along_path::SIDE.index(),
        AlongSide::Left.into_value(),
    );
    set(
        &mut doc,
        copies,
        along_path::OFFSET.index(),
        Value::Float(2.0),
    );
    let mirror = Value::Vector(Vector::new(-2.0, 2.0));
    set(&mut doc, object, path_object::SCALE.index(), mirror);
    let before = outlines(&mut Evaluator::new(), &doc);
    let unkept = ops::apply_transform(&mut doc, object, Apply::Scale).expect("applied");
    assert_eq!(unkept.copies, 0);
    let after = outlines(&mut Evaluator::new(), &doc);
    assert_eq!(before.len(), after.len());
    for (before, after) in before.iter().zip(&after) {
        assert!(near(Some(after.bounds()), before.bounds(), 1e-9));
    }
}

#[test]
fn applying_an_object_whose_along_path_follows_no_path_leaves_it_be() {
    // It copies nothing: nothing to keep.
    let (mut doc, stack) = document();
    let object = path_through(&mut doc, stack, &[(0.0, 0.0), (40.0, 0.0)]);
    let content = motif(
        &mut doc,
        stack,
        Vector::new(2.0, 2.0),
        Vector::new(500.0, 0.0),
    );
    let copies = along(&mut doc, object, content, 3);
    let path = SocketRef::new(copies, along_path::PATH.index());
    let id = doc.graph().links_into(path)[0];
    doc.apply(koebi_doc::Edit::Unlink(id)).expect("unlinked");
    let scale = Value::Vector(Vector::new(2.0, 2.0));
    set(&mut doc, object, path_object::SCALE.index(), scale);
    let unkept = ops::apply_transform(&mut doc, object, Apply::Scale).expect("applied");
    assert_eq!(unkept.copies, 0);
}
