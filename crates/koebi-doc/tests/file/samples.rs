//! The documents of the samples kept of each version of the format, made again as they were
//! written.

use koebi_core::LinearRgba;
use koebi_doc::file::{DocumentFile, Meta, PreviewZone};
use koebi_doc::kinds::{
    array, document, fill, group_object, merge, object_info, path_data, path_object,
    rotate_geometry, scale_geometry, swatch, transform_geometry, translate_geometry, vector,
};
use koebi_doc::ops::{self, Shape};
use koebi_doc::transforms::{self, Locks};
use koebi_doc::{
    BlendMode, ColorMode, ColorTag, Document, Edit, EnumKind, Link, MergeEntry, NodeId,
    ObjectSpace, PlacedLink, PrintTechnique, Settings, Setup, SocketEnum, SocketRef, UnitSystem,
    Value,
};
use koebi_geom::{Point, Vector};

fn set(doc: &mut Document, node: NodeId, index: usize, value: Value) {
    doc.apply(Edit::SetInput { node, index, value })
        .expect("a value of its type");
}

/// Links `from` to `to` at `position` (appended past the end), with `entry` for a Merge: the
/// link made, then made again in its place.
fn link(
    doc: &mut Document,
    from: SocketRef,
    to: SocketRef,
    position: usize,
    entry: Option<MergeEntry>,
) {
    let id = doc.link(from, to).expect("a link that fits");
    doc.apply(Edit::Unlink(id)).expect("unlinked");
    let link = Link { id, from, to };
    doc.apply(Edit::Link(PlacedLink {
        link,
        position,
        entry,
    }))
    .expect("linked again");
}

/// `members`, bottom first in `stack`, grouped as version 1 grouped them: the group's origin at
/// the middle of theirs, its stack linked last. `ops::group` has changed since; the sample keeps
/// what it wrote then.
fn grouped_as_in_version_1(doc: &mut Document, stack: NodeId, members: [NodeId; 2]) -> NodeId {
    let graph = doc.graph();
    let entered = members.map(|member| {
        graph
            .links()
            .find(|link| link.from.node == member && link.to.node == stack)
            .expect("in the stack")
            .id
    });
    let top = graph.position_of(entered[1]).expect("in the stack");
    let middle = members
        .iter()
        .map(|&member| (transforms::world(graph, member) * Point::ORIGIN).to_vector())
        .fold(Vector::ZERO, |sum, origin| sum + origin)
        / 2.0;
    let content = doc.add_node(merge::KIND).expect("added");
    let group = doc.add_node(group_object::KIND).expect("added");
    set(
        doc,
        group,
        group_object::LOCATION.index(),
        Value::Vector(middle),
    );
    link(
        doc,
        SocketRef::new(content, merge::LAYER.index()),
        SocketRef::new(group, group_object::CONTENT.index()),
        usize::MAX,
        None,
    );
    let space = transforms::world(doc.graph(), group);
    for (member, id) in members.into_iter().zip(entered) {
        let entry = doc.graph().merge_entry(id);
        let world = transforms::world(doc.graph(), member);
        doc.apply(Edit::Unlink(id)).expect("unlinked");
        link(
            doc,
            SocketRef::new(member, path_object::LAYER.index()),
            SocketRef::new(content, merge::LAYERS.index()),
            usize::MAX,
            entry,
        );
        let local = transforms::local(doc.graph(), member).expect("an object");
        let parent_inverse = space.inverse().expect("a group placed")
            * world
            * local.to_affine().inverse().expect("a shape placed");
        let settings = Box::new(Settings::Object {
            parent_inverse,
            locks: Locks::default(),
        });
        doc.apply(Edit::SetSettings {
            node: member,
            settings,
        })
        .expect("set");
    }
    link(
        doc,
        SocketRef::new(group, group_object::LAYER.index()),
        SocketRef::new(stack, merge::LAYERS.index()),
        top - 1,
        Some(MergeEntry::default()),
    );
    group
}

/// The document of the version 1 sample: two shapes, one tinted and blended, a stroke, a
/// group, a collection.
fn version_1() -> DocumentFile {
    let (mut doc, page) = ops::new_document().expect("a document");
    // Pages were named after their kind then.
    ops::rename(&mut doc, page.page, "Page").expect("renamed");
    let square = ops::add_shape(
        &mut doc,
        page.stack,
        Shape::Rectangle(Vector::new(40.0, 20.0)),
    )
    .expect("a shape");
    let circle = ops::add_shape(&mut doc, page.stack, Shape::Ellipse(Vector::new(8.0, 5.0)))
        .expect("a shape");
    set(
        &mut doc,
        square,
        path_object::LOCATION.index(),
        Value::Vector(Vector::new(32.0, 24.0)),
    );
    let paint = {
        let link = doc
            .graph()
            .links_into(SocketRef::new(square, path_object::PAINTS.index()))[0];
        doc.graph().link_of(link).expect("a link").from.node
    };
    set(
        &mut doc,
        paint,
        fill::COLOR.index(),
        Value::Color(LinearRgba::new(0.9, 0.1, 0.1, 0.5)),
    );
    ops::add_stroke(&mut doc, circle).expect("a stroke");
    ops::set_blend(&mut doc, circle, BlendMode::Multiply).expect("a blend");
    let group = grouped_as_in_version_1(&mut doc, page.stack, [square, circle]);
    let parts = ops::add_collection(&mut doc, "Parts", None).expect("a collection");
    ops::set_collection_color(&mut doc, parts, ColorTag::Green).expect("a color");
    ops::link_to_collection(&mut doc, parts, group).expect("linked");
    doc.reset_history();
    DocumentFile {
        document: doc,
        meta: Meta {
            application: "0.1.0".into(),
            created: 1_764_547_200,
            modified: 1_764_547_200,
            name: "Version 1".into(),
            ..Meta::default()
        },
        zone: PreviewZone::FirstPage,
        preview: None,
        kept: Vec::new(),
    }
}

/// The document of the version 2 sample: version 1's, and a second page, renamed, moved below
/// the first with a shape, its content clipped, which the preview shows.
fn version_2() -> DocumentFile {
    let mut sample = version_1();
    let doc = &mut sample.document;
    let page = ops::add_page(doc).expect("a page");
    ops::add_shape(doc, page.stack, Shape::Ellipse(Vector::new(30.0, 30.0))).expect("a shape");
    ops::rename(doc, page.page, "Back").expect("renamed");
    ops::move_page(doc, page.page, Vector::new(0.0, 250.0)).expect("moved");
    ops::set_page_clip(doc, page.page, true).expect("clipped");
    doc.reset_history();
    sample.meta.name = "Version 2".into();
    sample.zone = PreviewZone::Page(page.page);
    sample
}

/// The document of the version 3 sample: version 2's, its square's location and scale locked,
/// its circle's rotation.
fn version_3() -> DocumentFile {
    let mut sample = version_2();
    let doc = &mut sample.document;
    // Version 1's square and circle, its first shapes.
    let shapes: Vec<NodeId> = doc
        .graph()
        .nodes()
        .filter(|node| node.kind().id() == path_object::KIND.id)
        .map(koebi_doc::Node::id)
        .collect();
    let (square, circle) = (shapes[0], shapes[1]);
    let locks = Locks {
        location: true,
        scale: true,
        ..Locks::default()
    };
    ops::set_locks(doc, square, locks).expect("locked");
    let locks = Locks {
        rotation: true,
        ..Locks::default()
    };
    ops::set_locks(doc, circle, locks).expect("locked");
    doc.reset_history();
    sample.meta.name = "Version 3".into();
    sample
}

/// The document of the version 4 sample: version 3's, and on its second page a square clipping
/// a smaller one and masked by a third, and a group of two clipping to its first child.
fn version_4() -> DocumentFile {
    let mut sample = version_3();
    let doc = &mut sample.document;
    let stack = ops::pages(doc)
        .nth(1)
        .and_then(|page| ops::page_stack(doc, page))
        .expect("the second page's stack");
    let square = |doc: &mut Document, side: f64, x: f64| {
        let shape = Shape::Rectangle(Vector::new(side, side));
        let square = ops::add_shape(doc, stack, shape).expect("a square");
        ops::set_location(doc, square, Vector::new(x, 0.0)).expect("placed");
        square
    };
    let host = square(doc, 20.0, 0.0);
    let clipped = square(doc, 10.0, 8.0);
    let mask = square(doc, 15.0, -4.0);
    ops::clip_inside(doc, &[clipped], host).expect("clipped");
    ops::use_as_mask(doc, &[mask], host).expect("masked");
    let frame = square(doc, 12.0, 40.0);
    let inside = square(doc, 12.0, 46.0);
    let group = ops::group(doc, &[frame, inside]).expect("grouped");
    ops::set_clip_to_first(doc, group, true).expect("clipping");
    doc.reset_history();
    sample.meta.name = "Version 4".into();
    sample
}

/// The document of the version 5 sample: version 4's, which lists every node's pass-through
/// outputs among its sockets, and on its second page a square whose location a Vector node
/// drives, a link from a pass-through output (#384).
fn version_5() -> DocumentFile {
    let mut sample = version_4();
    let doc = &mut sample.document;
    let stack = ops::pages(doc)
        .nth(1)
        .and_then(|page| ops::page_stack(doc, page))
        .expect("the second page's stack");
    let shape = Shape::Rectangle(Vector::new(6.0, 6.0));
    let square = ops::add_shape(doc, stack, shape).expect("a square");
    let value = doc.add_node(vector::KIND).expect("a vector");
    set(
        doc,
        value,
        vector::VALUE.index(),
        Value::Vector(Vector::new(-30.0, 12.0)),
    );
    let passed = vector::KIND
        .pass_through_of(vector::VALUE.index())
        .expect("a pass-through value");
    doc.link(
        SocketRef::new(value, passed),
        SocketRef::new(square, path_object::LOCATION.index()),
    )
    .expect("driven");
    doc.reset_history();
    sample.meta.name = "Version 5".into();
    sample
}

/// The document of the version 6 sample: version 5's, whose objects pass their location,
/// rotation and scale through, and on its second page a linked duplicate of the square a
/// Vector node drives, copying its location and rotation (#380).
fn version_6() -> DocumentFile {
    let mut sample = version_5();
    let doc = &mut sample.document;
    let square = (doc.graph().links())
        .find(|link| {
            link.to.index == path_object::LOCATION.index()
                && transforms::driven(doc.graph(), link.to.node).location
        })
        .expect("the square a Vector node drives")
        .to
        .node;
    let copy = ops::duplicate_linked(doc, &[square], Vector::new(0.0, 20.0)).expect("a copy");
    let copies = ops::Copies {
        location: true,
        rotation: true,
        scale: false,
    };
    ops::set_copies(doc, copy[0].copy, copies).expect("copied");
    doc.reset_history();
    sample.meta.name = "Version 6".into();
    sample
}

/// The document of the version 7 sample, of graph format 5: version 6's, the square a Vector
/// node drives given a second fill, muted.
fn version_7() -> DocumentFile {
    let mut sample = version_6();
    let doc = &mut sample.document;
    let square = (doc.graph().links())
        .find(|link| {
            link.to.index == path_object::LOCATION.index()
                && (doc.graph().node(link.to.node))
                    .is_some_and(|node| node.kind().id() == path_object::KIND.id)
                && transforms::driven(doc.graph(), link.to.node).location
        })
        .expect("the square a Vector node drives")
        .to
        .node;
    let fill = ops::add_fill(doc, square).expect("a fill");
    ops::set_muted(doc, fill, true).expect("muted");
    doc.reset_history();
    sample.meta.name = "Version 7".into();
    sample
}

/// The document of the version 8 sample, of graph format 6: version 7's, the square a Vector
/// node drives copied by an Array round an arc.
fn version_8() -> DocumentFile {
    let mut sample = version_7();
    let doc = &mut sample.document;
    let square = (doc.graph().links())
        .find(|link| {
            link.to.index == path_object::LOCATION.index()
                && (doc.graph().node(link.to.node))
                    .is_some_and(|node| node.kind().id() == path_object::KIND.id)
                && transforms::driven(doc.graph(), link.to.node).location
        })
        .expect("the square a Vector node drives")
        .to
        .node;
    let copies = ops::add_modifier(doc, square, array::KIND).expect("an array");
    let circle = Value::Enum(EnumKind::ArrayMode, 2);
    ops::set_property(doc, copies, array::MODE.index(), circle).expect("round a circle");
    let arc = Value::Enum(EnumKind::ArraySpread, 1);
    ops::set_property(doc, copies, array::SPREAD.index(), arc).expect("over an arc");
    doc.reset_history();
    sample.meta.name = "Version 8".into();
    sample
}

/// The document of the version 9 sample, of graph format 6, its `META` with a print technique:
/// version 8's, set up in inches, for print, in process and spot inks. Older samples lack the
/// print technique and take the default.
fn version_9() -> DocumentFile {
    let mut sample = version_8();
    let doc = &mut sample.document;
    let setup = Setup {
        units: UnitSystem::Imperial,
        color_mode: ColorMode::Cmyk,
        print_technique: PrintTechnique::ProcessAndSpot,
    };
    doc.apply(Edit::SetSetup(setup)).expect("a setup");
    doc.reset_history();
    sample.meta.name = "Version 9".into();
    sample
}

/// The document of the version 10 sample, of graph format 6, with a `SWAT` section: version
/// 9's, with the swatches Ink and Teal, its first fill following Teal and its last driven by a
/// Swatch node following none.
fn version_10() -> DocumentFile {
    let mut sample = version_9();
    let doc = &mut sample.document;
    let ink = LinearRgba::new(0.02, 0.02, 0.05, 1.0);
    ops::add_swatch(doc, "Ink", ink).expect("a swatch");
    let teal = ops::add_swatch(doc, "Teal", LinearRgba::new(0.0, 0.4, 0.5, 1.0)).expect("Teal");
    let mut fills: Vec<NodeId> = (doc.graph().nodes())
        .filter(|node| node.kind().id() == fill::KIND.id)
        .map(koebi_doc::Node::id)
        .collect();
    fills.sort_unstable();
    let input = fill::COLOR.index();
    ops::follow_swatch(doc, fills[0], input, teal).expect("following Teal");
    let unbound = doc.add_node(swatch::KIND).expect("a Swatch node");
    let last = *fills.last().expect("fills");
    doc.link(SocketRef::new(unbound, 0), SocketRef::new(last, input))
        .expect("linked");
    doc.reset_history();
    sample.meta.name = "Version 10".into();
    sample
}

/// The document of the version 11 sample, of graph format 7, some nodes placed in the Node
/// Graph editor: version 10's, its first fill at (120, -40) and its document output at the
/// origin, placed there; its other nodes unplaced. In older samples every node lay at the
/// origin, and reads as unplaced.
fn version_11() -> DocumentFile {
    let mut sample = version_10();
    let doc = &mut sample.document;
    let mut fills: Vec<NodeId> = (doc.graph().nodes())
        .filter(|node| node.kind().id() == fill::KIND.id)
        .map(koebi_doc::Node::id)
        .collect();
    fills.sort_unstable();
    let output = (doc.graph().nodes())
        .find(|node| node.kind().id() == document::KIND.id)
        .expect("the document output")
        .id();
    let places = [
        (fills[0], Some(Point::new(120.0, -40.0))),
        (output, Some(Point::ORIGIN)),
    ];
    assert_eq!(ops::place_nodes(doc, &[], &places), Ok(2));
    doc.reset_history();
    sample.meta.name = "Version 11".into();
    sample
}

/// `sample`, a sample of a graph format before 10, as it reads: every node hides its unused
/// sockets in the Node Graph editor, a node then showing them only when it said so (ADR 0040).
fn hiding_unused(mut sample: DocumentFile) -> DocumentFile {
    let doc = &mut sample.document;
    let mut graphs = vec![Vec::new()];
    graphs.extend(doc.graph().groups().map(|(id, _)| vec![id]));
    for at in graphs {
        let graph = doc.graph_at(&at).expect("the graph");
        let nodes: Vec<NodeId> = graph.nodes().map(koebi_doc::Node::id).collect();
        ops::hide_unused(doc, &at, &nodes, true).expect("hidden");
    }
    doc.reset_history();
    sample
}

/// The document of the version 12 sample, of graph format 8, some nodes showing their unused
/// sockets in the Node Graph editor: version 11's, its document output and its first fill
/// showing them. In older samples every node hides them.
fn version_12() -> DocumentFile {
    let mut sample = hiding_unused(version_11());
    let doc = &mut sample.document;
    let mut fills: Vec<NodeId> = (doc.graph().nodes())
        .filter(|node| node.kind().id() == fill::KIND.id)
        .map(koebi_doc::Node::id)
        .collect();
    fills.sort_unstable();
    let output = (doc.graph().nodes())
        .find(|node| node.kind().id() == document::KIND.id)
        .expect("the document output")
        .id();
    assert_eq!(
        ops::hide_unused(doc, &[], &[fills[0], output], false),
        Ok(2)
    );
    doc.reset_history();
    sample.meta.name = "Version 12".into();
    sample
}

/// The document of the version 13 sample, of graph format 9, some nodes showing a live preview
/// in the Node Graph editor: version 12's, its first fill and its first path object showing
/// one. In older samples no node shows one.
fn version_13() -> DocumentFile {
    let mut sample = version_12();
    let doc = &mut sample.document;
    let first = |doc: &Document, id: &str| {
        (doc.graph().nodes())
            .filter(|node| node.kind().id() == id)
            .map(koebi_doc::Node::id)
            .min()
            .expect("a node of the kind")
    };
    let shown = [first(doc, fill::KIND.id), first(doc, path_object::KIND.id)];
    assert_eq!(ops::show_previews(doc, &[], &shown, true), Ok(2));
    doc.reset_history();
    sample.meta.name = "Version 13".into();
    sample
}

/// The document of the version 14 sample, of graph format 10, whose nodes show every socket
/// unless they hide their unused ones: version 13's, each node showing them but its document
/// output, which hides them.
fn version_14() -> DocumentFile {
    let mut sample = version_13();
    let doc = &mut sample.document;
    let output = (doc.graph().nodes())
        .find(|node| node.kind().id() == document::KIND.id)
        .expect("the document output")
        .id();
    let others: Vec<NodeId> = (doc.graph().nodes())
        .map(koebi_doc::Node::id)
        .filter(|&node| node != output)
        .collect();
    assert!(ops::hide_unused(doc, &[], &others, false).expect("shown") > 0);
    assert_eq!(ops::hide_unused(doc, &[], &[output], true), Ok(1));
    doc.reset_history();
    sample.meta.name = "Version 14".into();
    sample
}

/// The document of the version 15 sample, of graph format 11, whose object inputs refer to
/// objects (ADR 0042): version 14's, with an Object Info giving its first path object in the
/// world's space and a Path Data giving that object's path.
fn version_15() -> DocumentFile {
    let mut sample = version_14();
    let doc = &mut sample.document;
    let object = (doc.graph().nodes())
        .find(|node| node.kind().id() == path_object::KIND.id)
        .expect("a path object")
        .id();
    let info = doc.add_node(object_info::KIND).expect("an Object Info");
    ops::refer(doc, &[], info, object_info::OBJECT.index(), Some(object)).expect("referred");
    let world = Value::Enum(ObjectSpace::KIND, ObjectSpace::World.index());
    set(doc, info, object_info::SPACE.index(), world);
    let data = doc.add_node(path_data::KIND).expect("a Path Data");
    ops::refer(doc, &[], data, path_data::OBJECT.index(), Some(object)).expect("referred");
    doc.reset_history();
    sample.meta.name = "Version 15".into();
    sample
}

/// The document of the version 16 sample, of graph format 12, whose Transform geometry has
/// values of its own: version 15's, its first path object moved by a Transform modifier set in
/// each of them; and, linked in a row that no object draws, a Translate, a Rotate and a Scale
/// geometry.
fn version_16() -> DocumentFile {
    let mut sample = version_15();
    let doc = &mut sample.document;
    let object = (doc.graph().nodes())
        .find(|node| node.kind().id() == path_object::KIND.id)
        .expect("a path object")
        .id();
    let moved = ops::add_modifier(doc, object, transform_geometry::KIND).expect("a modifier");
    let [translated, rotated, scaled] = [
        translate_geometry::KIND,
        rotate_geometry::KIND,
        scale_geometry::KIND,
    ]
    .map(|kind| doc.add_node(kind).expect("a node"));
    let xy = |x: f64, y: f64| Value::Vector(Vector::new(x, y));
    for (node, input, value) in [
        (
            moved,
            transform_geometry::TRANSLATION.index(),
            xy(4.0, -2.0),
        ),
        (
            moved,
            transform_geometry::ROTATION.index(),
            Value::Float(0.25),
        ),
        (moved, transform_geometry::SCALE.index(), xy(1.5, 0.5)),
        (moved, transform_geometry::PIVOT.index(), xy(1.0, 2.0)),
        (
            translated,
            translate_geometry::TRANSLATION.index(),
            xy(-3.0, 1.0),
        ),
        (rotated, rotate_geometry::ANGLE.index(), Value::Float(-0.5)),
        (rotated, rotate_geometry::PIVOT.index(), xy(2.0, 0.0)),
        (scaled, scale_geometry::SCALE.index(), xy(2.0, 3.0)),
        (scaled, scale_geometry::PIVOT.index(), xy(0.0, -1.0)),
    ] {
        set(doc, node, input, value);
    }
    let chain = [
        (translated, translate_geometry::RESULT.index()),
        (rotated, rotate_geometry::RESULT.index()),
        (scaled, scale_geometry::RESULT.index()),
    ];
    for pair in chain.windows(2) {
        let (from, into) = (pair[0], pair[1].0);
        link(
            doc,
            SocketRef::new(from.0, from.1),
            SocketRef::new(into, 0),
            0,
            None,
        );
    }
    doc.reset_history();
    sample.meta.name = "Version 16".into();
    sample
}

/// The document of the version 17 sample, of graph format 13, whose groups clip objects and
/// give their own layer: version 16's, and on its second page a square clipped inside its
/// group and an instance of that group.
fn version_17() -> DocumentFile {
    let mut sample = version_16();
    let doc = &mut sample.document;
    let second = ops::pages(doc).nth(1).expect("a second page");
    let stack = ops::page_stack(doc, second).expect("its stack");
    let group = (ops::layers(doc, stack))
        .map(|(_, layer)| layer)
        .find(|&layer| ops::type_of(doc, layer) == Some(group_object::KIND.id))
        .expect("a group");
    let square = Shape::Rectangle(Vector::new(6.0, 6.0));
    let clipped = ops::add_shape(doc, stack, square).expect("a square");
    ops::set_location(doc, clipped, Vector::new(42.0, 4.0)).expect("placed");
    ops::clip_inside(doc, &[clipped], group).expect("clipped");
    ops::duplicate_linked(doc, &[group], Vector::new(0.0, 30.0)).expect("an instance");
    doc.reset_history();
    sample.meta.name = "Version 17".into();
    sample
}

/// Each kept sample, the document it holds, and whether it is the current version's.
pub(super) fn kept() -> [(&'static str, DocumentFile, bool); 17] {
    [
        ("version-1.koebi", hiding_unused(version_1()), false),
        ("version-2.koebi", hiding_unused(version_2()), false),
        ("version-3.koebi", hiding_unused(version_3()), false),
        ("version-4.koebi", hiding_unused(version_4()), false),
        ("version-5.koebi", hiding_unused(version_5()), false),
        ("version-6.koebi", hiding_unused(version_6()), false),
        ("version-7.koebi", hiding_unused(version_7()), false),
        ("version-8.koebi", hiding_unused(version_8()), false),
        ("version-9.koebi", hiding_unused(version_9()), false),
        ("version-10.koebi", hiding_unused(version_10()), false),
        ("version-11.koebi", hiding_unused(version_11()), false),
        ("version-12.koebi", version_12(), false),
        ("version-13.koebi", version_13(), false),
        ("version-14.koebi", version_14(), false),
        ("version-15.koebi", version_15(), false),
        ("version-16.koebi", version_16(), false),
        ("version-17.koebi", version_17(), true),
    ]
}
