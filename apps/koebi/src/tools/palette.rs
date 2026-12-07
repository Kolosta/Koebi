//! The tool palette: a column of tool buttons over the top left corner of a Viewport's canvas,
//! the tools of the session's mode in registry order, the tool in use pressed. A click chooses
//! a tool; its tooltip names it.

use koebi_core::{Rect, Vec2};
use koebi_design::DesignSystem;
use koebi_doc::Session;
use koebi_i18n::tr;
use koebi_tokens::{component, semantic};
use koebi_ui::{Button, Ui, WidgetId};

use super::{choose, current, tools_of};

/// How the palette looks.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct PaletteStyle {
    /// The side of a tool button.
    pub(crate) button: f32,
    /// The space between the palette and the canvas's edges.
    pub(crate) inset: f32,
}

impl PaletteStyle {
    /// Reads the style from the design's tokens.
    pub(crate) fn resolve(design: &DesignSystem) -> Self {
        Self {
            button: design.get(component::TOOL_PALETTE_BUTTON_SIZE),
            inset: design.get(semantic::SPACING_EDITOR_INSET),
        }
    }
}

/// Where the palette of `count` tools lies over `area`.
pub(crate) fn rect(area: Rect, count: usize, style: PaletteStyle) -> Rect {
    #[allow(clippy::cast_precision_loss, reason = "a few tools")]
    let height = style.button * count as f32;
    let min = area.min + Vec2::splat(style.inset);
    Rect::from_origin_size(min, Vec2::new(style.button, height))
}

/// Draws the palette of the session's mode over `area`; a click chooses a tool. Returns where
/// it lies, which clicks on the canvas leave alone.
pub(crate) fn show(
    ui: &mut Ui<'_>,
    id: WidgetId,
    area: Rect,
    session: &mut Session,
    style: PaletteStyle,
) -> Rect {
    let mode = session.mode();
    let count = tools_of(mode).count();
    let column = rect(area, count, style);
    if count == 0 {
        return Rect::ZERO;
    }
    let in_use = current(session).map(super::Tool::id);
    for (index, tool) in tools_of(mode).enumerate() {
        #[allow(clippy::cast_precision_loss, reason = "a few tools")]
        let at = column.min + Vec2::new(0.0, style.button * index as f32);
        let bounds = Rect::from_origin_size(at, Vec2::splat(style.button));
        let button = id.with(index as u64);
        let response = Button::new(button)
            .icon(tool.icon())
            .selected(in_use == Some(tool.id()))
            .width(style.button)
            .height(style.button)
            .show(ui, bounds);
        ui.tooltip(button, tr(tool.name()), bounds);
        if response.clicked {
            choose(session, tool);
        }
    }
    column
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_palette_stacks_its_buttons_inside_the_canvas_corner() {
        let area = Rect::from_min_max(Vec2::new(20.0, 30.0), Vec2::new(500.0, 400.0));
        let style = PaletteStyle {
            button: 32.0,
            inset: 8.0,
        };
        let column = rect(area, 3, style);
        assert_eq!(column.min, Vec2::new(28.0, 38.0));
        assert_eq!(column.size(), Vec2::new(32.0, 96.0));
        assert!(area.contains(column.max));
    }
}
