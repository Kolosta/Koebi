//! What the filter and the search list: the kinds and states kept, what is left out giving
//! its place, what the search finds, the pages a synced viewport shows, the lists the search
//! and the rows without collections have of their own, and the bar's popup.

use koebi_i18n::trc;

use super::super::bar;
use super::super::filter::{Filter, Kinds, Listing, State};
use super::super::rows::Layout;
use super::*;

/// The rows `filter` and `search` list in `document`, indented by the depth they show at, a
/// star after those the search found; those of what objects hold aside, as [`outline`] leaves
/// them.
fn listed(document: &Document, filter: Filter, search: &str) -> Vec<String> {
    listed_on(document, filter, search, None)
}

/// The same, only the pages of `pages` (sorted) and their objects when it is given.
fn listed_on(
    document: &Document,
    filter: Filter,
    search: &str,
    pages: Option<&[NodeId]>,
) -> Vec<String> {
    listed_in(document, Mode::Collections, (filter, search), pages)
}

/// The same, in `mode`.
pub(super) fn listed_in(
    document: &Document,
    mode: Mode,
    (filter, search): (Filter, &str),
    pages: Option<&[NodeId]>,
) -> Vec<String> {
    let mut rows = Rows::default();
    rows.build(document, mode.layout(filter.collections()));
    let mut listing = Listing::default();
    listing.list(&rows, document, (filter, search), pages);
    listing
        .listed()
        .iter()
        .filter(|listed| {
            rows.at(listed.row)
                .is_some_and(|row| row.target.part().is_none())
        })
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
    rows.build(&sample.document, Layout::Collections);
    assert_eq!(
        listed(&sample.document, Filter::default(), ""),
        outline(&rows)
    );
    assert!(!Filter::default().filters(Layout::Collections));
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
    assert!(without(Kinds::PAGES).filters(Layout::Collections));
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
    rows.build(document, Layout::Collections);
    assert_eq!(
        listed(document, in_state(State::All, true), ""),
        outline(&rows)
    );
    assert!(!in_state(State::All, true).filters(Layout::Collections));
    assert!(in_state(State::Active, false).filters(Layout::Collections));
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
        .map(|listed| view.rows.at(listed.row).expect("a row"))
        .filter(|row| row.target.part().is_none())
        .map(|row| row.key)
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
    // The press ended the search's edit first.
    harness.frame();
    assert_eq!(harness.selected(), [clouds]);
    harness.view.search.clear();
    harness.frame();
    assert_eq!(listed_keys(&harness).len(), 16);
    assert!(harness.view.list.is_folded(folded));
    assert_eq!(harness.rows_selected(cloud), [true]);
}

/// The id of the part `part` of the bar of the Outliner of [`Harness`].
pub(super) fn bar_part(part: u64) -> WidgetId {
    bar::id(WidgetId::new("outliner")).with(part)
}

impl Harness {
    /// A click on the widget `id` drawn in the last frame.
    pub(super) fn click_widget(&mut self, id: WidgetId) {
        let rect = self.state.widget_rect(id).expect("the widget shows");
        self.click(rect.center(), Modifiers::NONE);
    }
}

#[test]
fn the_filter_s_popup_keeps_and_leaves_out_kinds_and_states() {
    let mut harness = Harness::new(sample().document).with_bar();
    let button = bar_part(bar::FILTER_BUTTON);
    harness.click_widget(button);
    // Groups, then the Selected state: nothing selected, the clouds rise and go.
    harness.click_widget(button.with(bar::KIND + 1));
    assert!(!harness.view.filter.kinds.contains(Kinds::GROUPS));
    harness.click_widget(button.with(bar::STATE + 2));
    assert_eq!(harness.view.filter.state, State::Selected);
    assert_eq!(listed_keys(&harness).len(), 5);
    // Invert: every object but none selected.
    harness.click_widget(button.with(bar::INVERT));
    assert!(harness.view.filter.invert);
    assert_eq!(listed_keys(&harness).len(), 15);
    // Groups again.
    harness.click_widget(button.with(bar::KIND + 1));
    assert!(harness.view.filter.kinds.contains(Kinds::GROUPS));
}

#[test]
fn the_popup_s_buttons_show_what_they_keep_from_the_frame_of_the_click_on() {
    // Regression test (#360): a state's button showed unchosen in the frame of its click.
    let mut harness = Harness::new(sample().document).with_bar();
    let button = bar_part(bar::FILTER_BUTTON);
    harness.click_widget(button);
    // Filtering from here on, the filter's button stays the same; the last state is chosen,
    // below the others.
    harness.click_widget(button.with(bar::KIND + 1));
    let last = State::ALL.len() as u64 - 1;
    harness.click_widget(button.with(bar::STATE + last));
    harness.frame();
    let settled = |harness: &mut Harness, part: u64| {
        harness.click_widget(button.with(part));
        let clicked: Vec<_> = harness.scene.rect_fills().collect();
        harness.frame();
        clicked == harness.scene.rect_fills().collect::<Vec<_>>()
    };
    assert!(settled(&mut harness, bar::KIND), "a kind's toggle");
    assert!(
        settled(&mut harness, bar::STATE + 2),
        "a state above the chosen one"
    );
    assert_eq!(harness.view.filter.state, State::Selected);
    assert!(
        settled(&mut harness, bar::STATE + 2),
        "the chosen state again"
    );
    assert_eq!(harness.view.filter.state, State::Selected);
}

#[test]
fn the_bar_and_the_filter_s_popup_cut_no_label_in_any_language() {
    for language in koebi_i18n::languages() {
        koebi_i18n::with_language(language, || {
            let mut harness = Harness::new(sample().document).with_bar();
            let button = bar_part(bar::FILTER_BUTTON);
            harness.click_widget(button);
            harness.frame();
            assert!(
                harness
                    .state
                    .widget_rect(button.with(bar::INVERT))
                    .is_some()
            );
            let cut: Vec<_> = harness.state.truncated_labels().collect();
            assert!(cut.is_empty(), "{}: {cut:?}", language.code());
        });
    }
}

#[test]
fn the_objects_states_are_named_in_their_context() {
    let french = koebi_i18n::find("fr").expect("French");
    koebi_i18n::with_language(french, || {
        for state in State::ALL {
            assert_ne!(trc(State::CONTEXT, state.label()), state.label());
        }
    });
}

/// Whether row `ancestor` of `rows` is one that row `row` lies under.
fn lies_under(rows: &Rows, row: u32, ancestor: u32) -> bool {
    let all = rows.rows();
    let mut depth = all[row as usize].depth;
    for index in (ancestor as usize..row as usize).rev() {
        if all[index].depth < depth {
            if index == ancestor as usize {
                return true;
            }
            depth = all[index].depth;
        }
    }
    false
}

#[test]
fn every_filter_search_and_page_scope_lists_a_tree_under_the_project() {
    let mut sample = sample();
    let document = &mut sample.document;
    let first = koebi_doc::transforms::page_of(document.graph(), sample.sun).expect("a page");
    let second = ops::add_page(document).unwrap();
    ops::add_shape(
        document,
        second.stack,
        Shape::Rectangle(Vector::new(10.0, 10.0)),
    )
    .unwrap();
    let document = &sample.document;
    let mut both = [first, second.page];
    both.sort_unstable();
    // Every page, or those a synced viewport shows: one, the other, both or none.
    let scopes: [Option<&[NodeId]>; 5] = [
        None,
        Some(&[first]),
        Some(&[second.page]),
        Some(&both),
        Some(&[]),
    ];
    let (mut rows, mut listing) = (Rows::default(), Listing::default());
    let each = [
        Kinds::OBJECTS,
        Kinds::GROUPS,
        Kinds::PAGES,
        Kinds::COLLECTIONS,
    ];
    for bits in 0..16_u8 {
        let kinds = each
            .iter()
            .enumerate()
            .fold(Kinds::NONE, |kinds, (bit, kind)| {
                kinds.with(*kind, bits & (1 << bit) != 0)
            });
        rows.build(
            document,
            Mode::Collections.layout(kinds.contains(Kinds::COLLECTIONS)),
        );
        for (state, invert) in State::ALL
            .into_iter()
            .flat_map(|state| [(state, false), (state, true)])
        {
            for (search, pages) in ["", "o", "cloud", "far", "zzz"]
                .into_iter()
                .flat_map(|search| scopes.map(|pages| (search, pages)))
            {
                let filter = Filter {
                    kinds,
                    state,
                    invert,
                };
                listing.list(&rows, document, (filter, search), pages);
                let listed = listing.listed();
                let case = format!("{filter:?}, {search:?}, {pages:?}");
                let first = listed.first().expect("the project's row");
                assert_eq!(
                    rows.at(first.row).map(|row| row.target),
                    Some(Target::Project)
                );
                assert_eq!(first.depth, 0, "{case}");
                for (index, shown) in listed.iter().enumerate().skip(1) {
                    // One level below the last listed row above it at most, under a row it
                    // lies under.
                    let previous = listed[index - 1];
                    assert!(
                        (1..=previous.depth + 1).contains(&shown.depth),
                        "{case}: row {index}"
                    );
                    let parent = listed[..index]
                        .iter()
                        .rev()
                        .find(|above| above.depth + 1 == shown.depth)
                        .expect("a row above, one level up");
                    assert!(
                        lies_under(&rows, shown.row, parent.row),
                        "{case}: row {index}"
                    );
                    // What a search found holds it; what it did not find holds a row found.
                    let row = rows.at(shown.row).expect("a row");
                    if shown.found {
                        assert!(rows.name(row).to_lowercase().contains(search), "{case}");
                    } else if !search.is_empty() {
                        let below = listed[index + 1..]
                            .iter()
                            .take_while(|next| next.depth > shown.depth)
                            .any(|next| next.found);
                        assert!(below, "{case}: row {index}");
                    }
                }
            }
        }
    }
}

#[test]
fn the_rows_without_collections_have_a_list_of_their_own() {
    let sample = sample();
    let (back, clouds) = (
        Target::Collection(sample.back),
        Target::Object(sample.clouds),
    );
    let mut harness = Harness::new(sample.document);
    let back = harness.key(back);
    harness.view.list.set_folded(back, true);
    let collections = |harness: &mut Harness, kept: bool| {
        let kinds = &mut harness.view.filter.kinds;
        *kinds = kinds.with(Kinds::COLLECTIONS, kept);
        harness.frame();
    };
    collections(&mut harness, false);
    // The group starts folded there too.
    let clouds = harness.key(clouds);
    assert!(harness.view.flat.is_folded(clouds));
    harness.view.flat.set_folded(clouds, false);
    harness.frame();
    // Back off and on: each list keeps its folds.
    collections(&mut harness, true);
    assert!(harness.view.list.is_folded(back));
    assert!(harness.view.list.is_folded(clouds));
    collections(&mut harness, false);
    assert!(!harness.view.flat.is_folded(clouds));
}

#[test]
fn a_synced_viewport_keeps_only_the_pages_it_shows_and_their_objects() {
    let mut sample = sample();
    let document = &mut sample.document;
    let first = koebi_doc::transforms::page_of(document.graph(), sample.sun).expect("a page");
    let second = ops::add_page(document).unwrap();
    let star = ops::add_shape(
        document,
        second.stack,
        Shape::Rectangle(Vector::new(10.0, 10.0)),
    )
    .unwrap();
    ops::rename(document, star, "Star").unwrap();
    let document = &sample.document;
    let every = listed(document, Filter::default(), "");
    let on = |pages: &[NodeId]| listed_on(document, Filter::default(), "", Some(pages));
    let both = {
        let mut both = [first, second.page];
        both.sort_unstable();
        both
    };
    assert_eq!(on(&both), every);
    let first_only = on(&[first]);
    assert!(
        !first_only.iter().any(|row| row.contains("Star")),
        "{first_only:?}"
    );
    assert!(first_only.iter().any(|row| row.contains("Sun")));
    let second_only = on(&[second.page]);
    assert!(
        second_only.iter().any(|row| row.contains("Star")),
        "{second_only:?}"
    );
    assert!(
        !second_only
            .iter()
            .any(|row| row.contains("Sun") || row.contains("Page 1"))
    );
    // Nothing shown, nothing but the collections listed.
    assert_eq!(on(&[]), ["(project)", "  Back", "    Far", "  Front"]);
}

#[test]
fn steady_frames_with_the_bar_a_search_and_a_filter_allocate_nothing() {
    let sample = sample();
    let page = koebi_doc::transforms::page_of(sample.document.graph(), sample.sun);
    let mut harness = Harness::new(sample.document).with_bar();
    // The search typed in its field, which keeps the keyboard, synced with a viewport.
    harness.click_widget(bar_part(bar::SEARCH_FIELD));
    harness.input.typed("o");
    harness.view.filter.state = State::Visible;
    harness.pages = Some(page.into_iter().collect());
    harness.input.pointer_moved(harness.rect.center());
    // The first frames list the rows and size what they reuse.
    for _ in 0..3 {
        harness.frame();
    }
    assert_eq!(harness.view.search, "o");
    let (count, ()) = koebi_testkit::allocations(|| harness.frame());
    assert_eq!(
        count, 0,
        "a steady frame of a searched Outliner allocates nothing"
    );
    // The filter's popup open.
    harness.click_widget(bar_part(bar::FILTER_BUTTON));
    for _ in 0..3 {
        harness.frame();
    }
    assert!(
        harness
            .state
            .widget_rect(bar_part(bar::FILTER_BUTTON).with(bar::INVERT))
            .is_some()
    );
    let (count, ()) = koebi_testkit::allocations(|| harness.frame());
    assert_eq!(
        count, 0,
        "a steady frame of the filter's popup allocates nothing"
    );
}
