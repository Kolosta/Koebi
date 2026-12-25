//! The palette of a color picker ([`ColorPalette`]): colors offered as swatches in rows, each
//! picking its color and named in its tooltip when it has a name; the one the color follows
//! marked whatever the color, or else those of the color itself; and a last tile, a plus,
//! adding the color to the palette.
//!
//! The tiles share the swatches' side and gaps: the plus lies where the next swatch will.

use koebi_core::{Color, Rect, Vec2};
use koebi_i18n::tr;

use crate::id::WidgetId;
use crate::ui::Ui;
use crate::widgets::button::Button;

/// What the user did with a palette this frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PaletteChoice {
    /// Picked the color of the swatch at this index.
    Picked(usize),
    /// Asked for the color to be added to the palette.
    Added,
}

/// Which swatches a palette marks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Marked {
    /// Those of the picker's color.
    Equal,
    /// The one the color follows, if any, whatever the color.
    Followed(Option<usize>),
}

/// The colors a picker offers ([`super::ColorPicker::palette`]), configured with its methods.
#[derive(Clone, Copy, Debug)]
pub struct ColorPalette<'a> {
    colors: &'a [Color],
    names: &'a [String],
    marked: Marked,
    is_adding: bool,
}

impl Default for ColorPalette<'_> {
    fn default() -> Self {
        Self::new(&[])
    }
}

impl<'a> ColorPalette<'a> {
    /// A palette of `colors`, marking those equal to the picker's color.
    pub const fn new(colors: &'a [Color]) -> Self {
        Self {
            colors,
            names: &[],
            marked: Marked::Equal,
            is_adding: false,
        }
    }

    /// The colors' names, in their order, each shown in its swatch's tooltip.
    #[must_use]
    pub const fn names(mut self, names: &'a [String]) -> Self {
        self.names = names;
        self
    }

    /// The swatch the color follows, if any: marked whatever the color, and no other.
    #[must_use]
    pub const fn followed(mut self, followed: Option<usize>) -> Self {
        self.marked = Marked::Followed(followed);
        self
    }

    /// A last tile, a plus, asking for the color to be added ([`PaletteChoice::Added`]).
    #[must_use]
    pub const fn adding(mut self, is_adding: bool) -> Self {
        self.is_adding = is_adding;
        self
    }

    /// The color of the swatch at `index`.
    pub(super) fn color(&self, index: usize) -> Option<Color> {
        self.colors.get(index).copied()
    }

    /// How many tiles it shows: its swatches and its plus.
    pub(super) const fn tiles(&self) -> usize {
        self.colors.len() + if self.is_adding { 1 } else { 0 }
    }

    /// Shows the palette in `rect` (rows of tiles [`grid`] lays out), its widgets under `id`,
    /// marking as it says against `current`; what the user did.
    pub(super) fn show(
        &self,
        ui: &mut Ui<'_>,
        id: WidgetId,
        rect: Rect,
        current: Color,
    ) -> Option<PaletteChoice> {
        let style = ui.styles().color_picker;
        let row = ui.styles().button.height;
        let (columns, side) = grid(rect.width(), row, style.gap, self.tiles());
        let place = |index: usize| {
            let (column, line) = (index % columns, index / columns);
            Rect::from_origin_size(
                Vec2::new(
                    rect.min.x + (side + style.gap) * column as f32,
                    rect.min.y + (side + style.gap) * line as f32,
                ),
                Vec2::splat(side),
            )
        };
        let mut chosen = None;
        for (index, &color) in self.colors.iter().enumerate() {
            let at = place(index);
            let swatch = id.with(100 + index as u64);
            let marked = match self.marked {
                Marked::Equal => color == current,
                Marked::Followed(followed) => followed == Some(index),
            };
            if ui.swatch(swatch, at, color, marked).clicked {
                chosen = Some(PaletteChoice::Picked(index));
            }
            if let Some(name) = self.names.get(index).filter(|name| !name.is_empty()) {
                ui.tooltip(swatch, name, at);
            }
        }
        if self.is_adding {
            let at = place(self.colors.len());
            let add = id.with(99);
            let response = Button::new(add)
                .icon(koebi_icons::interface::PLUS)
                .show(ui, at);
            ui.tooltip(add, tr("Add the color to the swatches"), at);
            if response.clicked {
                chosen = Some(PaletteChoice::Added);
            }
        }
        chosen
    }
}

/// How many tiles of a palette go in a row of `width`, and their side: a little less than a
/// row of the interface, `gap` apart.
pub(super) fn grid(width: f32, row: f32, gap: f32, count: usize) -> (usize, f32) {
    let side = (row * 0.8).max(1.0);
    let fitting = ((width + gap) / (side + gap)).floor();
    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "a few swatches, a positive whole number"
    )]
    let columns = (fitting.max(1.0) as usize).min(count.max(1));
    (columns, side)
}

/// The height of `count` tiles in rows of `width`.
pub(super) fn height(width: f32, row: f32, gap: f32, count: usize) -> f32 {
    let (columns, side) = grid(width, row, gap, count);
    let lines = count.div_ceil(columns.max(1)) as f32;
    lines * side + (lines - 1.0).max(0.0) * gap
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn palettes_fill_rows_of_tiles() {
        assert_eq!(grid(100.0, 20.0, 4.0, 10), (5, 16.0));
        assert_eq!(grid(100.0, 20.0, 4.0, 2), (2, 16.0));
        assert_eq!(grid(5.0, 20.0, 4.0, 3).0, 1);
        // Ten tiles in rows of five: two rows and the gap between them.
        assert!((height(100.0, 20.0, 4.0, 10) - 36.0).abs() < 1e-6);
        assert!((height(100.0, 20.0, 4.0, 0)).abs() < 1e-6);
    }

    #[test]
    fn its_plus_is_a_tile_of_its_own() {
        let colors = [Color::from_hex(0x11_22_33); 3];
        assert_eq!(ColorPalette::new(&colors).tiles(), 3);
        assert_eq!(ColorPalette::new(&colors).adding(true).tiles(), 4);
        assert_eq!(ColorPalette::new(&[]).adding(true).tiles(), 1);
    }
}
