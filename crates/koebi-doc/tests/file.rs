//! `.koebi` files kept from every format version (`tests/files/`): each still opens, without
//! an issue, to the document it was written from. `KOEBI_BLESS=1` writes the current version's
//! sample when it is missing; older samples are never written again.

use std::path::{Path, PathBuf};

use koebi_core::LinearRgba;
use koebi_doc::file::{self, DocumentFile, Meta, PreviewZone};
use koebi_doc::kinds::{fill, path_object};
use koebi_doc::ops::{self, Shape};
use koebi_doc::transforms::Locks;
use koebi_doc::{BlendMode, ColorTag, Document, Edit, NodeId, SocketRef, Value};
use koebi_geom::Vector;

fn sample(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("files")
        .join(name)
}

fn set(doc: &mut Document, node: NodeId, index: usize, value: Value) {
    doc.apply(Edit::SetInput { node, index, value })
        .expect("a value of its type");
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
    let group = ops::group(&mut doc, &[square, circle]).expect("a group");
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

/// Each kept sample, the document it holds, and whether it is the current version's.
fn kept() -> [(&'static str, DocumentFile, bool); 3] {
    [
        ("version-1.koebi", version_1(), false),
        ("version-2.koebi", version_2(), false),
        ("version-3.koebi", version_3(), true),
    ]
}

#[test]
fn every_kept_version_opens_to_its_document() {
    for (name, expected, current) in kept() {
        let path = sample(name);
        if current && !path.exists() && std::env::var_os("KOEBI_BLESS").is_some() {
            std::fs::write(&path, file::write(&expected)).expect("the sample written");
        }
        let bytes = std::fs::read(&path).unwrap_or_else(|_| {
            panic!("tests/files/{name} (KOEBI_BLESS=1 writes the current one)")
        });
        let (opened, issues) = file::read(&bytes).expect("the sample opens");
        assert_eq!(issues, [], "{name}: {issues:?}");
        assert_eq!(
            opened.document.content(),
            expected.document.content(),
            "{name}"
        );
        assert_eq!(opened.meta, expected.meta, "{name}");
        assert_eq!(opened.zone, expected.zone, "{name}");
        if current {
            // The current format's sample, written again, gives the same bytes.
            assert_eq!(file::write(&opened), bytes, "{name}");
        }
    }
}
