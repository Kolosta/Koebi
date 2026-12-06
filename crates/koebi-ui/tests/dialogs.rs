//! Dialogs on screen: a dialog over a scrim, its message wrapped, its default button in the
//! accent tone, matches its golden image.

mod common;

use common::render;
use koebi_core::{Extent, Rect, Vec2};
use koebi_design::DesignSystem;
use koebi_render::Scene;
use koebi_testkit::{Tolerance, assert_golden, gpu_or_skip};
use koebi_text::Fonts;
use koebi_tokens::KOEBI;
use koebi_ui::{Button, Dialog, Input, Styles, Ui, UiState, WidgetId};

/// Anti-aliased edges may differ by a few units between drivers.
const CROSS_DRIVER: Tolerance = Tolerance::new(3, 8);

const SHEET: Extent = Extent::new(480, 320);

fn dialog_sheet() -> Scene {
    let design = DesignSystem::new(&KOEBI).expect("Koebi's schema is valid");
    let styles = Styles::resolve(&design);
    let mut scene = Scene::new();
    scene.set_clear_color(styles.background);
    let mut state = UiState::new();
    state.set_fonts(Fonts::with_embedded());
    let input = Input::new();
    let window = Rect::from_origin_size(Vec2::ZERO, Vec2::new(480.0, 320.0));
    for _ in 0..2 {
        scene.clear();
        let mut ui = Ui::new(&mut scene, &styles, &input, &mut state);
        Button::new(WidgetId::new("behind"))
            .label("Behind the scrim")
            .show(
                &mut ui,
                Rect::from_origin_size(Vec2::new(16.0, 16.0), Vec2::new(160.0, 28.0)),
            );
        Dialog::new(
            WidgetId::new("dialog"),
            "Save changes to \u{201c}Plan\u{201d}?",
            "Your changes will be lost if you close the document without saving them.",
        )
        .buttons(&["Don't Save", "Cancel", "Save"])
        .default_button(2)
        .cancel_button(1)
        .show(&mut ui, window);
    }
    scene
}

#[test]
fn a_dialog_matches_its_golden_image() {
    let Some(gpu) = gpu_or_skip("a_dialog_matches_its_golden_image") else {
        return;
    };
    let image = render(&gpu, SHEET, &dialog_sheet());
    assert_golden!(image, "dialog_dark", CROSS_DRIVER);
    gpu.assert_no_validation_errors();
}
