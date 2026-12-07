//! Tests of pie menus: placement, pointing, choosing by the held key or a click, closing.

use koebi_render::Scene;
use koebi_text::Fonts;

use super::*;
use crate::{Input, PointerButton, Styles, UiState};

const PIE_ID: WidgetId = WidgetId::new("pie");

const ITEMS: [PieItem<'static>; 4] = [
    PieItem::new("Left"),
    PieItem::new("Right"),
    PieItem::new("Bottom").enabled(false),
    PieItem::new("Top"),
];

fn bounds() -> Rect {
    Rect::from_origin_size(Vec2::ZERO, Vec2::new(600.0, 400.0))
}

const CENTER: Vec2 = Vec2::new(300.0, 200.0);

/// A pie, its UI state and input, one frame at a time.
struct Harness {
    state: UiState,
    pie: PieState,
    input: Input,
    styles: Styles,
}

impl Harness {
    fn new() -> Self {
        let mut state = UiState::new();
        state.set_fonts(Fonts::with_embedded());
        Self {
            state,
            pie: PieState::new(),
            input: Input::new(),
            styles: crate::test_styles(),
        }
    }

    /// Opens the pie at the center, the pointer there, S held.
    fn open(&mut self) {
        self.input.pointer_moved(CENTER);
        self.input.key(Key::S, true);
        self.pie.open(CENTER, Some(Key::S));
    }

    /// One frame of the pie: the item chosen, and what it drew.
    fn frame(&mut self) -> (Option<usize>, Scene) {
        let mut scene = Scene::new();
        let chosen = {
            let mut ui = Ui::new(&mut scene, &self.styles, &self.input, &mut self.state);
            ui.pie(PIE_ID, &mut self.pie, &ITEMS, bounds())
        };
        self.input.end_frame();
        (chosen, scene)
    }

    fn chosen(&mut self) -> Option<usize> {
        self.frame().0
    }

    /// A click of the primary button at `at`: the item chosen on either frame.
    fn click(&mut self, at: Vec2) -> Option<usize> {
        self.input.pointer_moved(at);
        self.input.primary_button(true, at);
        let pressed = self.chosen();
        self.input.primary_button(false, at);
        pressed.or_else(|| self.chosen())
    }
}

#[test]
fn items_lie_around_the_center_in_blenders_order() {
    let size = Vec2::new(60.0, 20.0);
    let rect = |slot: usize| item_rect(CENTER, SLOTS[slot], 100.0, size);
    // Left and right: beside the points at the radius, away from the center.
    assert_eq!(rect(0).max, Vec2::new(200.0, 210.0));
    assert_eq!(rect(1).min, Vec2::new(400.0, 190.0));
    // Bottom and top: centered on them.
    assert_eq!(rect(2).center(), Vec2::new(300.0, 300.0));
    assert_eq!(rect(3).center(), Vec2::new(300.0, 100.0));
    // The diagonals: top left, top right, bottom left, bottom right.
    assert!(rect(4).max.x < CENTER.x && rect(4).max.y < CENTER.y);
    assert!(rect(5).min.x > CENTER.x && rect(5).max.y < CENTER.y);
    assert!(rect(6).max.x < CENTER.x && rect(6).min.y > CENTER.y);
    assert!(rect(7).min.x > CENTER.x && rect(7).min.y > CENTER.y);
    // A pie past the window's edge moves back inside it, as far as it fits.
    let past = Rect::from_min_max(Vec2::new(-30.0, 10.0), Vec2::new(70.0, 60.0));
    assert_eq!(inside(past, bounds()), Vec2::new(30.0, 0.0));
    let wide = Rect::from_min_max(Vec2::new(-10.0, 10.0), Vec2::new(700.0, 60.0));
    assert_eq!(inside(wide, bounds()), Vec2::new(10.0, 0.0));
}

#[test]
fn the_pointer_points_at_the_item_under_it_or_the_nearest_direction() {
    let rects: Vec<Rect> = (0..4)
        .map(|slot| item_rect(CENTER, SLOTS[slot], 100.0, Vec2::new(60.0, 20.0)))
        .collect();
    // In the dead zone: nothing.
    assert_eq!(
        pointed_at(CENTER + Vec2::new(5.0, 5.0), CENTER, &rects, 14.0),
        None
    );
    // Past it, the nearest direction: right, then bottom, then top.
    assert_eq!(
        pointed_at(CENTER + Vec2::new(30.0, 8.0), CENTER, &rects, 14.0),
        Some(1)
    );
    assert_eq!(
        pointed_at(CENTER + Vec2::new(-4.0, 30.0), CENTER, &rects, 14.0),
        Some(2)
    );
    assert_eq!(
        pointed_at(CENTER + Vec2::new(10.0, -30.0), CENTER, &rects, 14.0),
        Some(3)
    );
    // Over an item, that item, whatever the direction.
    let over = rects[0].center();
    assert_eq!(pointed_at(over, CENTER, &rects, 14.0), Some(0));
}

#[test]
fn releasing_the_held_key_chooses_the_item_pointed_at() {
    let mut harness = Harness::new();
    harness.open();
    assert_eq!(harness.chosen(), None);
    // Towards the right while S is held: it points there, and waits.
    harness.input.pointer_moved(CENTER + Vec2::new(60.0, 5.0));
    assert_eq!(harness.chosen(), None);
    assert_eq!(harness.pie.pointed(), Some(1));
    assert!(harness.pie.is_open());
    // S released: the right item.
    harness.input.key(Key::S, false);
    assert_eq!(harness.chosen(), Some(1));
    assert!(!harness.pie.is_open());
    // Closed, it shows and chooses nothing.
    let (chosen, scene) = harness.frame();
    assert_eq!((chosen, scene.is_empty()), (None, true));
}

#[test]
fn released_at_once_the_pie_waits_for_a_click() {
    let mut harness = Harness::new();
    harness.open();
    harness.input.key(Key::S, false);
    assert_eq!(harness.chosen(), None);
    assert!(
        harness.pie.is_open(),
        "released in the center, it stays open"
    );
    // A click up the top: the top item.
    assert_eq!(harness.click(CENTER + Vec2::new(0.0, -70.0)), Some(3));
    assert!(!harness.pie.is_open());
    // Enter chooses the item pointed at too.
    harness.open();
    harness.input.key(Key::S, false);
    assert_eq!(harness.chosen(), None);
    harness.input.pointer_moved(CENTER + Vec2::new(-50.0, 0.0));
    assert_eq!(harness.chosen(), None);
    harness.input.trigger(&PIE_CHOOSE);
    assert_eq!(harness.chosen(), Some(0));
}

#[test]
fn a_click_in_the_center_the_right_button_or_escape_close_it() {
    let mut harness = Harness::new();
    for close in 0..3 {
        harness.open();
        harness.input.key(Key::S, false);
        harness.chosen();
        let chosen = match close {
            0 => harness.click(CENTER),
            1 => {
                harness.input.button(
                    PointerButton::Secondary,
                    true,
                    CENTER + Vec2::new(80.0, 0.0),
                );
                harness.chosen()
            }
            _ => {
                harness.input.trigger(&PIE_CLOSE);
                harness.chosen()
            }
        };
        assert_eq!(chosen, None, "{close}");
        assert!(!harness.pie.is_open(), "{close}");
        harness
            .input
            .button(PointerButton::Secondary, false, CENTER);
        harness.chosen();
    }
}

#[test]
fn a_disabled_item_is_pointed_at_but_not_chosen() {
    let mut harness = Harness::new();
    harness.open();
    harness.input.pointer_moved(CENTER + Vec2::new(0.0, 60.0));
    harness.chosen();
    assert_eq!(harness.pie.pointed(), Some(2));
    harness.input.key(Key::S, false);
    assert_eq!(harness.chosen(), None);
    assert!(harness.pie.is_open());
    assert_eq!(harness.click(CENTER + Vec2::new(0.0, 60.0)), None);
    assert!(harness.pie.is_open());
}

#[test]
fn the_ring_is_marked_towards_the_pointer_past_the_dead_zone() {
    let mut harness = Harness::new();
    harness.open();
    let (_, centered) = harness.frame();
    harness.input.pointer_moved(CENTER + Vec2::new(60.0, 0.0));
    let (_, pointing) = harness.frame();
    // The ring and its outline, a pill per item; past the dead zone, the indicator too.
    assert_eq!(centered.rect_count(), 2 + ITEMS.len());
    assert_eq!(pointing.rect_count(), centered.rect_count() + 1);
    assert!(centered.glyph_count() > 0, "the labels are drawn");
}
