//! What Geometry Info measures of a geometry, which places objects where the editors' static
//! reader finds them, and closes cycles as a link does.

use koebi_doc::eval::{Evaluator, Inspection};
use koebi_doc::kinds::{
    geometry_info, group_object, math, object_to_geometry, path_object, rectangle, stroke,
};
use koebi_doc::ops::{self, OpError, Shape};
use koebi_doc::{
    Document, Invalid, KindRef, LinkStatus, NodeId, ObjectPaints, ObjectSpace, SocketRef,
    SocketValue, Value, transforms,
};
use koebi_geom::{Affine, FillRule, Path, Point, Rect, Vector};

use super::regions::{
    area, bounds, choose, count, line_through, link, measured, near, number, region_of, set, spans,
    stroked, value, vector,
};
use super::{output, refer, source};

#[test]
fn geometry_info_measures_a_geometry_and_zero_of_none() {
    let (mut doc, page) = ops::new_document().expect("a document");
    let shape = doc.add_node(rectangle::KIND).expect("a rectangle");
    let size = Value::Vector(Vector::new(6.0, 2.0));
    set(&mut doc, shape, rectangle::SIZE.index(), size);
    let info = measured(&mut doc, shape, 0);
    let mut evaluator = Evaluator::new();
    spans(bounds(&mut evaluator, &doc, info), (-3.0, -1.0), (3.0, 1.0));
    let size = vector(&mut evaluator, &doc, info, geometry_info::SIZE.index());
    assert_eq!(size, Vector::new(6.0, 2.0));
    let center = vector(&mut evaluator, &doc, info, geometry_info::CENTER.index());
    assert_eq!(center, Vector::ZERO);
    near(
        number(&mut evaluator, &doc, info, geometry_info::LENGTH.index()),
        16.0,
    );
    near(area(&mut evaluator, &doc, info), 12.0);
    let [points, subpaths] =
        [geometry_info::POINTS, geometry_info::SUBPATHS].map(koebi_doc::Out::index);
    assert_eq!(count(&mut evaluator, &doc, info, points), 4);
    assert_eq!(count(&mut evaluator, &doc, info, subpaths), 1);
    // The rule matters to the area alone: the rest stays as measured.
    evaluator.reset_stats();
    choose(
        &mut doc,
        info,
        geometry_info::RULE.index(),
        FillRule::EvenOdd,
    );
    near(
        number(&mut evaluator, &doc, info, geometry_info::LENGTH.index()),
        16.0,
    );
    // An open path: both its ends count.
    let bent = line_through(&[(10.0, 0.0), (13.0, 0.0), (13.0, 4.0)]);
    let bent = ops::add_shape(&mut doc, page.stack, Shape::Path(bent)).expect("a path");
    let data = source(&doc, bent, path_object::GEOMETRY.index());
    let of_open = measured(&mut doc, data, 0);
    assert_eq!(count(&mut evaluator, &doc, of_open, points), 3);
    near(
        number(&mut evaluator, &doc, of_open, geometry_info::LENGTH.index()),
        7.0,
    );
    near(area(&mut evaluator, &doc, of_open), 6.0);
    // Two rings one in the other: the rule says whether the inner one is a hole.
    let mut rings = Path::rectangle(Rect::new(Point::ORIGIN, Point::new(4.0, 4.0)));
    let inner = Path::rectangle(Rect::new(Point::new(1.0, 1.0), Point::new(3.0, 3.0)));
    rings.subpaths.extend(inner.subpaths);
    let rings = ops::add_shape(&mut doc, page.stack, Shape::Path(rings)).expect("rings");
    let data = source(&doc, rings, path_object::GEOMETRY.index());
    let of_rings = measured(&mut doc, data, 0);
    for (rule, filled) in [(FillRule::NonZero, 16.0), (FillRule::EvenOdd, 12.0)] {
        choose(&mut doc, of_rings, geometry_info::RULE.index(), rule);
        near(area(&mut evaluator, &doc, of_rings), filled);
    }
    // Of nothing, nothing but zeros.
    let empty = doc.add_node(geometry_info::KIND).expect("a Geometry Info");
    for output in geometry_info::KIND.outputs {
        let of_none = self::output(&mut evaluator, &doc, empty, output.index);
        assert!(
            matches!(
                of_none,
                Inspection::Value(Value::Float(0.0) | Value::Int(0) | Value::Vector(Vector::ZERO))
            ),
            "{}: {of_none:?}",
            output.name
        );
    }
}

/// A square a Geometry Info places: at the right of the region of the strokes of the square of
/// [`stroked`], whose stroke is `line`, half as far through a Math node.
fn placed_by_a_measure() -> (Document, NodeId, NodeId, NodeId) {
    let (mut doc, stack, object, line) = stroked();
    let world = ObjectSpace::World;
    let (_, info) = region_of(&mut doc, object, ObjectPaints::Strokes, world);
    let small = Shape::Rectangle(Vector::new(1.0, 1.0));
    let follower = ops::add_shape(&mut doc, stack, small).expect("a follower");
    let location = (follower, path_object::LOCATION.index());
    link(&mut doc, (info, geometry_info::MAX.index()), location);
    // Turned by the area over a thousand, through a Math node: 0.08.
    let math = doc.add_node(math::KIND).expect("a Math node");
    choose(
        &mut doc,
        math,
        math::OPERATION.index(),
        koebi_doc::MathOp::Divide,
    );
    set(&mut doc, math, math::B.index(), Value::Float(1000.0));
    let area = (info, geometry_info::AREA.index());
    link(&mut doc, area, (math, math::A.index()));
    let rotation = (follower, path_object::ROTATION.index());
    link(&mut doc, (math, math::VALUE.index()), rotation);
    (doc, object, line, follower)
}

#[test]
fn an_object_placed_by_a_measure_is_read_where_it_is_drawn() {
    let (mut doc, object, line, follower) = placed_by_a_measure();
    let mut evaluator = Evaluator::new();
    let agree = |evaluator: &mut Evaluator, doc: &Document, at: Vector, turn: f64| {
        let world = path_object::WORLD.index();
        let drawn = Affine::from_value(&value(evaluator, doc, follower, world));
        let drawn = drawn.expect("a transform");
        let read = transforms::world(doc.graph(), follower);
        assert!(
            transforms::close(read, drawn, 1e-9),
            "{read:?} for {drawn:?}"
        );
        let local = transforms::local(doc.graph(), follower).expect("an object");
        assert!((local.location - at).length() < 1e-6, "{local:?}");
        assert!((local.rotation - turn).abs() < 1e-9, "{local:?}");
    };
    agree(&mut evaluator, &doc, Vector::new(6.0, 6.0), 0.08);
    // As what it measures changes: the stroke, then the object's place.
    set(&mut doc, line, stroke::WIDTH.index(), Value::Float(4.0));
    agree(&mut evaluator, &doc, Vector::new(7.0, 7.0), 0.16);
    ops::set_location(&mut doc, object, Vector::new(30.0, 0.0)).expect("moved");
    agree(&mut evaluator, &doc, Vector::new(37.0, 7.0), 0.16);
    assert!(doc.undo());
    agree(&mut evaluator, &doc, Vector::new(7.0, 7.0), 0.16);
    // A copy of the document reads its own.
    let copy = doc.clone();
    ops::set_location(&mut doc, object, Vector::new(-30.0, 0.0)).expect("moved");
    agree(&mut evaluator, &doc, Vector::new(-23.0, 7.0), 0.16);
    agree(&mut Evaluator::new(), &copy, Vector::new(7.0, 7.0), 0.16);
    // Through a node group's use, as outside it.
    let input = SocketRef::new(follower, path_object::LOCATION.index());
    let info = source(&doc, follower, path_object::LOCATION.index());
    let read = transforms::input_value(doc.graph(), input);
    ops::group_nodes(&mut doc, &[], &[info], "Corner").expect("grouped");
    assert_eq!(transforms::input_value(doc.graph(), input), read);
    // The graph of a node group read alone does not know what enters it: nothing measured.
    let turned = SocketRef::new(follower, path_object::ROTATION.index());
    let read_turn = transforms::input_value(doc.graph(), turned);
    let halved = source(&doc, follower, turned.index);
    let measuring = source(&doc, halved, math::A.index());
    let user = ops::group_nodes(&mut doc, &[], &[measuring, halved], "Turn").expect("grouped");
    assert_eq!(transforms::input_value(doc.graph(), turned), read_turn);
    let Some(KindRef::Group { group, .. }) = doc.graph().node(user).map(koebi_doc::Node::kind)
    else {
        unreachable!("a use of the group");
    };
    let inside = &doc.graph().group(*group).expect("the group").graph;
    let halving = (inside.nodes())
        .find(|node| node.kind().id() == math::KIND.id)
        .expect("the Math node");
    let measure = SocketRef::new(halving.id(), math::A.index());
    assert_eq!(transforms::input_value(inside, measure), None);
    // The link removed, the object keeps the place it was shown at.
    ops::unlink_input(&mut doc, follower, input.index).expect("unlinked");
    assert_eq!(transforms::input_value(doc.graph(), input), read);
}

#[test]
fn a_hidden_group_is_measured_with_the_members_it_gains_and_loses() {
    // Hidden, it draws nothing: what it holds coming or going changes no layer that is read.
    type Hide = fn(&mut Document, NodeId) -> NodeId;
    let hides: [(&str, Hide); 3] = [
        ("itself", |doc, group| {
            ops::set_visible(doc, group, false).expect("hidden");
            group
        }),
        ("by its collection", |doc, group| {
            let collection = ops::add_collection(doc, "Aside", None).expect("a collection");
            ops::move_to_collection(doc, group, Some(collection)).expect("moved");
            ops::set_collection_visible(doc, collection, false).expect("hidden");
            group
        }),
        ("seen through a hidden instance", |doc, group| {
            let shift = Vector::new(0.0, 50.0);
            let copies = ops::duplicate_linked(doc, &[group], shift).expect("an instance");
            ops::set_visible(doc, copies[0].copy, false).expect("hidden");
            copies[0].copy
        }),
    ];
    for (how, hide) in hides {
        let (mut doc, stack, object, _) = stroked();
        let group = ops::group(&mut doc, &[object]).expect("a group");
        let measured = hide(&mut doc, group);
        let (_, info) = region_of(&mut doc, measured, ObjectPaints::All, ObjectSpace::World);
        let small = Shape::Rectangle(Vector::new(1.0, 1.0));
        let follower = ops::add_shape(&mut doc, stack, small).expect("a follower");
        let location = (follower, path_object::LOCATION.index());
        link(&mut doc, (info, geometry_info::SIZE.index()), location);
        let mut evaluator = Evaluator::new();
        let mut lies = |doc: &Document, wide: f64, when: &str| {
            let drawn = vector(&mut evaluator, doc, info, geometry_info::SIZE.index());
            assert!((drawn.x - wide).abs() < 1e-6, "{how}, {when}: {drawn:?}");
            let read = transforms::local(doc.graph(), follower).expect("an object");
            assert!(
                (read.location - drawn).length() < 1e-6,
                "{how}, {when}: {read:?}"
            );
        };
        lies(&doc, 12.0, "one member");
        let inside = ops::stack_in(&doc, group).expect("its stack");
        let square = Shape::Rectangle(Vector::new(4.0, 4.0));
        let added = ops::add_shape(&mut doc, inside, square).expect("another member");
        lies(&doc, 12.0, "another inside the first");
        ops::set_location(&mut doc, added, Vector::new(20.0, 0.0)).expect("moved");
        lies(&doc, 28.0, "the other moved");
        ops::delete(&mut doc, added).expect("deleted");
        lies(&doc, 12.0, "the other gone");
        assert!(doc.undo());
        lies(&doc, 28.0, "the other back");
    }
}

#[test]
fn a_group_placed_by_a_measure_of_its_member_closes_a_cycle() {
    let (mut doc, _, object, _) = stroked();
    let group = ops::group(&mut doc, &[object]).expect("a group");
    let location = (group, group_object::LOCATION.index());
    // By a link from the member itself, without a reference: its geometry in the world.
    let info = measured(&mut doc, object, path_object::WORLD_GEOMETRY.index());
    let closing = link(&mut doc, (info, geometry_info::MAX.index()), location);
    let cycle = Some(LinkStatus::Invalid(Invalid::Cycle));
    assert_eq!(doc.graph().status(closing), cycle);
    let mut evaluator = Evaluator::new();
    let drawn = evaluator.bounds(&doc, group).expect("drawn");
    spans(drawn, (-6.0, -6.0), (6.0, 6.0));
    // By a reference to it: refused.
    let region = doc.add_node(object_to_geometry::KIND).expect("a region");
    let of_region = measured(&mut doc, region, object_to_geometry::RESULT.index());
    link(&mut doc, (of_region, geometry_info::MAX.index()), location);
    let input = object_to_geometry::OBJECT.index();
    for referred in [object, group] {
        assert_eq!(
            refer(&mut doc, region, input, Some(referred)),
            Err(OpError::Cycle)
        );
    }
    // In its own space, its geometry does not move with the group: the link is valid.
    let own = measured(&mut doc, object, path_object::LOCAL_GEOMETRY.index());
    let placing = link(&mut doc, (own, geometry_info::MAX.index()), location);
    let status = doc.graph().status(placing);
    assert!(matches!(status, Some(LinkStatus::Valid(_))), "{status:?}");
    let drawn = evaluator.bounds(&doc, group).expect("drawn");
    spans(drawn, (-1.0, -1.0), (11.0, 11.0));
}

#[test]
fn references_are_objects_alone() {
    // What Object to Geometry holds is a reference, as Object Info's: it goes with its object.
    let (mut doc, _, object, _) = stroked();
    let (region, _) = region_of(&mut doc, object, ObjectPaints::Strokes, ObjectSpace::Local);
    let input = SocketRef::new(region, object_to_geometry::OBJECT.index());
    assert_eq!(doc.graph().reference(input), Some(object));
    ops::delete(&mut doc, object).expect("deleted");
    let held = doc.graph().node(region).and_then(|node| node.input(0));
    assert_eq!(held, Some(&Value::Object(None)));
    assert!(doc.undo());
    assert_eq!(doc.graph().reference(input), Some(object));
}
