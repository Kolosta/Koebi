//! Mixed values: a number field, a color field and a dropdown standing for values that differ
//! show a dash, or "Mixed", in place of the value; and their golden image beside the same
//! fields of one value.

mod common;

use common::render;
use koebi_core::expr::MILLIMETER;
use koebi_core::{Color, Extent, Rect, Vec2};
use koebi_design::DesignSystem;
use koebi_render::Scene;
use koebi_testkit::{Tolerance, assert_golden, gpu_or_skip};
use koebi_text::Fonts;
use koebi_tokens::KOEBI;
use koebi_ui::{
    BarMapping, ColorField, ColorFieldState, Dropdown, Input, MenuItem, MenuState, NumberField,
    Styles, Ui, UiState, WidgetId,
};

/// Anti-aliased edges may differ by a few units between drivers.
const CROSS_DRIVER: Tolerance = Tolerance::new(3, 8);

const SIZE: Extent = Extent::new(320, 128);

/// A translucent blue: opaque on the left half of a color field, over the checkerboard on the
/// right.
const COLOR: Color = Color::from_hex(0x3D_8B_E0).with_alpha(0.6);

fn rect(x: f32, y: f32, width: f32, height: f32) -> Rect {
    Rect::from_origin_size(Vec2::new(x, y), Vec2::new(width, height))
}

/// Components drawn with Koebi's dark theme, one frame at a time.
struct Harness {
    styles: Styles,
    state: UiState,
    input: Input,
}

impl Harness {
    fn new() -> Self {
        let mut state = UiState::new();
        state.set_fonts(Fonts::with_embedded());
        let design = DesignSystem::new(&KOEBI).expect("Koebi's schema is valid");
        Self {
            styles: Styles::resolve(&design),
            state,
            input: Input::new(),
        }
    }

    /// One frame running `build`.
    fn frame(&mut self, build: impl FnOnce(&mut Ui<'_>)) -> Scene {
        let mut scene = Scene::new();
        scene.set_clear_color(self.styles.background);
        build(&mut Ui::new(
            &mut scene,
            &self.styles,
            &self.input,
            &mut self.state,
        ));
        self.input.end_frame();
        scene
    }
}

/// A column of fields at `left`, mixed or not: a length with its unit, a labelled opacity on a
/// bar, a color and a choice.
fn column(ui: &mut Ui<'_>, left: f32, mixed: bool) {
    let id = |name: &str| WidgetId::new(name).with(u64::from(mixed));
    let row = |index: u8| rect(left, 10.0 + 28.0 * f32::from(index), 145.0, 22.0);
    let (mut width, mut opacity, mut color) = (12.0, 0.4, COLOR);
    let (mut colors, mut menu) = (ColorFieldState::new(), MenuState::new());
    let items = [MenuItem::action("Round"), MenuItem::action("Square")];
    NumberField::new(id("width"), &mut width)
        .unit(&MILLIMETER)
        .mixed(mixed)
        .show(ui, row(0));
    NumberField::new(id("opacity"), &mut opacity)
        .label("Opacity")
        .range(0.0, 1.0)
        .bar(BarMapping::Linear)
        .mixed(mixed)
        .show(ui, row(1));
    let bounds = rect(0.0, 0.0, 320.0, 128.0);
    ColorField::new(id("color"), &mut color, &mut colors)
        .mixed(mixed)
        .show(ui, row(2), bounds);
    Dropdown::new(id("cap"), &mut menu, &items)
        .label("Round")
        .mixed(mixed)
        .show(ui, row(3), bounds);
}

#[test]
fn a_mixed_color_field_shows_a_dash_on_a_number_fields_background() {
    let mut harness = Harness::new();
    let field = rect(10.0, 10.0, 145.0, 22.0);
    let bounds = rect(0.0, 0.0, 320.0, 128.0);
    let shown = |harness: &mut Harness, mixed: bool, enabled: bool| {
        let mut color = COLOR;
        let mut state = ColorFieldState::new();
        harness.frame(|ui| {
            ColorField::new(WidgetId::new("color"), &mut color, &mut state)
                .mixed(mixed)
                .enabled(enabled)
                .show(ui, field, bounds);
        })
    };
    let plain = shown(&mut harness, false, true);
    // The checkerboard behind the right half, no text.
    assert_eq!((plain.fill_count(), plain.glyph_count()), (1, 0));
    let style = harness.styles.color_field;
    for (enabled, background) in [
        (true, style.mixed_background),
        (false, style.mixed_background_disabled),
    ] {
        let mixed = shown(&mut harness, true, enabled);
        assert_eq!((mixed.fill_count(), mixed.glyph_count()), (0, 1));
        // The background first, then the outline.
        let first = mixed.rect_fills().next().expect("a background");
        assert_eq!(first, background.premultiplied(), "enabled: {enabled}");
    }
    assert_ne!(style.mixed_background, style.mixed_background_disabled);
}

#[test]
fn mixed_fields_beside_fields_of_one_value_match_golden() {
    let Some(gpu) = gpu_or_skip("mixed_fields_beside_fields_of_one_value") else {
        return;
    };
    let mut harness = Harness::new();
    let scene = harness.frame(|ui| {
        column(ui, 10.0, false);
        column(ui, 165.0, true);
    });
    let image = render(&gpu, SIZE, &scene);
    assert_golden!(&image, "mixed_values_dark", CROSS_DRIVER);
    gpu.assert_no_validation_errors();
}
