//! The glyphs that stand for the pointer during a wrapped drag (ADR 0032): move, rotate turned
//! along the circle around its pivot, scale along the line from it; each on a light and a dark
//! canvas, its shadow keeping it visible on both.

mod common;

use common::render;
use koebi_core::{Color, Extent, Rect, Vec2};
use koebi_design::DesignSystem;
use koebi_render::{RectPrimitive, Scene};
use koebi_testkit::{Tolerance, assert_golden, gpu_or_skip};
use koebi_tokens::KOEBI;
use koebi_ui::{CursorGlyph, Input, Styles, Ui, UiState, VirtualCursor};

/// Anti-aliased edges may differ by a few units between drivers.
const CROSS_DRIVER: Tolerance = Tolerance::new(3, 8);

#[test]
fn cursor_glyphs_match_golden() {
    let Some(gpu) = gpu_or_skip("cursor_glyphs_match_golden") else {
        return;
    };
    let styles = Styles::resolve(&DesignSystem::new(&KOEBI).expect("Koebi's schema is valid"));
    let window = Rect::from_origin_size(Vec2::ZERO, Vec2::new(320.0, 96.0));
    let mut state = UiState::new();
    state.set_window(window);
    let mut input = Input::new();
    let mut scene = Scene::new();
    {
        let mut ui = Ui::new(&mut scene, &styles, &input, &mut state);
        // A light canvas above, a dark one below.
        let light = Rect::from_min_max(Vec2::ZERO, Vec2::new(320.0, 48.0));
        let dark = Rect::from_min_max(Vec2::new(0.0, 48.0), Vec2::new(320.0, 96.0));
        ui.scene()
            .push_rect(&RectPrimitive::new(light, Color::rgb(0.94, 0.94, 0.94)));
        ui.scene()
            .push_rect(&RectPrimitive::new(dark, Color::rgb(0.12, 0.12, 0.12)));
        for (row, y) in [(light, 24.0), (dark, 72.0)] {
            let glyphs = [
                (CursorGlyph::Move, Vec2::ZERO),
                // Rotations around a pivot below, to the left and above the cursor.
                (
                    CursorGlyph::Rotate { pivot: Vec2::ZERO },
                    Vec2::new(0.0, -40.0),
                ),
                (
                    CursorGlyph::Rotate { pivot: Vec2::ZERO },
                    Vec2::new(40.0, 0.0),
                ),
                (
                    CursorGlyph::Rotate { pivot: Vec2::ZERO },
                    Vec2::new(28.0, 28.0),
                ),
                // Scales flat, upright and diagonal.
                (
                    CursorGlyph::Scale { pivot: Vec2::ZERO },
                    Vec2::new(40.0, 0.0),
                ),
                (
                    CursorGlyph::Scale { pivot: Vec2::ZERO },
                    Vec2::new(0.0, 40.0),
                ),
                (
                    CursorGlyph::Scale { pivot: Vec2::ZERO },
                    Vec2::new(28.0, -28.0),
                ),
            ];
            for (index, (glyph, from_pivot)) in glyphs.into_iter().enumerate() {
                let at = Vec2::new(24.0 + 44.0 * index as f32, y);
                // The pivot lies where the cursor's line points from.
                let glyph = match glyph {
                    CursorGlyph::Move => CursorGlyph::Move,
                    CursorGlyph::Rotate { .. } => CursorGlyph::Rotate {
                        pivot: at - from_pivot,
                    },
                    CursorGlyph::Scale { .. } => CursorGlyph::Scale {
                        pivot: at - from_pivot,
                    },
                };
                ui.cursor_glyph(glyph, VirtualCursor::new(at), row);
            }
        }
    }
    input.end_frame();
    scene.set_clear_color(styles.background);
    let image = render(&gpu, Extent::new(320, 96), &scene);
    assert_golden!(&image, "cursor_glyphs", CROSS_DRIVER);
    gpu.assert_no_validation_errors();
}
