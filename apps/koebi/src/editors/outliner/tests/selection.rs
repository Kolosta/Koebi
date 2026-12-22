//! The selection the Outliner shares with the session and the other editors.

use koebi_ui::PointerButton;

use super::*;

#[test]
fn clicks_select_objects_and_collections_in_the_session() {
    let sample = sample();
    let (sky, tree, sun, front) = (sample.sky, sample.tree, sample.sun, sample.front);
    let mut harness = Harness::new(sample.document);
    harness.click(harness.row(Target::Object(tree), 0), Modifiers::NONE);
    assert_eq!(harness.selected(), [tree]);
    assert_eq!(harness.active(), Some(tree));
    // An object in two collections: one click selects both its rows.
    harness.click(harness.row(Target::Object(sky), 1), PRIMARY);
    harness.frame();
    assert_eq!(harness.rows_selected(Target::Object(sky)), [true, true]);
    assert_eq!(harness.active(), Some(sky));
    // Alt adds Sun and leaves Sky active.
    harness.click(harness.row(Target::Object(sun), 0), Modifiers::LEFT_ALT);
    let mut expected = vec![sky, tree, sun];
    expected.sort_unstable();
    assert_eq!(harness.selected(), expected);
    assert_eq!(harness.active(), Some(sky));
    // A collection is selected as objects are, and a plain click selects it alone.
    harness.click(harness.row(Target::Collection(front), 0), Modifiers::NONE);
    let selection = harness.document().selection();
    assert_eq!(selection.collections(), [front]);
    assert_eq!(selection.objects(), []);
    // A click below the rows deselects everything.
    let below = Vec2::new(120.0, harness.rect.max.y - 4.0);
    harness.click(below, Modifiers::NONE);
    assert!(harness.document().selection().is_empty());
}

#[test]
fn a_right_click_leaves_the_selection_and_another_editor_s_shows_at_once() {
    let sample = sample();
    let (tree, leaf) = (sample.tree, sample.leaf);
    let mut harness = Harness::new(sample.document);
    harness.click(harness.row(Target::Object(tree), 0), Modifiers::NONE);
    let at = harness.row(Target::Object(leaf), 0);
    harness.input.pointer_moved(at);
    harness.frame();
    for down in [true, false] {
        harness.input.button(PointerButton::Secondary, down, at);
        harness.frame();
    }
    assert_eq!(harness.selected(), [tree]);
    // A viewport selects Leaf: the Outliner shows it at once, Leaf's row active.
    harness.select_elsewhere(&[leaf]);
    harness.frame();
    assert_eq!(harness.rows_selected(Target::Object(leaf)), [true]);
    assert_eq!(harness.rows_selected(Target::Object(tree)), [false]);
    let leaf_row = harness.key(Target::Object(leaf));
    assert_eq!(harness.view.list.active(), Some(leaf_row));
}

#[test]
fn ctrl_deselects_an_object_listed_twice_from_either_of_its_rows() {
    // Regression test: the row left selected kept the object selected, and the rows no longer
    // showed the session's selection.
    let sample = sample();
    let (sky, tree) = (sample.sky, sample.tree);
    let mut harness = Harness::new(sample.document);
    harness.click(harness.row(Target::Object(tree), 0), Modifiers::NONE);
    harness.click(harness.row(Target::Object(sky), 0), PRIMARY);
    harness.frame();
    assert_eq!(harness.rows_selected(Target::Object(sky)), [true, true]);
    harness.click(harness.row(Target::Object(sky), 1), PRIMARY);
    harness.frame();
    assert_eq!(harness.selected(), [tree]);
    assert_eq!(harness.rows_selected(Target::Object(sky)), [false, false]);
}

#[test]
fn a_page_s_row_makes_it_active_and_the_project_s_selects_nothing() {
    let sample = sample();
    let tree = sample.tree;
    let mut harness = Harness::new(sample.document);
    let page = harness
        .view
        .rows
        .rows()
        .iter()
        .find_map(|row| match row.target {
            Target::Page(page) => Some(page),
            _ => None,
        })
        .unwrap();
    harness.click(harness.row(Target::Object(tree), 0), Modifiers::NONE);
    harness.click(harness.row(Target::Page(page), 0), PRIMARY);
    harness.frame();
    // The active object stays; the page's row shows no selection the session does not hold.
    assert_eq!(harness.document().selection().page(), Some(page));
    assert_eq!(harness.active(), Some(tree));
    assert_eq!(harness.rows_selected(Target::Page(page)), [false]);
    harness.click(harness.row(Target::Project, 0), Modifiers::NONE);
    harness.frame();
    assert_eq!(harness.selected(), []);
    assert_eq!(harness.rows_selected(Target::Project), [false]);
}
