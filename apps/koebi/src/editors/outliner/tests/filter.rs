//! What the filter and the search list: the kinds and states kept, what is left out giving
//! its place, what the search finds, and the list a search has of its own.

use super::super::filter::{Filter, Kinds, Listing, State};
use super::*;

/// The rows `filter` and `search` list in `document`, indented by the depth they show at, a
/// star after those the search found.
fn listed(document: &Document, filter: Filter, search: &str) -> Vec<String> {
    let mut rows = Rows::default();
    rows.build(document, filter.collections());
    let mut listing = Listing::default();
    listing.list(&rows, document, filter, search);
    listing
        .listed()
        .iter()
        .map(|listed| {
            let row = rows.at(listed.row).expect("a row listed is a row");
            let name = match row.target {
                Target::Project => "(project)",
                _ => rows.name(row),
            };
            let found = if listed.found { " *" } else { "" };
            format!("{}{name}{found}", "  ".repeat(usize::from(listed.depth)))
        })
        .collect()
}

/// The default filter without `kinds`.
fn without(kinds: Kinds) -> Filter {
    Filter {
        kinds: Kinds::ALL.with(kinds, false),
        ..Filter::default()
    }
}

/// The default filter keeping the objects in `state`, or out of it.
fn in_state(state: State, invert: bool) -> Filter {
    Filter {
        state,
        invert,
        ..Filter::default()
    }
}

#[test]
fn by_default_every_row_is_listed_as_built() {
    let sample = sample();
    let mut rows = Rows::default();
    rows.build(&sample.document, true);
    assert_eq!(
        listed(&sample.document, Filter::default(), ""),
        outline(&rows)
    );
    assert!(!Filter::default().filters());
}

#[test]
fn what_the_filter_leaves_out_gives_its_place_to_what_lies_under_it() {
    let sample = sample();
    let document = &sample.document;
    // Without groups, the clouds rise to the group's place.
    let groups = listed(document, without(Kinds::GROUPS), "");
    assert_eq!(groups[10..13], ["  Cloud A", "  Cloud B", "  Moon"]);
    // Without objects, groups, collections and pages stay: the clouds and Leaf go with the rest.
    assert_eq!(
        listed(document, without(Kinds::OBJECTS), ""),
        [
            "(project)",
            "  Back",
            "    Far",
            "  Front",
            "  Clouds",
            "  Page 1"
        ]
    );
    assert_eq!(
        listed(document, without(Kinds::PAGES), "")
            .last()
            .map(String::as_str),
        Some("  Sun")
    );
    assert!(without(Kinds::PAGES).filters());
}

#[test]
fn without_collections_every_object_lies_at_the_top_once() {
    let sample = sample();
    assert_eq!(
        listed(&sample.document, without(Kinds::COLLECTIONS), ""),
        [
            "(project)",
            "  Clouds",
            "    Cloud A",
            "    Cloud B",
            "  Ground",
            "  Hill",
            "  Moon",
            "  Sky",
            "  Sun",
            "  Tree",
            "    Leaf",
            "  Page 1",
        ]
    );
}

#[test]
fn states_keep_the_objects_in_them_or_out_of_them() {
    let sample = sample();
    let mut session = Session::new(sample.document);
    let mut selection = session.document().selection().clone();
    selection.clear();
    selection.select(sample.sky);
    selection.select(sample.leaf);
    session.select(Owner(1), selection).unwrap();
    let document = session.document();
    // Moon's eye is closed.
    let visible = listed(document, in_state(State::Visible, false), "");
    assert!(!visible.iter().any(|row| row.ends_with("Moon")));
    assert_eq!(visible.len(), 15);
    assert_eq!(
        listed(document, in_state(State::Visible, true), ""),
        [
            "(project)",
            "  Back",
            "    Far",
            "  Front",
            "  Moon",
            "  Page 1"
        ]
    );
    // Leaf, selected without Tree, rises to Tree's place.
    assert_eq!(
        listed(document, in_state(State::Selected, false), ""),
        [
            "(project)",
            "  Back",
            "    Far",
            "    Sky",
            "  Front",
            "    Sky",
            "    Leaf",
            "  Page 1"
        ]
    );
    assert_eq!(
        listed(document, in_state(State::Active, false), "")[4],
        "    Leaf"
    );
    // Moon is hidden: nothing selects it at once.
    let selectable = listed(document, in_state(State::Selectable, true), "");
    assert_eq!(selectable[4], "  Moon");
    // Inverting every state changes nothing.
    let mut rows = Rows::default();
    rows.build(document, true);
    assert_eq!(
        listed(document, in_state(State::All, true), ""),
        outline(&rows)
    );
    assert!(!in_state(State::All, true).filters());
    assert!(in_state(State::Active, false).filters());
}

#[test]
fn the_search_lists_what_it_finds_and_what_that_lies_under() {
    let sample = sample();
    let document = &sample.document;
    assert_eq!(
        listed(document, Filter::default(), "LEA"),
        ["(project)", "  Front", "    Tree", "      Leaf *"]
    );
    assert_eq!(
        listed(document, Filter::default(), " sky "),
        ["(project)", "  Back", "    Sky *", "  Front", "    Sky *"]
    );
    // A collection found shows without what it holds.
    assert_eq!(
        listed(document, Filter::default(), "far"),
        ["(project)", "  Back", "    Far *"]
    );
    assert_eq!(listed(document, Filter::default(), "zzz"), ["(project)"]);
    // The filter comes first: a group it leaves out is not found, its members are.
    assert_eq!(
        listed(document, without(Kinds::GROUPS), "cloud"),
        ["(project)", "  Cloud A *", "  Cloud B *"]
    );
}

/// The keys of the rows the Outliner of `harness` lists, in order.
fn listed_keys(harness: &Harness) -> Vec<u64> {
    let view = &harness.view;
    view.listing
        .listed()
        .iter()
        .map(|listed| view.rows.at(listed.row).expect("a row").key)
        .collect()
}

#[test]
fn a_search_typed_in_the_bar_has_a_list_of_its_own() {
    let sample = sample();
    let (clouds, cloud) = (sample.clouds, Target::Object(sample.clouds));
    let mut harness = Harness::new(sample.document).with_bar();
    let folded = harness.key(cloud);
    harness.view.list.set_folded(folded, true);
    harness.frame();
    // A click on the field, then a search.
    let bar = harness.bar.expect("a bar");
    harness.click(Vec2::new(bar.min.x + 60.0, bar.center().y), Modifiers::NONE);
    harness.input.typed("cloud");
    harness.frame();
    harness.frame();
    assert_eq!(harness.view.search, "cloud");
    assert_eq!(listed_keys(&harness).len(), 4);
    // The search's list folds nothing: the clouds show; the whole list keeps its fold.
    assert!(!harness.view.found.is_folded(folded));
    assert!(harness.view.list.is_folded(folded));
    // What is selected in the search's list is the session's, and shows in the whole list.
    let at = harness.rect.min + Vec2::new(120.0, harness.styles.list.row_height * 1.5);
    harness.click(at, Modifiers::NONE);
    assert_eq!(harness.selected(), [clouds]);
    harness.view.search.clear();
    harness.frame();
    assert_eq!(listed_keys(&harness).len(), 16);
    assert!(harness.view.list.is_folded(folded));
    assert_eq!(harness.rows_selected(cloud), [true]);
}

#[test]
fn the_filter_s_popup_keeps_and_leaves_out_kinds_and_states() {
    let mut harness = Harness::new(sample().document).with_bar();
    let bar = harness.bar.expect("a bar");
    let button = WidgetId::new("outliner")
        .with(u64::from_le_bytes(*b"top-bar\0"))
        .with(2);
    harness.click(
        Vec2::new(bar.max.x - bar.height() * 0.5, bar.center().y),
        Modifiers::NONE,
    );
    let click = |harness: &mut Harness, part: u64| {
        let rect = harness
            .state
            .widget_rect(button.with(part))
            .expect("the popup shows");
        harness.click(rect.center(), Modifiers::NONE);
    };
    // Groups, then the Selected state: nothing selected, the clouds rise and go.
    click(&mut harness, 11);
    assert!(!harness.view.filter.kinds.contains(Kinds::GROUPS));
    click(&mut harness, 22);
    assert_eq!(harness.view.filter.state, State::Selected);
    assert_eq!(listed_keys(&harness).len(), 5);
    // Invert: every object but none selected.
    click(&mut harness, 30);
    assert!(harness.view.filter.invert);
    assert_eq!(listed_keys(&harness).len(), 15);
}

#[test]
fn steady_frames_with_the_bar_a_search_and_a_filter_allocate_nothing() {
    let mut harness = Harness::new(sample().document).with_bar();
    harness.view.search.push('o');
    harness.view.filter.state = State::Visible;
    harness.input.pointer_moved(harness.rect.center());
    // The first frames list the rows and size what they reuse.
    for _ in 0..3 {
        harness.frame();
    }
    assert!(listed_keys(&harness).len() > 1);
    let (count, ()) = koebi_testkit::allocations(|| harness.frame());
    assert_eq!(
        count, 0,
        "a steady frame of a filtered Outliner allocates nothing"
    );
}
