//! Outline to Object and Fill to Object: an object of what another's paints cover, that follows
//! it.

use koebi_core::LinearRgba;
use koebi_doc::eval::Evaluator;
use koebi_doc::kinds::{fill, object_to_geometry, stroke};
use koebi_doc::ops::{self, Apply, Held, OpError, Shape};
use koebi_doc::{
    BlendMode, Document, MergeEntry, NodeId, ObjectPaints, ObjectSpace, SocketEnum, SocketRef,
    StrokeUnits, Value, transforms,
};
use koebi_geom::{Point, Rect, Transform, Vector};

use super::regions::{choose, set, spans, stroked};

const RED: LinearRgba = LinearRgba::new(1.0, 0.0, 0.0, 1.0);

fn convert(doc: &mut Document, object: NodeId, paints: ObjectPaints) -> Result<NodeId, OpError> {
    ops::paints_to_object(doc, &mut Evaluator::new(), object, paints)
}

fn square(doc: &mut Document, stack: NodeId, side: f64) -> NodeId {
    let shape = Shape::Rectangle(Vector::new(side, side));
    ops::add_shape(doc, stack, shape).expect("a square")
}

fn bounds(doc: &Document, object: NodeId) -> Rect {
    Evaluator::new().bounds(doc, object).expect("drawn")
}

#[track_caller]
fn same(a: Rect, b: Rect) {
    spans(a, (b.min.x, b.min.y), (b.max.x, b.max.y));
}

/// The input `index` of the paint of `object`, which has one.
fn painted(doc: &Document, object: NodeId, index: usize) -> Value {
    let paints: Vec<NodeId> = ops::paints(doc, object).collect();
    assert_eq!(paints.len(), 1);
    let node = doc.graph().node(paints[0]).expect("a paint");
    node.input(index).expect("a value").clone()
}

/// The objects entering `stack`, bottom first, each with its entry.
fn entering(doc: &Document, stack: NodeId) -> Vec<(NodeId, MergeEntry)> {
    let graph = doc.graph();
    let layers = SocketRef::new(stack, koebi_doc::kinds::merge::LAYERS.index());
    (graph.links_into(layers).iter())
        .map(|&id| {
            let from = graph.link_of(id).expect("a link").from.node;
            (from, graph.merge_entry(id).expect("an entry"))
        })
        .collect()
}

#[test]
fn an_outline_made_an_object_takes_the_strokes_place_and_look_and_follows_it() {
    let (mut doc, stack, object, line) = stroked();
    let above = square(&mut doc, stack, 1.0);
    let parent = square(&mut doc, stack, 1.0);
    let turned = Transform {
        location: Vector::new(30.0, 5.0),
        rotation: 0.4,
        scale: Vector::new(2.0, 0.5),
    };
    ops::set_transform(&mut doc, parent, turned).expect("turned");
    ops::parent(&mut doc, object, parent).expect("a parent");
    ops::set_transform(&mut doc, object, turned).expect("turned");
    ops::set_opacity(&mut doc, object, 0.25).expect("faded");
    set(&mut doc, line, stroke::COLOR.index(), Value::Color(RED));
    set(&mut doc, line, stroke::OPACITY.index(), Value::Float(0.5));
    choose(&mut doc, line, stroke::BLEND.index(), BlendMode::Multiply);
    let collection = ops::add_collection(&mut doc, "Lines", None).expect("a collection");
    ops::link_to_collection(&mut doc, collection, object).expect("in it");

    let before = doc.clone();
    let added = convert(&mut doc, object, ObjectPaints::Strokes).expect("converted");
    let order: Vec<NodeId> = entering(&doc, stack).iter().map(|entry| entry.0).collect();
    assert_eq!(order, [object, added, above, parent]);
    let [was, is] = [object, added].map(|of| transforms::world(doc.graph(), of));
    assert!(transforms::close(was, is, 1e-9), "{is:?}, not {was:?}");
    assert_eq!(transforms::parent(doc.graph(), added), Some(parent));
    assert_eq!(ops::opacity(&doc, added).expect("an object").value, 0.25);
    assert!(doc.collections().of(added).any(|of| of.id == collection));
    assert_eq!(painted(&doc, added, fill::COLOR.index()), Value::Color(RED));
    assert_eq!(
        painted(&doc, added, fill::OPACITY.index()),
        Value::Float(0.5)
    );
    let blend = Value::Enum(BlendMode::KIND, BlendMode::Multiply.index());
    assert_eq!(painted(&doc, added, fill::BLEND.index()), blend);
    assert_eq!(ops::customization(&doc, added), []);
    assert_eq!(ops::customization(&doc, object), []);

    // Wider, it is too; moved, it leaves the other where it is.
    let narrow = bounds(&doc, added).width();
    set(&mut doc, line, stroke::WIDTH.index(), Value::Float(4.0));
    assert!(bounds(&doc, added).width() > narrow + 0.5);
    same(bounds(&doc, added), bounds(&doc, object));
    ops::set_location(&mut doc, added, Vector::new(500.0, 0.0)).expect("moved");
    assert!(transforms::close(
        transforms::world(doc.graph(), object),
        was,
        1e-9
    ));
    // One step added it all.
    for _ in 0..3 {
        assert!(doc.undo());
    }
    assert!(doc.graph().node(added).is_none());
    assert_eq!(
        Evaluator::new().programs(&doc),
        Evaluator::new().programs(&before)
    );
}

#[test]
fn a_fill_made_an_object_is_what_the_fills_cover_in_the_topmost_ones_color() {
    let (mut doc, stack, object, line) = stroked();
    // Without a fill, or with a stroke in the view's pixels, there is no region.
    let refused = Err(OpError::NothingCovered(object));
    assert_eq!(convert(&mut doc, object, ObjectPaints::Fills), refused);
    choose(&mut doc, line, stroke::UNITS.index(), StrokeUnits::Viewport);
    assert_eq!(convert(&mut doc, object, ObjectPaints::Strokes), refused);
    assert_eq!(entering(&doc, stack).len(), 1);
    // A muted fill shows nothing, nor does a pattern's motif say one color.
    let [low, high, muted] = [(); 3].map(|()| ops::add_fill(&mut doc, object).expect("a fill"));
    set(&mut doc, high, fill::COLOR.index(), Value::Color(RED));
    let green = Value::Color(LinearRgba::new(0.0, 1.0, 0.0, 1.0));
    for other in [low, muted] {
        set(&mut doc, other, fill::COLOR.index(), green.clone());
    }
    ops::set_muted(&mut doc, muted, true).expect("muted");
    let motif = square(&mut doc, stack, 1.0);
    ops::add_pattern_fill(&mut doc, object, motif).expect("a pattern");
    let added = convert(&mut doc, object, ObjectPaints::Fills).expect("converted");
    assert_eq!(painted(&doc, added, fill::COLOR.index()), Value::Color(RED));
    spans(bounds(&doc, added), (-5.0, -5.0), (5.0, 5.0));
}

#[test]
fn a_groups_member_and_a_mask_made_objects_enter_a_stack() {
    let (mut doc, stack, object, _) = stroked();
    let host = square(&mut doc, stack, 40.0);
    let group = ops::group(&mut doc, &[object, host]).expect("a group");
    let moved = Vector::new(7.0, 3.0);
    ops::set_location(&mut doc, group, moved).expect("moved");
    let member = convert(&mut doc, object, ObjectPaints::Strokes).expect("converted");
    assert_eq!(ops::held(&doc, member), Some(Held::Member(group)));
    // The group's own, in its place too.
    let whole = convert(&mut doc, group, ObjectPaints::Strokes).expect("converted");
    assert_eq!(ops::held(&doc, whole), None);
    assert_eq!(bounds(&doc, whole), bounds(&doc, member));
    // A mask lies in no stack: above what it masks, where it lies itself.
    ops::set_location(&mut doc, host, moved).expect("moved");
    ops::use_as_mask(&mut doc, &[object], host).expect("a mask");
    let world = transforms::world(doc.graph(), object);
    let freed = convert(&mut doc, object, ObjectPaints::Strokes).expect("converted");
    assert_eq!(ops::held(&doc, freed), Some(Held::Member(group)));
    let placed = transforms::world(doc.graph(), freed);
    assert!(transforms::close(placed, world, 1e-9));
    // Nor does it change a mask or a clip that a group's member shapes: above what they cut.
    let inner = ops::group(&mut doc, &[freed]).expect("a group");
    ops::use_as_mask(&mut doc, &[inner], host).expect("a mask");
    let apart = convert(&mut doc, freed, ObjectPaints::Fills).expect("converted");
    assert_eq!(ops::held(&doc, apart), Some(Held::Member(group)));
    let pair = [(); 2].map(|()| square(&mut doc, stack, 5.0));
    let clip = ops::group(&mut doc, &pair).expect("a group");
    ops::set_clip_to_first(&mut doc, clip, true).expect("clipping");
    let [out, within] =
        pair.map(|of| convert(&mut doc, of, ObjectPaints::Fills).expect("converted"));
    assert_eq!(ops::held(&doc, out), None);
    assert_eq!(ops::held(&doc, within), Some(Held::Member(clip)));
    // Of no object, or of one flattened, nothing.
    assert_eq!(
        convert(&mut doc, stack, ObjectPaints::Strokes),
        Err(OpError::WrongKind(stack))
    );
    let flat = Transform {
        scale: Vector::ZERO,
        ..Transform::IDENTITY
    };
    ops::set_transform(&mut doc, group, flat).expect("flat");
    let count = doc.graph().nodes().count();
    assert_eq!(
        convert(&mut doc, object, ObjectPaints::Strokes),
        Err(OpError::Degenerate)
    );
    assert_eq!(doc.graph().nodes().count(), count);
}

/// The object made keeps its place: what would move its source's geometry in the space it reads
/// it in is refused.
#[test]
fn an_object_read_in_its_own_space_keeps_its_origin_and_its_scale() {
    let (mut doc, _, object, _) = stroked();
    let doubled = Transform {
        scale: Vector::new(2.0, 2.0),
        ..Transform::IDENTITY
    };
    ops::set_transform(&mut doc, object, doubled).expect("scaled");
    let copies = ops::duplicate_linked(&mut doc, &[object], Vector::ZERO).expect("copied");
    let origin = |doc: &mut Document, of: NodeId| {
        let point = ops::SetOrigin::ToPoint(Point::new(3.0, 0.0));
        ops::set_origin(doc, &mut Evaluator::new(), of, point)
    };
    // Its instance follows its origin, not what reads that instance.
    let mut read = doc.clone();
    origin(&mut doc, object).expect("moved");
    convert(&mut read, copies[0].copy, ObjectPaints::Strokes).expect("converted");
    assert_eq!(origin(&mut read, object), Err(OpError::Shared));

    let (mut doc, _, object, _) = stroked();
    ops::set_transform(&mut doc, object, doubled).expect("scaled");
    let added = convert(&mut doc, object, ObjectPaints::Strokes).expect("converted");
    let lies = bounds(&doc, added);
    let refused = Err(OpError::Shared);
    assert_eq!(
        ops::apply_transform(&mut doc, object, Apply::Scale),
        refused
    );
    assert_eq!(origin(&mut doc, object), refused);
    // The object made is read by none, and in the world's space its source may change its own.
    ops::apply_transform(&mut doc, added, Apply::Scale).expect("applied");
    same(bounds(&doc, added), lies);
    let region = doc.graph().referrers(object).next().expect("read").node;
    choose(
        &mut doc,
        region,
        object_to_geometry::SPACE.index(),
        ObjectSpace::World,
    );
    ops::apply_transform(&mut doc, object, Apply::Scale).expect("applied");
}
