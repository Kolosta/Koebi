//! A color picker's palette: a swatch picks its color and says which it was, even of the color
//! the picker has; the swatch followed is marked whatever the color; the plus asks for the color
//! to be added; and its golden image, named swatches in rows with the plus after them.

mod common;

use common::render;
use koebi_core::{Color, Extent, Rect, Vec2};
use koebi_design::DesignSystem;
use koebi_render::Scene;
use koebi_testkit::{Tolerance, assert_golden, gpu_or_skip};
use koebi_text::Fonts;
use koebi_tokens::KOEBI;
use koebi_ui::{
    ColorPalette, ColorPicker, ColorPickerState, Input, PaletteChoice, PickerResponse,
    PickerSection, Styles, Ui, UiState, WidgetId,
};

/// Anti-aliased edges may differ by a few units between drivers.
const CROSS_DRIVER: Tolerance = Tolerance::new(3, 8);

const PICKER: WidgetId = WidgetId::new("picker");

/// Only the palette.
const PALETTE_ONLY: [PickerSection; 1] = [PickerSection::Palette];

const COLORS: [Color; 5] = [
    Color::from_hex(0x00_80_80),
    Color::from_hex(0xD0_30_20),
    Color::from_hex(0xF2_C9_4C),
    Color::from_hex(0x3D_8B_E0),
    Color::from_hex(0x1E_1E_1E),
];

/// Frames of a picker showing only its palette, 180 wide, following swatch `followed`.
struct Harness {
    styles: Styles,
    state: UiState,
    input: Input,
    picker: ColorPickerState,
    color: Color,
    names: Vec<String>,
    followed: Option<usize>,
}

impl Harness {
    fn new(followed: Option<usize>) -> Self {
        let mut state = UiState::new();
        state.set_fonts(Fonts::with_embedded());
        let design = DesignSystem::new(&KOEBI).expect("Koebi's schema is valid");
        Self {
            styles: Styles::resolve(&design),
            state,
            input: Input::new(),
            picker: ColorPickerState::new(),
            color: COLORS[3],
            names: ["Teal", "Red", "Sun", "Sky", "Ink"]
                .map(String::from)
                .to_vec(),
            followed,
        }
    }

    /// One frame of the picker at (10, 10).
    fn frame(&mut self) -> (PickerResponse, Scene) {
        let mut scene = Scene::new();
        let response = {
            let mut ui = Ui::new(&mut scene, &self.styles, &self.input, &mut self.state);
            let palette = ColorPalette::new(&COLORS)
                .names(&self.names)
                .followed(self.followed)
                .adding(true);
            let picker = ColorPicker::new(PICKER, &mut self.picker, &mut self.color)
                .sections(&PALETTE_ONLY)
                .palette(palette);
            let size = Vec2::new(180.0, picker.size(&ui).y);
            picker.show(&mut ui, Rect::from_origin_size(Vec2::splat(10.0), size))
        };
        self.input.end_frame();
        (response, scene)
    }

    /// Clicks the tile `id`: what the frame of the release gave.
    fn click(&mut self, id: WidgetId) -> PickerResponse {
        self.frame();
        let at = self.state.widget_rect(id).expect("a tile").center();
        self.input.pointer_moved(at);
        self.frame();
        self.input.primary_button(true, at);
        self.frame();
        self.input.primary_button(false, at);
        self.frame().0
    }
}

#[test]
fn a_swatch_picks_its_color_and_says_which_the_plus_asks_for_the_color() {
    let mut harness = Harness::new(None);
    let picked = harness.click(PICKER.with(101));
    assert_eq!(
        picked,
        PickerResponse {
            changed: true,
            palette: Some(PaletteChoice::Picked(1)),
        }
    );
    assert_eq!(harness.color, COLORS[1]);
    // The swatch of the color it has: no change, but picked all the same.
    let again = harness.click(PICKER.with(101));
    assert_eq!(
        (again.changed, again.palette),
        (false, Some(PaletteChoice::Picked(1)))
    );
    // The plus, after the swatches: the color stays.
    let added = harness.click(PICKER.with(99));
    assert_eq!(
        (added.changed, added.palette),
        (false, Some(PaletteChoice::Added))
    );
    assert_eq!(harness.color, COLORS[1]);
    let (plus, last) = (
        harness.state.widget_rect(PICKER.with(99)).unwrap(),
        harness.state.widget_rect(PICKER.with(104)).unwrap(),
    );
    assert!(
        plus.min.x > last.max.x || plus.min.y > last.max.y,
        "{plus:?} {last:?}"
    );
    assert_eq!(plus.size(), last.size());
}

#[test]
fn a_palette_of_named_swatches_marking_the_one_followed_matches_golden() {
    let Some(gpu) = gpu_or_skip("a_palette_of_named_swatches_marking_the_one_followed") else {
        return;
    };
    // Following Teal, though the color is Sky's: Teal is marked, Sky is not.
    let mut harness = Harness::new(Some(0));
    harness.frame();
    let (_, mut scene) = harness.frame();
    scene.set_clear_color(harness.styles.background);
    let image = render(&gpu, Extent::new(200, 80), &scene);
    assert_golden!(&image, "color_palette_followed_dark", CROSS_DRIVER);
    gpu.assert_no_validation_errors();
}
