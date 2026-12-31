//! The application asks for the programs every frame, and for objects' places as it draws
//! their marks: when nothing changed, the answers allocate nothing (CLAUDE.md, *Hot paths*;
//! ADR 0026 counts it).

use koebi_doc::eval::Evaluator;
use koebi_doc::kinds::{
    clamp, color, fill, geometry_info, map_range, math, mix, path_object, random_value, transform,
    vector, vector_math,
};
use koebi_doc::ops::{self, Shape};
use koebi_doc::{
    Document, Edit, GroupSocket, Interface, KindRef, Quantity, SocketRef, SocketType, Value,
    transforms,
};
use koebi_geom::{Affine, Vector};

#[global_allocator]
static ALLOCATOR: koebi_testkit::CountingAllocator = koebi_testkit::CountingAllocator;

#[test]
fn programs_asked_for_again_allocate_nothing() {
    let mut doc = Document::new();
    let page = ops::add_page(&mut doc).expect("a page");
    for i in 0..20 {
        let size = Vector::new(1.0 + f64::from(i), 2.0);
        ops::add_shape(&mut doc, page.stack, Shape::Rectangle(size)).expect("a shape");
    }
    let mut evaluator = Evaluator::new();
    let revision = evaluator.programs(&doc)[0].revision();
    let (count, revisions) = koebi_testkit::allocations(|| {
        (0..100)
            .map(|_| evaluator.programs(&doc)[0].revision())
            .fold(0, |sum, seen| sum + u64::from(seen == revision))
    });
    assert_eq!(revisions, 100);
    assert_eq!(count, 0, "asking again allocated {count} times");
    // An edit is evaluated, once; asking again after it allocates nothing either.
    let object = doc
        .graph()
        .nodes()
        .find(|node| node.kind().id() == path_object::KIND.id)
        .map(koebi_doc::Node::id)
        .expect("an object");
    doc.apply(Edit::SetInput {
        node: object,
        index: path_object::LOCATION.index(),
        value: Value::Vector(Vector::new(5.0, 0.0)),
    })
    .expect("a location");
    let edited = evaluator.programs(&doc)[0].revision();
    assert_ne!(edited, revision);
    let (count, ()) = koebi_testkit::allocations(|| {
        for _ in 0..100 {
            assert_eq!(evaluator.programs(&doc)[0].revision(), edited);
        }
    });
    assert_eq!(count, 0, "asking again allocated {count} times");
}

#[test]
fn previews_asked_for_again_allocate_nothing() {
    let mut doc = Document::new();
    let page = ops::add_page(&mut doc).expect("a page");
    let objects: Vec<_> = (0..20)
        .map(|i| {
            let size = Vector::new(1.0 + f64::from(i), 2.0);
            ops::add_shape(&mut doc, page.stack, Shape::Rectangle(size)).expect("a shape")
        })
        .collect();
    let group = ops::group(&mut doc, &objects[..5]).expect("a group");
    ops::set_visible(&mut doc, objects[10], false).expect("an eye");
    let mut evaluator = Evaluator::new();
    evaluator.programs(&doc);
    let asked: Vec<_> = objects.iter().copied().chain([group]).collect();
    let revisions: Vec<_> = asked
        .iter()
        .map(|&object| evaluator.preview(&doc, object).map(|p| p.revision()))
        .collect();
    assert!(revisions.iter().all(Option::is_some));
    // Rows in sight ask for theirs every frame: the same previews, without allocating.
    let (count, same) = koebi_testkit::allocations(|| {
        (0..100).all(|_| {
            evaluator.programs(&doc);
            asked.iter().zip(&revisions).all(|(&object, revision)| {
                evaluator.preview(&doc, object).map(|p| p.revision()) == *revision
            })
        })
    });
    assert!(same);
    assert_eq!(count, 0, "asking again allocated {count} times");
}

#[test]
fn vignettes_asked_for_on_an_unchanged_graph_allocate_nothing() {
    let mut doc = Document::new();
    let page = ops::add_page(&mut doc).expect("a page");
    let square = Shape::Rectangle(Vector::new(20.0, 20.0));
    let object = ops::add_shape(&mut doc, page.stack, square).expect("a shape");
    let motif = Shape::Rectangle(Vector::new(2.0, 2.0));
    let motif = ops::add_shape(&mut doc, page.stack, motif).expect("a motif");
    ops::add_stroke(&mut doc, object).expect("a stroke");
    ops::add_instanced_fill(&mut doc, object).expect("an instanced fill");
    ops::add_pattern_fill(&mut doc, object, motif).expect("a pattern fill");
    let paints: Vec<_> = ops::paints(&doc, object).collect();
    ops::set_muted(&mut doc, paints[1], true).expect("a stroke mutes");
    let mut evaluator = Evaluator::new();
    evaluator.programs(&doc);
    let revisions: Vec<_> = {
        let mut previewer = evaluator.previewer(&doc);
        paints
            .iter()
            .map(|&paint| previewer.vignette(paint).map(|p| p.revision()))
            .collect()
    };
    assert!(revisions.iter().all(Option::is_some));
    // The Properties editor's rails ask for theirs every frame.
    let (count, same) = koebi_testkit::allocations(|| {
        (0..100).all(|_| {
            evaluator.programs(&doc);
            let mut previewer = evaluator.previewer(&doc);
            paints.iter().zip(&revisions).all(|(&paint, revision)| {
                previewer.vignette(paint).map(|p| p.revision()) == *revision
            })
        })
    });
    assert!(same);
    assert_eq!(count, 0, "asking again allocated {count} times");
}

/// Issue #336: an object's parent and world transform took the links' statuses from scratch,
/// a set and a walk per link, at each level of its chain.
#[test]
fn places_asked_for_on_an_unchanged_graph_allocate_nothing() {
    let mut doc = Document::new();
    let page = ops::add_page(&mut doc).expect("a page");
    let square = || Shape::Rectangle(Vector::new(2.0, 2.0));
    let objects: Vec<_> = (0..6_u32)
        .map(|i| {
            let object = ops::add_shape(&mut doc, page.stack, square()).expect("a shape");
            let at = Vector::new(f64::from(i), f64::from(i * i));
            ops::set_location(&mut doc, object, at).expect("a location");
            object
        })
        .collect();
    // A chain of parents, in a group.
    for pair in objects[..4].windows(2) {
        ops::parent(&mut doc, pair[1], pair[0]).expect("a parent");
    }
    let group = ops::group(&mut doc, &objects[4..]).expect("a group");
    ops::parent(&mut doc, group, objects[3]).expect("a parent");
    // The top of the chain in the space a Transform node gives, its location a Vector node's.
    let value = doc.add_node(transform::KIND).expect("a transform");
    let location = doc.add_node(vector::KIND).expect("a vector");
    let at = Value::Vector(Vector::new(3.0, 4.0));
    ops::set_property(&mut doc, location, vector::VALUE.index(), at).expect("a value");
    doc.link(
        SocketRef::new(location, 0),
        SocketRef::new(value, transform::LOCATION.index()),
    )
    .expect("its location");
    doc.link(
        SocketRef::new(value, transform::TRANSFORM.index()),
        SocketRef::new(objects[0], path_object::PARENT.index()),
    )
    .expect("its space");
    // A member's location the same Vector node drives: read through the link.
    doc.link(
        SocketRef::new(location, 0),
        SocketRef::new(objects[2], path_object::LOCATION.index()),
    )
    .expect("its location");
    // Places computing nodes give along the chain: a location from that Vector node twice, a
    // rotation of a Math node whose A a chain of nodes computes.
    let sum = doc.add_node(vector_math::KIND).expect("a vector math node");
    for input in [vector_math::A, vector_math::B] {
        doc.link(
            SocketRef::new(location, 0),
            SocketRef::new(sum, input.index()),
        )
        .expect("an operand");
    }
    doc.link(
        SocketRef::new(sum, vector_math::VECTOR.index()),
        SocketRef::new(objects[1], path_object::LOCATION.index()),
    )
    .expect("its location");
    let turn = doc.add_node(math::KIND).expect("a math node");
    doc.link(
        SocketRef::new(turn, math::VALUE.index()),
        SocketRef::new(objects[3], path_object::ROTATION.index()),
    )
    .expect("its rotation");
    // Its A drawn at random, taken to another range, clamped and mixed.
    let chain = [
        (map_range::KIND, map_range::VALUE.index()),
        (clamp::KIND, clamp::VALUE.index()),
        (mix::float::KIND, mix::float::A.index()),
    ];
    let mut last = doc
        .add_node(random_value::float::KIND)
        .expect("a random value");
    for (kind, input) in chain {
        let node = doc.add_node(kind).expect("a node");
        doc.link(SocketRef::new(last, 0), SocketRef::new(node, input))
            .expect("a link");
        last = node;
    }
    doc.link(
        SocketRef::new(last, mix::float::RESULT.index()),
        SocketRef::new(turn, math::A.index()),
    )
    .expect("its A");
    let graph = doc.graph();
    let deepest = objects[5];
    let first = (
        transforms::parent(graph, objects[3]),
        transforms::world(graph, deepest),
    );
    let (count, places) = koebi_testkit::allocations(|| {
        (0..100)
            .map(|_| {
                (
                    transforms::parent(graph, objects[3]),
                    transforms::world(graph, deepest),
                    transforms::space(graph, deepest),
                )
            })
            .fold(0, |same, (parent, world, space)| {
                same + usize::from((parent, world) == first && space != Affine::IDENTITY)
            })
    });
    assert_eq!(places, 100);
    assert_eq!(count, 0, "asking again allocated {count} times");
}

/// A place measured on a geometry is evaluated by the graph's own reader, once for each change:
/// asked for again, it allocates nothing.
#[test]
fn places_measured_on_a_geometry_asked_for_again_allocate_nothing() {
    let mut doc = Document::new();
    let page = ops::add_page(&mut doc).expect("a page");
    let square = || Shape::Rectangle(Vector::new(2.0, 2.0));
    let [measured, placed] =
        [(); 2].map(|()| ops::add_shape(&mut doc, page.stack, square()).expect("a shape"));
    let info = doc.add_node(geometry_info::KIND).expect("a Geometry Info");
    for (from, to) in [
        (
            SocketRef::new(measured, path_object::WORLD_GEOMETRY.index()),
            SocketRef::new(info, geometry_info::GEOMETRY.index()),
        ),
        (
            SocketRef::new(info, geometry_info::MAX.index()),
            SocketRef::new(placed, path_object::LOCATION.index()),
        ),
    ] {
        doc.link(from, to).expect("a link");
    }
    for x in [5.0, 6.0] {
        ops::set_location(&mut doc, measured, Vector::new(x, 0.0)).expect("a location");
        let world = transforms::world(doc.graph(), placed);
        assert_eq!(world.translation(), Vector::new(x + 1.0, 1.0));
        let (count, same) = koebi_testkit::allocations(|| {
            (0..100).all(|_| transforms::world(doc.graph(), placed) == world)
        });
        assert!(same);
        assert_eq!(count, 0, "asking again allocated {count} times");
    }
}

#[test]
fn reading_the_paints_at_a_place_again_allocates_nothing() {
    let mut doc = Document::new();
    let page = ops::add_page(&mut doc).expect("a page");
    let objects: Vec<_> = (0..20)
        .map(|i| {
            let size = Vector::new(1.0 + f64::from(i), 2.0);
            ops::add_shape(&mut doc, page.stack, Shape::Rectangle(size)).expect("a shape")
        })
        .collect();
    let targets = ops::PaintTargets {
        lead: objects[0],
        objects: &objects,
    };
    let place = ops::PaintPlace {
        family: ops::PaintFamily::Fills,
        rank: 0,
    };
    let color = fill::COLOR.index();
    // As an editor keeps them: a list found once, then read field by field.
    let mut found = Vec::with_capacity(objects.len());
    let read = |found: &mut Vec<_>| {
        found.clear();
        found.extend(ops::paints_at(&doc, &targets, place).map(|(_, paint)| paint));
        ops::input_of(&doc, found, color).map(|shared| shared.is_mixed)
    };
    assert_eq!(read(&mut found), Some(false));
    let (count, mixed) =
        koebi_testkit::allocations(|| (0..100).filter(|_| read(&mut found) == Some(true)).count());
    assert_eq!(mixed, 0);
    assert_eq!(count, 0, "reading again allocated {count} times");
}

/// Uses of node groups evaluate in scopes of their own (ADR 0036): asked for again with nothing
/// changed, programs and previews reach none of them and allocate nothing.
#[test]
fn programs_and_previews_with_group_uses_asked_for_again_allocate_nothing() {
    let mut doc = Document::new();
    let page = ops::add_page(&mut doc).expect("a page");
    // A fill of the color entering it, made inside a group.
    let socket = |name: &str, ty| GroupSocket {
        name: name.into(),
        ty,
        quantity: Quantity::Scalar,
    };
    let interface = Interface {
        inputs: vec![socket("Color", SocketType::Color)],
        outputs: vec![socket("Paint", SocketType::Paint)],
    };
    let group = doc.add_group("Tint", interface).expect("a group");
    let inside = &doc.graph().group(group).expect("the group").graph;
    let end = |is_input: bool| {
        inside
            .nodes()
            .find(|node| match node.kind() {
                KindRef::GroupInput(_) => is_input,
                KindRef::GroupOutput(_) => !is_input,
                _ => false,
            })
            .map(koebi_doc::Node::id)
            .expect("an end")
    };
    let (input, output) = (end(true), end(false));
    let inner = doc
        .add_node_in(&[group], KindRef::Static(fill::KIND))
        .expect("a fill");
    doc.link_in(
        &[group],
        SocketRef::new(input, 0),
        SocketRef::new(inner, fill::COLOR.index()),
    )
    .expect("a link");
    doc.link_in(
        &[group],
        SocketRef::new(inner, fill::PAINT.index()),
        SocketRef::new(output, 0),
    )
    .expect("a link");
    let mut objects = Vec::new();
    for i in 0..10 {
        let size = Vector::new(1.0 + f64::from(i), 2.0);
        let object = ops::add_shape(&mut doc, page.stack, Shape::Rectangle(size)).expect("a shape");
        let paints = SocketRef::new(object, path_object::PAINTS.index());
        let paint = doc.graph().links_into(paints)[0];
        let paint = doc.graph().link_of(paint).expect("a link").from.node;
        doc.apply(Edit::RemoveNode(paint)).expect("removed");
        let source = doc.add_node(color::KIND).expect("a color");
        let user = doc.use_group(group).expect("a use");
        doc.link(SocketRef::new(source, 0), SocketRef::new(user, 0))
            .expect("a link");
        doc.link(SocketRef::new(user, 0), paints).expect("a link");
        objects.push(object);
    }
    let mut evaluator = Evaluator::new();
    let revision = evaluator.programs(&doc)[0].revision();
    let previews: Vec<_> = (objects.iter())
        .map(|&object| evaluator.preview(&doc, object).map(|p| p.revision()))
        .collect();
    assert!(previews.iter().all(Option::is_some));
    let (count, same) = koebi_testkit::allocations(|| {
        (0..100).all(|_| {
            evaluator.programs(&doc)[0].revision() == revision
                && objects.iter().zip(&previews).all(|(&object, preview)| {
                    evaluator.preview(&doc, object).map(|p| p.revision()) == *preview
                })
        })
    });
    assert!(same);
    assert_eq!(count, 0, "asking again allocated {count} times");
}

/// What the Node Graph shows of sockets (ADR 0037), at the top and inside a use of a node
/// group: asked for again with nothing changed, the same values and programs, without
/// allocating.
#[test]
fn inspections_asked_for_again_allocate_nothing() {
    use koebi_core::LinearRgba;
    use koebi_doc::eval::{Inspected, Inspection};
    use koebi_doc::kinds::{float, preview};

    let mut doc = Document::new();
    let page = ops::add_page(&mut doc).expect("a page");
    let size = Vector::new(4.0, 2.0);
    let object = ops::add_shape(&mut doc, page.stack, Shape::Rectangle(size)).expect("a shape");
    let source = |doc: &Document, index: usize| {
        let link = doc.graph().links_into(SocketRef::new(object, index))[0];
        doc.graph().link_of(link).expect("a link").from.node
    };
    let geometry = source(&doc, path_object::GEOMETRY.index());
    let paint = source(&doc, path_object::PAINTS.index());
    // A group whose number and layer inputs each enter a Preview, drawing nothing, used once.
    let socket = |name: &str, ty| GroupSocket {
        name: name.into(),
        ty,
        quantity: Quantity::Scalar,
    };
    let interface = Interface {
        inputs: vec![
            socket("Size", SocketType::Float),
            socket("Layer", SocketType::Layer),
        ],
        outputs: Vec::new(),
    };
    let group = doc.add_group("Sized", interface).expect("a group");
    let input = (doc.graph().group(group).expect("the group").graph.nodes())
        .find(|node| matches!(node.kind(), KindRef::GroupInput(_)))
        .map(koebi_doc::Node::id)
        .expect("its input");
    let [shown, shown_layer] = [0, 1].map(|index| {
        let shown = doc
            .add_node_in(&[group], KindRef::Static(preview::KIND))
            .expect("a preview");
        doc.link_in(
            &[group],
            SocketRef::new(input, index),
            SocketRef::new(shown, 0),
        )
        .expect("a link");
        shown
    });
    let value = doc.add_node(float::KIND).expect("a number");
    let user = doc.use_group(group).expect("a use");
    doc.link(SocketRef::new(value, 0), SocketRef::new(user, 0))
        .expect("a link");
    let layer = SocketRef::new(object, path_object::LAYER.index());
    doc.link(layer, SocketRef::new(user, 1)).expect("a link");
    let asked: [(&[_], _, _); 6] = [
        (&[], object, Inspected::Output(path_object::LAYER.index())),
        (&[], geometry, Inspected::Output(0)),
        (&[], paint, Inspected::Output(0)),
        (&[], value, Inspected::Output(0)),
        (&[user], shown, Inspected::Input(0)),
        (&[user], shown_layer, Inspected::Input(0)),
    ];
    let gray = LinearRgba::new(0.5, 0.5, 0.5, 1.0);
    let mut evaluator = Evaluator::new();
    evaluator.programs(&doc);
    let mut previewer = evaluator.previewer(&doc);
    let first: Vec<_> = (asked.iter())
        .map(|&(uses, node, socket)| previewer.inspect(uses, node, socket, gray))
        .collect();
    assert!(
        first[..3]
            .iter()
            .all(|shown| matches!(shown, Inspection::Picture(_)))
    );
    assert_eq!(first[4], Inspection::Value(Value::Float(0.0)));
    assert!(matches!(first[5], Inspection::Picture(_)));
    // Nodes in sight ask for theirs every frame.
    let (count, same) = koebi_testkit::allocations(|| {
        (0..100).all(|_| {
            evaluator.programs(&doc);
            let mut previewer = evaluator.previewer(&doc);
            (asked.iter().zip(&first)).all(|(&(uses, node, socket), first)| {
                let again = previewer.inspect(uses, node, socket, gray);
                match (&again, first) {
                    (Inspection::Picture(again), Inspection::Picture(first)) => {
                        std::sync::Arc::ptr_eq(again, first)
                    }
                    _ => again == *first,
                }
            })
        })
    });
    assert!(same);
    assert_eq!(count, 0, "asking again allocated {count} times");
}
