//! A color row following a swatch of the document: picked in its picker's palette or added with
//! its plus, recolored with every input following it, unlinked by the button at its end, each
//! change one undo step.

use koebi_doc::kinds::fill;
use koebi_doc::{SwatchId, Value};
use koebi_ui::MENU_CLOSE;

use super::super::{Panel, Tab};
use super::settings::{setting, tall};
use super::*;

const TEAL: Color = Color::from_hex(0x00_80_80);
const RED: Color = Color::from_hex(0xD0_30_20);

/// The id of the button unlinking color field `field` from its swatch.
fn unlink(field: WidgetId) -> WidgetId {
    field.with(10)
}

/// The id of swatch `index` in the palette of color field `field`'s picker, past them its plus.
fn tile(field: WidgetId, index: usize) -> WidgetId {
    field.with(1).with(100 + index as u64)
}

/// The id of the plus of color field `field`'s palette.
fn plus(field: WidgetId) -> WidgetId {
    field.with(1).with(99)
}

/// A [`tall`] editor of the square, its fill's color row in sight, the document holding the
/// swatches Teal and Red: the editor, the fill, the swatches and the row's color field.
fn swatched() -> (Harness, NodeId, [SwatchId; 2], WidgetId) {
    let mut swatches = [SwatchId(0); 2];
    let (mut harness, square) = tall(|document, _| {
        for (slot, (name, color)) in [("Teal", TEAL), ("Red", RED)].into_iter().enumerate() {
            swatches[slot] = ops::add_swatch(document, name, color.to_linear()).unwrap();
        }
    });
    harness.open_but(&[Panel::Fills, Panel::Strokes, Panel::Order]);
    harness.frame();
    let fill = harness.paints(square)[0];
    (
        harness,
        fill,
        swatches,
        setting(ids::FILL, fill::COLOR.index()),
    )
}

impl Harness {
    /// The swatch the fill `paint`'s color follows.
    fn followed(&self, paint: NodeId) -> Option<SwatchId> {
        ops::followed_swatch(self.document(), paint, fill::COLOR.index())
    }

    /// The color `paint`'s color input holds as its own.
    fn own_color(&self, paint: NodeId) -> Option<Value> {
        (self.document().graph().node(paint))
            .and_then(|node| node.input(fill::COLOR.index()))
            .cloned()
    }

    /// Opens color field `field`'s picker; it shows the frame after.
    fn open_picker(&mut self, field: WidgetId) {
        self.click(field);
        self.frame();
    }

    /// Closes the picker open, keeping its changes.
    fn close_picker(&mut self) {
        self.input.trigger(&MENU_CLOSE);
        self.frame();
        self.frame();
    }
}

#[test]
fn a_swatch_picked_is_followed_edited_by_its_row_and_unlinked_in_one_step_each() {
    let (mut harness, paint, [_, red], color) = swatched();
    // No swatch followed: no button.
    assert!(harness.state.widget_rect(unlink(color)).is_none());
    let steps = harness.steps();
    harness.open_picker(color);
    harness.click(tile(color, 1));
    harness.close_picker();
    assert_eq!(harness.followed(paint), Some(red));
    assert_eq!(
        harness.own_color(paint),
        Some(Value::Color(RED.to_linear()))
    );
    assert_eq!(
        (harness.steps(), harness.last_step()),
        (steps + 1, Some("Color"))
    );
    // The button at the row's end, a square after the gap of the row's columns.
    let (field, button) = (harness.rect_of(color), harness.rect_of(unlink(color)));
    let opacity = harness.rect_of(setting(ids::FILL, fill::OPACITY.index()));
    let gap = harness.styles.property_group.column_gap;
    assert!(
        (button.max.x - opacity.max.x).abs() < 0.01,
        "{button:?} {opacity:?}"
    );
    assert!((button.width() - button.height()).abs() < 0.01);
    assert!(
        (button.min.x - field.max.x - gap).abs() < 0.01,
        "{field:?} {button:?}"
    );
    assert!((field.min.x - opacity.min.x).abs() < 0.01);
    // Its row recolors the swatch, and its own color with it.
    harness.open_picker(color);
    let picker = color.with(1);
    harness.click(picker.with(25));
    harness.frame();
    harness.type_in(picker.with(30), "0000FF");
    harness.close_picker();
    let blue = Color::from_hex(0x00_00_FF).to_linear();
    let swatch = harness
        .document()
        .swatches()
        .get(red)
        .map(|swatch| swatch.color);
    assert_eq!(swatch, Some(blue));
    assert_eq!(harness.own_color(paint), Some(Value::Color(blue)));
    // Unlinked: the color stays, the button goes.
    let steps = harness.steps();
    harness.click(unlink(color));
    harness.frame();
    assert_eq!(harness.followed(paint), None);
    assert_eq!(harness.own_color(paint), Some(Value::Color(blue)));
    assert_eq!(
        (harness.steps(), harness.last_step()),
        (steps + 1, Some("Unlink From Swatch"))
    );
    assert!(harness.state.widget_rect(unlink(color)).is_none());
}

#[test]
fn the_plus_adds_the_color_as_a_swatch_the_row_follows() {
    let (mut harness, paint, _, color) = swatched();
    let own = harness.own_color(paint);
    harness.open_picker(color);
    harness.click(plus(color));
    harness.close_picker();
    let added = harness
        .followed(paint)
        .expect("a swatch added and followed");
    let swatches = harness.document().swatches();
    assert_eq!(swatches.len(), 3);
    let swatch = swatches.get(added).unwrap();
    assert_eq!(swatch.name, "Swatch 1");
    assert_eq!(Some(Value::Color(swatch.color)), own);
    assert_eq!(harness.last_step(), Some("Color"));
}

#[test]
fn a_steady_frame_of_a_row_following_a_swatch_allocates_nothing() {
    let (mut harness, _, _, color) = swatched();
    harness.open_picker(color);
    harness.click(tile(color, 0));
    harness.frame();
    let (count, ()) = koebi_testkit::allocations(|| harness.frame());
    assert_eq!(count, 0, "a steady frame with the picker open allocated");
    harness.close_picker();
    let (count, ()) = koebi_testkit::allocations(|| harness.frame());
    assert_eq!(count, 0, "a steady frame of the row allocated");
}

#[test]
fn a_row_following_a_swatch_golden() {
    let (mut document, [square, _]) = document(0);
    let teal = ops::add_swatch(&mut document, "Teal", TEAL.to_linear()).unwrap();
    let paint = ops::paints(&document, square).next().unwrap();
    ops::follow_swatch(&mut document, paint, fill::COLOR.index(), teal).unwrap();
    let mut harness = Harness::with_bar(document, 240.0);
    harness.show_tab(Tab::Paint);
    harness.open_but(&[Panel::Fills, Panel::Strokes, Panel::Order]);
    harness.input.pointer_moved(Vec2::new(-10.0, -10.0));
    for _ in 0..3 {
        harness.frame();
    }
    assert_golden(&mut harness, "properties_swatch");
}
