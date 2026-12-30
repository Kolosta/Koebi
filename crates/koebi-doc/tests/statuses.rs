//! Links' statuses kept with the graph (issue #336): worked out again whenever nodes or links
//! come or go, undone and redone included; read again by evaluation when they change; and
//! objects' places up chains that loop, as evaluation draws them.

use koebi_doc::eval::{Evaluator, Step};

use koebi_doc::kinds::{fill, float, group_object as g, merge, path_object as o};
use koebi_doc::ops::{self, Shape};
use koebi_doc::transforms::{self, close};
use koebi_doc::{Document, Edit, Invalid, LinkId, LinkStatus, NodeId, SocketRef, Value};
use koebi_geom::{Affine, Vector};

fn valid(doc: &Document, link: LinkId) -> bool {
    matches!(doc.graph().status(link), Some(LinkStatus::Valid(_)))
}

/// Three numbers in a ring, a to b to c to a: the last link closes the cycle.
fn ring(doc: &mut Document) -> ([NodeId; 3], [LinkId; 3]) {
    let nodes = [(); 3].map(|()| doc.add_node(float::KIND).expect("a number"));
    let links = [(0, 1), (1, 2), (2, 0)].map(|(from, to)| {
        doc.link(SocketRef::new(nodes[from], 0), SocketRef::new(nodes[to], 0))
            .expect("a link")
    });
    (nodes, links)
}

#[test]
fn statuses_follow_links_undone_redone_and_graphs_copied() {
    let mut doc = Document::new();
    let (_, [ab, _, ca]) = ring(&mut doc);
    assert!(!valid(&doc, ca));
    doc.apply(Edit::Unlink(ab)).expect("unlinked");
    assert!(valid(&doc, ca));
    // The link back: the cycle closes again, its newest link the invalid one.
    assert!(doc.undo());
    assert!(valid(&doc, ab) && !valid(&doc, ca));
    assert!(doc.redo());
    assert!(valid(&doc, ca));
    // A copy changed leaves the graph it was taken of as it was.
    let mut copy = doc.clone();
    assert!(copy.undo());
    assert!(!valid(&copy, ca));
    assert!(valid(&doc, ca));
}

/// The opacity of the first fill drawn on page 0.
fn drawn_opacity(evaluator: &mut Evaluator, doc: &Document) -> f64 {
    evaluator.programs(doc)[0]
        .steps()
        .iter()
        .find_map(|step| match step {
            Step::Draw(draw) => Some(draw.opacity),
            _ => None,
        })
        .expect("a draw")
}

#[test]
fn a_link_made_valid_by_another_gone_is_read_again() {
    let mut doc = Document::new();
    let stack = ops::add_page(&mut doc).expect("a page").stack;
    let square =
        ops::add_shape(&mut doc, stack, Shape::Rectangle(Vector::new(4.0, 4.0))).expect("a square");
    let paint = {
        let graph = doc.graph();
        let paints = graph.links_into(SocketRef::new(square, o::PAINTS.index()));
        graph.link_of(paints[0]).expect("a fill").from.node
    };
    let ([a, b, _], [ab, ..]) = ring(&mut doc);
    for (node, value) in [(a, 0.25), (b, 0.75)] {
        let value = Value::Float(value);
        doc.apply(Edit::SetInput {
            node,
            index: 0,
            value,
        })
        .expect("a value");
    }
    doc.link(
        SocketRef::new(a, 0),
        SocketRef::new(paint, fill::OPACITY.index()),
    )
    .expect("a link");
    // The link into a closes the cycle: a gives its own number.
    let mut evaluator = Evaluator::new();
    assert!((drawn_opacity(&mut evaluator, &doc) - 0.25).abs() < 1e-12);
    // Without a to b, it is valid: a gives b's number, through c, though a did not change.
    doc.apply(Edit::Unlink(ab)).expect("unlinked");
    assert!((drawn_opacity(&mut evaluator, &doc) - 0.75).abs() < 1e-12);
}

/// `parent_inverse × local` of `object`.
fn placed(doc: &Document, object: NodeId) -> Affine {
    let graph = doc.graph();
    let local = transforms::local(graph, object).expect("an object");
    transforms::parent_inverse(graph, object) * local.to_affine()
}

#[test]
fn places_up_a_loop_stop_before_the_first_object_met_again() {
    let mut doc = Document::new();
    let stack = ops::add_page(&mut doc).expect("a page").stack;
    let squares: Vec<NodeId> = [(10.0, 20.0, 0.3), (40.0, 5.0, -0.6)]
        .iter()
        .map(|&(x, y, turn)| {
            let square = Shape::Rectangle(Vector::new(4.0, 4.0));
            let object = ops::add_shape(&mut doc, stack, square).expect("a square");
            ops::set_location(&mut doc, object, Vector::new(x, y)).expect("a location");
            let turn = Value::Float(turn);
            ops::set_property(&mut doc, object, o::ROTATION.index(), turn).expect("turned");
            object
        })
        .collect();
    let (member, other) = (squares[0], squares[1]);
    let group = ops::group(&mut doc, &squares).expect("a group");
    let scale = Value::Vector(Vector::new(2.0, 0.5));
    ops::set_property(&mut doc, group, g::SCALE.index(), scale).expect("scaled");
    // The group clipped into one of its members, which it holds, as a file may hold it.
    let clipped = doc.add_node(merge::KIND).expect("a stack");
    let layer = SocketRef::new(group, g::LAYER.index());
    doc.link(layer, SocketRef::new(clipped, merge::LAYERS.index()))
        .expect("a link");
    let stack = SocketRef::new(clipped, merge::LAYER.index());
    let closing = doc
        .link(stack, SocketRef::new(member, o::CLIPPED.index()))
        .expect("a link");
    let graph = doc.graph();
    let cycle = Some(LinkStatus::Invalid(Invalid::Cycle));
    assert_eq!(graph.status(closing), cycle);
    // What holds an object is read from the links, valid or not.
    assert_eq!(transforms::above(graph, group), Some(member));
    let [m, gr, x] = [member, group, other].map(|object| placed(&doc, object));
    // On the loop: the group, then its member, before the group again.
    assert!(close(transforms::world(graph, group), m * gr, 1e-12));
    assert!(close(transforms::world(graph, member), gr * m, 1e-12));
    // Under it: the other member, the group, its member.
    assert!(close(transforms::world(graph, other), m * gr * x, 1e-12));
    assert!(close(transforms::space(graph, other), m * gr, 1e-12));
}

/// Two squares, the first in a group: the document, the group, its member and the other.
fn held() -> (Document, NodeId, NodeId, NodeId) {
    let mut doc = Document::new();
    let stack = ops::add_page(&mut doc).expect("a page").stack;
    let mut square = |x: f64| {
        let square = Shape::Rectangle(Vector::new(4.0, 4.0));
        let object = ops::add_shape(&mut doc, stack, square).expect("a square");
        ops::set_location(&mut doc, object, Vector::new(x, 0.0)).expect("a location");
        object
    };
    let (member, other) = (square(10.0), square(30.0));
    let group = ops::group(&mut doc, &[member]).expect("a group");
    ops::set_location(&mut doc, group, Vector::new(100.0, 0.0)).expect("a location");
    (doc, group, member, other)
}

#[test]
fn a_group_parented_to_what_it_holds_closes_a_cycle() {
    let (mut doc, group, member, _) = held();
    let [group_world, member_world] =
        [group, member].map(|object| transforms::world(doc.graph(), object));
    // No link says that the member lies in the group's space: it counts as one.
    let link = doc
        .link(
            SocketRef::new(member, o::WORLD.index()),
            SocketRef::new(group, g::PARENT.index()),
        )
        .expect("a link");
    let cycle = Some(LinkStatus::Invalid(Invalid::Cycle));
    assert_eq!(doc.graph().status(link), cycle);
    assert_eq!(transforms::parent(doc.graph(), group), None);
    // The link drives nothing: both stay where they are, and are drawn there.
    for (object, world) in [(group, group_world), (member, member_world)] {
        assert!(close(transforms::world(doc.graph(), object), world, 1e-12));
    }
    // Parented to another, the member no longer lies in the group's space: the link is valid.
    let (mut doc, group, member, other) = held();
    ops::parent(&mut doc, member, other).expect("parented");
    let link = doc
        .link(
            SocketRef::new(member, o::WORLD.index()),
            SocketRef::new(group, g::PARENT.index()),
        )
        .expect("a link");
    let status = |doc: &Document, id| doc.graph().status(id);
    assert!(matches!(status(&doc, link), Some(LinkStatus::Valid(_))));
}

#[test]
fn an_object_whose_parent_link_is_invalid_lies_in_its_groups_space_for_cycles_too() {
    let (mut doc, group, member, other) = held();
    let parented = |doc: &mut Document, child: NodeId, input: usize, to: NodeId, output: usize| {
        doc.link(SocketRef::new(to, output), SocketRef::new(child, input))
            .expect("a link")
    };
    // The member reads a place from what it shows, which no input takes: a link of no type.
    let of_no_type = parented(&mut doc, member, o::PARENT.index(), other, o::LAYER.index());
    let closing = parented(&mut doc, group, g::PARENT.index(), member, o::WORLD.index());
    let status = |doc: &Document, id| doc.graph().status(id);
    assert!(matches!(
        status(&doc, of_no_type),
        Some(LinkStatus::Invalid(Invalid::Types { .. }))
    ));
    // So it lies in its group's space: the group cannot lie in its.
    let cycle = Some(LinkStatus::Invalid(Invalid::Cycle));
    assert_eq!(status(&doc, closing), cycle);
    let reached = doc
        .graph()
        .reached_from(SocketRef::new(group, g::LOCATION.index()));
    assert!(reached.contains(&(member, o::WORLD.index())));
}
