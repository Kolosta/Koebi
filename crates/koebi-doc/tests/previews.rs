//! Previews ([`Evaluator::preview`]): what one object draws, as a program of its own over a
//! transparent page that fits it; kept while it does not change, whatever else does; shown
//! when the object is hidden; a group's members with it.

use std::sync::Arc;

use koebi_core::LinearRgba;
use koebi_doc::eval::{Draw, Evaluator, Program, Step};
use koebi_doc::kinds::path_object;
use koebi_doc::ops::{self, Shape};
use koebi_doc::{Document, Edit, NodeId, Value};
use koebi_geom::{Point, Rect, Vector};

fn set(doc: &mut Document, node: NodeId, index: usize, value: Value) {
    doc.apply(Edit::SetInput { node, index, value })
        .expect("a value of its type");
}

fn draws(program: &Program) -> Vec<&Draw> {
    program
        .steps()
        .iter()
        .filter_map(|step| match step {
            Step::Draw(draw) => Some(draw),
            _ => None,
        })
        .collect()
}

/// A page of rectangles, each of its size and centered on `(x, 0)`.
fn page_of(doc: &mut Document, rectangles: &[(f64, Vector)]) -> (NodeId, Vec<NodeId>) {
    let page = ops::add_page(doc).expect("a page");
    let objects = rectangles
        .iter()
        .map(|&(x, size)| {
            let object = ops::add_shape(doc, page.stack, Shape::Rectangle(size)).expect("a shape");
            let location = Value::Vector(Vector::new(x, 0.0));
            set(doc, object, path_object::LOCATION.index(), location);
            object
        })
        .collect();
    (page.page, objects)
}

fn near(a: Rect, b: Rect) -> bool {
    (a.min.x - b.min.x).abs() < 1e-9
        && (a.min.y - b.min.y).abs() < 1e-9
        && (a.max.x - b.max.x).abs() < 1e-9
        && (a.max.y - b.max.y).abs() < 1e-9
}

#[test]
fn a_preview_draws_what_its_object_draws_over_a_page_that_fits_it() {
    let mut doc = Document::new();
    let (_, objects) = page_of(
        &mut doc,
        &[
            (100.0, Vector::new(10.0, 4.0)),
            (0.0, Vector::new(2.0, 2.0)),
        ],
    );
    let mut evaluator = Evaluator::new();
    let page = Arc::clone(&evaluator.programs(&doc)[0]);
    let preview = evaluator
        .preview(&doc, objects[0])
        .expect("a rectangle draws");
    assert_eq!(preview.page(), objects[0]);
    assert_eq!(preview.background(), LinearRgba::new(0.0, 0.0, 0.0, 0.0));
    assert_eq!(preview.clip(), None);
    let fits = Rect::new(Point::new(95.0, -2.0), Point::new(105.0, 2.0));
    assert!(near(preview.bounds(), fits), "{:?}", preview.bounds());
    // Its one fill, the very outline its page draws: the canvas prepares it once.
    let drawn = draws(&preview);
    assert_eq!(drawn.len(), 1);
    assert!(
        draws(&page)
            .iter()
            .any(|draw| Arc::ptr_eq(&draw.outline, &drawn[0].outline))
    );
    // What is not an object has none.
    let stack = ops::page_stack(&doc, page.page()).expect("the page's stack");
    for node in [page.page(), stack] {
        assert!(evaluator.preview(&doc, node).is_none());
    }
}

#[test]
fn a_preview_stays_the_same_until_what_its_object_draws_changes() {
    let mut doc = Document::new();
    let size = Vector::new(2.0, 2.0);
    let (_, objects) = page_of(&mut doc, &[(0.0, size), (10.0, size)]);
    let mut evaluator = Evaluator::new();
    let first = evaluator.preview(&doc, objects[0]).expect("a preview");
    let again = evaluator.preview(&doc, objects[0]).expect("a preview");
    assert!(Arc::ptr_eq(&first, &again));
    // Another object moved: this one's preview stays, revision and all.
    set(
        &mut doc,
        objects[1],
        path_object::LOCATION.index(),
        Value::Vector(Vector::new(20.0, 0.0)),
    );
    evaluator.programs(&doc);
    let kept = evaluator.preview(&doc, objects[0]).expect("a preview");
    assert_eq!(kept.revision(), first.revision());
    // Moved itself: a new preview, where it lies now.
    set(
        &mut doc,
        objects[0],
        path_object::LOCATION.index(),
        Value::Vector(Vector::new(-4.0, 3.0)),
    );
    let moved = evaluator.preview(&doc, objects[0]).expect("a preview");
    assert_ne!(moved.revision(), first.revision());
    let fits = Rect::new(Point::new(-5.0, 2.0), Point::new(-3.0, 4.0));
    assert!(near(moved.bounds(), fits), "{:?}", moved.bounds());
    // Its fill gone, it draws nothing: no preview.
    let fill = ops::paints(&doc, objects[0]).next().expect("its fill");
    ops::remove_paint(&mut doc, objects[0], fill).unwrap();
    assert!(evaluator.preview(&doc, objects[0]).is_none());
    assert!(doc.undo());
    assert!(evaluator.preview(&doc, objects[0]).is_some());
}

#[test]
fn a_hidden_object_s_preview_shows_what_it_would_draw() {
    let mut doc = Document::new();
    let (_, objects) = page_of(&mut doc, &[(0.0, Vector::new(2.0, 2.0))]);
    let object = objects[0];
    let mut evaluator = Evaluator::new();
    let shown = evaluator.preview(&doc, object).expect("a preview");
    // Hidden by its eye: its page draws nothing of it, its preview the same fill.
    ops::set_visible(&mut doc, object, false).unwrap();
    assert_eq!(draws(&evaluator.programs(&doc)[0]).len(), 0);
    let hidden = evaluator.preview(&doc, object).expect("a preview");
    assert_eq!(*hidden, *shown);
    assert_eq!(
        evaluator.preview(&doc, object).map(|p| p.revision()),
        Some(hidden.revision()),
        "kept while hidden"
    );
    // Hidden by a collection too.
    ops::set_visible(&mut doc, object, true).unwrap();
    let far = ops::add_collection(&mut doc, "Far", None).unwrap();
    ops::move_to_collection(&mut doc, object, Some(far)).unwrap();
    ops::set_collection_visible(&mut doc, far, false).unwrap();
    assert_eq!(draws(&evaluator.programs(&doc)[0]).len(), 0);
    let collected = evaluator.preview(&doc, object).expect("a preview");
    assert_eq!(*collected, *shown);
}

#[test]
fn a_group_s_preview_draws_its_members_but_those_hidden() {
    let mut doc = Document::new();
    let size = Vector::new(2.0, 2.0);
    let (_, objects) = page_of(&mut doc, &[(-5.0, size), (5.0, size)]);
    let group = ops::group(&mut doc, &objects).unwrap();
    let mut evaluator = Evaluator::new();
    let preview = evaluator.preview(&doc, group).expect("a preview");
    assert_eq!(draws(&preview).len(), 2);
    let fits = Rect::new(Point::new(-6.0, -1.0), Point::new(6.0, 1.0));
    assert!(near(preview.bounds(), fits), "{:?}", preview.bounds());
    // A member hidden: the group draws the other, and so does its preview.
    ops::set_visible(&mut doc, objects[1], false).unwrap();
    let preview = evaluator.preview(&doc, group).expect("a preview");
    assert_eq!(draws(&preview).len(), 1);
    let fits = Rect::new(Point::new(-6.0, -1.0), Point::new(-4.0, 1.0));
    assert!(near(preview.bounds(), fits), "{:?}", preview.bounds());
    // The member's own preview still shows it.
    assert!(evaluator.preview(&doc, objects[1]).is_some());
    // A preview of an object deleted is forgotten with it.
    ops::delete(&mut doc, objects[0]).unwrap();
    evaluator.programs(&doc);
    assert!(evaluator.preview(&doc, objects[0]).is_none());
}

#[test]
fn an_eye_turned_off_and_on_keeps_the_same_preview() {
    let mut doc = Document::new();
    let (_, objects) = page_of(&mut doc, &[(0.0, Vector::new(10.0, 4.0))]);
    let mut evaluator = Evaluator::new();
    let shown = evaluator.preview(&doc, objects[0]).expect("a preview");
    // Hidden, it draws what it drew: the same program, so the canvas draws nothing again.
    ops::set_visible(&mut doc, objects[0], false).expect("hidden");
    let hidden = evaluator.preview(&doc, objects[0]).expect("a preview");
    assert!(Arc::ptr_eq(&shown, &hidden));
    ops::set_visible(&mut doc, objects[0], true).expect("shown");
    let again = evaluator.preview(&doc, objects[0]).expect("a preview");
    assert!(Arc::ptr_eq(&shown, &again));
}

#[test]
fn a_previewer_gives_several_previews_of_the_document_as_it_stands() {
    let mut doc = Document::new();
    let (_, objects) = page_of(
        &mut doc,
        &[(0.0, Vector::new(10.0, 4.0)), (20.0, Vector::new(2.0, 2.0))],
    );
    let mut evaluator = Evaluator::new();
    let mut previewer = evaluator.previewer(&doc);
    let first = previewer.preview(objects[0]).expect("a preview");
    let second = previewer.preview(objects[1]).expect("a preview");
    assert_ne!(first.revision(), second.revision());
    // What one asks for alone is what the previewer gave.
    assert!(Arc::ptr_eq(
        &evaluator.preview(&doc, objects[1]).expect("a preview"),
        &second
    ));
    // Not an object: nothing.
    let page = ops::pages(&doc).next().expect("a page");
    assert!(evaluator.previewer(&doc).preview(page).is_none());
}
