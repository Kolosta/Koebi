//! Pictures recorded and given again: where they land, what they keep, how they batch.

use koebi_core::{Color, Rect, Space, Vec2};
use koebi_text::{FontId, GlyphId};

use super::super::{
    GlyphPrimitive, LEAST_TEXT_SIZE, LinePrimitive, PrimitiveKind, RectPrimitive, Scene,
};
use super::Picture;
use crate::{Fill, FillPrimitive, HueModel, Pointing};

fn rect(x: f32, y: f32, width: f32, height: f32) -> Rect {
    Rect::from_origin_size(Vec2::new(x, y), Vec2::new(width, height))
}

fn glyph(origin: Vec2, size: f32) -> GlyphPrimitive {
    GlyphPrimitive {
        font: FontId::default(),
        glyph: GlyphId(36),
        size,
        origin,
        rotation: 0.0,
        color: Color::WHITE,
    }
}

/// A box drawn in `scene`: a background with a border, a label, a highlight over the label and
/// text over the highlight, at `at`.
fn draw_box(scene: &mut Scene, at: Vec2) {
    let background = RectPrimitive::new(rect(at.x, at.y, 40.0, 20.0), Color::BLACK)
        .with_corner_radius(4.0)
        .with_border(1.0, Color::WHITE);
    scene.push_rect(&background);
    scene.push_glyph(&glyph(at + Vec2::new(4.0, 12.0), 2.0));
    scene.push_rect(&RectPrimitive::new(
        rect(at.x + 3.0, at.y + 6.0, 6.0, 10.0),
        Color::WHITE,
    ));
    scene.push_glyph(&glyph(at + Vec2::new(5.0, 12.0), 2.0));
}

/// `draw` recorded in `space`.
fn recorded(space: Space, draw: impl FnOnce(&mut Scene)) -> Picture {
    let mut scene = Scene::new();
    scene.push_space(space);
    let mut picture = Picture::new();
    scene.begin_picture();
    draw(&mut scene);
    scene.end_picture(&mut picture);
    assert!(scene.is_empty(), "recorded, not drawn");
    picture
}

fn kinds(scene: &Scene) -> Vec<PrimitiveKind> {
    scene.batches().map(|(_, batch)| batch.kind).collect()
}

#[test]
fn a_picture_given_again_where_it_was_recorded_gives_what_was_pushed() {
    let space = Space::new(0.5, Vec2::new(30.0, 10.0));
    let picture = recorded(space, |scene| draw_box(scene, Vec2::new(10.0, 20.0)));
    let mut drawn = Scene::new();
    drawn.push_space(space);
    draw_box(&mut drawn, Vec2::new(10.0, 20.0));
    let mut given = Scene::new();
    given.push_space(space);
    given.push_picture(&picture, Vec2::ZERO);
    assert_eq!(given.rect_instances(), drawn.rect_instances());
    assert_eq!(given.glyphs(), drawn.glyphs());
    assert_eq!(kinds(&given), kinds(&drawn));
}

#[test]
fn a_picture_lands_moved_and_scaled_with_the_space_in_force() {
    let picture = recorded(Space::IDENTITY, |scene| {
        draw_box(scene, Vec2::ZERO);
        scene.push_line(&LinePrimitive::new(
            Vec2::new(0.0, 0.0),
            Vec2::new(10.0, 0.0),
            2.0,
            Color::WHITE,
        ));
    });
    // Moved by (100, 50) in units twice as large, around an origin at (5, 5).
    let mut given = Scene::new();
    given.push_space(Space::new(2.0, Vec2::new(5.0, 5.0)));
    given.push_picture(&picture, Vec2::new(100.0, 50.0));
    let mut drawn = Scene::new();
    drawn.push_space(Space::new(2.0, Vec2::new(205.0, 105.0)));
    draw_box(&mut drawn, Vec2::ZERO);
    drawn.push_line(&LinePrimitive::new(
        Vec2::new(0.0, 0.0),
        Vec2::new(10.0, 0.0),
        2.0,
        Color::WHITE,
    ));
    assert_eq!(given.rect_instances(), drawn.rect_instances());
    assert_eq!(given.line_instances(), drawn.line_instances());
    assert_eq!(given.glyphs(), drawn.glyphs());
}

#[test]
fn a_picture_keeps_what_lies_outside_the_clip_and_text_however_small() {
    let mut scene = Scene::new();
    scene.push_clip(rect(0.0, 0.0, 10.0, 10.0));
    scene.begin_picture();
    // Outside the clip in force, and text a tenth of the least size.
    scene.push_rect(&RectPrimitive::new(
        rect(50.0, 50.0, 10.0, 10.0),
        Color::WHITE,
    ));
    scene.push_glyph(&glyph(Vec2::new(55.0, 55.0), 0.025));
    // A clip of its own.
    scene.push_clip(rect(50.0, 50.0, 4.0, 4.0));
    scene.push_rect(&RectPrimitive::new(
        rect(50.0, 50.0, 10.0, 10.0),
        Color::BLACK,
    ));
    scene.pop_clip();
    let mut picture = Picture::new();
    scene.end_picture(&mut picture);
    assert!(!picture.is_empty());
    assert_eq!(
        scene.clip(),
        Some(rect(0.0, 0.0, 10.0, 10.0)),
        "the clip in force again"
    );
    scene.pop_clip();
    // Given ten times larger: the text shows, and its clip comes with it.
    scene.push_space(Space::new(10.0, Vec2::ZERO));
    scene.push_picture(&picture, Vec2::ZERO);
    assert_eq!((scene.rect_count(), scene.glyph_count()), (2, 1));
    let clips = scene.clip_ids(PrimitiveKind::Rect);
    assert_eq!(clips[0], 0);
    let own = scene.clip_table()[clips[1] as usize - 1];
    assert_eq!(own.rect, rect(500.0, 500.0, 40.0, 40.0));
    // Given where it was recorded: the text is too small to show, the clip in force cuts.
    scene.pop_space();
    scene.push_clip(rect(0.0, 0.0, 52.0, 52.0));
    scene.push_picture(&picture, Vec2::ZERO);
    assert_eq!((scene.rect_count(), scene.glyph_count()), (4, 1));
    let within = scene.clip_ids(PrimitiveKind::Rect)[3];
    assert_eq!(
        scene.clip_table()[within as usize - 1].rect,
        rect(50.0, 50.0, 2.0, 2.0)
    );
}

#[test]
fn pictures_given_side_by_side_share_their_batches() {
    let picture = recorded(Space::IDENTITY, |scene| draw_box(scene, Vec2::ZERO));
    let mut scene = Scene::new();
    // Under them all, the canvas.
    scene.push_rect(&RectPrimitive::new(
        rect(0.0, 0.0, 2000.0, 2000.0),
        Color::BLACK,
    ));
    for at in 0..200_u8 {
        let (column, row) = (f32::from(at % 20), f32::from(at / 20));
        scene.push_picture(&picture, Vec2::new(column * 41.0, row * 21.0));
    }
    assert_eq!(
        kinds(&scene),
        [
            PrimitiveKind::Rect,
            PrimitiveKind::Glyph,
            PrimitiveKind::Rect,
            PrimitiveKind::Glyph,
        ]
    );
    assert_eq!(scene.rect_count(), 1 + 2 * 200);
    // What is pushed over one of them afterwards draws over all of it.
    scene.push_rect(&RectPrimitive::new(rect(5.0, 5.0, 2.0, 2.0), Color::WHITE));
    assert_eq!(scene.draw_count(), 5);
}

#[test]
fn a_picture_outside_the_clip_or_with_nothing_left_to_show_gives_nothing() {
    let tiny = recorded(Space::IDENTITY, |scene| {
        scene.push_glyph(&glyph(Vec2::ZERO, 1.0));
    });
    let boxed = recorded(Space::IDENTITY, |scene| draw_box(scene, Vec2::ZERO));
    let mut scene = Scene::new();
    scene.push_space(Space::new(0.1, Vec2::ZERO));
    scene.push_picture(&tiny, Vec2::ZERO);
    assert!(scene.is_empty());
    assert_eq!(scene.draw_count(), 0);
    scene.pop_space();
    scene.push_clip(rect(0.0, 0.0, 10.0, 10.0));
    scene.push_picture(&boxed, Vec2::new(100.0, 0.0));
    assert!(scene.is_empty());
    assert!(Picture::new().is_empty());
    scene.push_picture(&Picture::new(), Vec2::ZERO);
    assert!(scene.is_empty());
}

#[test]
fn a_picture_begun_while_another_records_goes_to_it_and_ending_twice_does_nothing() {
    let mut scene = Scene::new();
    scene.push_rect(&RectPrimitive::new(rect(0.0, 0.0, 5.0, 5.0), Color::WHITE));
    scene.begin_picture();
    assert!(scene.is_recording());
    scene.begin_picture();
    draw_box(&mut scene, Vec2::ZERO);
    let (mut inner, mut outer) = (Picture::new(), Picture::new());
    scene.end_picture(&mut inner);
    assert!(scene.is_recording());
    assert!(inner.is_empty());
    scene.push_rect(&RectPrimitive::new(rect(0.0, 0.0, 5.0, 5.0), Color::BLACK));
    scene.end_picture(&mut outer);
    assert!(!scene.is_recording());
    assert_eq!(outer.rects.len(), 3);
    scene.end_picture(&mut inner);
    assert!(inner.is_empty());
    assert_eq!(scene.rect_count(), 1, "the scene's own as they were");
}

#[test]
fn recording_again_and_giving_again_allocate_nothing() {
    let mut scene = Scene::new();
    let mut picture = Picture::new();
    let frame = |scene: &mut Scene, picture: &mut Picture| {
        scene.clear();
        scene.push_space(Space::new(0.5, Vec2::new(3.0, 4.0)));
        scene.begin_picture();
        scene.push_clip(rect(0.0, 0.0, 30.0, 30.0));
        draw_box(scene, Vec2::ZERO);
        scene.pop_clip();
        scene.end_picture(picture);
        for at in 0..10_u8 {
            scene.push_picture(picture, Vec2::new(f32::from(at) * 50.0, 0.0));
        }
    };
    for _ in 0..3 {
        frame(&mut scene, &mut picture);
    }
    let (count, ()) = koebi_testkit::allocations(|| frame(&mut scene, &mut picture));
    assert_eq!(count, 0);
}

#[test]
fn a_picture_keeps_its_batches_but_not_the_grid_it_was_recorded_with() {
    let mut scene = Scene::new();
    let mut picture = Picture::new();
    for _ in 0..2 {
        scene.begin_picture();
        draw_box(&mut scene, Vec2::new(500.0, 300.0));
        scene.end_picture(&mut picture);
        assert!(!picture.batches.is_empty());
        assert_eq!(picture.batches.grid_cells(), 0);
    }
    // The scene's own grid still finds what lies under what follows.
    draw_box(&mut scene, Vec2::ZERO);
    assert_eq!(
        kinds(&scene),
        [
            PrimitiveKind::Rect,
            PrimitiveKind::Glyph,
            PrimitiveKind::Rect,
            PrimitiveKind::Glyph,
        ]
    );
}

#[test]
fn layers_pushed_while_recording_stay_on_the_picture_s_and_end_with_it() {
    let mut scene = Scene::new();
    scene.push_layer(2);
    scene.begin_picture();
    scene.push_rect(&RectPrimitive::new(
        rect(0.0, 0.0, 10.0, 10.0),
        Color::WHITE,
    ));
    scene.push_layer(5);
    assert_eq!(scene.layer(), 2);
    scene.push_clip(rect(0.0, 0.0, 4.0, 4.0));
    scene.push_rect(&RectPrimitive::new(
        rect(20.0, 0.0, 10.0, 10.0),
        Color::WHITE,
    ));
    // Left pushed: popped as it ends.
    let mut picture = Picture::new();
    scene.end_picture(&mut picture);
    assert_eq!((scene.layer(), scene.clip()), (2, None));
    assert_eq!(picture.batches.len(), 1, "one layer, one batch");
    scene.pop_layer();
    assert_eq!(scene.layer(), 0);
    scene.push_picture(&picture, Vec2::ZERO);
    assert_eq!(scene.draw_count(), 1);
}

#[test]
fn a_picture_given_while_another_records_keeps_its_text_however_small() {
    let inner = recorded(Space::IDENTITY, |scene| {
        scene.push_glyph(&glyph(Vec2::new(5.0, 5.0), 2.0));
    });
    let mut scene = Scene::new();
    scene.push_space(Space::new(0.01, Vec2::ZERO));
    scene.begin_picture();
    scene.push_picture(&inner, Vec2::ZERO);
    let mut outer = Picture::new();
    scene.end_picture(&mut outer);
    scene.pop_space();
    assert_eq!(outer.glyphs.len(), 1);
    // A hundred times larger, as large as it was drawn.
    scene.push_picture(&outer, Vec2::ZERO);
    assert_eq!(scene.glyphs()[0].size, 2.0);
}

#[test]
fn text_given_again_shows_down_to_the_least_size_in_the_window_s_pixels() {
    let picture = recorded(Space::IDENTITY, |scene| {
        scene.push_glyph(&glyph(Vec2::ZERO, 1.0));
    });
    let given = |scale: f32, scale_factor: f32| {
        let mut scene = Scene::new();
        scene.set_scale_factor(scale_factor);
        scene.push_space(Space::new(scale, Vec2::ZERO));
        scene.push_picture(&picture, Vec2::new(10.0, 10.0));
        scene.glyph_count()
    };
    let least = LEAST_TEXT_SIZE / 3.0;
    assert_eq!(given(least * 1.01, 3.0), 1);
    assert_eq!(given(least * 0.99, 3.0), 0);
    assert_eq!(given(least * 1.01, 1.0), 0);
}

#[test]
fn pictures_shrunk_side_by_side_share_their_batches() {
    // Half a pixel apart, as the nodes of a graph far out.
    let picture = recorded(Space::IDENTITY, |scene| draw_box(scene, Vec2::ZERO));
    let mut scene = Scene::new();
    scene.push_space(Space::new(0.5, Vec2::ZERO));
    for at in 0..100_u8 {
        let (column, row) = (f32::from(at % 10), f32::from(at / 10));
        scene.push_picture(&picture, Vec2::new(column * 41.0, row * 21.0));
    }
    assert_eq!(scene.draw_count(), 4);
}

#[test]
fn every_fill_lands_moved_and_scaled_with_the_space_in_force() {
    let fills = [
        Fill::Corners {
            top_left: Color::WHITE,
            top_right: Color::BLACK,
            bottom_right: Color::WHITE,
            bottom_left: Color::BLACK,
        },
        Fill::Checker {
            size: 3.0,
            light: Color::WHITE,
            dark: Color::BLACK,
        },
        Fill::Hues {
            model: HueModel::Oklch,
            vertical: true,
            lightness: 0.7,
            chroma: 0.1,
        },
        Fill::HueSaturation { value: 0.5 },
        Fill::Wheel {
            model: HueModel::Hsl,
            level: 0.5,
            chroma: 0.1,
        },
        Fill::Ring {
            model: HueModel::Hsv,
            inner: 0.6,
            lightness: 0.5,
            chroma: 0.1,
        },
        Fill::Triangle { hue: 0.25 },
        Fill::Arrow {
            pointing: Pointing::Down,
            color: Color::WHITE,
            outline: Color::BLACK,
            outline_width: 1.5,
        },
        Fill::Dots {
            origin: Vec2::new(1.0, 2.0),
            spacing: 8.0,
            subdivisions: 4,
            size: 2.0,
            color: Color::WHITE,
            fine: 0.5,
        },
    ];
    for fill in fills {
        // Every kind: a new one does not build here until it is checked too.
        match fill {
            Fill::Corners { .. }
            | Fill::Checker { .. }
            | Fill::Hues { .. }
            | Fill::HueSaturation { .. }
            | Fill::Wheel { .. }
            | Fill::Ring { .. }
            | Fill::Triangle { .. }
            | Fill::Arrow { .. }
            | Fill::Dots { .. } => {}
        }
        let primitive =
            FillPrimitive::new(rect(2.0, 3.0, 20.0, 10.0), fill).with_corner_radius(2.0);
        let picture = recorded(Space::IDENTITY, |scene| scene.push_fill(&primitive));
        let mut given = Scene::new();
        given.push_space(Space::new(2.0, Vec2::new(5.0, 5.0)));
        given.push_picture(&picture, Vec2::new(100.0, 50.0));
        let mut drawn = Scene::new();
        drawn.push_space(Space::new(2.0, Vec2::new(205.0, 105.0)));
        drawn.push_fill(&primitive);
        assert_eq!(given.fill_instances(), drawn.fill_instances(), "{fill:?}");
    }
}
