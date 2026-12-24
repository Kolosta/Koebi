//! A path object's paints put in order as one step: what the Properties editor's rails do when
//! a paint is dragged among its kind or among all of them.

use koebi_doc::kinds::{fill as f, path_object as o};
use koebi_doc::ops::{self, OpError, Shape};
use koebi_doc::{Document, LinkId, NodeId, SocketRef};
use koebi_geom::Vector;

/// A square with a stroke over its fill and a second fill on top: the document, the square
/// and its paints, bottom first.
fn painted() -> (Document, NodeId, [NodeId; 3]) {
    let (mut doc, page) = ops::new_document().expect("a new document");
    let square = ops::add_shape(
        &mut doc,
        page.stack,
        Shape::Rectangle(Vector::new(20.0, 20.0)),
    )
    .expect("a square");
    let fill = ops::paints(&doc, square)
        .next()
        .expect("a shape comes with a fill");
    let stroke = ops::add_stroke(&mut doc, square).expect("a stroke");
    let top = ops::add_fill(&mut doc, square).expect("a fill");
    (doc, square, [fill, stroke, top])
}

/// The links into `object`'s paints, sorted.
fn links(doc: &Document, object: NodeId) -> Vec<LinkId> {
    let mut links = doc
        .graph()
        .links_into(SocketRef::new(object, o::PAINTS.index()))
        .to_vec();
    links.sort_unstable();
    links
}

#[test]
fn ordering_paints_puts_each_in_its_place_in_one_step_keeping_its_link() {
    let (mut doc, square, [fill, stroke, top]) = painted();
    let kept = links(&doc, square);
    let steps = doc.undo_labels().count();
    ops::order_paints(&mut doc, square, &[top, fill, stroke]).unwrap();
    assert_eq!(
        ops::paints(&doc, square).collect::<Vec<_>>(),
        [top, fill, stroke]
    );
    assert_eq!(links(&doc, square), kept);
    assert_eq!(doc.undo_labels().count(), steps + 1);
    assert_eq!(doc.undo_labels().last(), Some("Order paints"));
    assert!(doc.undo());
    assert_eq!(
        ops::paints(&doc, square).collect::<Vec<_>>(),
        [fill, stroke, top]
    );
    // The order they hold already makes no step.
    ops::order_paints(&mut doc, square, &[fill, stroke, top]).unwrap();
    assert_eq!(doc.undo_labels().count(), steps);
}

#[test]
fn ordering_other_paints_than_the_object_s_is_refused() {
    let (mut doc, square, [fill, stroke, top]) = painted();
    let before = doc.clone();
    for order in [
        &[fill, stroke][..],
        &[fill, stroke, top, top],
        &[fill, fill, top],
        &[fill, stroke, square],
    ] {
        assert!(matches!(
            ops::order_paints(&mut doc, square, order),
            Err(OpError::Customized(_))
        ));
    }
    let page = ops::active_page(&doc).unwrap();
    assert!(matches!(
        ops::order_paints(&mut doc, page, &[]),
        Err(OpError::WrongKind(_))
    ));
    assert_eq!(doc.content(), before.content());
}

#[test]
fn a_paint_feeding_the_object_twice_is_ordered_from_the_links_not_placed_yet() {
    // Regression test: each paint's link was looked for among all of them, so a paint linked
    // twice could take the link already placed and end in another order, without an error.
    let (mut doc, square, [fill, stroke, top]) = painted();
    let paints = SocketRef::new(square, o::PAINTS.index());
    doc.link(SocketRef::new(fill, f::PAINT.index()), paints)
        .expect("a second link of the fill");
    assert_eq!(
        ops::paints(&doc, square).collect::<Vec<_>>(),
        [fill, stroke, top, fill]
    );
    for order in [
        [fill, top, fill, stroke],
        [top, fill, stroke, fill],
        [fill, fill, stroke, top],
        [stroke, fill, top, fill],
    ] {
        ops::order_paints(&mut doc, square, &order).unwrap();
        assert_eq!(ops::paints(&doc, square).collect::<Vec<_>>(), order);
    }
}
