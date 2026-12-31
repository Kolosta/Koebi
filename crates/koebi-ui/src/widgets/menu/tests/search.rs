//! Menus that search: a field heading the root, typed into at once, the caller listing what
//! its text finds.

use std::time::Instant;

use koebi_core::input::{Key, Modifiers};
use koebi_input::{InputEvent, InputSettings, Keymap};

use super::*;
use crate::widgets::text_field::{TEXT_ACTIONS, TEXT_CANCEL, TEXT_CONFIRM, TextField};

const NAMES: [&str; 4] = ["Circle", "Rectangle", "Big Circle", "Star"];

/// A searching menu of [`NAMES`], filtered as a caller does.
impl Harness {
    /// One frame of the searching menu, listing what its text finds; the choice, by name.
    fn search_frame(&mut self) -> (Option<&'static str>, Scene) {
        self.search_frame_marking(None)
    }

    /// The same, the item named `selected` marked so.
    fn search_frame_marking(&mut self, selected: Option<&str>) -> (Option<&'static str>, Scene) {
        let found: Vec<&'static str> = (NAMES.iter().copied())
            .filter(|name| self.menu.finds(name))
            .collect();
        let items: Vec<MenuItem<'_>> = (found.iter())
            .map(|&name| MenuItem::action(name).selected(Some(name) == selected))
            .collect();
        let mut scene = Scene::new();
        let chosen = {
            let mut ui = Ui::new(&mut scene, &self.styles, &self.input, &mut self.state);
            ui.search_menu(MENU_ID, &mut self.menu, &items, bounds(), "Search")
        };
        self.input.end_frame();
        (chosen.map(|choice| found[choice.index()]), scene)
    }

    /// Opens the searching menu and shows its first frame.
    fn open_search(&mut self) {
        self.menu.open_at(Vec2::new(10.0, 10.0));
        self.search_frame();
    }

    /// The height of the band the search field heads the root with: the field and the
    /// padding above it.
    fn search_band(&self) -> f32 {
        // In a state of its own: a frame of the menu's would change what it laid out.
        let mut state = UiState::new();
        state.set_fonts(Fonts::with_embedded());
        let (mut scene, input) = (Scene::new(), Input::new());
        let mut ui = Ui::new(&mut scene, &self.styles, &input, &mut state);
        let field = TextField::new(MENU_ID, &mut String::new())
            .icon(koebi_icons::interface::SEARCH)
            .size(&mut ui);
        self.styles.menu.padding_vertical + field.y
    }

    /// The middle of row `item` of the searching root, below its field, on the last frame.
    fn search_row(&self, item: usize) -> Vec2 {
        let head = self.search_band();
        let style = &self.styles.menu;
        let panel = self.menu.levels[0].rect;
        let top = panel.min.y + style.border_width + head + style.rows_inset();
        Vec2::new(
            panel.min.x + 30.0,
            top + (item as f32 + 0.5) * style.item_height,
        )
    }

    /// Types `text`, then shows the frame that lists what it finds.
    fn type_search(&mut self, text: &str) {
        self.input.typed(text);
        self.search_frame();
        self.search_frame();
    }
}

#[test]
fn a_search_menu_types_at_once_and_lists_what_its_text_finds() {
    let mut harness = Harness::new();
    harness.open_search();
    assert!(harness.state.is_editing_text(), "the field edits at once");
    harness.type_search("ci");
    assert_eq!(harness.menu.search(), "ci");
    // The first item found holds the highlight: Enter chooses it.
    assert_eq!(harness.menu.highlighted(), Some(0));
    harness.input.trigger(&TEXT_CONFIRM);
    let (chosen, _) = harness.search_frame();
    assert_eq!(chosen, Some("Circle"));
    assert!(!harness.menu.is_open());
    // Opened again, it searches nothing.
    harness.open_search();
    assert_eq!(harness.menu.search(), "");
}

#[test]
fn up_and_down_move_the_highlight_while_the_text_edits() {
    let mut harness = Harness::new();
    harness.open_search();
    harness.type_search("CIRCLE");
    harness.input.trigger(&MENU_NEXT);
    harness.search_frame();
    assert_eq!(harness.menu.highlighted(), Some(1));
    assert!(harness.state.is_editing_text());
    harness.input.trigger(&TEXT_CONFIRM);
    assert_eq!(harness.search_frame().0, Some("Big Circle"));
}

#[test]
fn space_types_and_escape_closes_the_menu() {
    let mut harness = Harness::new();
    harness.open_search();
    // The keymap may give Space to the menu as well as type it: it only types.
    harness.input.typed("big ");
    harness.input.trigger(&MENU_CHOOSE);
    assert_eq!(harness.search_frame().0, None);
    assert_eq!(harness.menu.search(), "big ");
    assert!(harness.menu.is_open());
    harness.input.trigger(&TEXT_CANCEL);
    let (chosen, _) = harness.search_frame();
    assert!(chosen.is_none() && !harness.menu.is_open());
}

#[test]
fn a_search_finding_nothing_says_so_and_enter_chooses_nothing() {
    let mut harness = Harness::new();
    harness.open_search();
    harness.type_search("hexagon");
    let (_, scene) = harness.search_frame();
    // The text typed and the row saying so, which nothing highlights.
    assert_eq!(scene.glyph_count(), "hexagon".len() + "Nothingfound".len());
    assert_eq!(harness.menu.highlighted(), None);
    harness.input.trigger(&TEXT_CONFIRM);
    assert_eq!(harness.search_frame().0, None);
    harness.search_frame();
    assert!(harness.menu.is_open());
    assert!(harness.state.is_editing_text(), "typing goes on");
}

#[test]
fn the_rows_lie_below_the_field_and_a_click_chooses_one() {
    let mut harness = Harness::new();
    harness.open_search();
    harness.search_frame();
    let panel = harness.menu.levels[0].rect;
    let head = harness.search_band();
    let style = &harness.styles.menu;
    // As wide as the field needs, beside the items' margins.
    let narrowest = harness.styles.text_field.min_width + 2.0 * style.item_margin;
    assert!(panel.width() >= narrowest, "{}", panel.width());
    let rows = NAMES.len() as f32 * style.item_height;
    let height = 2.0 * style.border_width + head + 2.0 * style.rows_inset() + rows;
    assert!(
        (panel.height() - height).abs() < 1.0,
        "{} {height}",
        panel.height()
    );
    // The third row, below the field.
    let third = harness.search_row(2);
    harness.click(third);
    // The press reaches it once the field's edit ended, a frame later.
    assert_eq!(harness.search_frame().0, None);
    assert_eq!(harness.search_frame().0, Some("Big Circle"));
}

#[test]
fn a_search_menu_stays_open_while_the_pointer_wanders() {
    let mut harness = Harness::new();
    harness.input.pointer_moved(Vec2::new(30.0, 30.0));
    harness.open_search();
    harness.search_frame();
    harness.input.pointer_moved(Vec2::new(395.0, 295.0));
    harness.search_frame();
    harness.search_frame();
    assert!(harness.menu.is_open());
    // A press outside closes it, once the field's edit ended.
    harness.click(Vec2::new(395.0, 295.0));
    harness.search_frame();
    harness.search_frame();
    assert!(!harness.menu.is_open());
}

#[test]
fn a_search_menu_opens_on_the_item_marked_selected() {
    let mut harness = Harness::new();
    harness.menu.open_at(Vec2::new(10.0, 10.0));
    harness.search_frame_marking(Some("Big Circle"));
    assert_eq!(harness.menu.highlighted(), Some(2));
    // Typing, the first item found takes it.
    harness.input.typed("c");
    harness.search_frame_marking(Some("Big Circle"));
    harness.search_frame_marking(Some("Big Circle"));
    assert_eq!(harness.menu.highlighted(), Some(0));
}

#[test]
fn the_root_keeps_its_size_and_place_while_its_list_shrinks() {
    let mut harness = Harness::new();
    // Near the bottom of the bounds, the menu rises to fit.
    harness.menu.open_at(Vec2::new(10.0, 280.0));
    harness.search_frame();
    harness.search_frame();
    let opened = harness.menu.levels[0].rect;
    assert!(opened.max.y <= bounds().max.y && opened.min.y < 280.0);
    harness.type_search("star");
    assert_eq!(harness.menu.levels[0].rect, opened);
    // Nothing found: as high and in place, as wide as the row saying so.
    harness.type_search("x");
    let shown = harness.menu.levels[0].rect;
    assert_eq!((shown.min, shown.height()), (opened.min, opened.height()));
    assert!(shown.width() >= opened.width());
    // Opened again, it takes the size of what it lists then.
    harness.menu.close();
    harness.menu.open_at(Vec2::new(10.0, 10.0));
    harness.search_frame();
    harness.search_frame();
    assert_eq!(harness.menu.levels[0].rect.size(), opened.size());
}

#[test]
fn a_new_list_lets_the_pointer_highlight_the_row_it_rests_on() {
    let mut harness = Harness::new();
    harness.open_search();
    harness.search_frame();
    let third = harness.search_row(2);
    harness.input.pointer_moved(third);
    harness.search_frame();
    assert_eq!(harness.menu.highlighted(), Some(2));
    // The list changes: the first item found takes the highlight from the still pointer.
    harness.type_search("c");
    assert_eq!(harness.menu.highlighted(), Some(0));
    // Moving within the same row, now another item's, it takes it back.
    harness.input.pointer_moved(third + Vec2::new(4.0, 1.0));
    harness.search_frame();
    assert_eq!(harness.menu.highlighted(), Some(2));
}

/// Presses and releases `key` through `keymap`, as the window does, triggering what it gives.
fn press(harness: &mut Harness, keymap: &mut Keymap, key: Key) {
    let mut chain = Vec::new();
    harness
        .state
        .chain_at(Some(Vec2::new(20.0, 20.0)), &mut chain);
    for down in [true, false] {
        harness.input.key(key, down);
        let event = InputEvent::Key {
            key,
            down,
            repeat: false,
            modifiers: Modifiers::NONE,
        };
        let triggers = keymap.handle(event, &chain, &InputSettings::default(), Instant::now());
        for triggered in triggers.iter() {
            harness.input.trigger(triggered.action);
        }
    }
}

#[test]
fn the_keymap_gives_the_arrows_to_the_menu_and_the_other_keys_to_the_field() {
    let mut harness = Harness::new();
    let mut keymap = Keymap::new(&[&MENU_ACTIONS, &TEXT_ACTIONS]).unwrap();
    harness.open_search();
    harness.search_frame();
    // Down moves the highlight; the field still edits.
    press(&mut harness, &mut keymap, Key::Down);
    harness.search_frame();
    assert_eq!(harness.menu.highlighted(), Some(1));
    assert!(harness.state.is_editing_text());
    // Space types, choosing nothing.
    harness.input.typed(" ");
    press(&mut harness, &mut keymap, Key::Space);
    assert_eq!(harness.search_frame().0, None);
    harness.search_frame();
    assert_eq!(harness.menu.search(), " ");
    // Enter chooses what the space finds.
    press(&mut harness, &mut keymap, Key::Enter);
    assert_eq!(harness.search_frame().0, Some("Big Circle"));
    // Escape closes the menu at once.
    harness.open_search();
    press(&mut harness, &mut keymap, Key::Escape);
    harness.search_frame();
    assert!(!harness.menu.is_open());
}

#[test]
fn enter_opens_a_submenu_of_a_search_menu_and_chooses_in_it() {
    let mut harness = Harness::new();
    let mut keymap = Keymap::new(&[&MENU_ACTIONS, &TEXT_ACTIONS]).unwrap();
    let shapes = [MenuItem::action("Circle"), MenuItem::action("Rectangle")];
    let items = [
        MenuItem::submenu("Shapes", &shapes),
        MenuItem::action("Star"),
    ];
    let frame = |harness: &mut Harness| {
        let mut scene = Scene::new();
        let chosen = {
            let mut ui = Ui::new(
                &mut scene,
                &harness.styles,
                &harness.input,
                &mut harness.state,
            );
            ui.search_menu(MENU_ID, &mut harness.menu, &items, bounds(), "Search")
        };
        harness.input.end_frame();
        chosen.map(|choice| choice.path().to_vec())
    };
    harness.menu.open_at(Vec2::new(10.0, 10.0));
    frame(&mut harness);
    frame(&mut harness);
    assert_eq!(harness.menu.highlighted(), Some(0));
    // Right moves the field's caret: the submenu stays shut.
    press(&mut harness, &mut keymap, Key::Right);
    frame(&mut harness);
    assert_eq!(harness.menu.depth(), 1);
    // Enter opens it, its first item highlighted, the field still editing.
    press(&mut harness, &mut keymap, Key::Enter);
    assert_eq!(frame(&mut harness), None);
    assert_eq!(harness.menu.depth(), 2);
    assert_eq!(harness.menu.highlighted(), Some(0));
    frame(&mut harness);
    assert!(harness.state.is_editing_text());
    // Down moves its highlight; Enter chooses there.
    press(&mut harness, &mut keymap, Key::Down);
    frame(&mut harness);
    assert_eq!(harness.menu.highlighted(), Some(1));
    // Escape closes the submenu alone, typing going on; again, the menu.
    press(&mut harness, &mut keymap, Key::Escape);
    frame(&mut harness);
    assert_eq!(harness.menu.depth(), 1);
    assert_eq!(harness.menu.highlighted(), Some(0));
    frame(&mut harness);
    assert!(harness.state.is_editing_text());
    // Typing with a submenu open closes it: the root lists what the text finds.
    press(&mut harness, &mut keymap, Key::Enter);
    frame(&mut harness);
    assert_eq!(harness.menu.depth(), 2);
    harness.input.typed("x");
    frame(&mut harness);
    frame(&mut harness);
    assert_eq!(harness.menu.depth(), 1);
    assert_eq!(harness.menu.search(), "x");
    // Enter chooses in an open submenu.
    harness.menu.close();
    harness.menu.open_at(Vec2::new(10.0, 10.0));
    frame(&mut harness);
    frame(&mut harness);
    press(&mut harness, &mut keymap, Key::Enter);
    frame(&mut harness);
    frame(&mut harness);
    press(&mut harness, &mut keymap, Key::Down);
    frame(&mut harness);
    assert_eq!(harness.menu.highlighted(), Some(1));
    press(&mut harness, &mut keymap, Key::Enter);
    assert_eq!(frame(&mut harness), Some(vec![0, 1]));
    assert!(!harness.menu.is_open());
    press(&mut harness, &mut keymap, Key::Escape);
}

#[test]
fn a_choice_among_what_a_search_found_is_not_the_one_the_next_opening_lies_over() {
    let mut harness = Harness::new();
    harness.menu.open_at_pointer(Vec2::new(40.0, 40.0));
    harness.search_frame();
    harness.type_search("star");
    // The fourth name, the first row of what "star" finds.
    harness.input.trigger(&TEXT_CONFIRM);
    assert_eq!(harness.search_frame().0, Some("Star"));
    // Opened at the pointer again: over the first item, not the first row's index's.
    harness.menu.open_at_pointer(Vec2::new(40.0, 40.0));
    harness.search_frame();
    assert_eq!(harness.menu.highlighted(), Some(0));
    assert_eq!(harness.menu.last_choice, None);
    // A choice of the whole list is remembered.
    harness.input.trigger(&MENU_NEXT);
    harness.search_frame();
    harness.input.trigger(&TEXT_CONFIRM);
    assert_eq!(harness.search_frame().0, Some("Rectangle"));
    assert_eq!(harness.menu.last_choice, Some(1));
}

#[test]
fn a_searching_menu_showing_allocates_nothing() {
    let mut harness = Harness::new();
    harness.open_search();
    harness.input.pointer_moved(Vec2::new(30.0, 30.0));
    let mut scene = Scene::new();
    for text in ["c", "xyz"] {
        harness.type_search(text);
        let items: Vec<MenuItem<'_>> = (NAMES.iter())
            .filter(|name| harness.menu.finds(name))
            .map(|name| MenuItem::action(name))
            .collect();
        let mut frame = |harness: &mut Harness| {
            scene.clear();
            {
                let mut ui = Ui::new(
                    &mut scene,
                    &harness.styles,
                    &harness.input,
                    &mut harness.state,
                );
                ui.search_menu(MENU_ID, &mut harness.menu, &items, bounds(), "Search");
            }
            harness.input.end_frame();
        };
        for _ in 0..5 {
            frame(&mut harness);
        }
        let (count, ()) = koebi_testkit::allocations(|| frame(&mut harness));
        assert_eq!(count, 0, "searching {text:?}");
    }
}
