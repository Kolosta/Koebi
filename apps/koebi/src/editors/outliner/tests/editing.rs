//! What the Outliner edits: toggles, names, Delete; its keys; its steady frames.

use koebi_ui::{TEXT_CANCEL, TEXT_CONFIRM};

use super::*;
use crate::editors::outliner::{FOLD_ALL, SHOW_ACTIVE, UNFOLD_ALL};

#[test]
fn eyes_and_selectable_toggles_switch_in_one_step_each() {
    let sample = sample();
    let (moon, back, far) = (sample.moon, sample.back, sample.far);
    let mut harness = Harness::new(sample.document);
    let steps = harness.steps();
    harness.click(harness.toggle(Target::Object(moon), 0.0), Modifiers::NONE);
    assert!(ops::visibility(harness.document(), moon).unwrap().visible);
    assert_eq!(harness.steps(), steps + 1);
    // A click on a toggle selects nothing.
    assert_eq!(harness.selected(), []);
    harness.click(
        harness.toggle(Target::Collection(back), 0.0),
        Modifiers::NONE,
    );
    harness.click(
        harness.toggle(Target::Collection(back), 1.0),
        Modifiers::NONE,
    );
    let collection = harness.document().collections().get(back).unwrap();
    assert!(!collection.visible && !collection.selectable);
    assert_eq!(harness.steps(), steps + 3);
    // What Back holds dims at once.
    harness.frame();
    let rows = &harness.view.rows;
    assert!(rows.of(key(rows, Target::Collection(far))).unwrap().dimmed);
}

#[test]
fn a_double_click_renames_in_one_step_and_escape_keeps_the_name() {
    let sample = sample();
    let (sun, front) = (sample.sun, sample.front);
    let mut harness = Harness::new(sample.document);
    // The first click selects, a step of its own.
    harness.double_click(harness.row(Target::Object(sun), 0));
    assert!(harness.view.list.renaming().is_some());
    let steps = harness.steps();
    harness.input.typed("Star");
    harness.frame();
    harness.input.trigger(&TEXT_CONFIRM);
    harness.frame();
    let name = harness.document().graph().node(sun).unwrap().name.clone();
    assert_eq!(name, "Star");
    assert_eq!(harness.steps(), steps + 1);
    assert_eq!(harness.document().undo_labels().last(), Some("Rename"));
    // Escape: the collection keeps its name, and no step is made.
    harness.double_click(harness.row(Target::Collection(front), 0));
    let steps = harness.steps();
    harness.input.typed("Near");
    harness.frame();
    harness.input.trigger(&TEXT_CANCEL);
    harness.frame();
    let collection = harness.document().collections().get(front).unwrap();
    assert_eq!(collection.name, "Front");
    assert_eq!(harness.steps(), steps);
}

#[test]
fn delete_takes_the_selected_objects_and_collections_in_one_step() {
    let sample = sample();
    let (sun, front, tree, leaf) = (sample.sun, sample.front, sample.tree, sample.leaf);
    let mut harness = Harness::new(sample.document);
    harness.click(harness.row(Target::Object(sun), 0), Modifiers::NONE);
    harness.click(harness.row(Target::Collection(front), 0), PRIMARY);
    let steps = harness.steps();
    harness.trigger(&crate::operations::outliner::DELETE);
    let document = harness.document();
    assert!(document.graph().node(sun).is_none());
    assert!(document.collections().get(front).is_none());
    // What the collection held stays in the document.
    assert!(document.graph().node(tree).is_some() && document.graph().node(leaf).is_some());
    assert!(document.selection().is_empty());
    assert_eq!(harness.steps(), steps + 1);
    harness.frame();
    let rows = harness.view.rows.rows();
    assert!(rows.iter().all(|row| row.target != Target::Object(sun)));
}

#[test]
fn show_active_unfolds_what_holds_the_active_row_and_folds_go_all_at_once() {
    let sample = sample();
    let (leaf, tree, front, clouds) = (sample.leaf, sample.tree, sample.front, sample.clouds);
    let mut harness = Harness::new(sample.document);
    harness.trigger(&FOLD_ALL);
    let folded = |harness: &Harness, target| harness.view.list.is_folded(harness.key(target));
    assert!(folded(&harness, Target::Object(tree)));
    assert!(folded(&harness, Target::Object(clouds)));
    // The project stays open: what it holds shows, folded.
    assert!(!folded(&harness, Target::Project));
    // Leaf active, then Numpad .: what holds its row unfolds, and it is the list's active row.
    harness.select_elsewhere(&[leaf]);
    harness.trigger(&SHOW_ACTIVE);
    assert!(!folded(&harness, Target::Object(tree)));
    assert!(!folded(&harness, Target::Collection(front)));
    assert!(folded(&harness, Target::Object(clouds)));
    let leaf_row = harness.key(Target::Object(leaf));
    assert_eq!(harness.view.list.active(), Some(leaf_row));
    // One row unfolded: Fold all folds them all again; then Unfold all opens them all.
    harness.trigger(&FOLD_ALL);
    assert!(folded(&harness, Target::Object(tree)));
    harness.trigger(&UNFOLD_ALL);
    assert!(!folded(&harness, Target::Object(tree)));
    assert!(!folded(&harness, Target::Object(clouds)));
}

#[test]
fn steady_frames_of_the_outliner_allocate_nothing() {
    let sample = sample();
    let sky = sample.sky;
    let mut harness = Harness::new(sample.document);
    harness.click(harness.row(Target::Object(sky), 0), Modifiers::NONE);
    harness
        .input
        .pointer_moved(harness.row(Target::Object(sky), 1));
    // The first frames lay the rows out and size what they reuse.
    for _ in 0..3 {
        harness.frame();
    }
    let (count, ()) = koebi_testkit::allocations(|| harness.frame());
    assert_eq!(count, 0, "a steady frame of the Outliner allocates nothing");
}

#[test]
fn an_eye_marks_the_rows_again_and_only_an_edit_of_the_outline_builds_them_again() {
    let sample = sample();
    let (moon, sun) = (sample.moon, sample.sun);
    let mut harness = Harness::new(sample.document);
    let built = harness.view.built;
    let dimmed = |harness: &Harness, object| {
        let rows = &harness.view.rows;
        rows.of(key(rows, Target::Object(object))).unwrap().dimmed
    };
    assert!(dimmed(&harness, moon));
    harness.click(harness.toggle(Target::Object(moon), 0.0), Modifiers::NONE);
    harness.frame();
    assert!(!dimmed(&harness, moon));
    assert_eq!(harness.view.built, built);
    // A name is part of the outline: the rows are built again.
    harness
        .session
        .run("Rename", |document| ops::rename(document, sun, "Star"))
        .unwrap();
    harness.frame();
    assert_ne!(harness.view.built, built);
}

#[test]
fn a_rename_is_kept_by_a_click_elsewhere() {
    let sample = sample();
    let (sun, tree) = (sample.sun, sample.tree);
    let mut harness = Harness::new(sample.document);
    harness.double_click(harness.row(Target::Object(sun), 0));
    harness.input.typed("Star");
    harness.frame();
    harness.click(harness.row(Target::Object(tree), 0), Modifiers::NONE);
    let name = harness.document().graph().node(sun).unwrap().name.clone();
    assert_eq!(name, "Star");
    assert_eq!(harness.view.list.renaming(), None);
}

#[test]
fn delete_waits_for_a_selection_and_for_another_editor_s_gesture() {
    use crate::operations::Operation as _;
    use crate::operations::outliner::Delete;
    let sample = sample();
    let sun = sample.sun;
    let mut harness = Harness::new(sample.document);
    assert!(!Delete.poll(&harness.session));
    harness.select_elsewhere(&[sun]);
    assert!(Delete.poll(&harness.session));
    harness.session.begin(Owner(1), "Move").unwrap();
    assert!(!Delete.poll(&harness.session));
    // Triggered then, it deletes nothing.
    harness.trigger(&crate::operations::outliner::DELETE);
    assert!(harness.document().graph().node(sun).is_some());
}

#[test]
fn another_document_shows_as_first_met() {
    let sample = sample();
    let (back, tree) = (Target::Collection(sample.back), Target::Object(sample.tree));
    let mut harness = Harness::new(sample.document);
    let (folded, unfolded) = (harness.key(back), harness.key(tree));
    harness.view.list.set_folded(folded, true);
    harness.unfold(tree);
    // Another document, made at another time: its ids, and its rows' keys, are the same; the
    // folds asked of the first mean nothing there, and its objects start folded again.
    harness.session.replace(super::sample().document);
    harness.generation += 1;
    harness.made += 1;
    harness.frame();
    assert_eq!(harness.key(back), folded);
    assert!(!harness.view.list.is_folded(folded));
    assert!(harness.view.list.is_folded(unfolded));
}

/// Review of #377: the same document opened again (another generation, made at the same
/// time) keeps the folds asked of it.
#[test]
fn the_same_document_opened_again_keeps_its_folds() {
    let sample = sample();
    let (back, tree) = (Target::Collection(sample.back), Target::Object(sample.tree));
    let mut harness = Harness::new(sample.document);
    let (folded, unfolded) = (harness.key(back), harness.key(tree));
    harness.view.list.set_folded(folded, true);
    harness.unfold(tree);
    harness.session.replace(super::sample().document);
    harness.generation += 1;
    harness.frame();
    assert!(harness.view.list.is_folded(folded));
    assert!(!harness.view.list.is_folded(unfolded));
}

#[test]
fn show_active_scrolls_the_active_row_to_the_middle() {
    let sample = sample();
    let leaf = sample.leaf;
    // Rows of 20 in 120: Leaf, the eleventh once Tree unfolds (under Tree's fill), 200 down,
    // has its middle 150 below the top shown.
    let mut harness = Harness::sized(sample.document, 120.0);
    let row = harness.styles.list.row_height;
    harness.select_elsewhere(&[leaf]);
    harness.trigger(&SHOW_ACTIVE);
    harness.frame();
    let middle = row * 10.5 - 60.0;
    assert_eq!(harness.view.list.scroll().offset().y, middle);
}
