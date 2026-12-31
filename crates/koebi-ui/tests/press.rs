//! Components act on press: the response comes with the frame of the press and the release adds
//! nothing, but for what a press may drag. A menu opened by a press takes its release too.

use core::time::Duration;

use koebi_core::{Color, Rect, Vec2};
use koebi_design::DesignSystem;
use koebi_render::Scene;
use koebi_text::Fonts;
use koebi_tokens::KOEBI;
use koebi_ui::{
    Button, ButtonGroup, Checkbox, ColorField, ColorFieldState, Dropdown, GroupCell, Input,
    MenuItem, MenuState, NumberField, Styles, TextField, Ui, UiState, WidgetId,
};

const ID: WidgetId = WidgetId::new("component");
const OTHER: WidgetId = WidgetId::new("other");
const MENU: WidgetId = WidgetId::new("menu");

fn rect(x: f32, y: f32, width: f32, height: f32) -> Rect {
    Rect::from_origin_size(Vec2::new(x, y), Vec2::new(width, height))
}

fn window() -> Rect {
    rect(0.0, 0.0, 600.0, 600.0)
}

fn place() -> Rect {
    rect(20.0, 10.0, 120.0, 22.0)
}

/// Frames of an interface, its state and input kept between them.
struct Harness {
    state: UiState,
    input: Input,
    styles: Styles,
}

impl Harness {
    fn new() -> Self {
        let design = DesignSystem::new(&KOEBI).expect("Koebi's schema is valid");
        let mut state = UiState::new();
        state.set_fonts(Fonts::with_embedded());
        state.set_window(window());
        Self {
            state,
            input: Input::new(),
            styles: Styles::resolve(&design),
        }
    }

    fn frame<R>(&mut self, show: impl FnOnce(&mut Ui<'_>) -> R) -> R {
        let mut scene = Scene::new();
        let result = show(&mut Ui::new(
            &mut scene,
            &self.styles,
            &self.input,
            &mut self.state,
        ));
        self.input.end_frame();
        result
    }

    /// Moves the pointer to `at` and turns the primary button `down` or up there.
    fn button(&mut self, down: bool, at: Vec2) {
        self.input.pointer_moved(at);
        self.input.primary_button(down, at);
    }
}

/// Whether `show` acted in the frame of a press at `at` and in the frame of its release.
#[track_caller]
fn acts(at: Vec2, mut show: impl FnMut(&mut Ui<'_>) -> bool) -> (bool, bool) {
    let mut harness = Harness::new();
    harness.frame(&mut show);
    harness.button(true, at);
    let press = harness.frame(&mut show);
    harness.button(false, at);
    (press, harness.frame(&mut show))
}

#[test]
fn components_act_in_the_frame_of_the_press_and_not_on_the_release() {
    let on_press = (true, false);
    let center = place().center();
    let button = |ui: &mut Ui<'_>| Button::new(ID).label("Apply").show(ui, place()).clicked;
    assert_eq!(acts(center, button), on_press, "button");
    let mut on = false;
    let toggle = |ui: &mut Ui<'_>| {
        Button::new(ID)
            .label("Snap")
            .toggle(&mut on)
            .show(ui, place())
            .changed
    };
    assert_eq!(acts(center, toggle), on_press, "toggle");
    let mut checked = false;
    let checkbox = |ui: &mut Ui<'_>| {
        let response = Checkbox::new(ID, &mut checked)
            .label("Snap")
            .show(ui, place());
        response.clicked && response.changed
    };
    assert_eq!(acts(center, checkbox), on_press, "checkbox");
    let group = |ui: &mut Ui<'_>| {
        let mut cells = [GroupCell::new(Button::new(ID).label("One"))];
        ButtonGroup::horizontal()
            .show(ui, place(), &mut cells)
            .clicked
            == Some(0)
    };
    assert_eq!(acts(center, group), on_press, "group");
    let swatch = |ui: &mut Ui<'_>| ui.swatch(ID, place(), Color::WHITE, false).clicked;
    assert_eq!(acts(center, swatch), on_press, "swatch");
    let dot = |ui: &mut Ui<'_>| ui.reset_dot(ID, place(), "Reset").clicked;
    assert_eq!(acts(center, dot), on_press, "reset dot");
    // The step buttons at the ends of a number field, whose body a press drags.
    let mut value = 1.0;
    let mut step = |ui: &mut Ui<'_>| {
        NumberField::new(ID, &mut value)
            .range(0.0, 10.0)
            .show(ui, place())
            .changed
    };
    let edge = Vec2::new(place().max.x - 4.0, center.y);
    assert_eq!(acts(edge, &mut step), on_press, "step button");
    assert_eq!(acts(center, &mut step), (false, false), "number field");
}

#[test]
fn dropdowns_and_color_fields_open_on_the_press() {
    let center = place().center();
    let mut menu = MenuState::new();
    let opens = acts(center, |ui| {
        Dropdown::new(ID, &mut menu, &ITEMS)
            .label("Mode")
            .show(ui, place(), window());
        menu.is_open()
    });
    assert_eq!(opens, (true, true), "a dropdown opens and stays open");
    let (mut color, mut picker) = (Color::WHITE, ColorFieldState::new());
    let opens = acts(center, |ui| {
        ColorField::new(ID, &mut color, &mut picker).show(ui, place(), window());
        picker.is_open()
    });
    assert_eq!(opens, (true, true), "a color field opens and stays open");
}

const ITEMS: [MenuItem<'static>; 3] = [
    MenuItem::action("Object"),
    MenuItem::action("Edit"),
    MenuItem::submenu("More", &MORE),
];
const MORE: [MenuItem<'static>; 2] = [MenuItem::action("Draw"), MenuItem::action("Paint")];

/// A dropdown and its menu, as an editor shows them.
struct Mode {
    harness: Harness,
    menu: MenuState,
}

impl Mode {
    fn new() -> Self {
        let mut mode = Self {
            harness: Harness::new(),
            menu: MenuState::new(),
        };
        mode.frame();
        mode
    }

    /// A frame, and the path of the item it chose.
    fn frame(&mut self) -> Option<Vec<usize>> {
        let menu = &mut self.menu;
        self.harness.frame(|ui| {
            Dropdown::new(ID, menu, &ITEMS)
                .label("Mode")
                .show(ui, place(), window())
                .map(|choice| choice.path().to_vec())
        })
    }

    /// The middle of the row `item` of the root menu.
    fn row(&self, item: usize) -> Vec2 {
        let panel = self.menu.rect().expect("an open menu");
        let height = panel.height() / ITEMS.len() as f32;
        Vec2::new(
            panel.min.x + 20.0,
            panel.min.y + height * (item as f32 + 0.5),
        )
    }

    fn press(&mut self) {
        self.harness.button(true, place().center());
        assert_eq!(self.frame(), None);
        assert!(self.menu.is_open());
    }

    fn drag_to(&mut self, at: Vec2) {
        self.harness.input.pointer_moved(at);
        assert_eq!(self.frame(), None);
    }

    fn release(&mut self, at: Vec2) -> Option<Vec<usize>> {
        self.harness.button(false, at);
        self.frame()
    }
}

#[test]
fn a_press_a_drag_and_a_release_choose_the_item_under_the_release() {
    let mut mode = Mode::new();
    mode.press();
    let edit = mode.row(1);
    mode.drag_to(edit);
    // Lit though the dropdown holds the pointer.
    assert_eq!(mode.menu.highlighted(), Some(1));
    assert_eq!(mode.release(edit), Some(vec![1]));
    assert!(!mode.menu.is_open());
}

#[test]
fn a_press_dragged_through_a_submenu_chooses_there() {
    let mut mode = Mode::new();
    mode.press();
    let more = mode.row(2);
    mode.drag_to(more);
    // Resting on it opens the submenu, the button still down.
    let delay = mode.harness.styles.input.submenu_delay;
    mode.harness.input.set_time(delay + Duration::from_secs(1));
    mode.frame();
    assert_eq!(mode.menu.depth(), 2);
    mode.frame();
    let root = mode.menu.rect().expect("an open menu");
    let draw = Vec2::new(root.max.x + 20.0, more.y);
    mode.drag_to(draw);
    mode.drag_to(draw);
    assert_eq!(mode.release(draw), Some(vec![2, 0]));
}

#[test]
fn a_release_on_the_control_or_off_the_items_leaves_the_menu_open() {
    let mut mode = Mode::new();
    mode.press();
    assert_eq!(mode.release(place().center()), None);
    assert!(mode.menu.is_open());
    // Then a press chooses, on its own frame.
    let object = mode.row(0);
    mode.drag_to(object);
    mode.harness.button(true, object);
    assert_eq!(mode.frame(), Some(vec![0]));
    assert_eq!(mode.release(object), None);
    // Dragged away from the items.
    mode.press();
    let away = place().center() + Vec2::new(12.0, 0.0);
    mode.drag_to(away);
    assert_eq!(mode.release(away), None);
    assert!(mode.menu.is_open());
}

#[test]
fn a_release_where_the_press_opened_the_menu_chooses_nothing() {
    // The menu opens over the pointer: its first item lies there.
    let mut harness = Harness::new();
    let mut menu = MenuState::new();
    let at = place().center();
    let mut frame = |harness: &mut Harness| {
        harness.frame(|ui| {
            if ui.interact(ID, place()).pressed {
                menu.open_at_pointer(at);
            }
            let chosen = ui.menu(MENU, &mut menu, &ITEMS, window());
            (chosen.is_some(), menu.is_open())
        })
    };
    frame(&mut harness);
    harness.button(true, at);
    assert_eq!(frame(&mut harness), (false, true));
    assert_eq!(frame(&mut harness), (false, true));
    harness.button(false, at);
    assert_eq!(frame(&mut harness), (false, true));
}

#[test]
fn a_press_acts_once_the_text_field_it_leaves_gave_its_text() {
    // The button is drawn first: it must read what was typed all the same.
    let mut harness = Harness::new();
    let field = rect(20.0, 60.0, 120.0, 22.0);
    let (mut text, mut applied) = (String::from("Cube"), String::new());
    let mut read = None;
    let mut frame = |harness: &mut Harness| {
        harness.frame(|ui| {
            if Button::new(ID).label("Save").show(ui, place()).clicked {
                read = Some(applied.clone());
            }
            if TextField::new(OTHER, &mut text).show(ui, field).confirmed() {
                applied.clone_from(&text);
            }
        });
        read.take()
    };
    frame(&mut harness);
    harness.button(true, field.center());
    frame(&mut harness);
    harness.button(false, field.center());
    frame(&mut harness);
    harness.input.typed("Sphere");
    frame(&mut harness);
    // Even released before the next frame.
    harness.button(true, place().center());
    harness.button(false, place().center());
    assert_eq!(frame(&mut harness), None);
    assert!(harness.state.redraw_at().is_some());
    assert_eq!(frame(&mut harness).as_deref(), Some("Sphere"));
    assert_eq!(harness.state.active(), None);
    assert_eq!(frame(&mut harness), None);
}

#[test]
fn a_press_stays_the_widgets_that_the_end_of_an_edit_moves() {
    // A search field that empties when it is left, over the choices its text finds.
    let mut harness = Harness::new();
    let field = rect(20.0, 60.0, 120.0, 22.0);
    let mut search = String::new();
    let mut frame = |harness: &mut Harness| {
        harness.frame(|ui| {
            let response = TextField::new(OTHER, &mut search).show(ui, field);
            if response.confirmed() {
                search.clear();
            }
            let found = ["Red", "Green"]
                .into_iter()
                .filter(|name| name.to_lowercase().contains(&search));
            let mut chosen = None;
            for (row, name) in found.enumerate() {
                let place = rect(20.0, 100.0 + 30.0 * row as f32, 120.0, 22.0);
                if Button::new(WidgetId::new(name))
                    .label(name)
                    .show(ui, place)
                    .clicked
                {
                    chosen = Some(name);
                }
            }
            chosen
        })
    };
    frame(&mut harness);
    harness.button(true, field.center());
    frame(&mut harness);
    harness.button(false, field.center());
    frame(&mut harness);
    harness.input.typed("gree");
    frame(&mut harness);
    frame(&mut harness);
    // "Green" lies alone, where "Red" comes back.
    harness.button(true, Vec2::new(80.0, 111.0));
    assert_eq!(frame(&mut harness), None);
    assert_eq!(frame(&mut harness), Some("Green"));
    harness.button(false, Vec2::new(80.0, 111.0));
    assert_eq!(frame(&mut harness), None);
}

#[test]
fn a_press_that_closed_its_control_does_nothing_beneath_until_its_release() {
    let mut harness = Harness::new();
    let mut is_shown = true;
    let mut frame = |harness: &mut Harness| {
        harness.frame(|ui| {
            let beneath = ui.interact(OTHER, window());
            if is_shown && Button::new(ID).label("Close").show(ui, place()).clicked {
                is_shown = false;
            }
            beneath
        })
    };
    let at = place().center();
    frame(&mut harness);
    harness.button(true, at);
    frame(&mut harness);
    // The button is gone, its press still down and moving.
    for step in 1..4 {
        harness
            .input
            .pointer_moved(at + Vec2::new(20.0 * step as f32, 0.0));
        let beneath = frame(&mut harness);
        assert!(!beneath.hovered && !beneath.pressed && !beneath.held);
        // No shortcut either, such as a drag of what lies there.
        assert!(harness.state.is_action_in_progress());
    }
    harness.button(false, at);
    let beneath = frame(&mut harness);
    assert!(beneath.hovered && !beneath.clicked);
    harness.button(true, at);
    assert!(frame(&mut harness).pressed);
}
