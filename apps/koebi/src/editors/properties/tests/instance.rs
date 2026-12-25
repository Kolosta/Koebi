//! The Instance panel: shown for an instance only, its source picked from a list searched by
//! name, the parts it copies of its source's set in one step each and held as driven, Make
//! Single; its steady frames, its labels and its image.

use koebi_doc::kinds::path_object;
use koebi_doc::ops::Copies;

use super::*;

/// The id of the Instance panel's part `part`.
fn instance(part: u64) -> WidgetId {
    ID.with(ids::INSTANCE).with(part)
}

/// A document of [`document`]'s square and a linked duplicate of it, active: the square and the
/// instance.
fn instanced() -> (Document, NodeId, NodeId) {
    let (mut document, [square, _]) = document(0);
    let shift = Vector::new(30.0, 0.0);
    let copy = ops::duplicate_linked(&mut document, &[square], shift).unwrap()[0].copy;
    let mut selection = Selection::default();
    selection.select(copy);
    document.select(selection, "Select");
    (document, square, copy)
}

#[test]
fn the_instance_panel_shows_for_an_instance_only() {
    let (document, square, _) = instanced();
    let mut harness = Harness::new(document);
    let source = instance(instance_ids::SOURCE).with(0);
    assert!(harness.state.widget_rect(source).is_some());
    harness.activate(square);
    harness.frame();
    assert!(harness.state.widget_rect(source).is_none());
}

#[test]
fn the_source_is_picked_from_the_path_objects_whose_link_closes_no_loop() {
    let (mut document, square, copy) = instanced();
    let shift = Vector::new(0.0, 40.0);
    let target = ops::duplicate(&mut document, &[square], shift).unwrap()[0].copy;
    ops::rename(&mut document, target, "Target").unwrap();
    // Masked by the instance, it draws from it: it may not be its source.
    let masked = ops::duplicate(&mut document, &[square], -shift).unwrap()[0].copy;
    ops::rename(&mut document, masked, "Masked").unwrap();
    ops::use_as_mask(&mut document, &[copy], masked).unwrap();
    let mut harness = Harness::new(document);
    let row = instance(instance_ids::SOURCE);
    harness.click(row.with(0));
    let found = harness.view.source.found();
    assert!(
        found.contains(&square) && found.contains(&target),
        "{found:?}"
    );
    assert!(
        !found.contains(&masked) && !found.contains(&copy),
        "{found:?}"
    );
    let names: Vec<String> = found.iter().map(|&object| harness.name(object)).collect();
    assert!(names.is_sorted(), "{names:?}");
    harness.input.trigger(&MENU_CLOSE);
    harness.frame();
    // Copying its source's location, it copies the new one's.
    harness.click(instance(instance_ids::LOCATION));
    // The panels below the Transform panel slide as it shows the location's source.
    harness.settle();
    let steps = harness.steps();
    harness.pick(row.with(0), "targ");
    assert_eq!(ops::source_of(harness.document(), copy), Some(target));
    assert_eq!(harness.steps(), steps + 1);
    assert_eq!(harness.last_step(), Some("Set Source"));
    assert!(ops::copies(harness.document(), copy).location);
    assert_eq!(harness.local(copy).location, harness.local(target).location);
    // The eyedropper refuses the masked object; pressed again, it gives up.
    let steps = harness.steps();
    assert!(!harness.eyedrop(row.with(1), masked));
    harness.click(row.with(1));
    assert!(!harness.picking.is_picking());
    assert_eq!(harness.steps(), steps);
    // A press on another control ends it too, doing nothing else: the copy toggles stay.
    harness.click(row.with(1));
    assert!(harness.picking.is_picking());
    let copied = ops::copies(harness.document(), copy);
    harness.click(instance(instance_ids::ROTATION));
    assert!(!harness.picking.is_picking());
    assert_eq!(ops::copies(harness.document(), copy), copied);
    assert_eq!(harness.steps(), steps);
    // It takes the square back, in one step.
    assert!(harness.eyedrop(row.with(1), square));
    assert_eq!(ops::source_of(harness.document(), copy), Some(square));
    assert_eq!(harness.steps(), steps + 1);
}

#[test]
fn copying_a_part_links_it_in_one_step_and_holds_it_where_the_source_puts_it() {
    let (document, _, copy) = instanced();
    let mut harness = Harness::new(document);
    let steps = harness.steps();
    harness.click(instance(instance_ids::LOCATION));
    // The panels below the Transform panel slide as it shows the location's source.
    harness.settle();
    harness.click(instance(instance_ids::SCALE));
    let copies = Copies {
        location: true,
        rotation: false,
        scale: true,
    };
    assert_eq!(ops::copies(harness.document(), copy), copies);
    let labels: Vec<_> = harness.document().undo_labels().skip(steps).collect();
    assert_eq!(labels, ["Copy Location", "Copy Scale"]);
    // It lies where the square does; the Transform panel's location waits: what shows is the
    // link's.
    let at = Vector::new(40.0, 30.0);
    assert_eq!(harness.local(copy).location, at);
    let steps = harness.steps();
    harness.type_in(field(0), "100");
    assert_eq!(harness.local(copy).location, at);
    assert_eq!(harness.steps(), steps);
    // No longer copied, it stays where it lies, and its location is its own again.
    harness.click(instance(instance_ids::LOCATION));
    assert!(!ops::copies(harness.document(), copy).location);
    assert_eq!(harness.local(copy).location, at);
    harness.type_in(field(0), "100");
    assert_eq!(harness.local(copy).location.x, 100.0);
}

#[test]
fn make_single_makes_the_instance_an_object_of_its_own() {
    let (document, _, copy) = instanced();
    let mut harness = Harness::new(document);
    harness.click(instance(instance_ids::SINGLE));
    let kind = harness.document().graph().node(copy).unwrap().kind().id();
    assert_eq!(kind, path_object::KIND.id);
    assert_eq!(harness.last_step(), Some("Make Single"));
    // The panel gives way to the path object's.
    harness.frame();
    assert!(
        harness
            .state
            .widget_rect(instance(instance_ids::SOURCE))
            .is_none()
    );
}

#[test]
fn a_steady_frame_of_the_instance_panel_allocates_nothing() {
    let (document, square, _) = instanced();
    let mut harness = Harness::new(document);
    harness.click(instance(instance_ids::ROTATION));
    for _ in 0..3 {
        harness.frame();
    }
    let (count, ()) = koebi_testkit::allocations(|| harness.frame());
    assert_eq!(
        count, 0,
        "a steady frame of the Instance panel allocates nothing"
    );
    // Its source's list open, searching.
    harness.click(instance(instance_ids::SOURCE).with(0));
    harness.input.typed("squ");
    for _ in 0..3 {
        harness.frame();
    }
    assert_eq!(harness.view.source.found(), [square]);
    let (count, ()) = koebi_testkit::allocations(|| harness.frame());
    assert_eq!(
        count, 0,
        "a steady frame searching the sources allocates nothing"
    );
}

#[test]
fn the_instance_panel_cuts_no_label_in_any_language() {
    for language in koebi_i18n::languages() {
        koebi_i18n::with_language(language, || {
            let (document, _, _) = instanced();
            let mut harness = Harness::new(document);
            harness.frame();
            let cut: Vec<_> = harness.state.truncated_labels().collect();
            assert!(cut.is_empty(), "{}: {cut:?}", language.code());
        });
    }
}

#[test]
fn the_instance_panel_golden() {
    // Its location copied, the Transform panel folded.
    let (document, _, _) = instanced();
    let mut harness = Harness::sized(document, 240.0);
    harness.view.fold(Panel::Transform);
    harness.frame();
    harness.frame();
    harness.click(instance(instance_ids::LOCATION));
    for _ in 0..3 {
        harness.frame();
    }
    assert!(
        harness
            .state
            .widget_rect(instance(instance_ids::SINGLE))
            .is_some()
    );
    assert_golden(&mut harness, "properties_instance");
}

#[test]
fn the_source_s_list_cuts_no_label_in_any_language() {
    for language in koebi_i18n::languages() {
        koebi_i18n::with_language(language, || {
            let (document, _, _) = instanced();
            let mut harness = Harness::new(document);
            harness.click(instance(instance_ids::SOURCE).with(0));
            harness.input.typed("nothing at all");
            harness.frame();
            harness.frame();
            let cut: Vec<_> = harness.state.truncated_labels().collect();
            assert!(cut.is_empty(), "{}: {cut:?}", language.code());
        });
    }
}

#[test]
fn the_source_s_list_golden() {
    // Searched for "s": the squares, the instance's own marked, the circle left out.
    let (mut document, square, _) = instanced();
    for (name, shift) in [("Small Square", 40.0), ("Circle", -40.0)] {
        let copy = ops::duplicate(&mut document, &[square], Vector::new(0.0, shift)).unwrap();
        ops::rename(&mut document, copy[0].copy, name).unwrap();
    }
    let mut harness = Harness::sized(document, 240.0);
    harness.view.fold(Panel::Transform);
    harness.frame();
    harness.frame();
    harness.click(instance(instance_ids::SOURCE).with(0));
    harness.input.typed("s");
    for _ in 0..3 {
        harness.frame();
    }
    assert_golden(&mut harness, "properties_source_list");
}
