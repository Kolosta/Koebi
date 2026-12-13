//! What a modal transform draws over the canvas, for the selection's and the marks' alike: the
//! pivot's cross, lines outlined to show on light pages, a dashed guide to the pointer, and
//! the values typed at the canvas's bottom left.

use koebi_core::{Rect, Vec2};
use koebi_render::{LinePrimitive, Scene};
use koebi_ui::{Align, PanelLevel, Ui};

use super::ModalStyle;
use super::input::Typed;

/// The cross that marks the pivot at `pivot`, its arms two dashes long.
pub(super) fn cross(scene: &mut Scene, pivot: Vec2, style: ModalStyle) {
    let arm = style.dash * 2.0;
    for (from, to) in [
        (pivot - Vec2::new(arm, 0.0), pivot + Vec2::new(arm, 0.0)),
        (pivot - Vec2::new(0.0, arm), pivot + Vec2::new(0.0, arm)),
    ] {
        outlined(scene, from, to, style);
    }
}

/// A line in the guide's color over its outline.
pub(super) fn outlined(scene: &mut Scene, from: Vec2, to: Vec2, style: ModalStyle) {
    scene.push_line(&LinePrimitive::new(from, to, 3.0, style.outline));
    scene.push_line(&LinePrimitive::new(from, to, 1.0, style.guide));
}

/// A dashed guide from `from` to `to`, dashes and gaps of the style's length, outlined, its
/// first dash at `from`.
pub(super) fn dashed(scene: &mut Scene, from: Vec2, to: Vec2, style: ModalStyle) {
    let line = to - from;
    let length = line.length();
    let dash = style.dash;
    if length <= 0.0 || dash <= 0.0 {
        return;
    }
    let along = line / length;
    let mut at = 0.0;
    while at < length {
        let end = (at + dash).min(length);
        outlined(scene, from + along * at, from + along * end, style);
        at += 2.0 * dash;
    }
}

/// The values `typed`, as it describes them, at the bottom left of the canvas `area`.
pub(super) fn draw_typed(ui: &mut Ui<'_>, area: Rect, typed: &Typed) {
    let text = typed.shown();
    let font = ui.styles().text.label.clone();
    let color = ui.styles().text.primary;
    let height = ui.styles().button.height;
    let inset = ui.styles().panel.padding;
    let width = ui.text_width(text, &font) + 2.0 * inset;
    let rect = Rect::from_min_max(
        Vec2::new(area.min.x + inset, area.max.y - inset - height),
        Vec2::new(area.min.x + inset + width, area.max.y - inset),
    );
    let inside = ui.panel(rect, PanelLevel::Second);
    ui.label(text, inside, &font, color, Align::Start);
}
