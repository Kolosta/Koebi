//! Tests of rows that show previews ([`ItemMark::Preview`]): asked of the delegate for the
//! rows in sight only, at their size in physical pixels; an image over a checkerboard, else
//! the row's icon.

use koebi_core::Extent;
use koebi_render::ImageId;

use super::*;

/// The height of rows that show previews: as an Outliner's Layers mode asks for.
const TALL: f32 = 48.0;

/// Gives an image for the rows of `shown`, records the rows asked for and at what size.
#[derive(Default)]
struct Pictures {
    shown: Vec<u64>,
    asked: Vec<(u64, Extent)>,
}

impl ListDelegate for Pictures {
    fn preview(&mut self, item: &ListItem<'_>, extent: Extent) -> Option<ItemPreview> {
        self.asked.push((item.id, extent));
        self.shown.contains(&item.id).then(|| ItemPreview {
            image: ImageId::from_raw(1),
            uv: Rect::from_min_max(Vec2::ZERO, Vec2::splat(0.5)),
        })
    }
}

/// Thirty top-level rows, each with a preview, but the second, with an icon.
fn tall_items() -> Vec<ListItem<'static>> {
    (1..=30)
        .map(|id| {
            let item = ListItem::new(id, "Layer");
            if id == 2 {
                item.with_icon(koebi_icons::interface::CHEVRON_RIGHT)
            } else {
                item.with_preview(koebi_icons::interface::CHEVRON_RIGHT)
            }
        })
        .collect()
}

/// A frame of a list `height` high of [`tall_items`], scrolled down by `scrolled` as far as it
/// scrolls.
fn frame(pictures: &mut Pictures, list: &mut ListState, height: f32, scrolled: f32) -> Scene {
    let styles = crate::test_styles();
    let (mut scene, mut state, mut input) = (Scene::new(), UiState::new(), Input::new());
    let items = tall_items();
    let options = ListOptions {
        row_height: Some(TALL),
        ..ListOptions::TREE
    };
    let rect = Rect::from_origin_size(Vec2::ZERO, Vec2::new(200.0, height));
    // The first frame learns how far the rows reach, the second shows them scrolled.
    for _ in 0..2 {
        list.scroll().set_offset(Vec2::new(0.0, scrolled));
        scene.clear();
        pictures.asked.clear();
        let mut ui = Ui::new(&mut scene, &styles, &input, &mut state);
        ui.list(LIST_ID, rect, list, &items, &options, pictures);
        drop(ui);
        input.end_frame();
    }
    scene
}

#[test]
fn previews_are_asked_for_the_rows_in_sight_at_their_size_in_pixels() {
    let style = style();
    let mut pictures = Pictures {
        shown: vec![1, 3],
        ..Pictures::default()
    };
    let mut list = ListState::new();
    // A view of 180: the rows of 48 at 0, 48, 96 and 144 show; not the twenty-six below.
    let scene = frame(&mut pictures, &mut list, 180.0, 0.0);
    let side = TALL - 2.0 * (style.preview_inset + style.preview_padding);
    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "36"
    )]
    let extent = Extent::new(side as u32, side as u32);
    assert_eq!(pictures.asked, [(1, extent), (3, extent), (4, extent)]);
    // Two images over their checkerboards; the others show their icons, the second row its own.
    assert_eq!(scene.image_count(), 2);
    assert_eq!(scene.icon_count(), 2);
    assert!(scene.rect_count() > 2, "the checkerboards");
    // Scrolled to the bottom: the last rows are asked for, the first no longer.
    let scene = frame(&mut pictures, &mut list, 180.0, 30.0 * TALL);
    let asked: Vec<u64> = pictures.asked.iter().map(|(id, _)| *id).collect();
    assert_eq!(asked, [27, 28, 29, 30]);
    assert_eq!(scene.image_count(), 0);
    assert_eq!(scene.icon_count(), 4);
}

#[test]
fn rows_one_unit_high_ask_for_a_preview_the_size_of_an_icon() {
    // Rows one unit high still keep an icon's room: the preview has none left once inset.
    let style = style();
    assert!(ROW - 2.0 * (style.preview_inset + style.preview_padding) > 0.0);
    let mut pictures = Pictures {
        shown: vec![1],
        ..Pictures::default()
    };
    let styles = crate::test_styles();
    let (mut scene, mut state, input) = (Scene::new(), UiState::new(), Input::new());
    let items = [ListItem::new(1, "Layer").with_preview(koebi_icons::interface::CHEVRON_RIGHT)];
    let mut list = ListState::new();
    let rect = Rect::from_origin_size(Vec2::ZERO, Vec2::new(200.0, 100.0));
    let mut ui = Ui::new(&mut scene, &styles, &input, &mut state);
    ui.list(
        LIST_ID,
        rect,
        &mut list,
        &items,
        &ListOptions::TREE,
        &mut pictures,
    );
    drop(ui);
    // One unit high, the slot is an icon's: what is left of it inside its padding is asked.
    let side = styles.icon.size - 2.0 * style.preview_padding;
    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "small"
    )]
    let side = side.round() as u32;
    assert_eq!(pictures.asked, [(1, Extent::new(side, side))]);
    assert_eq!(scene.image_count(), 1);
}

#[test]
fn badges_lie_after_the_mark_in_the_label_s_color() {
    let styles = crate::test_styles();
    let (mut scene, mut state, input) = (Scene::new(), UiState::new(), Input::new());
    let items = [
        ListItem::new(1, "Layer")
            .with_icon(koebi_icons::interface::CHEVRON_RIGHT)
            .with_badges([Some(koebi_icons::interface::CHEVRON_RIGHT), None]),
        ListItem::new(2, "Layer")
            .with_preview(koebi_icons::interface::CHEVRON_RIGHT)
            .with_badges([None, Some(koebi_icons::interface::CHEVRON_RIGHT)]),
        ListItem::new(3, "Layer")
            .with_icon(koebi_icons::interface::CHEVRON_RIGHT)
            .with_badges([Some(koebi_icons::interface::CHEVRON_RIGHT); 2]),
    ];
    let mut list = ListState::new();
    let rect = Rect::from_origin_size(Vec2::ZERO, Vec2::new(200.0, 100.0));
    let mut ui = Ui::new(&mut scene, &styles, &input, &mut state);
    ui.list(
        LIST_ID,
        rect,
        &mut list,
        &items,
        &ListOptions::TREE,
        &mut (),
    );
    drop(ui);
    let icons: Vec<([f32; 4], [f32; 4])> = scene.icon_draws().collect();
    assert_eq!(icons.len(), 7);
    let (size, gap, label) = (styles.icon.size, styles.list.gap, styles.list.label);
    // After an icon, one icon and a gap further, in the label's color.
    let ([mark, ..], _) = icons[0];
    let ([badge, ..], color) = icons[1];
    assert!((badge - (mark + size + gap)).abs() < 0.5, "{mark} {badge}");
    assert_eq!(color, [label.r, label.g, label.b, label.a]);
    // After a preview, past its well; the second alone, in the first's place.
    let ([shown, ..], _) = icons[2];
    let ([badge, ..], _) = icons[3];
    assert!(badge > shown + size, "{shown} {badge}");
    // Two, one after the other.
    let ([first, ..], _) = icons[5];
    let ([second, ..], _) = icons[6];
    assert!(
        (second - (first + size + gap)).abs() < 0.5,
        "{first} {second}"
    );
}
