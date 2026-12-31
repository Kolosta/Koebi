//! Tests of the document: its outline revision, its setup and the numbers of its steps.

use crate::marks::StrokeMark;
use crate::ops::{self, Shape};
use crate::{Document, Edit, Selection, Setup};
use koebi_geom::Vector;

#[test]
fn the_outline_revision_follows_nodes_names_and_collections_not_values_or_the_selection() {
    let (mut doc, page) = ops::new_document().unwrap();
    let shape = Shape::Rectangle(Vector::new(10.0, 10.0));
    let mut outline = doc.outline_revision();
    let mut changed = |doc: &Document| {
        let now = doc.outline_revision();
        let moved = now != outline;
        outline = now;
        moved
    };
    let object = ops::add_shape(&mut doc, page.stack, shape).unwrap();
    assert!(changed(&doc));
    // A value, the selection: the document changes, its outline does not.
    let revision = doc.revision();
    ops::set_visible(&mut doc, object, false).unwrap();
    let mut selection = Selection::default();
    selection.select(object);
    doc.select(selection, "Select");
    assert_ne!(doc.revision(), revision);
    assert!(!changed(&doc));
    ops::rename(&mut doc, object, "Sun").unwrap();
    assert!(changed(&doc));
    let collection = ops::add_collection(&mut doc, "Sky", None).unwrap();
    assert!(changed(&doc));
    ops::link_to_collection(&mut doc, collection, object).unwrap();
    assert!(changed(&doc));
    // A stroke's marks coming, then moving: only their count is the outline's.
    let stroke = ops::add_stroke(&mut doc, object).unwrap();
    assert!(changed(&doc));
    let mark = ops::add_mark(&mut doc, stroke, StrokeMark::default()).unwrap();
    assert!(changed(&doc));
    ops::update_marks(&mut doc, &[mark], |_, mark| mark.at = 0.5).unwrap();
    assert!(!changed(&doc));
    for _ in 0..3 {
        assert!(doc.undo());
    }
    assert!(changed(&doc));
    // Undone and redone: the same.
    assert!(doc.undo());
    assert!(changed(&doc));
    assert!(doc.redo());
    assert!(changed(&doc));
    // The link, the collection and the name undone; then the selection and the eye.
    for _ in 0..3 {
        assert!(doc.undo());
    }
    assert!(changed(&doc));
    assert!(doc.undo() && doc.undo());
    assert!(!changed(&doc));
}

#[test]
fn the_setup_is_an_edit_undone_and_redone_that_leaves_the_outline() {
    let (mut doc, _) = ops::new_document().unwrap();
    assert_eq!(doc.setup(), Setup::default());
    let (revision, outline) = (doc.revision(), doc.outline_revision());
    let print = Setup {
        units: crate::UnitSystem::Imperial,
        color_mode: crate::ColorMode::Cmyk,
        ..Setup::default()
    };
    doc.begin("Unit System");
    doc.apply(Edit::SetSetup(print)).unwrap();
    doc.commit();
    assert_eq!(doc.setup(), print);
    assert!(doc.is_changed());
    assert_ne!(doc.revision(), revision);
    assert_eq!(doc.outline_revision(), outline);
    assert_eq!(doc.undo_labels().last(), Some("Unit System"));
    assert!(doc.undo());
    assert_eq!(doc.setup(), Setup::default());
    assert!(doc.redo());
    assert_eq!(doc.setup(), print);
}

#[test]
fn the_last_step_keeps_its_number_through_a_rollback_and_a_redo() {
    let (mut doc, page) = ops::new_document().unwrap();
    doc.reset_history();
    assert_eq!(doc.last_step(), None);
    ops::rename(&mut doc, page.page, "Sheet").unwrap();
    let first = doc.last_step();
    assert!(first.is_some());
    // An edit rolled back makes no step.
    let revision = doc.revision();
    doc.begin("Rename");
    ops::rename(&mut doc, page.page, "Cover").unwrap();
    doc.cancel();
    assert_ne!(doc.revision(), revision);
    assert_eq!(doc.last_step(), first);
    // A step of its own number, whatever it is; undone, the first is the last again.
    ops::rename(&mut doc, page.page, "Cover").unwrap();
    let second = doc.last_step();
    assert_ne!(second, first);
    assert!(doc.undo());
    assert_eq!(doc.last_step(), first);
    assert!(doc.redo());
    assert_eq!(doc.last_step(), second);
    // Another in its place is another step.
    assert!(doc.undo());
    ops::rename(&mut doc, page.page, "Cover").unwrap();
    assert!(![first, second].contains(&doc.last_step()));
}
