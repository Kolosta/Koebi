//! Operations and their history: each one undone and redone gives the same document, random
//! sequences of them unwind to the start, parenting and applying keep world placements.

use koebi_doc::eval::Evaluator;
use koebi_doc::kinds::{group_object as g, path_object as o};
use koebi_doc::ops::{self, Apply, ClearParent, OpError, Shape};
use koebi_doc::transforms::{self, Locks, close};
use koebi_doc::{BlendMode, ColorTag, Document, NodeId, SocketRef, Value};
use koebi_geom::{Path, Point, Rect, Vector};

/// A small deterministic generator.
struct Random(u64);

impl Random {
    fn next(&mut self) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        self.0 >> 33
    }

    fn below(&mut self, n: usize) -> usize {
        usize::try_from(self.next()).unwrap_or(0) % n.max(1)
    }

    fn unit(&mut self) -> f64 {
        #[allow(clippy::cast_precision_loss, reason = "31 bits")]
        let value = self.next() as f64 / f64::from(1_u32 << 31);
        value
    }
}

fn page(doc: &mut Document) -> NodeId {
    ops::add_page(doc).expect("a page").stack
}

fn place(
    doc: &mut Document,
    object: NodeId,
    location: (f64, f64),
    rotation: f64,
    scale: (f64, f64),
) {
    for (index, value) in [
        (
            o::LOCATION.index(),
            Value::Vector(Vector::new(location.0, location.1)),
        ),
        (o::ROTATION.index(), Value::Float(rotation)),
        (
            o::SCALE.index(),
            Value::Vector(Vector::new(scale.0, scale.1)),
        ),
    ] {
        ops::set_property(doc, object, index, value).expect("a placement");
    }
}

/// Undoing then redoing the last step gives the document it made.
#[track_caller]
fn round_trip(doc: &mut Document) {
    let after = doc.clone();
    assert!(doc.undo());
    assert!(doc.redo());
    assert_eq!(doc.content(), after.content());
}

#[test]
fn every_operation_undoes_and_redoes() {
    let mut doc = Document::new();
    let stack = page(&mut doc);
    round_trip(&mut doc);
    let square =
        ops::add_shape(&mut doc, stack, Shape::Rectangle(Vector::new(20.0, 10.0))).unwrap();
    round_trip(&mut doc);
    let circle = ops::add_shape(&mut doc, stack, Shape::Ellipse(Vector::new(5.0, 5.0))).unwrap();
    round_trip(&mut doc);
    let triangle = ops::add_shape(&mut doc, stack, Shape::Triangle(8.0)).unwrap();
    round_trip(&mut doc);
    let drawn = Path::rectangle(Rect::new(Point::new(0.0, 0.0), Point::new(3.0, 4.0)));
    ops::add_shape(&mut doc, stack, Shape::Path(drawn)).unwrap();
    round_trip(&mut doc);
    let stroke = ops::add_stroke(&mut doc, square).unwrap();
    round_trip(&mut doc);
    let second = ops::add_fill(&mut doc, square).unwrap();
    round_trip(&mut doc);
    ops::move_paint(&mut doc, square, stroke, 0).unwrap();
    round_trip(&mut doc);
    let order: Vec<NodeId> = ops::paints(&doc, square).rev().collect();
    ops::order_paints(&mut doc, square, &order).unwrap();
    round_trip(&mut doc);
    ops::remove_paint(&mut doc, square, second).unwrap();
    round_trip(&mut doc);
    ops::set_blend(&mut doc, circle, BlendMode::Multiply).unwrap();
    round_trip(&mut doc);
    ops::set_entry_opacity(&mut doc, circle, 0.4).unwrap();
    round_trip(&mut doc);
    ops::move_in_stack(&mut doc, triangle, 0).unwrap();
    round_trip(&mut doc);
    let group = ops::group(&mut doc, &[square, circle]).unwrap();
    round_trip(&mut doc);
    ops::parent(&mut doc, triangle, group).unwrap();
    round_trip(&mut doc);
    ops::apply_transform(&mut doc, group, Apply::All).unwrap();
    round_trip(&mut doc);
    ops::clear_parent(&mut doc, triangle, ClearParent::KeepTransform).unwrap();
    round_trip(&mut doc);
    let copy = ops::duplicate(&mut doc, &[triangle], Vector::ZERO).unwrap()[0].copy;
    round_trip(&mut doc);
    ops::duplicate_linked(&mut doc, &[copy], Vector::ZERO).unwrap();
    round_trip(&mut doc);
    ops::ungroup(&mut doc, group).unwrap();
    round_trip(&mut doc);
    // Collections, every change undoable: Carto's were not.
    let shapes = ops::add_collection(&mut doc, "Shapes", None).unwrap();
    round_trip(&mut doc);
    let inner = ops::add_collection(&mut doc, "Round", Some(shapes)).unwrap();
    round_trip(&mut doc);
    ops::link_to_collection(&mut doc, inner, circle).unwrap();
    round_trip(&mut doc);
    ops::rename_collection(&mut doc, inner, "Circles").unwrap();
    round_trip(&mut doc);
    ops::set_collection_color(&mut doc, inner, ColorTag::Blue).unwrap();
    round_trip(&mut doc);
    ops::set_collection_selectable(&mut doc, inner, false).unwrap();
    round_trip(&mut doc);
    ops::set_collection_visible(&mut doc, shapes, false).unwrap();
    round_trip(&mut doc);
    // Hidden through its parent collection.
    assert!(doc.collections().hides(circle));
    assert!(!doc.collections().hides(square));
    ops::move_collection(&mut doc, inner, None).unwrap();
    round_trip(&mut doc);
    assert!(!doc.collections().hides(circle));
    ops::unlink_from_collection(&mut doc, inner, circle).unwrap();
    round_trip(&mut doc);
    ops::remove_collection(&mut doc, shapes).unwrap();
    round_trip(&mut doc);
    // A collection cannot go inside itself.
    let outer = ops::add_collection(&mut doc, "Outer", None).unwrap();
    let nested = ops::add_collection(&mut doc, "Nested", Some(outer)).unwrap();
    assert!(ops::move_collection(&mut doc, outer, Some(nested)).is_err());
}

#[test]
fn random_sequences_unwind_to_the_start_and_wind_back() {
    for seed in 1..=12 {
        let mut random = Random(seed);
        let mut doc = Document::new();
        let stack = page(&mut doc);
        let start = doc.clone();
        let base = doc.undo_labels().count();
        let mut objects: Vec<NodeId> = Vec::new();
        for _ in 0..40 {
            let before = doc.clone();
            let done = match random.below(10) {
                0 | 1 => {
                    let size = Vector::new(1.0 + random.unit() * 20.0, 1.0 + random.unit() * 20.0);
                    ops::add_shape(&mut doc, stack, Shape::Rectangle(size)).map(|o| objects.push(o))
                }
                2 if !objects.is_empty() => {
                    let o = objects[random.below(objects.len())];
                    let location = (random.unit() * 50.0, random.unit() * 50.0);
                    place(
                        &mut doc,
                        o,
                        location,
                        random.unit(),
                        (0.5 + random.unit(), 0.5 + random.unit()),
                    );
                    Ok(())
                }
                3 if objects.len() >= 2 => {
                    let (a, b) = (
                        objects[random.below(objects.len())],
                        objects[random.below(objects.len())],
                    );
                    ops::parent(&mut doc, a, b)
                }
                4 if !objects.is_empty() => {
                    let o = objects[random.below(objects.len())];
                    let mode = [
                        ClearParent::Clear,
                        ClearParent::KeepTransform,
                        ClearParent::Inverse,
                    ][random.below(3)];
                    ops::clear_parent(&mut doc, o, mode)
                }
                5 if !objects.is_empty() => {
                    let o = objects[random.below(objects.len())];
                    ops::duplicate(&mut doc, &[o], Vector::new(5.0, 5.0))
                        .map(|copies| objects.extend(copies.iter().map(|copy| copy.copy)))
                }
                6 if !objects.is_empty() => {
                    let o = objects[random.below(objects.len())];
                    ops::apply_transform(
                        &mut doc,
                        o,
                        [Apply::Location, Apply::Rotation, Apply::Scale, Apply::All]
                            [random.below(4)],
                    )
                    .map(|_| ())
                }
                7 if !objects.is_empty() => {
                    let o = objects[random.below(objects.len())];
                    ops::add_stroke(&mut doc, o).map(|_| ())
                }
                8 if !objects.is_empty() => {
                    let o = objects[random.below(objects.len())];
                    ops::move_in_stack(&mut doc, o, random.below(objects.len()))
                }
                _ => {
                    let id = ops::add_collection(&mut doc, "C", None);
                    id.and_then(|c| match objects.first() {
                        Some(o) => ops::link_to_collection(&mut doc, c, *o),
                        None => Ok(()),
                    })
                }
            };
            // A refused operation leaves the document as it was.
            if done.is_err() {
                assert_eq!(doc.content(), before.content(), "seed {seed}");
            }
        }
        let end = doc.clone();
        let count = doc.undo_labels().count() - base;
        assert!(count > 10, "seed {seed}: {count} steps");
        for _ in 0..count {
            assert!(doc.undo());
        }
        assert_eq!(doc.content(), start.content(), "seed {seed}: undone");
        for _ in 0..count {
            assert!(doc.redo());
        }
        assert_eq!(doc.content(), end.content(), "seed {seed}: redone");
    }
}

#[test]
fn parenting_keeps_places_and_clearing_with_keep_transformation_restores_them() {
    let mut random = Random(7);
    for _ in 0..20 {
        let mut doc = Document::new();
        let stack = page(&mut doc);
        let shapes: Vec<NodeId> = (0..3)
            .map(|_| {
                ops::add_shape(&mut doc, stack, Shape::Ellipse(Vector::new(2.0, 1.0))).unwrap()
            })
            .collect();
        for &shape in &shapes {
            let scale = 0.3 + random.unit() * 2.0;
            place(
                &mut doc,
                shape,
                (random.unit() * 100.0 - 50.0, random.unit() * 100.0 - 50.0),
                random.unit() * 6.0,
                (scale, scale),
            );
        }
        let worlds: Vec<_> = shapes
            .iter()
            .map(|s| transforms::world(doc.graph(), *s))
            .collect();
        // A chain: the last under the middle under the first.
        ops::parent(&mut doc, shapes[1], shapes[0]).unwrap();
        ops::parent(&mut doc, shapes[2], shapes[1]).unwrap();
        for (shape, world) in shapes.iter().zip(&worlds) {
            assert!(close(transforms::world(doc.graph(), *shape), *world, 1e-9));
        }
        // Moving the root carries the chain, each keeping its own scale.
        let own_scale = transforms::local(doc.graph(), shapes[2]).unwrap().scale;
        place(&mut doc, shapes[0], (5.0, 5.0), 0.5, (2.0, 2.0));
        assert_eq!(
            transforms::local(doc.graph(), shapes[2]).unwrap().scale,
            own_scale
        );
        let moved: Vec<_> = shapes
            .iter()
            .map(|s| transforms::world(doc.graph(), *s))
            .collect();
        // Clearing with Keep Transformation restores those placements.
        ops::clear_parent(&mut doc, shapes[2], ClearParent::KeepTransform).unwrap();
        ops::clear_parent(&mut doc, shapes[1], ClearParent::KeepTransform).unwrap();
        for (shape, world) in shapes.iter().zip(&moved) {
            assert!(close(transforms::world(doc.graph(), *shape), *world, 1e-9));
        }
        assert!(ops::parent(&mut doc, shapes[0], shapes[0]).is_err());
    }
}

#[test]
fn locks_are_one_step_and_stay_through_parenting_and_applying() {
    let mut doc = Document::new();
    let stack = page(&mut doc);
    let [parent, child] = [0, 1]
        .map(|_| ops::add_shape(&mut doc, stack, Shape::Ellipse(Vector::new(2.0, 1.0))).unwrap());
    assert_eq!(transforms::locks(doc.graph(), child), Locks::default());
    let locks = Locks {
        location: true,
        rotation: true,
        ..Locks::default()
    };
    ops::set_locks(&mut doc, child, locks).unwrap();
    assert_eq!(transforms::locks(doc.graph(), child), locks);
    round_trip(&mut doc);
    // Parenting sets the parent inverse beside them; clearing and applying keep them.
    place(&mut doc, parent, (10.0, 5.0), 0.5, (2.0, 2.0));
    ops::parent(&mut doc, child, parent).unwrap();
    assert_eq!(transforms::locks(doc.graph(), child), locks);
    ops::apply_transform(&mut doc, parent, Apply::All).unwrap();
    assert_eq!(transforms::locks(doc.graph(), child), locks);
    ops::clear_parent(&mut doc, child, ClearParent::KeepTransform).unwrap();
    assert_eq!(transforms::locks(doc.graph(), child), locks);
    // The same locks again make no step.
    let steps = doc.undo_labels().count();
    ops::set_locks(&mut doc, child, locks).unwrap();
    assert_eq!(doc.undo_labels().count(), steps);
    // A node that is not an object has no locks to set; undone, nothing is locked.
    assert!(matches!(
        ops::set_locks(&mut doc, stack, locks),
        Err(OpError::WrongKind(_))
    ));
    while doc.undo() {}
    assert_eq!(transforms::locks(doc.graph(), child), Locks::default());
    assert!(matches!(
        ops::set_locks(&mut doc, NodeId(u64::MAX), locks),
        Err(OpError::NoNode(_))
    ));
}

#[test]
fn locks_keep_the_parts_they_lock_from_before() {
    let before = koebi_geom::Transform {
        location: Vector::new(1.0, 2.0),
        rotation: 0.5,
        scale: Vector::new(2.0, 3.0),
    };
    let after = koebi_geom::Transform {
        location: Vector::new(-4.0, 7.0),
        rotation: 1.5,
        scale: Vector::new(0.5, 0.25),
    };
    assert_eq!(Locks::default().keep(before, after), after);
    let rotation = Locks {
        rotation: true,
        ..Locks::default()
    };
    // An object whose rotation is locked still goes round the pivot: its location changes.
    assert_eq!(
        rotation.keep(before, after),
        koebi_geom::Transform {
            rotation: before.rotation,
            ..after
        }
    );
    let all = Locks {
        location: true,
        rotation: true,
        scale: true,
    };
    assert_eq!(all.keep(before, after), before);
    // A flipped object, as stored, against the same placement as a decomposition writes it
    // (its x scale positive, half a turn more): the parts kept are those of one placement.
    let flipped = koebi_geom::Transform {
        location: Vector::new(1.0, 2.0),
        rotation: 0.0,
        scale: Vector::new(-1.0, 2.0),
    };
    let decomposed = flipped.to_affine().decompose().transform;
    for locks in [
        rotation,
        Locks {
            scale: true,
            ..Locks::default()
        },
    ] {
        let kept = locks.keep(flipped, decomposed);
        assert!(
            close(kept.to_affine(), flipped.to_affine(), 1e-12),
            "{locks:?}"
        );
        assert!(
            (kept.rotation - flipped.rotation).abs() < 1e-12,
            "{locks:?}"
        );
        assert_eq!(kept.scale, flipped.scale, "{locks:?}");
    }
}

#[test]
fn applying_transforms_keeps_every_world_placement() {
    let mut doc = Document::new();
    let stack = page(&mut doc);
    let parent = ops::add_shape(&mut doc, stack, Shape::Rectangle(Vector::new(10.0, 4.0))).unwrap();
    let child = ops::add_shape(&mut doc, stack, Shape::Triangle(3.0)).unwrap();
    place(&mut doc, parent, (10.0, 20.0), 0.7, (2.0, 0.5));
    place(&mut doc, child, (30.0, -5.0), -0.3, (1.5, 1.5));
    ops::parent(&mut doc, child, parent).unwrap();
    let child_world = transforms::world(doc.graph(), child);
    for what in [Apply::Scale, Apply::Rotation, Apply::Location, Apply::All] {
        ops::apply_transform(&mut doc, parent, what).unwrap();
        assert!(
            close(transforms::world(doc.graph(), child), child_world, 1e-9),
            "{what:?}"
        );
        // The parent's own transform reset, its look carried by its geometry chain.
        let reset = transforms::local(doc.graph(), parent).unwrap();
        match what {
            Apply::Scale => assert_eq!(reset.scale, Vector::new(1.0, 1.0)),
            Apply::Rotation => assert!(reset.rotation.abs() < 1e-15),
            Apply::Location => assert_eq!(reset.location, Vector::ZERO),
            Apply::All => assert!(close(
                transforms::world(doc.graph(), parent),
                koebi_geom::Affine::IDENTITY,
                1e-12
            )),
        }
    }
    // A group's members keep their places when it is applied, and when it is ungrouped.
    let a = ops::add_shape(&mut doc, stack, Shape::Ellipse(Vector::new(1.0, 1.0))).unwrap();
    let b = ops::add_shape(&mut doc, stack, Shape::Ellipse(Vector::new(1.0, 1.0))).unwrap();
    place(&mut doc, a, (1.0, 2.0), 0.1, (1.0, 1.0));
    place(&mut doc, b, (-4.0, 3.0), 0.0, (2.0, 2.0));
    let worlds = [a, b].map(|o| transforms::world(doc.graph(), o));
    let group = ops::group(&mut doc, &[a, b]).unwrap();
    for (o, w) in [a, b].iter().zip(&worlds) {
        assert!(close(transforms::world(doc.graph(), *o), *w, 1e-9));
    }
    ops::set_property(&mut doc, group, g::ROTATION.index(), Value::Float(0.4)).unwrap();
    let turned = [a, b].map(|o| transforms::world(doc.graph(), o));
    ops::apply_transform(&mut doc, group, Apply::All).unwrap();
    for (o, w) in [a, b].iter().zip(&turned) {
        assert!(close(transforms::world(doc.graph(), *o), *w, 1e-9));
    }
    ops::ungroup(&mut doc, group).unwrap();
    for (o, w) in [a, b].iter().zip(&turned) {
        assert!(close(transforms::world(doc.graph(), *o), *w, 1e-9));
    }
}

#[test]
fn a_gesture_is_one_step_and_the_history_is_bounded() {
    let mut doc = Document::new();
    let stack = page(&mut doc);
    let shape = ops::add_shape(&mut doc, stack, Shape::Rectangle(Vector::new(1.0, 1.0))).unwrap();
    let before = doc.clone();
    doc.begin("Drag");
    for step in 0..50 {
        let at = Value::Vector(Vector::new(f64::from(step), 0.0));
        doc.apply(koebi_doc::Edit::SetInput {
            node: shape,
            index: o::LOCATION.index(),
            value: at,
        })
        .unwrap();
    }
    doc.commit();
    assert!(doc.undo());
    assert_eq!(doc.content(), before.content());
    // A cancelled gesture leaves nothing.
    doc.begin("Drag");
    let at = Value::Vector(Vector::new(9.0, 9.0));
    doc.apply(koebi_doc::Edit::SetInput {
        node: shape,
        index: o::LOCATION.index(),
        value: at,
    })
    .unwrap();
    doc.cancel();
    assert_eq!(doc.content(), before.content());
    // Bounded.
    doc.set_history_limit(3);
    for _ in 0..10 {
        ops::add_stroke(&mut doc, shape).unwrap();
    }
    assert_eq!(doc.undo_labels().count(), 3);
    assert!(doc.is_changed());
    doc.mark_saved();
    assert!(!doc.is_changed());
}

#[test]
fn a_new_document_holds_one_a4_landscape_page_and_no_history() {
    let (mut doc, page) = ops::new_document().expect("a document");
    assert!(!doc.is_changed());
    assert_eq!(doc.undo_labels().count(), 0);
    assert!(!doc.undo());
    let programs = Evaluator::new().programs(&doc).to_vec();
    assert_eq!(programs.len(), 1);
    assert_eq!(programs[0].page(), page.page);
    assert_eq!(programs[0].size(), Vector::new(297.0, 210.0));
    // Its first edit is the first step to undo.
    ops::add_shape(
        &mut doc,
        page.stack,
        Shape::Rectangle(Vector::new(10.0, 10.0)),
    )
    .expect("a shape");
    assert!(doc.is_changed());
    assert!(doc.undo());
    assert!(!doc.undo());
}

/// The objects of `doc`'s graph, by kind id.
fn count(doc: &Document, kind: &str) -> usize {
    doc.graph()
        .nodes()
        .filter(|node| node.kind().id() == kind)
        .count()
}

#[test]
fn deleting_takes_the_object_and_what_only_it_uses() {
    let mut doc = Document::new();
    let stack = page(&mut doc);
    let square = Shape::Rectangle(Vector::new(10.0, 10.0));
    let a = ops::add_shape(&mut doc, stack, square.clone()).expect("a");
    let b = ops::add_shape(&mut doc, stack, square).expect("b");
    ops::add_stroke(&mut doc, a).expect("a stroke");
    let collection = ops::add_collection(&mut doc, "Things", None).expect("a collection");
    ops::link_to_collection(&mut doc, collection, a).expect("a member");
    let before = doc.clone();
    let nodes = doc.graph().nodes().count();
    ops::delete(&mut doc, a).expect("deleted");
    assert!(doc.graph().node(a).is_none());
    // Its rectangle, fill and stroke went with it; b and its own stay.
    assert_eq!(doc.graph().nodes().count(), nodes - 4);
    assert!(doc.graph().node(b).is_some());
    assert_eq!(count(&doc, "koebi.paint.fill"), 1);
    assert_eq!(count(&doc, "koebi.paint.stroke"), 0);
    assert!(doc.collections().of(a).next().is_none());
    // One step, undone to the document as it was.
    assert_eq!(doc.undo_labels().last(), Some("Delete"));
    round_trip(&mut doc);
    assert!(doc.undo());
    assert_eq!(doc.content(), before.content());
    // Not an object: refused.
    assert!(ops::delete(&mut doc, stack).is_err());
}

/// Review of #312: Keep Transformation dropped what a location, rotation and scale cannot tell:
/// the skew of a turned child under a parent scaled unevenly since.
#[test]
fn clearing_a_parent_keeps_a_skewed_placement() {
    let mut doc = Document::new();
    let stack = page(&mut doc);
    let square = Shape::Rectangle(Vector::new(10.0, 10.0));
    let parent = ops::add_shape(&mut doc, stack, square.clone()).expect("parent");
    let child = ops::add_shape(&mut doc, stack, square).expect("child");
    place(&mut doc, parent, (40.0, 10.0), 0.2, (1.0, 1.0));
    place(&mut doc, child, (70.0, 30.0), 0.7, (1.0, 2.0));
    ops::parent(&mut doc, child, parent).expect("parented");
    place(&mut doc, parent, (40.0, 10.0), 0.2, (3.0, 1.0));
    let world = transforms::world(doc.graph(), child);
    ops::clear_parent(&mut doc, child, ClearParent::KeepTransform).expect("cleared");
    assert_eq!(transforms::parent(doc.graph(), child), None);
    assert!(close(transforms::world(doc.graph(), child), world, 1e-9));
    // What a location, rotation and scale tell is in them: the skew alone is left over.
    let local = transforms::local(doc.graph(), child).expect("an object");
    let over = transforms::parent_inverse(doc.graph(), child);
    assert!(close(over * local.to_affine(), world, 1e-9));
    round_trip(&mut doc);
}

/// Review of #312: Keep Transformation failed, and the delete of a parent with it, for a turned
/// child flat on one axis under a parent scaled unevenly: what its location, rotation and scale
/// could not tell had no parent inverse to go in.
#[test]
fn deleting_the_parent_of_a_child_flat_on_one_axis_keeps_it() {
    let mut doc = Document::new();
    let stack = page(&mut doc);
    let square = Shape::Rectangle(Vector::new(10.0, 10.0));
    let parent = ops::add_shape(&mut doc, stack, square.clone()).expect("parent");
    let child = ops::add_shape(&mut doc, stack, square).expect("child");
    ops::parent(&mut doc, child, parent).expect("parented");
    place(&mut doc, parent, (40.0, 10.0), 0.0, (2.0, 1.0));
    place(&mut doc, child, (20.0, 30.0), 0.5, (0.0, 1.0));
    let origin = transforms::world(doc.graph(), child) * Point::ORIGIN;
    ops::delete(&mut doc, parent).expect("deleted");
    assert_eq!(transforms::parent(doc.graph(), child), None);
    let kept = transforms::world(doc.graph(), child) * Point::ORIGIN;
    assert!(
        (kept - origin).length() < 1e-9,
        "{kept:?} is not {origin:?}"
    );
    round_trip(&mut doc);
}

/// Review of #312: an object in no page that only an instance used went with the instance, but
/// its collections kept its id.
#[test]
fn deleting_an_instance_takes_its_source_out_of_its_collections() {
    let mut doc = Document::new();
    let stack = page(&mut doc);
    let square = Shape::Rectangle(Vector::new(10.0, 10.0));
    let source = ops::add_shape(&mut doc, stack, square).expect("source");
    let copies = ops::duplicate_linked(&mut doc, &[source], Vector::ZERO).expect("an instance");
    let collection = ops::add_collection(&mut doc, "Sources", None).expect("a collection");
    ops::link_to_collection(&mut doc, collection, source).expect("in the collection");
    // Out of its page, the source only feeds the instance.
    let graph = doc.graph();
    let entered = graph
        .links()
        .find(|link| link.from.node == source && link.to.node == stack);
    let entered = entered.expect("the source in the stack").id;
    doc.apply(koebi_doc::Edit::Unlink(entered))
        .expect("unlinked");
    ops::delete(&mut doc, copies[0].copy).expect("deleted");
    assert!(doc.graph().node(source).is_none());
    let collection = doc.collections().get(collection).expect("the collection");
    assert!(collection.members.is_empty());
    round_trip(&mut doc);
}

#[test]
fn a_collection_removed_leaves_what_it_holds_to_its_parent() {
    // Regression test (#360): the objects of a collection inside another lost every
    // collection, and jumped to the project, while the collections inside it moved up to its
    // parent.
    let mut doc = Document::new();
    let stack = page(&mut doc);
    let square = || Shape::Rectangle(Vector::new(10.0, 10.0));
    let (kept, alone) = (
        ops::add_shape(&mut doc, stack, square()).expect("a shape"),
        ops::add_shape(&mut doc, stack, square()).expect("a shape"),
    );
    let outer = ops::add_collection(&mut doc, "Outer", None).expect("a collection");
    let middle = ops::add_collection(&mut doc, "Middle", Some(outer)).expect("a collection");
    let inner = ops::add_collection(&mut doc, "Inner", Some(middle)).expect("a collection");
    for object in [kept, alone] {
        ops::link_to_collection(&mut doc, middle, object).expect("in the collection");
    }
    ops::link_to_collection(&mut doc, outer, kept).expect("in the collection");
    let steps = doc.undo_labels().count();
    ops::remove_collection(&mut doc, middle).expect("removed");
    assert_eq!(doc.undo_labels().count(), steps + 1);
    let collections = doc.collections();
    assert!(collections.get(middle).is_none());
    assert_eq!(collections.get(inner).and_then(|c| c.parent), Some(outer));
    let members = &collections.get(outer).expect("the parent").members;
    assert_eq!(
        members.iter().copied().collect::<Vec<_>>(),
        sorted([kept, alone])
    );
    round_trip(&mut doc);
    // At the top, what it held goes to the project: in no collection.
    ops::remove_collection(&mut doc, outer).expect("removed");
    assert_eq!(doc.collections().of(alone).count(), 0);
    assert_eq!(doc.collections().get(inner).and_then(|c| c.parent), None);
    round_trip(&mut doc);
}

#[test]
fn deleting_a_hierarchy_takes_its_collections_and_the_objects_only_they_hold() {
    let mut doc = Document::new();
    let stack = page(&mut doc);
    let square = || Shape::Rectangle(Vector::new(10.0, 10.0));
    let [inside, deeper, shared, loose] =
        core::array::from_fn(|_| ops::add_shape(&mut doc, stack, square()).expect("a shape"));
    let top = ops::add_collection(&mut doc, "Top", None).expect("a collection");
    let child = ops::add_collection(&mut doc, "Child", Some(top)).expect("a collection");
    let grandchild =
        ops::add_collection(&mut doc, "Grandchild", Some(child)).expect("a collection");
    let other = ops::add_collection(&mut doc, "Other", None).expect("a collection");
    for (collection, object) in [
        (top, inside),
        (grandchild, deeper),
        (child, shared),
        (other, shared),
    ] {
        ops::link_to_collection(&mut doc, collection, object).expect("in the collection");
    }
    let steps = doc.undo_labels().count();
    ops::delete_collection_hierarchy(&mut doc, top).expect("deleted");
    assert_eq!(doc.undo_labels().count(), steps + 1);
    let graph = doc.graph();
    assert!(graph.node(inside).is_none() && graph.node(deeper).is_none());
    // In a collection outside, it stays there; in none, it was never the hierarchy's.
    assert!(graph.node(shared).is_some() && graph.node(loose).is_some());
    let collections = doc.collections();
    assert_eq!(
        collections.iter().map(|c| c.id).collect::<Vec<_>>(),
        [other]
    );
    assert_eq!(collections.of(shared).count(), 1);
    round_trip(&mut doc);
    assert!(ops::delete_collection_hierarchy(&mut doc, top).is_err());
}

#[test]
fn deleting_a_hierarchy_keeps_a_group_holding_what_a_collection_outside_holds() {
    let mut doc = Document::new();
    let stack = page(&mut doc);
    let square = || Shape::Rectangle(Vector::new(10.0, 10.0));
    let [held, other] =
        core::array::from_fn(|_| ops::add_shape(&mut doc, stack, square()).expect("a shape"));
    let group = ops::group(&mut doc, &[held, other]).expect("a group");
    let top = ops::add_collection(&mut doc, "Top", None).expect("a collection");
    let outside = ops::add_collection(&mut doc, "Outside", None).expect("a collection");
    ops::link_to_collection(&mut doc, top, group).expect("in the collection");
    ops::link_to_collection(&mut doc, outside, held).expect("in the collection");
    ops::delete_collection_hierarchy(&mut doc, top).expect("deleted");
    // Deleting the group would take its member Outside holds: it only leaves Top.
    let graph = doc.graph();
    assert!(
        [group, held, other]
            .iter()
            .all(|&o| graph.node(o).is_some())
    );
    assert_eq!(doc.collections().of(group).count(), 0);
    assert!(doc.collections().get(top).is_none());
    round_trip(&mut doc);
}

#[test]
fn moving_to_a_collection_leaves_every_other_and_new_ones_are_numbered() {
    let mut doc = Document::new();
    let stack = page(&mut doc);
    let object = ops::add_shape(&mut doc, stack, Shape::Rectangle(Vector::new(10.0, 10.0)))
        .expect("a shape");
    assert_eq!(ops::new_collection_name(&doc), "Collection 1");
    let [a, b, c] = ["Collection 1", "Collection 3", "C"]
        .map(|name| ops::add_collection(&mut doc, name, None).expect("a collection"));
    assert_eq!(ops::new_collection_name(&doc), "Collection 2");
    for collection in [a, b] {
        ops::link_to_collection(&mut doc, collection, object).expect("in the collection");
    }
    let steps = doc.undo_labels().count();
    ops::move_to_collection(&mut doc, object, Some(c)).expect("moved");
    assert_eq!(doc.undo_labels().count(), steps + 1);
    let ids = |doc: &Document| {
        doc.collections()
            .of(object)
            .map(|c| c.id)
            .collect::<Vec<_>>()
    };
    assert_eq!(ids(&doc), [c]);
    round_trip(&mut doc);
    // Where it is already alone, nothing changes, and no step is made.
    ops::move_to_collection(&mut doc, object, Some(c)).expect("moved");
    assert_eq!(doc.undo_labels().count(), steps + 1);
    ops::move_to_collection(&mut doc, object, None).expect("out of every collection");
    assert_eq!(ids(&doc), []);
    round_trip(&mut doc);
}

/// `objects`, sorted.
fn sorted<const N: usize>(mut objects: [NodeId; N]) -> [NodeId; N] {
    objects.sort_unstable();
    objects
}

#[test]
fn deleting_takes_a_value_it_alone_uses_however_many_times() {
    use koebi_doc::kinds::{color, fill, stroke};

    let mut doc = Document::new();
    let stack = page(&mut doc);
    let square = Shape::Rectangle(Vector::new(10.0, 10.0));
    let a = ops::add_shape(&mut doc, stack, square.clone()).expect("a");
    let b = ops::add_shape(&mut doc, stack, square).expect("b");
    let stroke_of_a = ops::add_stroke(&mut doc, a).expect("a stroke");
    let paint = |doc: &Document, object: NodeId| {
        let graph = doc.graph();
        let paints = graph.links_into(SocketRef::new(object, o::PAINTS.index()));
        graph.link_of(paints[0]).expect("a fill").from.node
    };
    let (fill_of_a, fill_of_b) = (paint(&doc, a), paint(&doc, b));
    // One color for a's fill and stroke, another for a's fill... and b's.
    let only_a = doc.add_node(color::KIND).expect("a color");
    let shared = doc.add_node(color::KIND).expect("a color");
    let into = |node: NodeId, index: usize| SocketRef::new(node, index);
    for (from, to) in [
        (only_a, into(fill_of_a, fill::COLOR.index())),
        (only_a, into(stroke_of_a, stroke::COLOR.index())),
        (shared, into(fill_of_a, fill::OPACITY.index())),
        (shared, into(fill_of_b, fill::COLOR.index())),
    ] {
        doc.link(into(from, 0), to).expect("a link");
    }
    ops::delete(&mut doc, a).expect("deleted");
    assert!(doc.graph().node(only_a).is_none());
    assert!(doc.graph().node(shared).is_some());
    assert!(doc.graph().node(fill_of_b).is_some());
}

#[test]
fn deleting_a_parent_keeps_its_children_in_place_and_a_group_takes_its_members() {
    let mut doc = Document::new();
    let stack = page(&mut doc);
    let square = Shape::Rectangle(Vector::new(10.0, 10.0));
    let parent = ops::add_shape(&mut doc, stack, square.clone()).expect("parent");
    let child = ops::add_shape(&mut doc, stack, square.clone()).expect("child");
    place(&mut doc, parent, (40.0, 10.0), 0.5, (2.0, 2.0));
    place(&mut doc, child, (70.0, 30.0), -0.25, (1.0, 1.5));
    ops::parent(&mut doc, child, parent).expect("parented");
    let world = transforms::world(doc.graph(), child);
    ops::delete(&mut doc, parent).expect("deleted");
    assert_eq!(transforms::parent(doc.graph(), child), None);
    assert!(close(transforms::world(doc.graph(), child), world, 1e-9));
    // A group goes with every member.
    let other = ops::add_shape(&mut doc, stack, square).expect("other");
    let group = ops::group(&mut doc, &[child, other]).expect("a group");
    let groups = count(&doc, g::KIND.id);
    ops::delete(&mut doc, group).expect("deleted");
    assert_eq!(count(&doc, g::KIND.id), groups - 1);
    assert!(doc.graph().node(child).is_none());
    assert!(doc.graph().node(other).is_none());
    assert_eq!(count(&doc, o::KIND.id), 0);
    // The page's stack stays, empty.
    assert!(doc.graph().node(stack).is_some());
    round_trip(&mut doc);
}

#[test]
fn a_motion_in_the_world_moves_objects_under_parents_and_groups_as_much() {
    let mut doc = Document::new();
    let stack = page(&mut doc);
    let square = Shape::Rectangle(Vector::new(10.0, 10.0));
    let parent = ops::add_shape(&mut doc, stack, square.clone()).expect("parent");
    let child = ops::add_shape(&mut doc, stack, square.clone()).expect("child");
    place(&mut doc, parent, (40.0, 10.0), 0.7, (2.0, 0.5));
    place(&mut doc, child, (70.0, 30.0), -0.25, (1.0, 1.5));
    ops::parent(&mut doc, child, parent).expect("parented");
    let other = ops::add_shape(&mut doc, stack, square).expect("other");
    let group = ops::group(&mut doc, &[other]).expect("a group");
    assert_eq!(
        transforms::ancestors(doc.graph(), child).collect::<Vec<_>>(),
        [parent]
    );
    assert_eq!(
        transforms::ancestors(doc.graph(), other).collect::<Vec<_>>(),
        [group]
    );
    assert_eq!(transforms::ancestors(doc.graph(), parent).count(), 0);
    let motion = Vector::new(12.5, -7.25);
    for object in [child, parent, other] {
        let before = transforms::world(doc.graph(), object) * Point::ORIGIN;
        let map = transforms::world_to_location(doc.graph(), object).expect("invertible");
        let location = transforms::local(doc.graph(), object)
            .expect("an object")
            .location;
        ops::set_location(&mut doc, object, location + map.apply_vector(motion)).expect("moved");
        let after = transforms::world(doc.graph(), object) * Point::ORIGIN;
        assert!(((after - before) - motion).length() < 1e-9, "{object:?}");
    }
}

#[test]
fn the_fill_and_stroke_of_a_style_set_and_remove_plain_paints_only() {
    use koebi_core::LinearRgba;
    use koebi_doc::kinds::{fill, stroke};
    use koebi_doc::session::{DefaultStroke, DefaultStyle};

    let mut doc = Document::new();
    let stack = page(&mut doc);
    let square =
        ops::add_shape(&mut doc, stack, Shape::Rectangle(Vector::new(20.0, 10.0))).unwrap();
    let motif = ops::add_shape(&mut doc, stack, Shape::Ellipse(Vector::new(2.0, 2.0))).unwrap();
    let black = LinearRgba::new(0.0, 0.0, 0.0, 1.0);
    // A new shape: a black fill, no stroke; a page is no path object.
    assert_eq!(
        ops::style_of(&doc, square),
        Some(DefaultStyle {
            fill: Some(black),
            stroke: None
        })
    );
    assert_eq!(ops::style_of(&doc, stack), None);
    // A stroke comes on top of the paints; setting it again changes the same one.
    let red = LinearRgba::new(1.0, 0.0, 0.0, 0.5);
    let wide = DefaultStroke {
        color: red,
        width: 3.0,
    };
    ops::set_stroke(&mut doc, square, Some(wide)).unwrap();
    round_trip(&mut doc);
    ops::set_stroke(&mut doc, square, Some(DefaultStroke { width: 4.0, ..wide })).unwrap();
    let paints = |doc: &Document| -> Vec<String> {
        let graph = doc.graph();
        graph
            .links_into(SocketRef::new(square, o::PAINTS.index()))
            .iter()
            .filter_map(|id| graph.link_of(*id))
            .filter_map(|link| graph.node(link.from.node))
            .map(|node| node.kind().id().to_owned())
            .collect()
    };
    assert_eq!(paints(&doc), [fill::KIND.id, stroke::KIND.id]);
    assert_eq!(
        ops::style_of(&doc, square).and_then(|style| style.stroke),
        Some(DefaultStroke { width: 4.0, ..wide })
    );
    // No fill removes the plain fills, not a pattern fill; a fill comes back below the rest.
    ops::add_pattern_fill(&mut doc, square, motif).unwrap();
    ops::set_fill(&mut doc, square, None).unwrap();
    round_trip(&mut doc);
    assert_eq!(
        paints(&doc),
        [stroke::KIND.id, koebi_doc::kinds::pattern_fill::KIND.id]
    );
    assert_eq!(ops::style_of(&doc, square).unwrap().fill, None);
    ops::set_fill(&mut doc, square, Some(red)).unwrap();
    round_trip(&mut doc);
    assert_eq!(
        paints(&doc),
        [
            fill::KIND.id,
            stroke::KIND.id,
            koebi_doc::kinds::pattern_fill::KIND.id
        ]
    );
    assert_eq!(ops::style_of(&doc, square).unwrap().fill, Some(red));
    // No stroke; each change was one step.
    ops::set_stroke(&mut doc, square, None).unwrap();
    assert_eq!(ops::style_of(&doc, square).unwrap().stroke, None);
    assert!(doc.undo());
    assert_eq!(
        ops::style_of(&doc, square).unwrap().stroke,
        Some(DefaultStroke { width: 4.0, ..wide })
    );
    assert!(matches!(
        ops::set_fill(&mut doc, stack, None),
        Err(OpError::WrongKind(_))
    ));
}

#[test]
fn pages_line_up_move_with_their_content_resize_rename_and_clip() {
    use koebi_doc::eval::Step;
    use koebi_doc::kinds::page as p;

    let (mut doc, first) = ops::new_document().expect("a document");
    let second = ops::add_page(&mut doc).expect("a page");
    assert_eq!(
        ops::pages(&doc).collect::<Vec<_>>(),
        [first.page, second.page]
    );
    assert_eq!(ops::page_stack(&doc, second.page), Some(second.stack));
    // A new page lies right of the last one, their tops aligned.
    let programs = Evaluator::new().programs(&doc).to_vec();
    assert_eq!(
        programs[1].bounds(),
        Rect::new(
            Point::new(297.0 + ops::PAGE_GAP, 0.0),
            Point::new(2.0 * 297.0 + ops::PAGE_GAP, 210.0)
        )
    );
    // The active page: the first, until the selection names another.
    assert_eq!(ops::active_page(&doc), Some(first.page));
    let mut selection = doc.selection().clone();
    selection.set_page(Some(second.page));
    doc.select(selection, "Activate page");
    assert_eq!(ops::active_page(&doc), Some(second.page));

    // Moving a page moves the objects of its stack, a parented child following its parent
    // and a group's members their group.
    let square = ops::add_shape(
        &mut doc,
        second.stack,
        Shape::Rectangle(Vector::new(10.0, 10.0)),
    )
    .expect("a shape");
    let child = ops::add_shape(
        &mut doc,
        second.stack,
        Shape::Rectangle(Vector::new(4.0, 4.0)),
    )
    .expect("a shape");
    place(&mut doc, square, (400.0, 50.0), 0.5, (2.0, 1.0));
    place(&mut doc, child, (420.0, 60.0), 0.0, (1.0, 1.0));
    ops::parent(&mut doc, child, square).expect("parented");
    let grouped: Vec<NodeId> = (0..2)
        .map(|_| {
            ops::add_shape(
                &mut doc,
                second.stack,
                Shape::Rectangle(Vector::new(3.0, 3.0)),
            )
            .expect("a shape")
        })
        .collect();
    let group = ops::group(&mut doc, &grouped).expect("a group");
    let on_first = ops::add_shape(
        &mut doc,
        first.stack,
        Shape::Rectangle(Vector::new(5.0, 5.0)),
    )
    .expect("a shape");
    let origin = |doc: &Document, object| transforms::world(doc.graph(), object) * Point::ORIGIN;
    let before: Vec<Point> = [square, child, grouped[0], grouped[1], group, on_first]
        .iter()
        .map(|&object| origin(&doc, object))
        .collect();
    let to = Vector::new(0.0, 250.0);
    let motion = to - Vector::new(297.0 + ops::PAGE_GAP, 0.0);
    ops::move_page(&mut doc, second.page, to).expect("moved");
    round_trip(&mut doc);
    let after: Vec<Point> = [square, child, grouped[0], grouped[1], group, on_first]
        .iter()
        .map(|&object| origin(&doc, object))
        .collect();
    for (index, (was, is)) in before.iter().zip(&after).enumerate().take(5) {
        assert!(
            (*was + motion).distance(*is) < 1e-9,
            "object {index}: {was:?} + {motion:?} != {is:?}"
        );
    }
    assert_eq!(after[5], before[5], "the first page's objects stay");
    assert_eq!(
        doc.graph()
            .typed::<p::Page>(second.page)
            .unwrap()
            .get(p::POSITION),
        to
    );

    // Resizing keeps the corner; a size of nothing is refused.
    ops::resize_page(&mut doc, second.page, Vector::new(100.0, 100.0)).expect("resized");
    round_trip(&mut doc);
    assert_eq!(
        Evaluator::new().programs(&doc)[1].bounds(),
        Rect::new(Point::new(0.0, 250.0), Point::new(100.0, 350.0))
    );
    assert_eq!(
        ops::resize_page(&mut doc, second.page, Vector::new(0.0, 10.0)),
        Err(OpError::Degenerate)
    );
    assert_eq!(
        ops::resize_page(&mut doc, square, Vector::new(10.0, 10.0)),
        Err(OpError::WrongKind(square))
    );

    // Renaming.
    ops::rename(&mut doc, second.page, "Back").expect("renamed");
    round_trip(&mut doc);
    assert_eq!(doc.graph().node(second.page).unwrap().name, "Back");

    // Clipping: the page's content shows through a mask of its bounds.
    let mut evaluator = Evaluator::new();
    let unclipped = std::sync::Arc::clone(&evaluator.programs(&doc)[1]);
    assert_eq!(unclipped.clip(), None);
    ops::set_page_clip(&mut doc, second.page, true).expect("clipped");
    round_trip(&mut doc);
    let clipped = std::sync::Arc::clone(&evaluator.programs(&doc)[1]);
    assert_eq!(clipped.clip(), Some(clipped.bounds()));
    let root = clipped.root().expect("it draws");
    assert!(matches!(
        &clipped.steps()[root.0],
        Step::Mask { content, invert: false, .. } if unclipped.root() == Some(*content)
    ));
    // Nothing changed: the same program.
    assert_eq!(evaluator.programs(&doc)[1].revision(), clipped.revision());
}

#[test]
fn a_styled_shape_takes_the_style_in_one_step_and_reshapes_within_its_kind() {
    use koebi_core::LinearRgba;
    use koebi_doc::kinds::{ellipse, path_data, polygon, rectangle};
    use koebi_doc::session::{DefaultStroke, DefaultStyle};
    use koebi_doc::{Settings, SocketRef};
    use koebi_geom::{Anchor, Spline, Subpath};

    let mut doc = Document::new();
    let stack = page(&mut doc);
    let style = DefaultStyle {
        fill: None,
        stroke: Some(DefaultStroke {
            color: LinearRgba::new(0.0, 0.0, 1.0, 1.0),
            width: 2.0,
        }),
    };
    let square = ops::add_styled_shape(
        &mut doc,
        stack,
        Shape::Rectangle(Vector::new(20.0, 10.0)),
        &style,
    )
    .unwrap();
    round_trip(&mut doc);
    assert_eq!(ops::style_of(&doc, square), Some(style));
    assert_eq!(doc.undo_labels().last(), Some("Add rectangle"));
    let steps = doc.undo_labels().count();
    let source = |doc: &Document, object: NodeId| {
        let graph = doc.graph();
        let link = graph.links_into(SocketRef::new(object, o::GEOMETRY.index()))[0];
        graph.link_of(link).unwrap().from.node
    };
    // Each kind takes its own measure, as one step.
    ops::reshape(&mut doc, square, Shape::Rectangle(Vector::new(4.0, 6.0))).unwrap();
    round_trip(&mut doc);
    let graph = doc.graph();
    let rect = graph
        .typed::<rectangle::Rectangle>(source(&doc, square))
        .unwrap();
    assert_eq!(rect.get(rectangle::SIZE), Vector::new(4.0, 6.0));
    assert_eq!(doc.undo_labels().count(), steps + 1);
    let round = ops::add_styled_shape(
        &mut doc,
        stack,
        Shape::Ellipse(Vector::new(1.0, 1.0)),
        &DefaultStyle::default(),
    )
    .unwrap();
    assert_eq!(ops::style_of(&doc, round), Some(DefaultStyle::default()));
    ops::reshape(&mut doc, round, Shape::Ellipse(Vector::new(3.0, 2.0))).unwrap();
    let graph = doc.graph();
    let oval = graph
        .typed::<ellipse::Ellipse>(source(&doc, round))
        .unwrap();
    assert_eq!(oval.get(ellipse::RADII), Vector::new(3.0, 2.0));
    let tri = ops::add_shape(&mut doc, stack, Shape::Triangle(1.0)).unwrap();
    ops::reshape(&mut doc, tri, Shape::Triangle(5.0)).unwrap();
    let graph = doc.graph();
    let poly = graph.typed::<polygon::Polygon>(source(&doc, tri)).unwrap();
    assert!((poly.get(polygon::RADIUS) - 5.0).abs() < 1e-12);
    let line = |x: f64| Path {
        subpaths: vec![Subpath {
            anchors: vec![
                Anchor::corner(Point::new(0.0, 0.0)),
                Anchor::corner(Point::new(x, 1.0)),
            ],
            closed: false,
            spline: Spline::Bezier,
        }],
    };
    let curve = ops::add_shape(&mut doc, stack, Shape::Path(line(1.0))).unwrap();
    ops::reshape(&mut doc, curve, Shape::Path(line(7.0))).unwrap();
    round_trip(&mut doc);
    let graph = doc.graph();
    let node = graph.node(source(&doc, curve)).unwrap();
    assert_eq!(node.kind().id(), path_data::KIND.id);
    assert!(matches!(&node.settings, Settings::Path(path) if **path == line(7.0)));
    // A path object's path reads back; another geometry, or another node, has none.
    assert_eq!(
        ops::path_of(&doc, curve).map(|path| &**path),
        Some(&line(7.0))
    );
    assert_eq!(ops::path_of(&doc, square), None);
    assert_eq!(ops::path_of(&doc, stack), None);
    // Edit mode edits the selected objects whose geometry is a path.
    let mut selection = doc.selection().clone();
    selection.select(square);
    selection.select(curve);
    doc.select(selection, "Select");
    assert_eq!(ops::edited_paths(&doc).collect::<Vec<_>>(), [curve]);
    // Another kind, or no path object, changes nothing.
    let before = doc.clone();
    assert!(matches!(
        ops::reshape(&mut doc, square, Shape::Ellipse(Vector::new(1.0, 1.0))),
        Err(OpError::Customized(_))
    ));
    assert!(matches!(
        ops::reshape(&mut doc, stack, Shape::Triangle(1.0)),
        Err(OpError::WrongKind(_))
    ));
    assert!(matches!(
        ops::add_styled_shape(&mut doc, square, Shape::Triangle(1.0), &style),
        Err(OpError::WrongKind(_))
    ));
    assert_eq!(doc.content(), before.content());
    assert_eq!(doc.undo_labels().count(), before.undo_labels().count());
}

/// Select Grouped's *Type*: what makes a path object's geometry, or another object's own kind.
#[test]
fn the_type_of_an_object_is_what_makes_its_geometry_or_its_own_kind() {
    let mut doc = Document::new();
    let stack = page(&mut doc);
    let square = ops::add_shape(&mut doc, stack, Shape::Rectangle(Vector::new(2.0, 2.0))).unwrap();
    let other = ops::add_shape(&mut doc, stack, Shape::Rectangle(Vector::new(4.0, 1.0))).unwrap();
    let round = ops::add_shape(&mut doc, stack, Shape::Ellipse(Vector::new(1.0, 1.0))).unwrap();
    let drawn = ops::add_shape(&mut doc, stack, Shape::Path(Path::default())).unwrap();
    assert_eq!(ops::type_of(&doc, square), ops::type_of(&doc, other));
    assert_ne!(ops::type_of(&doc, square), ops::type_of(&doc, round));
    assert_ne!(ops::type_of(&doc, round), ops::type_of(&doc, drawn));
    let group = ops::group(&mut doc, &[round]).unwrap();
    assert_eq!(ops::type_of(&doc, group), Some(g::KIND.id));
    // A stack is no object.
    assert_eq!(ops::type_of(&doc, stack), None);
    // A transform applied puts a node between the rectangle and its object: still a rectangle.
    place(&mut doc, square, (5.0, 0.0), 0.5, (2.0, 1.0));
    ops::apply_transform(&mut doc, square, Apply::All).unwrap();
    assert_eq!(ops::type_of(&doc, square), ops::type_of(&doc, other));
}

/// What selects many objects at once leaves the hidden and the locked ones.
#[test]
fn hidden_and_locked_objects_cannot_be_selected_at_once() {
    let mut doc = Document::new();
    let stack = page(&mut doc);
    let shape = Shape::Rectangle(Vector::new(2.0, 2.0));
    let shown = ops::add_shape(&mut doc, stack, shape.clone()).unwrap();
    let off = ops::add_shape(&mut doc, stack, shape.clone()).unwrap();
    let hidden = ops::add_shape(&mut doc, stack, shape.clone()).unwrap();
    let locked = ops::add_shape(&mut doc, stack, shape).unwrap();
    ops::set_property(&mut doc, off, o::VISIBLE.index(), Value::Bool(false)).unwrap();
    let back = ops::add_collection(&mut doc, "Back", None).unwrap();
    let fixed = ops::add_collection(&mut doc, "Fixed", None).unwrap();
    ops::link_to_collection(&mut doc, back, hidden).unwrap();
    ops::link_to_collection(&mut doc, fixed, locked).unwrap();
    ops::set_collection_visible(&mut doc, back, false).unwrap();
    ops::set_collection_selectable(&mut doc, fixed, false).unwrap();
    assert!(ops::selectable(&doc, shown));
    for object in [off, hidden, locked, stack] {
        assert!(!ops::selectable(&doc, object));
    }
}

/// What Select Grouped's *Siblings* compares: what an object lies under, and its stack.
#[test]
fn an_object_lies_under_its_parent_else_its_group_and_enters_one_stack() {
    let mut doc = Document::new();
    let stack = page(&mut doc);
    let shape = Shape::Rectangle(Vector::new(2.0, 2.0));
    let a = ops::add_shape(&mut doc, stack, shape.clone()).unwrap();
    let b = ops::add_shape(&mut doc, stack, shape.clone()).unwrap();
    let c = ops::add_shape(&mut doc, stack, shape).unwrap();
    assert_eq!(transforms::above(doc.graph(), a), None);
    assert_eq!(transforms::stack_of(doc.graph(), a), Some(stack));
    let group = ops::group(&mut doc, &[a, b]).unwrap();
    ops::parent(&mut doc, b, c).unwrap();
    let graph = doc.graph();
    assert_eq!(transforms::above(graph, a), Some(group));
    // A parent comes before a group.
    assert_eq!(transforms::above(graph, b), Some(c));
    assert_eq!(
        transforms::stack_of(graph, a),
        transforms::stack_of(graph, b)
    );
    assert_ne!(transforms::stack_of(graph, a), Some(stack));
    assert_eq!(transforms::stack_of(graph, group), Some(stack));
    // A stack enters no stack.
    assert_eq!(transforms::stack_of(graph, stack), None);
    // Every object at once, those at the top left out.
    let hierarchy = transforms::hierarchy(graph);
    assert_eq!(
        hierarchy.into_iter().collect::<Vec<_>>(),
        [(a, group), (b, c)]
    );
}

#[test]
fn marks_are_set_on_the_top_stroke_in_document_units_one_step_each_repeats_staying() {
    use koebi_doc::marks::{MarkPhase, MarkShape, StrokeRepeat};
    use koebi_doc::session::{DefaultStroke, NewMark};
    use koebi_doc::{Edit, Settings, SocketValue, StrokeUnits};

    let mut doc = Document::new();
    let stack = page(&mut doc);
    let square =
        ops::add_shape(&mut doc, stack, Shape::Rectangle(Vector::new(20.0, 10.0))).unwrap();
    // No stroke yet: nothing to mark; a page is no path object.
    assert_eq!(ops::mark_strokes(&doc, square).count(), 0);
    assert_eq!(ops::mark_strokes(&doc, stack).count(), 0);
    let stroke = DefaultStroke {
        color: koebi_core::LinearRgba::new(0.0, 0.0, 0.0, 1.0),
        width: 2.0,
    };
    ops::set_stroke(&mut doc, square, Some(stroke)).unwrap();
    let top = ops::mark_strokes(&doc, square).last().unwrap();
    assert!(ops::stroke_settings(&doc, square).is_none());
    // A repeat set beforehand stays when the marks change.
    let mut settings = (**ops::stroke_settings(&doc, top).unwrap()).clone();
    settings.repeats.push(StrokeRepeat::default());
    doc.apply(Edit::SetSettings {
        node: top,
        settings: Box::new(Settings::Stroke(std::sync::Arc::new(settings))),
    })
    .unwrap();
    let placed = NewMark {
        shape: Some(MarkShape::Rectangle),
        subtract: true,
    }
    .mark(0, 0.25);
    ops::set_marks(&mut doc, top, vec![placed.clone(), NewMark::tick(0, 0.5)]).unwrap();
    round_trip(&mut doc);
    // One step: undone, the marks are gone and the repeat stays.
    assert!(doc.undo());
    let undone = ops::stroke_settings(&doc, top).unwrap();
    assert_eq!((undone.marks.len(), undone.repeats.len()), (0, 1));
    assert!(doc.redo());
    let settings = ops::stroke_settings(&doc, top).unwrap();
    assert_eq!(settings.repeats.len(), 1);
    assert_eq!(settings.marks.len(), 2);
    assert_eq!(settings.marks[0], placed);
    assert_eq!(
        settings.marks[0].objects[0].mode,
        koebi_doc::instanced::StampMode::Subtract
    );
    assert_eq!(settings.marks[1].phase, MarkPhase::Dash);
    assert_eq!(settings.marks[1].objects, []);
    // An empty mark has no object; a gap is never subtracted.
    let empty = NewMark {
        shape: None,
        subtract: false,
    };
    assert_eq!(empty.mark(0, 0.0).objects, []);
    let gap = NewMark {
        shape: Some(MarkShape::Gap),
        subtract: true,
    }
    .mark(0, 0.0);
    assert_eq!(gap.objects[0].mode, koebi_doc::instanced::StampMode::Fusion);
    // A node that is no stroke has no marks to set.
    assert!(ops::set_marks(&mut doc, square, Vec::new()).is_err());
    // A stroke measured in the view's pixels draws no marks: it takes none.
    doc.apply(Edit::SetInput {
        node: top,
        index: koebi_doc::kinds::stroke::UNITS.index(),
        value: StrokeUnits::Viewport.into_value(),
    })
    .unwrap();
    assert_eq!(ops::mark_strokes(&doc, square).count(), 0);
    assert_eq!(MarkPhase::Neutral.next().next().next(), MarkPhase::Neutral);
}

#[test]
fn marks_are_added_changed_and_deleted_one_step_each_the_selection_following() {
    use koebi_doc::marks::{MarkPhase, MarkSide};
    use koebi_doc::session::{DefaultStroke, MarkRef, NewMark};

    let mut doc = Document::new();
    let stack = page(&mut doc);
    let stroke = Some(DefaultStroke {
        color: koebi_core::LinearRgba::new(0.0, 0.0, 0.0, 1.0),
        width: 2.0,
    });
    let mut strokes = Vec::new();
    for size in [20.0, 30.0] {
        let square =
            ops::add_shape(&mut doc, stack, Shape::Rectangle(Vector::new(size, size))).unwrap();
        ops::set_stroke(&mut doc, square, stroke).unwrap();
        strokes.push(ops::mark_strokes(&doc, square).last().unwrap());
    }
    let (a, b) = (strokes[0], strokes[1]);
    // Added after the others, one step each.
    let added: Vec<MarkRef> = [(a, 0.1), (a, 0.2), (a, 0.3), (b, 0.5)]
        .into_iter()
        .map(|(stroke, at)| ops::add_mark(&mut doc, stroke, NewMark::tick(0, at)).unwrap())
        .collect();
    let mark = |stroke, index| MarkRef { stroke, index };
    assert_eq!(added, [mark(a, 0), mark(a, 1), mark(a, 2), mark(b, 0)]);
    round_trip(&mut doc);
    let marks = |doc: &Document, stroke| ops::stroke_settings(doc, stroke).unwrap().marks.clone();
    assert_eq!(marks(&doc, a)[2].at, 0.3);
    // Changed together, one step; a mark no longer there is passed over.
    let changed = ops::update_marks(&mut doc, &[mark(a, 0), mark(b, 0), mark(a, 7)], |_, m| {
        m.side = m.side.next();
    })
    .unwrap();
    assert_eq!(changed, 2);
    assert_eq!(
        [marks(&doc, a)[0].side, marks(&doc, b)[0].side],
        [MarkSide::Left, MarkSide::Left]
    );
    assert!(doc.undo());
    assert_eq!(marks(&doc, b)[0].side, MarkSide::Center);
    assert!(doc.redo());
    // A tick centers a dash already: a mark left as it was counts for nothing.
    let steps = doc.undo_labels().count();
    let unchanged = ops::update_marks(&mut doc, &[mark(a, 1)], |_, m| m.phase = MarkPhase::Dash);
    assert_eq!(unchanged, Ok(0));
    assert_eq!(doc.undo_labels().count(), steps);
    // Marks listed in any order, strokes interleaved, change all the same, in one step.
    let changed = ops::update_marks(&mut doc, &[mark(a, 2), mark(b, 0), mark(a, 1)], |_, m| {
        m.offset += 1.0;
    });
    assert_eq!(changed, Ok(3));
    assert_eq!(doc.undo_labels().count(), steps + 1);
    assert_eq!(
        [
            marks(&doc, a)[1].offset,
            marks(&doc, a)[2].offset,
            marks(&doc, b)[0].offset
        ],
        [1.0; 3]
    );
    // Deleted with their selection, one step: the later marks keep theirs.
    let mut selection = doc.selection().clone();
    for selected in [mark(a, 0), mark(a, 2), mark(b, 0)] {
        selection.select_mark(selected);
    }
    doc.select(selection, "Select");
    let deleted = ops::delete_marks(&mut doc, &[mark(b, 0), mark(a, 0), mark(a, 0), mark(b, 3)]);
    assert_eq!(deleted, Ok(2));
    assert_eq!(marks(&doc, b), []);
    assert_eq!(
        marks(&doc, a).iter().map(|m| m.at).collect::<Vec<_>>(),
        [0.2, 0.3]
    );
    assert_eq!(doc.selection().marks(), [mark(a, 1)]);
    assert!(doc.undo());
    assert_eq!(marks(&doc, a).len(), 3);
    assert_eq!(
        doc.selection().marks(),
        [mark(a, 0), mark(a, 2), mark(b, 0)]
    );
    assert!(doc.redo());
    assert_eq!(ops::delete_marks(&mut doc, &[mark(b, 0)]), Ok(0));
    assert!(ops::add_mark(&mut doc, stack, NewMark::tick(0, 0.0)).is_err());
    assert_eq!(
        [MarkSide::Right, MarkSide::Inside, MarkSide::Outside].map(MarkSide::next),
        [MarkSide::Center; 3]
    );
}

#[test]
fn marks_count_in_shares_or_lengths_of_their_own_stroke_s_width_in_one_step() {
    use koebi_doc::marks::edit::{GapEnd, ObjectList, ObjectPlace};
    use koebi_doc::marks::{MarkObject, MarkShape, MarkSide};
    use koebi_doc::session::{DefaultStroke, MarkRef, NewMark};

    let mut doc = Document::new();
    let stack = page(&mut doc);
    let mut strokes = Vec::new();
    for width in [2.0, 4.0] {
        let square =
            ops::add_shape(&mut doc, stack, Shape::Rectangle(Vector::new(20.0, 20.0))).unwrap();
        let stroke = DefaultStroke {
            color: koebi_core::LinearRgba::new(0.0, 0.0, 0.0, 1.0),
            width,
        };
        ops::set_stroke(&mut doc, square, Some(stroke)).unwrap();
        strokes.push(ops::mark_strokes(&doc, square).last().unwrap());
    }
    // A mark half the width away on each, holding an object as wide and long as the stroke.
    let marked: Vec<MarkRef> = strokes
        .iter()
        .map(|&stroke| {
            let mark = koebi_doc::marks::StrokeMark {
                side: MarkSide::Left,
                offset: 50.0,
                objects: vec![MarkObject::default()],
                ..NewMark::tick(0, 0.5)
            };
            ops::add_mark(&mut doc, stroke, mark).unwrap()
        })
        .collect();
    let held = |doc: &Document| -> Vec<(f64, f64, bool)> {
        strokes
            .iter()
            .map(|&stroke| {
                let mark = &ops::stroke_settings(doc, stroke).unwrap().marks[0];
                let size = mark.objects.first().map_or(0.0, |object| object.size);
                (mark.offset, size, mark.in_percent())
            })
            .collect()
    };
    let steps = doc.undo_labels().count();
    // In lengths: each by its own stroke's width, in one step.
    assert_eq!(ops::count_marks_in(&mut doc, &marked, false), Ok(2));
    assert_eq!(held(&doc), [(1.0, 2.0, false), (2.0, 4.0, false)]);
    assert_eq!(doc.undo_labels().count(), steps + 1);
    round_trip(&mut doc);
    // Counted that way already: nothing to do, no step.
    assert_eq!(ops::count_marks_in(&mut doc, &marked, false), Ok(0));
    assert_eq!(doc.undo_labels().count(), steps + 1);
    // Back in shares, listed in any order.
    let reversed = [marked[1], marked[0]];
    assert_eq!(ops::count_marks_in(&mut doc, &reversed, true), Ok(2));
    assert_eq!(held(&doc), [(50.0, 100.0, true); 2]);
    assert!(doc.undo());
    assert_eq!(held(&doc), [(1.0, 2.0, false), (2.0, 4.0, false)]);
    // An object added counts as its mark does, sized from its own stroke, in one step.
    let steps = doc.undo_labels().count();
    let circles = ops::add_mark_objects(&mut doc, &marked, ObjectList::Mark, MarkShape::Circle);
    assert_eq!(circles, Ok(2));
    assert_eq!(doc.undo_labels().count(), steps + 1);
    let added: Vec<(MarkShape, f64, bool)> = strokes
        .iter()
        .map(|&stroke| {
            let object = &ops::stroke_settings(&doc, stroke).unwrap().marks[0].objects[1];
            (object.shape, object.size, object.percent)
        })
        .collect();
    assert_eq!(
        added,
        [
            (MarkShape::Circle, 2.0, false),
            (MarkShape::Circle, 4.0, false)
        ]
    );
    // A gap, then a circle at its start, sized from each stroke too: one step, undone as one.
    let start = ObjectList::GapEnd(2, GapEnd::Start);
    let ends = |doc: &Document| -> Vec<Option<Vec<f64>>> {
        strokes
            .iter()
            .map(|&stroke| {
                let mark = &ops::stroke_settings(doc, stroke).unwrap().marks[0];
                let held = mark.list(start)?;
                Some(held.iter().map(|object| object.size).collect())
            })
            .collect()
    };
    let gaps = ops::add_mark_objects(&mut doc, &marked, ObjectList::Mark, MarkShape::Gap);
    assert_eq!(gaps, Ok(2));
    let circles = ops::add_mark_objects(&mut doc, &marked, start, MarkShape::Circle);
    assert_eq!(circles, Ok(2));
    assert_eq!(doc.undo_labels().count(), steps + 3);
    assert_eq!(ends(&doc), [Some(vec![2.0]), Some(vec![4.0])]);
    round_trip(&mut doc);
    let place = ObjectPlace::new(start, 0);
    assert_eq!(ops::remove_mark_objects(&mut doc, &marked, place), Ok(2));
    assert_eq!(ends(&doc), [Some(Vec::new()), Some(Vec::new())]);
    // None left there, nor an end to an object that is no gap: no step.
    assert_eq!(ops::remove_mark_objects(&mut doc, &marked, place), Ok(0));
    let circle = ObjectList::GapEnd(0, GapEnd::Start);
    let refused = ops::add_mark_objects(&mut doc, &marked, circle, MarkShape::Circle);
    assert_eq!(refused, Ok(0));
    assert_eq!(doc.undo_labels().count(), steps + 4);
    for _ in 0..3 {
        assert!(doc.undo());
    }
    assert_eq!(ends(&doc), [None, None]);
    // The width those lengths and shares count on is each stroke's own.
    assert_eq!(ops::stroke_width(&doc, strokes[1]), Some(4.0));
    assert_eq!(ops::stroke_width(&doc, stack), None);
    // Removed at a place, from each mark: one step; the marks left without objects count in
    // shares of their own stroke's width again, and have no unit to convert.
    let own = |index: usize| ObjectPlace::new(ObjectList::Mark, index);
    for index in [1, 0] {
        assert_eq!(
            ops::remove_mark_objects(&mut doc, &marked, own(index)),
            Ok(2)
        );
    }
    assert_eq!(doc.undo_labels().count(), steps + 3);
    assert_eq!(held(&doc), [(50.0, 0.0, true), (50.0, 0.0, true)]);
    assert_eq!(ops::remove_mark_objects(&mut doc, &marked, own(0)), Ok(0));
    assert_eq!(ops::count_marks_in(&mut doc, &marked, false), Ok(0));
    assert_eq!(doc.undo_labels().count(), steps + 3);
}

#[test]
fn marks_are_added_together_in_one_step_after_the_others() {
    use koebi_doc::session::{DefaultStroke, MarkRef, NewMark};

    let mut doc = Document::new();
    let stack = page(&mut doc);
    let square =
        ops::add_shape(&mut doc, stack, Shape::Rectangle(Vector::new(20.0, 20.0))).unwrap();
    let stroke = Some(DefaultStroke {
        color: koebi_core::LinearRgba::new(0.0, 0.0, 0.0, 1.0),
        width: 2.0,
    });
    ops::set_stroke(&mut doc, square, stroke).unwrap();
    let top = ops::mark_strokes(&doc, square).last().unwrap();
    ops::add_mark(&mut doc, top, NewMark::tick(0, 0.1)).unwrap();
    let steps = doc.undo_labels().count();
    // Two at once: after the first, in order, one step.
    let added = ops::add_marks(
        &mut doc,
        top,
        [NewMark::tick(0, 0.7), NewMark::tick(0, 0.4)],
    )
    .unwrap();
    let mark = |index| MarkRef { stroke: top, index };
    assert_eq!(added, [mark(1), mark(2)]);
    let shares = |doc: &Document| -> Vec<f64> {
        let marks = &ops::stroke_settings(doc, top).unwrap().marks;
        marks.iter().map(|mark| mark.at).collect()
    };
    assert_eq!(shares(&doc), [0.1, 0.7, 0.4]);
    assert_eq!(doc.undo_labels().count(), steps + 1);
    round_trip(&mut doc);
    assert!(doc.undo());
    assert_eq!(shares(&doc), [0.1]);
    assert!(doc.redo());
    // None: no step; on what is no stroke, an error.
    assert_eq!(ops::add_marks(&mut doc, top, []).unwrap(), []);
    assert_eq!(doc.undo_labels().count(), steps + 1);
    assert!(ops::add_marks(&mut doc, square, [NewMark::tick(0, 0.5)]).is_err());
}

/// The Outliner's eye: one step each way, none when it shows already.
#[test]
fn an_object_is_shown_and_hidden_by_its_visible_input_one_step_each() {
    let mut doc = Document::new();
    let stack = page(&mut doc);
    let shape = ops::add_shape(&mut doc, stack, Shape::Rectangle(Vector::new(2.0, 2.0))).unwrap();
    let shown = ops::Visibility {
        visible: true,
        linked: false,
    };
    assert_eq!(ops::visibility(&doc, shape), Some(shown));
    let steps = doc.undo_labels().count();
    ops::set_visible(&mut doc, shape, true).unwrap();
    assert_eq!(doc.undo_labels().count(), steps);
    ops::set_visible(&mut doc, shape, false).unwrap();
    assert_eq!(doc.undo_labels().last(), Some("Hide"));
    assert!(!ops::selectable(&doc, shape));
    assert_eq!(ops::visibility(&doc, shape).map(|v| v.visible), Some(false));
    ops::set_visible(&mut doc, shape, true).unwrap();
    assert_eq!(doc.undo_labels().last(), Some("Show"));
    assert_eq!(doc.undo_labels().count(), steps + 2);
    // What is not an object has no eye.
    assert_eq!(ops::visibility(&doc, stack), None);
    assert!(ops::set_visible(&mut doc, stack, false).is_err());
}

/// The Properties editor's opacity (#380): the object's own, apart from its entry in its
/// stack; clamped, one step, none when it holds that already, refused when a link drives it.
#[test]
fn an_object_s_own_opacity_is_one_step_apart_from_its_entry_s() {
    let mut doc = Document::new();
    let stack = page(&mut doc);
    let shape = ops::add_shape(&mut doc, stack, Shape::Rectangle(Vector::new(2.0, 2.0))).unwrap();
    let opaque = ops::Opacity {
        value: 1.0,
        linked: false,
    };
    assert_eq!(ops::opacity(&doc, shape), Some(opaque));
    let steps = doc.undo_labels().count();
    ops::set_opacity(&mut doc, shape, 1.0).unwrap();
    assert_eq!(doc.undo_labels().count(), steps);
    ops::set_opacity(&mut doc, shape, 1.5).unwrap();
    assert_eq!(doc.undo_labels().count(), steps);
    // No number is no opacity.
    assert_eq!(
        ops::set_opacity(&mut doc, shape, f64::NAN),
        Err(OpError::Degenerate)
    );
    assert_eq!(ops::opacity(&doc, shape), Some(opaque));
    ops::set_opacity(&mut doc, shape, 0.25).unwrap();
    assert_eq!(doc.undo_labels().last(), Some("Opacity"));
    assert_eq!(ops::opacity(&doc, shape).map(|o| o.value), Some(0.25));
    // Its entry's opacity is another.
    assert_eq!(ops::entry_of(&doc, shape).map(|e| e.opacity), Some(1.0));
    round_trip(&mut doc);
    assert!(doc.undo());
    assert_eq!(ops::opacity(&doc, shape), Some(opaque));
    // Driven by a link: what shows is the link's.
    let value = doc.add_node(koebi_doc::kinds::float::KIND).unwrap();
    doc.link(
        SocketRef::new(value, 0),
        SocketRef::new(shape, o::OPACITY.index()),
    )
    .unwrap();
    assert_eq!(ops::opacity(&doc, shape).map(|o| o.linked), Some(true));
    assert_eq!(ops::opacity(&doc, shape).map(|o| o.value), Some(0.0));
    assert_eq!(ops::set_opacity(&mut doc, shape, 0.5), Err(OpError::Driven));
    // What is not an object has no opacity.
    assert_eq!(ops::opacity(&doc, stack), None);
    assert!(ops::set_opacity(&mut doc, stack, 0.5).is_err());
}
