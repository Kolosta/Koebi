//! Components waiting for another action ([`Ui::wait_while`]): drawn as at rest, taking neither
//! the pointer nor the keyboard's focus and keeping both from what lies beneath, their open menu
//! or picker closing, while what only changes the view (a fold, what is drawn [`Ui::live`])
//! reacts.

use koebi_core::{Color, Rect, Vec2};
use koebi_design::DesignSystem;
use koebi_render::Scene;
use koebi_text::Fonts;
use koebi_tokens::KOEBI;
use koebi_ui::{
    Button, CollapsiblePanel, CollapsiblePanelState, ColorField, ColorFieldState, Dropdown, Input,
    MenuItem, MenuState, Styles, TEXT_NEXT_FIELD, TextField, Ui, UiState, WidgetId,
};

const BUTTON: WidgetId = WidgetId::new("button");
const BENEATH: WidgetId = WidgetId::new("beneath");
const FIELD: WidgetId = WidgetId::new("field");

fn rect(x: f32, y: f32, width: f32, height: f32) -> Rect {
    Rect::from_origin_size(Vec2::new(x, y), Vec2::new(width, height))
}

fn window() -> Rect {
    rect(0.0, 0.0, 600.0, 600.0)
}

fn button() -> Rect {
    rect(20.0, 10.0, 80.0, 22.0)
}

/// Frames of an interface, its state and input kept between them.
struct Harness {
    state: UiState,
    input: Input,
    styles: Styles,
    scene: Scene,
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
            scene: Scene::new(),
        }
    }

    fn frame<R>(&mut self, show: impl FnOnce(&mut Ui<'_>) -> R) -> R {
        self.scene.clear();
        let result = show(&mut Ui::new(
            &mut self.scene,
            &self.styles,
            &self.input,
            &mut self.state,
        ));
        self.input.end_frame();
        result
    }

    /// What the last frame drew.
    fn drawn(&self) -> String {
        format!("{:?}", self.scene)
    }

    /// Presses and releases at `at`, for the next frame.
    fn click(&mut self, at: Vec2) {
        self.input.pointer_moved(at);
        self.input.primary_button(true, at);
        self.input.primary_button(false, at);
    }
}

#[test]
fn a_waiting_button_looks_at_rest_and_keeps_the_pointer_from_what_lies_beneath() {
    let show = |ui: &mut Ui<'_>, is_waiting: bool| {
        let beneath = ui.interact(BENEATH, rect(0.0, 0.0, 200.0, 60.0));
        let shown = ui.wait_while(is_waiting, |ui| {
            Button::new(BUTTON).label("Apply").show(ui, button())
        });
        (beneath, shown)
    };
    let mut harness = Harness::new();
    harness.frame(|ui| show(ui, false));
    let rest = harness.drawn();
    harness.frame(|ui| show(ui, true));
    harness.click(button().center());
    let (beneath, shown) = harness.frame(|ui| show(ui, true));
    assert!(!shown.hovered && !shown.pressed && !shown.clicked);
    assert!(!beneath.hovered && !beneath.pressed);
    assert!(harness.drawn() == rest, "it looks as at rest");
    // It reacts once the frame before drew it so.
    harness.frame(|ui| show(ui, false));
    harness.click(button().center());
    assert!(harness.frame(|ui| show(ui, false)).1.clicked);
}

#[test]
fn what_changes_the_view_alone_reacts_in_a_waiting_editor() {
    let mut harness = Harness::new();
    let mut panel = CollapsiblePanelState::new(true);
    let mut show = |harness: &mut Harness| {
        let live = harness.frame(|ui| {
            ui.wait_while(true, |ui| {
                CollapsiblePanel::new(FIELD, &mut panel, "Transform").show(
                    ui,
                    rect(0.0, 100.0, 300.0, 400.0),
                    |_, _| 40.0,
                );
                ui.live(|ui| Button::new(BUTTON).label("Apply").show(ui, button()))
            })
        });
        (panel.is_open(), live.clicked)
    };
    assert_eq!(show(&mut harness), (true, false));
    harness.click(button().center());
    assert_eq!(show(&mut harness), (true, true));
    let style = &harness.styles.collapsible_panel;
    let header = Vec2::new(100.0, 100.0 + style.header_height * 0.5);
    harness.click(header);
    assert_eq!(show(&mut harness), (false, false));
}

#[test]
fn an_open_menu_or_picker_closes_once_its_control_waits() {
    let mut harness = Harness::new();
    let (mut menu, mut picker) = (MenuState::new(), ColorFieldState::new());
    let mut color = Color::WHITE;
    let items = [MenuItem::action("Normal"), MenuItem::action("Multiply")];
    let colors = rect(20.0, 50.0, 80.0, 22.0);
    let mut show = |harness: &mut Harness, is_waiting: bool| {
        harness.frame(|ui| {
            ui.wait_while(is_waiting, |ui| {
                Dropdown::new(BUTTON, &mut menu, &items)
                    .label("Normal")
                    .show(ui, button(), window());
                ColorField::new(FIELD, &mut color, &mut picker).show(ui, colors, window());
            });
        });
        (menu.is_open(), picker.is_open())
    };
    show(&mut harness, false);
    harness.click(button().center());
    assert_eq!(show(&mut harness, false), (true, false));
    assert_eq!(show(&mut harness, true), (false, false));
    show(&mut harness, false);
    harness.click(colors.center());
    assert_eq!(show(&mut harness, false), (false, true));
    assert_eq!(show(&mut harness, true), (false, false));
}

#[test]
fn tab_skips_a_waiting_field_and_an_edit_begun_before_goes_on() {
    let mut harness = Harness::new();
    let mut texts = ["Cube", "Waiting", "Sphere"].map(String::from);
    let fields = [
        rect(20.0, 10.0, 80.0, 22.0),
        rect(20.0, 40.0, 80.0, 22.0),
        rect(20.0, 70.0, 80.0, 22.0),
    ];
    let mut show = |harness: &mut Harness, waits: [bool; 3]| {
        harness.frame(|ui| {
            let mut index = 0;
            texts.each_mut().map(|text| {
                let (at, id) = (fields[index], FIELD.with(index as u64));
                let is_waiting = waits[index];
                index += 1;
                ui.wait_while(is_waiting, |ui| TextField::new(id, text).show(ui, at))
                    .editing
            })
        })
    };
    show(&mut harness, [false; 3]);
    harness.click(fields[0].center());
    assert_eq!(show(&mut harness, [false; 3]), [true, false, false]);
    // Its editor waits now: what is typed is not lost.
    assert_eq!(
        show(&mut harness, [true, true, false]),
        [true, false, false]
    );
    harness.input.trigger(&TEXT_NEXT_FIELD);
    assert_eq!(
        show(&mut harness, [true, true, false]),
        [false, false, true]
    );
}
