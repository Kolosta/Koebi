//! Copies of objects: duplicated whole or linked, in stacks, groups and parents, and pasted
//! where they were copied, on another page, in another document.

use koebi_core::LinearRgba;
use koebi_doc::eval::{Evaluator, Step};
use koebi_doc::kinds::{color, fill, instance_object, path_object as o};
use koebi_doc::ops::{self, COPY_STEP, ObjectCopy, Shape};
use koebi_doc::transforms::{self, close};
use koebi_doc::{BlendMode, Document, KindRef, NodeId, Session, SocketRef, Value};
use koebi_geom::{Affine, Vector};

const SHIFT: Vector = Vector::new(30.0, -4.0);

/// A square `size` wide in `stack`, its center at (`x`, `y`).
fn square(doc: &mut Document, stack: NodeId, size: f64, (x, y): (f64, f64)) -> NodeId {
    let object =
        ops::add_shape(doc, stack, Shape::Rectangle(Vector::new(size, size))).expect("a square");
    set(doc, object, o::LOCATION.index(), Vector::new(x, y));
    object
}

fn set(doc: &mut Document, node: NodeId, index: usize, value: impl Into<Set>) {
    ops::set_property(doc, node, index, value.into().0).expect("an input of the node");
}

/// A value to set.
struct Set(Value);

impl From<Vector> for Set {
    fn from(value: Vector) -> Self {
        Self(Value::Vector(value))
    }
}

impl From<f64> for Set {
    fn from(value: f64) -> Self {
        Self(Value::Float(value))
    }
}

impl From<LinearRgba> for Set {
    fn from(value: LinearRgba) -> Self {
        Self(Value::Color(value))
    }
}

/// The first fill of `object`.
fn fill_of(doc: &Document, object: NodeId) -> NodeId {
    let graph = doc.graph();
    let paints = graph.links_into(SocketRef::new(object, o::PAINTS.index()));
    graph.link_of(paints[0]).expect("a fill's paint").from.node
}

/// What page `index` shows, from the bottom: the object, its middle and width in thousandths,
/// its color.
fn shown(doc: &Document, index: usize) -> Vec<(Option<NodeId>, [i64; 3], LinearRgba)> {
    let mut evaluator = Evaluator::new();
    let program = &evaluator.programs(doc)[index];
    let mut shown = Vec::new();
    for step in program.steps() {
        if let Step::Draw(draw) = step {
            let bounds = draw.outline.bounds();
            let middle = bounds.center();
            #[allow(clippy::cast_possible_truncation, reason = "a small page")]
            let place =
                [middle.x, middle.y, bounds.width()].map(|value| (value * 1000.0).round() as i64);
            shown.push((draw.object, place, draw.color));
        }
    }
    shown
}

/// `shown` without the objects.
fn looks(shown: &[(Option<NodeId>, [i64; 3], LinearRgba)]) -> Vec<([i64; 3], LinearRgba)> {
    shown
        .iter()
        .map(|&(_, place, color)| (place, color))
        .collect()
}

/// The objects of `stack`, bottom first.
fn objects_of(doc: &Document, stack: NodeId) -> Vec<NodeId> {
    let graph = doc.graph();
    graph
        .links_into(SocketRef::new(stack, 0))
        .iter()
        .map(|&link| {
            graph
                .link_of(link)
                .expect("an entry of the stack")
                .from
                .node
        })
        .collect()
}

#[track_caller]
fn assert_moved(doc: &Document, copy: ObjectCopy, shift: Vector) {
    let graph = doc.graph();
    let expected = Affine::translate(shift) * transforms::world(graph, copy.of);
    let world = transforms::world(graph, copy.copy);
    assert!(close(world, expected, 1e-9), "{world:?} != {expected:?}");
}

/// Undoing then redoing the last step gives the document it made.
#[track_caller]
fn round_trip(doc: &mut Document, before: &Document) {
    let after = doc.clone();
    assert!(doc.undo());
    assert_eq!(doc.content(), before.content());
    assert!(doc.redo());
    assert_eq!(doc.content(), after.content());
}

/// A page with, from the bottom: a square turned and shrunk, named `up`; `down`, its child;
/// a group turned, of a square and of a group of another, whose innermost is `up`'s child too.
struct Scene {
    doc: Document,
    stack: NodeId,
    up: NodeId,
    down: NodeId,
    outer: NodeId,
    inner: NodeId,
    deep: NodeId,
}

fn scene() -> Scene {
    let mut doc = Document::new();
    let stack = ops::add_page(&mut doc).expect("a page").stack;
    let up = square(&mut doc, stack, 10.0, (40.0, 40.0));
    set(&mut doc, up, o::ROTATION.index(), 0.5);
    set(&mut doc, up, o::SCALE.index(), Vector::new(0.5, 0.5));
    let down = square(&mut doc, stack, 6.0, (60.0, 40.0));
    ops::parent(&mut doc, down, up).expect("a parent");
    set(&mut doc, up, o::ROTATION.index(), 0.9);
    let deep = square(&mut doc, stack, 4.0, (80.0, 90.0));
    let inner = ops::group(&mut doc, &[deep]).expect("a group");
    let beside = square(&mut doc, stack, 5.0, (95.0, 90.0));
    let outer = ops::group(&mut doc, &[beside, inner]).expect("a group");
    set(&mut doc, outer, 2, 0.3);
    ops::parent(&mut doc, deep, up).expect("a parent");
    Scene {
        doc,
        stack,
        up,
        down,
        outer,
        inner,
        deep,
    }
}

#[test]
fn duplicates_enter_above_their_originals_with_all_they_hold() {
    let Scene {
        mut doc,
        stack,
        up,
        down,
        outer,
        inner,
        deep,
    } = scene();
    let before = doc.clone();
    let seen = looks(&shown(&doc, 0));
    // In any order, a member beside its group: it comes with it.
    let copies = ops::duplicate(&mut doc, &[outer, deep, down, up], SHIFT).unwrap();
    round_trip(&mut doc, &before);
    assert_eq!(doc.undo_labels().last(), Some("Duplicate"));
    let of: Vec<NodeId> = copies.iter().map(|copy| copy.of).collect();
    assert_eq!(of, [up, down, outer]);
    for &copy in &copies {
        assert_moved(&doc, copy, SHIFT);
    }
    let [up2, down2, outer2] = [0, 1, 2].map(|index: usize| copies[index].copy);
    assert_eq!(
        objects_of(&doc, stack),
        [up, up2, down, down2, outer, outer2]
    );
    // The child follows the copy of its parent, and so does the innermost of the group.
    let graph = doc.graph();
    assert_eq!(transforms::parent(graph, down2), Some(up2));
    assert_eq!(transforms::children(graph, up), [down, deep]);
    let deep2 = transforms::children(graph, up2)[1];
    let inner2 = transforms::group_of(graph, deep2).unwrap();
    assert_ne!(inner2, inner);
    assert_eq!(transforms::group_of(graph, inner2), Some(outer2));
    // Everything shows twice, the copies moved as one.
    let twice = looks(&shown(&doc, 0));
    let moved =
        |&([x, y, width], color): &([i64; 3], LinearRgba)| ([x + 30_000, y - 4_000, width], color);
    let mut expected: Vec<_> = seen.iter().copied().chain(seen.iter().map(moved)).collect();
    let order = |looks: &mut Vec<([i64; 3], LinearRgba)>| looks.sort_by_key(|look| look.0);
    let mut twice = twice;
    order(&mut twice);
    order(&mut expected);
    assert_eq!(twice, expected);
    // Its paints are its own.
    let red = LinearRgba::new(1.0, 0.0, 0.0, 1.0);
    let paint = fill_of(&doc, up2);
    set(&mut doc, paint, fill::COLOR.index(), red);
    let reds = shown(&doc, 0).iter().filter(|look| look.2 == red).count();
    assert_eq!(reds, 1);
}

#[test]
fn duplicates_take_what_was_left_out_where_it_is() {
    let Scene {
        mut doc, up, down, ..
    } = scene();
    // A color that drives the child's fill, in a collection.
    let paint = fill_of(&doc, down);
    let shared = doc.add_node(color::KIND).unwrap();
    doc.link(
        SocketRef::new(shared, 0),
        SocketRef::new(paint, fill::COLOR.index()),
    )
    .unwrap();
    let collection = ops::add_collection(&mut doc, "Small", None).unwrap();
    ops::link_to_collection(&mut doc, collection, down).unwrap();
    ops::set_blend(&mut doc, down, BlendMode::Multiply).unwrap();
    let copy = ops::duplicate(&mut doc, &[down], SHIFT).unwrap()[0];
    // Moved in the world, through the parent's turn and scale: both children of the same.
    assert_moved(&doc, copy, SHIFT);
    assert_eq!(transforms::parent(doc.graph(), copy.copy), Some(up));
    assert!(doc.collections().of(copy.copy).any(|c| c.id == collection));
    let green = LinearRgba::new(0.0, 1.0, 0.0, 1.0);
    set(&mut doc, shared, color::COLOR.index(), green);
    let greens = shown(&doc, 0).iter().filter(|look| look.2 == green).count();
    assert_eq!(greens, 2);
    // Composited as its original.
    let graph = doc.graph();
    let entry = graph
        .links_from(SocketRef::new(copy.copy, 0))
        .next()
        .unwrap();
    assert_eq!(
        graph.merge_entry(entry.id).unwrap().blend,
        BlendMode::Multiply
    );
}

#[test]
fn linked_duplicates_show_what_becomes_of_their_originals() {
    let Scene {
        mut doc,
        up,
        down,
        outer,
        ..
    } = scene();
    let before = doc.clone();
    let copies = ops::duplicate_linked(&mut doc, &[up, down, outer], SHIFT).unwrap();
    round_trip(&mut doc, &before);
    for &copy in &copies {
        assert_moved(&doc, copy, SHIFT);
    }
    let [up2, down2, outer2] = [0, 1, 2].map(|index: usize| copies[index].copy);
    assert_eq!(transforms::parent(doc.graph(), down2), Some(up2));
    // A group of linked copies, its place its own.
    let kind = |doc: &Document, object| doc.graph().node(object).unwrap().kind().clone();
    assert_eq!(kind(&doc, outer2), kind(&doc, outer));
    let instance = KindRef::Static(instance_object::KIND);
    assert_eq!(kind(&doc, up2), instance);
    let green = LinearRgba::new(0.0, 1.0, 0.0, 1.0);
    let paint = fill_of(&doc, up);
    set(&mut doc, paint, fill::COLOR.index(), green);
    let greens: Vec<_> = shown(&doc, 0)
        .iter()
        .filter(|look| look.2 == green)
        .map(|look| look.0)
        .collect();
    assert_eq!(greens, [Some(up), Some(up2)]);
    // An instance alone gives another of the same source, whole or linked; with its source,
    // one of the copy.
    for again in [ops::duplicate, ops::duplicate_linked] {
        let copy = again(&mut doc, &[up2], SHIFT).unwrap()[0];
        assert_eq!(kind(&doc, copy.copy), instance);
        let greens = shown(&doc, 0).iter().filter(|look| look.2 == green).count();
        assert_eq!(greens, 3);
        assert!(doc.undo());
    }
    let pair = ops::duplicate(&mut doc, &[up, up2], SHIFT).unwrap();
    let paint = fill_of(&doc, pair[0].copy);
    let red = LinearRgba::new(1.0, 0.0, 0.0, 1.0);
    set(&mut doc, paint, fill::COLOR.index(), red);
    let reds: Vec<_> = shown(&doc, 0)
        .iter()
        .filter(|look| look.2 == red)
        .map(|look| look.0)
        .collect();
    assert_eq!(reds, [Some(pair[0].copy), Some(pair[1].copy)]);
}

#[test]
fn what_is_no_object_is_not_copied() {
    let Scene { mut doc, stack, .. } = scene();
    let before = doc.clone();
    assert!(ops::duplicate(&mut doc, &[stack], SHIFT).is_err());
    assert!(ops::copy_objects(&doc, &[stack]).is_err());
    assert_eq!(ops::duplicate(&mut doc, &[], SHIFT).unwrap(), []);
    assert_eq!(ops::copy_objects(&doc, &[]).unwrap(), None);
    assert_eq!(doc.content(), before.content());
}

/// Copies `objects` of `session`.
fn copy(session: &mut Session, objects: &[NodeId]) {
    let copied = ops::copy_objects(session.document(), objects)
        .expect("copies")
        .expect("an object");
    session.clipboard_mut().copy_objects(copied);
}

#[test]
fn a_paste_lies_a_step_past_each_copy_there_is() {
    let Scene {
        doc,
        stack,
        up,
        outer,
        ..
    } = scene();
    let mut session = Session::new(doc);
    let page = ops::active_page(session.document()).unwrap();
    assert_eq!(session.paste_objects(page).unwrap(), []);
    copy(&mut session, &[outer, up]);
    let before = session.document().clone();
    let first = session.paste_objects(page).unwrap();
    for &copy in &first {
        assert_moved(session.document(), copy, COPY_STEP);
    }
    // Above everything, in their own order.
    let objects = objects_of(session.document(), stack);
    assert_eq!(objects[objects.len() - 2..], [first[0].copy, first[1].copy]);
    assert_eq!(first[0].of, up);
    let mut document = session.document().clone();
    round_trip(&mut document, &before);
    assert_eq!(document.undo_labels().last(), Some("Paste"));
    let second = session.paste_objects(page).unwrap();
    assert_moved(session.document(), second[0], COPY_STEP * 2.0);
    // One undone leaves its place.
    assert!(session.undo().unwrap());
    let again = session.paste_objects(page).unwrap();
    assert_moved(session.document(), again[0], COPY_STEP * 2.0);
}

#[test]
fn objects_cut_come_back_where_they_were_without_what_is_gone() {
    let Scene {
        doc,
        up,
        down,
        deep,
        ..
    } = scene();
    let mut session = Session::new(doc);
    let page = ops::active_page(session.document()).unwrap();
    let worlds = |document: &Document| {
        [down, deep].map(|object| transforms::world(document.graph(), object))
    };
    let before = worlds(session.document());
    // A child of an object that goes, and a member of a turned group.
    copy(&mut session, &[down, deep]);
    session
        .run("Cut", |document| {
            for object in [down, deep, up] {
                ops::delete(document, object)?;
            }
            Ok::<_, ops::OpError>(())
        })
        .unwrap();
    let pasted = session.paste_objects(page).unwrap();
    let graph = session.document().graph();
    for (copy, world) in pasted.iter().zip(before) {
        assert_eq!(transforms::above(graph, copy.copy), None);
        assert!(close(transforms::world(graph, copy.copy), world, 1e-9));
    }
    // Their placement is told by their location, rotation and scale.
    let child = pasted[0].copy;
    assert!(close(
        transforms::local(graph, child).unwrap().to_affine(),
        before[0],
        1e-9
    ));
}

#[test]
fn a_paste_on_another_page_lies_where_it_did_on_its_own() {
    let Scene { mut doc, up, .. } = scene();
    let second = ops::add_page(&mut doc).unwrap();
    let mut session = Session::new(doc);
    copy(&mut session, &[up]);
    let pasted = session.paste_objects(second.page).unwrap()[0];
    let document = session.document();
    assert_eq!(objects_of(document, second.stack), [pasted.copy]);
    // Pages lie side by side, 297 wide and 20 apart.
    assert_moved(document, pasted, Vector::new(297.0 + ops::PAGE_GAP, 0.0));
    assert_eq!(looks(&shown(document, 1)).len(), 1);
}

#[test]
fn objects_pasted_in_another_document_bring_what_feeds_them() {
    let Scene {
        mut doc,
        stack,
        up,
        down,
        ..
    } = scene();
    // An instance of a square, and a square filled with another as its motif and a color of a
    // node of its own: neither the source, nor the motif, nor the parent are copied.
    let instance = ops::duplicate_linked(&mut doc, &[up], SHIFT).unwrap()[0].copy;
    let host = square(&mut doc, stack, 50.0, (200.0, 100.0));
    let shared = doc.add_node(color::KIND).unwrap();
    let green = LinearRgba::new(0.0, 1.0, 0.0, 1.0);
    set(&mut doc, shared, color::COLOR.index(), green);
    let paint = fill_of(&doc, host);
    doc.link(
        SocketRef::new(shared, 0),
        SocketRef::new(paint, fill::COLOR.index()),
    )
    .unwrap();
    ops::add_pattern_fill(&mut doc, host, up).unwrap();
    let collection = ops::add_collection(&mut doc, "Small", None).unwrap();
    ops::link_to_collection(&mut doc, collection, host).unwrap();
    let copied = [instance, host, down];
    let mut session = Session::new(doc);
    copy(&mut session, &copied);
    // What they show, and the pattern's motif, drawn where its own space puts it.
    let motif = ([0, 0, 10_000], LinearRgba::new(0.0, 0.0, 0.0, 1.0));
    let of = |document: &Document, objects: &[NodeId]| {
        let mut shown = shown(document, 0);
        shown.retain(|look| {
            look.0.is_some_and(|object| objects.contains(&object)) || (look.1, look.2) == motif
        });
        looks(&shown)
    };
    let seen = of(session.document(), &copied);
    assert_eq!((seen.len(), seen[3]), (4, motif));

    let (document, new) = ops::new_document().unwrap();
    session.replace(document);
    let pasted = session.paste_objects(new.page).unwrap();
    let document = session.document();
    assert_eq!(pasted.len(), 3);
    let copies: Vec<NodeId> = pasted.iter().map(|copy| copy.copy).collect();
    assert_eq!(of(document, &copies), seen);
    assert_eq!(shown(document, 0).len(), seen.len());
    assert_eq!(objects_of(document, new.stack).len(), 3);
    assert_eq!(document.collections().iter().count(), 0);
    // The next one lies a step further, there too.
    let again = session.paste_objects(new.page).unwrap();
    let graph = session.document().graph();
    let expected = Affine::translate(COPY_STEP) * transforms::world(graph, pasted[0].copy);
    assert!(close(
        transforms::world(graph, again[0].copy),
        expected,
        1e-9
    ));
}
