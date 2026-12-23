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
    harness.unfold(Target::Object(tree));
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

/// The sample's Outliner, its search typed: the clouds and what they lie under listed.
fn searching(sample: Sample, search: &str) -> Harness {
    let mut harness = Harness::new(sample.document);
    harness.view.search.push_str(search);
    harness.frame();
    harness
}

#[test]
fn ctrl_keeps_what_a_search_leaves_out_selected_and_a_plain_click_drops_it() {
    let sample = sample();
    let (sun, tree, clouds) = (sample.sun, sample.tree, sample.clouds);
    let mut harness = searching(sample, "cloud");
    harness.select_elsewhere(&[sun, tree]);
    harness.frame();
    // Ctrl adds the clouds; Sun and Tree, which the search leaves out, stay selected.
    harness.click(harness.row(Target::Object(clouds), 0), PRIMARY);
    let mut expected = vec![sun, tree, clouds];
    expected.sort_unstable();
    assert_eq!(harness.selected(), expected);
    assert_eq!(harness.active(), Some(clouds));
    // A plain click selects the clouds alone.
    harness.click(harness.row(Target::Object(clouds), 0), Modifiers::NONE);
    assert_eq!(harness.selected(), [clouds]);
}

#[test]
fn the_active_row_follows_the_active_object_among_the_rows_listed() {
    let sample = sample();
    let (sky, sun) = (sample.sky, sample.sun);
    let mut harness = Harness::new(sample.document);
    // Sky lies in Back and in Front: a click on its second row keeps that one active.
    harness.click(harness.row(Target::Object(sky), 1), Modifiers::NONE);
    let rows = &harness.view.rows;
    let keys: Vec<u64> = rows
        .rows()
        .iter()
        .filter(|row| row.target == Target::Object(sky))
        .map(|row| row.key)
        .collect();
    assert_eq!(harness.view.list.active(), keys.get(1).copied());
    // The search's list starts on its first row listed.
    harness.view.search.push_str("sky");
    harness.frame();
    let active = harness.view.current().active();
    assert_eq!(active, keys.first().copied());
    assert!(listed_rows(&harness).contains(&active.expect("an active row")));
    // Back to the whole list: the row clicked is active again.
    harness.view.search.clear();
    harness.frame();
    assert_eq!(harness.view.list.active(), keys.get(1).copied());
    // Another object made active elsewhere: its row.
    harness.select_elsewhere(&[sun]);
    harness.frame();
    assert_eq!(
        harness.view.list.active(),
        Some(harness.key(Target::Object(sun)))
    );
}

/// The keys of the rows listed.
fn listed_rows(harness: &Harness) -> Vec<u64> {
    let view = &harness.view;
    view.listing
        .listed()
        .iter()
        .filter_map(|listed| view.rows.at(listed.row).map(|row| row.key))
        .collect()
}
