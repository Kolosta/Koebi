//! What the Node Graph shows of a socket's value (ADR 0037): the value itself, or a picture of
//! what it draws, read in the scope of the uses of node groups an editor entered, and kept while
//! it stays the same.

use std::sync::Arc;

use koebi_core::LinearRgba;
use koebi_doc::eval::{Draw, Evaluator, Inspected, Inspection, Program, Step};
use koebi_doc::kinds::{coverage, fill, float, layer_coverage, path_object, preview, vector};
use koebi_doc::ops::{self, Shape};
use koebi_doc::{
    Document, Edit, GroupId, GroupSocket, Interface, KindRef, Node, NodeId, Quantity, SocketRef,
    SocketType, Value,
};
use koebi_geom::{FillRule, Vector};

/// The color the Node Graph fills geometry with, here.
const GRAY: LinearRgba = LinearRgba::new(0.5, 0.5, 0.5, 1.0);
/// Another.
const TEAL: LinearRgba = LinearRgba::new(0.0, 0.5, 0.5, 1.0);

/// A page with a 10 by 4 rectangle: the document, the object, its geometry's source and its
/// fill.
fn rectangle() -> (Document, NodeId, NodeId, NodeId) {
    let (mut doc, page) = ops::new_document().expect("a document");
    let object = ops::add_shape(
        &mut doc,
        page.stack,
        Shape::Rectangle(Vector::new(10.0, 4.0)),
    )
    .expect("a shape");
    let source = |doc: &Document, index: usize| {
        let graph = doc.graph();
        let link = graph.links_into(SocketRef::new(object, index))[0];
        graph.link_of(link).expect("a link").from.node
    };
    let geometry = source(&doc, path_object::GEOMETRY.index());
    let paint = source(&doc, path_object::PAINTS.index());
    (doc, object, geometry, paint)
}

/// What `socket` of `node` gives in the scope of `uses`, geometry filled in gray.
fn inspect(
    evaluator: &mut Evaluator,
    doc: &Document,
    uses: &[NodeId],
    node: NodeId,
    socket: Inspected,
) -> Inspection {
    evaluator.previewer(doc).inspect(uses, node, socket, GRAY)
}

/// The program of a picture.
fn picture(inspection: Inspection) -> Arc<Program> {
    match inspection {
        Inspection::Picture(program) => Some(program),
        _ => None,
    }
    .expect("a picture")
}

/// The draws of `program`.
fn draws(program: &Program) -> Vec<&Draw> {
    (program.steps().iter())
        .filter_map(|step| match step {
            Step::Draw(draw) => Some(draw),
            _ => None,
        })
        .collect()
}

/// A node of `kind` added to the top graph, its first input set to `value`.
fn value_node(doc: &mut Document, kind: &'static koebi_doc::NodeKind, value: Value) -> NodeId {
    let node = doc.add_node(kind).expect("a node");
    doc.apply(Edit::SetInput {
        node,
        index: 0,
        value,
    })
    .expect("a value");
    node
}

#[test]
fn a_socket_gives_its_value_as_it_is_converted_by_its_link() {
    let (mut doc, _, _, paint) = rectangle();
    let number = value_node(&mut doc, float::KIND, Value::Float(0.25));
    let offset = value_node(&mut doc, vector::KIND, Value::Vector(Vector::new(3.0, 4.0)));
    let (by_number, by_vector, unlinked) = (
        doc.add_node(preview::KIND).expect("a preview"),
        doc.add_node(preview::KIND).expect("a preview"),
        doc.add_node(preview::KIND).expect("a preview"),
    );
    doc.link(SocketRef::new(number, 0), SocketRef::new(by_number, 0))
        .expect("a link");
    doc.link(SocketRef::new(offset, 0), SocketRef::new(by_vector, 0))
        .expect("a link");
    let mut evaluator = Evaluator::new();
    let mut shown = |doc: &Document, node, socket| inspect(&mut evaluator, doc, &[], node, socket);
    let at = Inspected::Input(preview::VALUE.index());
    assert_eq!(
        shown(&doc, by_number, at),
        Inspection::Value(Value::Float(0.25))
    );
    assert_eq!(
        shown(&doc, by_vector, at),
        Inspection::Value(Value::Vector(Vector::new(3.0, 4.0)))
    );
    // What a number's output gives, and the gray it gives a color through a link.
    assert_eq!(
        shown(&doc, number, Inspected::Output(0)),
        Inspection::Value(Value::Float(0.25))
    );
    let color = Inspected::Input(fill::COLOR.index());
    let own = shown(&doc, paint, color);
    assert!(matches!(own, Inspection::Value(Value::Color(_))), "{own:?}");
    doc.link(
        SocketRef::new(number, 0),
        SocketRef::new(paint, fill::COLOR.index()),
    )
    .expect("a link");
    let Inspection::Value(Value::Color(gray)) = shown(&doc, paint, color) else {
        panic!("a color");
    };
    assert_eq!((gray.r, gray.g, gray.b), (0.25, 0.25, 0.25));
    // Nothing: nothing enters, no such socket, no such node.
    assert_eq!(shown(&doc, unlinked, at), Inspection::Nothing);
    assert_eq!(
        shown(&doc, by_number, Inspected::Input(1)),
        Inspection::Nothing
    );
    assert_eq!(
        shown(&doc, number, Inspected::Output(3)),
        Inspection::Nothing
    );
    assert_eq!(shown(&doc, NodeId(9_999), at), Inspection::Nothing);
}

#[test]
fn layers_geometry_paints_and_coverages_are_pictured() {
    let (mut doc, object, geometry, paint) = rectangle();
    let covered = doc.add_node(coverage::KIND).expect("a coverage");
    let geometry_out = SocketRef::new(geometry, 0);
    doc.link(
        geometry_out,
        SocketRef::new(covered, coverage::GEOMETRY.index()),
    )
    .expect("a link");
    let layered = doc.add_node(layer_coverage::KIND).expect("a coverage");
    let layer = SocketRef::new(object, path_object::LAYER.index());
    doc.link(
        layer,
        SocketRef::new(layered, layer_coverage::LAYER.index()),
    )
    .expect("a link");
    let mut evaluator = Evaluator::new();
    let mut shown = |doc: &Document, node, index| {
        inspect(&mut evaluator, doc, &[], node, Inspected::Output(index))
    };
    // A layer: what it draws, fitted to its bounds, as its object's preview is.
    let drawn = picture(shown(&doc, object, path_object::LAYER.index()));
    let mut fresh = Evaluator::new();
    let preview = fresh.preview(&doc, object).expect("a preview");
    assert_eq!(drawn.steps(), preview.steps());
    assert_eq!(drawn.bounds(), preview.bounds());
    assert_eq!(drawn.page(), object);
    // A geometry, and an outline a coverage covers: filled with the color asked for.
    for (node, rule) in [(geometry, FillRule::NonZero), (covered, FillRule::NonZero)] {
        let filled = picture(shown(&doc, node, 0));
        let draws = draws(&filled);
        assert_eq!(draws.len(), 1);
        assert_eq!((draws[0].color, draws[0].rule), (GRAY, rule));
        assert_eq!(draws[0].opacity, 1.0);
        assert_eq!(filled.bounds(), preview.bounds());
    }
    // A layer's opacity: the layer itself.
    let opacity = picture(shown(&doc, layered, layer_coverage::COVERAGE.index()));
    assert_eq!(opacity.steps(), preview.steps());
    // A paint: its vignette.
    let vignette = fresh.previewer(&doc).vignette(paint).expect("a vignette");
    let painted = picture(shown(&doc, paint, fill::PAINT.index()));
    assert_eq!(painted.steps(), vignette.steps());
    assert_eq!(painted.bounds(), vignette.bounds());
    // Hidden, the object's layer draws nothing: a picture of nothing.
    ops::set_visible(&mut doc, object, false).expect("an eye");
    assert_eq!(
        shown(&doc, object, path_object::LAYER.index()),
        Inspection::Empty
    );
}

#[test]
fn a_picture_asked_for_again_is_the_same_program_until_it_draws_something_else() {
    let (mut doc, object, geometry, _) = rectangle();
    let mut evaluator = Evaluator::new();
    let layer = Inspected::Output(path_object::LAYER.index());
    let first = picture(inspect(&mut evaluator, &doc, &[], object, layer));
    let again = picture(inspect(&mut evaluator, &doc, &[], object, layer));
    assert!(Arc::ptr_eq(&first, &again));
    // Its location set to where it is: a new layer, drawing the same, keeps the program.
    let location = path_object::LOCATION.index();
    let here = (doc.graph().node(object))
        .and_then(|node| node.input(location))
        .cloned()
        .expect("a location");
    doc.apply(Edit::SetInput {
        node: object,
        index: location,
        value: here,
    })
    .expect("a location");
    let same = picture(inspect(&mut evaluator, &doc, &[], object, layer));
    assert!(Arc::ptr_eq(&first, &same));
    // Hidden, it draws nothing; shown again, what it drew.
    ops::set_visible(&mut doc, object, false).expect("an eye");
    assert_eq!(
        inspect(&mut evaluator, &doc, &[], object, layer),
        Inspection::Empty
    );
    ops::set_visible(&mut doc, object, true).expect("an eye");
    let back = picture(inspect(&mut evaluator, &doc, &[], object, layer));
    assert_eq!(back, first);
    // Moved, it draws elsewhere: a new revision.
    doc.apply(Edit::SetInput {
        node: object,
        index: location,
        value: Value::Vector(Vector::new(5.0, 0.0)),
    })
    .expect("a location");
    let moved = picture(inspect(&mut evaluator, &doc, &[], object, layer));
    assert_ne!(moved.revision(), first.revision());
    // The color fills geometry only: another one for a layer keeps its program.
    let mut previewer = evaluator.previewer(&doc);
    let teal = previewer.inspect(&[], object, layer, TEAL);
    assert_eq!(teal, Inspection::Picture(Arc::clone(&moved)));
    let output = Inspected::Output(0);
    let gray = picture(previewer.inspect(&[], geometry, output, GRAY));
    let teal = picture(previewer.inspect(&[], geometry, output, TEAL));
    assert_ne!(gray.revision(), teal.revision());
    assert_eq!(draws(&teal)[0].color, TEAL);
}

/// A group whose input, a number, enters a Preview inside and leaves as its output: the group
/// and the Preview.
fn shown_group(doc: &mut Document, name: &str) -> (GroupId, NodeId) {
    let socket = |name: &str| GroupSocket {
        name: name.into(),
        ty: SocketType::Float,
        quantity: Quantity::Scalar,
    };
    let interface = Interface {
        inputs: vec![socket("Size")],
        outputs: vec![socket("Size")],
    };
    let group = doc.add_group(name, interface).expect("a group");
    let (input, output) = ends(doc, &[group]);
    let shown = doc
        .add_node_in(&[group], KindRef::Static(preview::KIND))
        .expect("a preview");
    doc.link_in(&[group], SocketRef::new(input, 0), SocketRef::new(shown, 0))
        .expect("a link");
    doc.link_in(
        &[group],
        SocketRef::new(input, 0),
        SocketRef::new(output, 0),
    )
    .expect("a link");
    (group, shown)
}

/// The Group Input and Group Output of the group at `path`.
fn ends(doc: &Document, path: &[GroupId]) -> (NodeId, NodeId) {
    let graph = doc.graph_at(path).expect("the group's graph");
    let end = |is_input: bool| {
        (graph.nodes())
            .find(|node| match node.kind() {
                KindRef::GroupInput(_) => is_input,
                KindRef::GroupOutput(_) => !is_input,
                _ => false,
            })
            .map(Node::id)
            .expect("an end")
    };
    (end(true), end(false))
}

/// A use of `group` at the top, a number node of `size` entering it: the use and the number.
fn sized_use(doc: &mut Document, group: GroupId, size: f64) -> (NodeId, NodeId) {
    let number = value_node(doc, float::KIND, Value::Float(size));
    let user = doc.use_group(group).expect("a use");
    doc.link(SocketRef::new(number, 0), SocketRef::new(user, 0))
        .expect("a link");
    (user, number)
}

#[test]
fn inside_a_group_a_socket_gives_what_it_gives_for_the_use_entered() {
    let (mut doc, _) = ops::new_document().expect("a document");
    let (group, shown) = shown_group(&mut doc, "Sized");
    // Two uses, which nothing reads: each is evaluated for what is asked inside it.
    let (small, number) = sized_use(&mut doc, group, 1.0);
    let (large, _) = sized_use(&mut doc, group, 2.0);
    let mut evaluator = Evaluator::new();
    let at = Inspected::Input(0);
    let mut seen = |doc: &Document, uses: &[NodeId]| inspect(&mut evaluator, doc, uses, shown, at);
    assert_eq!(seen(&doc, &[small]), Inspection::Value(Value::Float(1.0)));
    assert_eq!(seen(&doc, &[large]), Inspection::Value(Value::Float(2.0)));
    // What enters a use changes: what is asked inside it follows.
    doc.apply(Edit::SetInput {
        node: number,
        index: 0,
        value: Value::Float(3.0),
    })
    .expect("a value");
    assert_eq!(seen(&doc, &[small]), Inspection::Value(Value::Float(3.0)));
    assert_eq!(seen(&doc, &[large]), Inspection::Value(Value::Float(2.0)));
    // No scope to read in: a node that is no use, a use gone, a muted use.
    assert_eq!(seen(&doc, &[number]), Inspection::Nothing);
    assert_eq!(seen(&doc, &[NodeId(9_999)]), Inspection::Nothing);
    assert_eq!(ops::mute_nodes(&mut doc, &[], &[small], true), Ok(1));
    assert_eq!(seen(&doc, &[small]), Inspection::Nothing);
    assert_eq!(seen(&doc, &[large]), Inspection::Value(Value::Float(2.0)));
}

#[test]
fn an_edit_inside_a_group_shows_in_the_scope_of_a_use_nothing_reads() {
    let (mut doc, _) = ops::new_document().expect("a document");
    let (group, shown) = shown_group(&mut doc, "Sized");
    let (user, _) = sized_use(&mut doc, group, 1.0);
    let mut evaluator = Evaluator::new();
    let at = Inspected::Input(0);
    let mut seen = |doc: &Document| inspect(&mut evaluator, doc, &[user], shown, at);
    assert_eq!(seen(&doc), Inspection::Value(Value::Float(1.0)));
    // A number made inside, then linked into the Preview in place of what enters the use.
    let inner = doc
        .add_node_in(&[group], KindRef::Static(float::KIND))
        .expect("a number");
    let set = |doc: &mut Document, value| {
        let edit = Edit::SetInput {
            node: inner,
            index: float::VALUE.index(),
            value: Value::Float(value),
        };
        doc.apply(Edit::within(&[group], edit)).expect("a value");
    };
    set(&mut doc, 4.0);
    assert_eq!(seen(&doc), Inspection::Value(Value::Float(1.0)));
    doc.link_in(&[group], SocketRef::new(inner, 0), SocketRef::new(shown, 0))
        .expect("a link");
    assert_eq!(seen(&doc), Inspection::Value(Value::Float(4.0)));
    // Its value changed inside.
    set(&mut doc, 6.0);
    assert_eq!(seen(&doc), Inspection::Value(Value::Float(6.0)));
}

#[test]
fn a_use_inside_a_group_gives_what_enters_it_from_the_uses_around() {
    let (mut doc, _) = ops::new_document().expect("a document");
    let (inner, shown) = shown_group(&mut doc, "Inner");
    let (outer, _) = shown_group(&mut doc, "Outer");
    // Inside Outer, its input enters a use of Inner, found where Outer is defined.
    let interface = Arc::clone(&doc.graph().group(inner).expect("a group").interface);
    let nested = doc
        .add_node_in(
            &[outer],
            KindRef::Group {
                group: inner,
                interface,
            },
        )
        .expect("a use");
    let (input, _) = ends(&doc, &[outer]);
    doc.link_in(
        &[outer],
        SocketRef::new(input, 0),
        SocketRef::new(nested, 0),
    )
    .expect("a link");
    let (user, _) = sized_use(&mut doc, outer, 5.0);
    let mut evaluator = Evaluator::new();
    let at = Inspected::Input(0);
    assert_eq!(
        inspect(&mut evaluator, &doc, &[user, nested], shown, at),
        Inspection::Value(Value::Float(5.0))
    );
    // The uses in their order only: the inner one is no use of the top graph.
    let is_top_use =
        (doc.graph().node(nested)).is_some_and(|node| matches!(node.kind(), KindRef::Group { .. }));
    assert!(!is_top_use);
    assert_eq!(
        inspect(&mut evaluator, &doc, &[nested, user], shown, at),
        Inspection::Nothing
    );
}
