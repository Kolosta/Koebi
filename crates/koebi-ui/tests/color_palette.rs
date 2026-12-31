//! A color picker's palette: a swatch picks its color and says which it was, even of the color
//! the picker has; the swatch followed is marked whatever the color; the plus asks for the color
//! to be added; the swatch of the color the picker opened with says it brought it back; and its
//! golden image, named swatches in rows with the plus after them.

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

/// The area, with the swatch of the color before the picker opened, and the palette.
const WITH_AREA: [PickerSection; 2] = [PickerSection::Area, PickerSection::Palette];

const COLORS: [Color; 5] = [
    Color::from_hex(0x00_80_80),
    Color::from_hex(0xD0_30_20),
    Color::from_hex(0xF2_C9_4C),
    Color::from_hex(0x3D_8B_E0),
    Color::from_hex(0x1E_1E_1E),
];

/// Frames of a picker showing `sections`, 180 wide or as its area needs, its palette following
/// swatch `followed`.
struct Harness {
    styles: Styles,
    state: UiState,
    input: Input,
    picker: ColorPickerState,
    color: Color,
    names: Vec<String>,
    followed: Option<usize>,
    sections: &'static [PickerSection],
}

impl Harness {
    fn new(followed: Option<usize>, sections: &'static [PickerSection]) -> Self {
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
            sections,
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
                .sections(self.sections)
                .palette(palette);
            // As wide as its area needs, at least 180.
            let natural = picker.size(&ui);
            let size = Vec2::new(natural.x.max(180.0), natural.y);
            picker.show(&mut ui, Rect::from_origin_size(Vec2::splat(10.0), size))
        };
        self.input.end_frame();
        (response, scene)
    }

    /// Clicks the tile `id`: what the frame of the press gave.
    fn click(&mut self, id: WidgetId) -> PickerResponse {
        self.frame();
        let at = self.state.widget_rect(id).expect("a tile").center();
        self.input.pointer_moved(at);
        self.frame();
        self.input.primary_button(true, at);
        let pressed = self.frame().0;
        self.input.primary_button(false, at);
        self.frame();
        pressed
    }
}

#[test]
fn a_swatch_picks_its_color_and_says_which_the_plus_asks_for_the_color() {
    let mut harness = Harness::new(None, &PALETTE_ONLY);
    let picked = harness.click(PICKER.with(101));
    assert_eq!(
        picked,
        PickerResponse {
            changed: true,
            palette: Some(PaletteChoice::Picked(1)),
            restored: false,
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
fn the_swatch_of_the_color_the_picker_opened_with_says_it_brought_it_back() {
    let mut harness = Harness::new(None, &WITH_AREA);
    harness.picker.opened_with(COLORS[3]);
    harness.click(PICKER.with(101));
    assert_eq!(harness.color, COLORS[1]);
    let back = harness.click(PICKER.with(11));
    assert_eq!((back.changed, back.restored), (true, true));
    assert_eq!(harness.color, COLORS[3]);
    // The current color's swatch does nothing.
    let current = harness.click(PICKER.with(10));
    assert_eq!((current.changed, current.restored), (false, false));
}

#[test]
fn a_palette_of_named_swatches_marking_the_one_followed_matches_golden() {
    let Some(gpu) = gpu_or_skip("a_palette_of_named_swatches_marking_the_one_followed") else {
        return;
    };
    // Following Teal, though the color is Sky's: Teal is marked, Sky is not.
    let mut harness = Harness::new(Some(0), &PALETTE_ONLY);
    harness.frame();
    let (_, mut scene) = harness.frame();
    scene.set_clear_color(harness.styles.background);
    let image = render(&gpu, Extent::new(200, 80), &scene);
    assert_golden!(&image, "color_palette_followed_dark", CROSS_DRIVER);
    gpu.assert_no_validation_errors();
}
