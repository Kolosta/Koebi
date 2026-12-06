//! `.koebi` files kept from every format version (`tests/files/`): each still opens, without
//! an issue, to the document it was written from. `KOEBI_BLESS=1` writes the current version's
//! sample when it is missing; older samples are never written again.

use std::path::{Path, PathBuf};

use koebi_core::LinearRgba;
use koebi_doc::file::{self, DocumentFile, Meta, PreviewZone};
use koebi_doc::kinds::{fill, path_object};
use koebi_doc::ops::{self, Shape};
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

#[test]
fn every_kept_version_opens_to_its_document() {
    let path = sample("version-1.koebi");
    let expected = version_1();
    if !path.exists() && std::env::var_os("KOEBI_BLESS").is_some() {
        std::fs::write(&path, file::write(&expected)).expect("the sample written");
    }
    let bytes =
        std::fs::read(&path).expect("tests/files/version-1.koebi (KOEBI_BLESS=1 writes it)");
    let (opened, issues) = file::read(&bytes).expect("the sample opens");
    assert_eq!(issues, [], "{issues:?}");
    assert_eq!(opened.document.content(), expected.document.content());
    assert_eq!(opened.meta, expected.meta);
    // While version 1 is the current format, writing it again gives the same bytes.
    assert_eq!(file::write(&opened), bytes);
}
