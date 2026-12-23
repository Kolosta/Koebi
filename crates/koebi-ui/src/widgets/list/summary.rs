//! Rows counted by kind ([`RowSummary`]): what the pill carrying several dragged rows shows,
//! and what a folded row holds, after its label in place of the number of rows it hides.
//!
//! A summary draws an icon for each kind, then its number: always in the pill, past one after a
//! label. A kind holding a selected row shows on the background of selected rows
//! (`list-row.summary.selected.*`), as Carto's Outliner shows it.

use koebi_core::{Rect, Vec2};
use koebi_icons::IconId;
use koebi_render::RectPrimitive;

use super::layout::decimal;
use crate::icon::icon_bounds;
use crate::text::Align;
use crate::ui::Ui;

/// Most kinds of rows a summary counts.
const SUMMARY_PARTS: usize = 10;

/// Rows counted by kind: an icon for each kind with how many rows are of it, and whether one
/// of them is selected; ten kinds at most, in the order they came.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RowSummary {
    parts: [Option<SummaryPart>; SUMMARY_PARTS],
}

/// A kind of rows a [`RowSummary`] counts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SummaryPart {
    /// The icon of the kind.
    pub icon: IconId,
    /// How many rows are of it.
    pub count: usize,
    /// Whether one of them is selected.
    pub selected: bool,
}

impl RowSummary {
    /// Counts `count` more rows of the kind `icon` shows; an eleventh kind is left out.
    pub fn add(&mut self, icon: IconId, count: usize) {
        self.count(icon, count, false);
    }

    /// Counts `count` more rows of the kind `icon` shows, one of them selected at least.
    pub fn add_selected(&mut self, icon: IconId, count: usize) {
        self.count(icon, count, true);
    }

    fn count(&mut self, icon: IconId, count: usize, selected: bool) {
        if count == 0 {
            return;
        }
        for part in &mut self.parts {
            match part {
                Some(kind) if kind.icon == icon => {
                    kind.count += count;
                    kind.selected |= selected;
                    return;
                }
                Some(_) => {}
                None => {
                    *part = Some(SummaryPart {
                        icon,
                        count,
                        selected,
                    });
                    return;
                }
            }
        }
    }

    /// The kinds counted, in the order they came.
    pub fn parts(&self) -> impl Iterator<Item = SummaryPart> + '_ {
        self.parts.iter().map_while(|part| *part)
    }

    /// Whether nothing was counted.
    pub fn is_empty(&self) -> bool {
        self.parts[0].is_none()
    }
}

impl Ui<'_> {
    /// How wide `summary` draws ([`Ui::list_summary`]), its numbers `always` or past one.
    pub(super) fn list_summary_width(&mut self, summary: &RowSummary, always: bool) -> f32 {
        let styles = self.styles();
        let (gap, icon, detail) = (styles.list.gap, styles.icon.size, &styles.text.detail);
        let mut digits = [0; 20];
        let mut width = 0.0;
        for (index, part) in summary.parts().enumerate() {
            if index > 0 {
                width += gap;
            }
            width += icon;
            if always || part.count > 1 {
                width += gap + self.text_width(decimal(part.count, &mut digits), detail);
            }
        }
        width
    }

    /// Draws `summary` from the left of `rect`, its numbers `always` or past one, faded to
    /// `opacity`: each kind's icon (on the selected rows' background when one of its rows is),
    /// then its number. The kinds that do not fit before `rect`'s end are left out, from the
    /// first that does not.
    pub(super) fn list_summary(
        &mut self,
        summary: &RowSummary,
        rect: Rect,
        always: bool,
        opacity: f32,
    ) {
        let styles = self.styles();
        let style = styles.list;
        let (icon_size, detail) = (styles.icon.size, &styles.text.detail);
        let mut digits = [0; 20];
        let mut x = rect.min.x;
        for part in summary.parts() {
            let count = (always || part.count > 1).then(|| decimal(part.count, &mut digits));
            let count_width = count.map_or(0.0, |count| self.text_width(count, detail));
            let width = icon_size + count.map_or(0.0, |_| style.gap + count_width);
            if x + width > rect.max.x + 0.01 {
                return;
            }
            let slot = Rect::from_min_max(
                Vec2::new(x, rect.min.y),
                Vec2::new(x + icon_size, rect.max.y),
            );
            let bounds = icon_bounds(slot, icon_size);
            if part.selected {
                let padding = Vec2::splat(style.summary_padding);
                let background = Rect::from_min_max(bounds.min - padding, bounds.max + padding);
                let color = style.summary_selected;
                self.scene.push_rect(
                    &RectPrimitive::new(background, color.with_alpha(color.a * opacity))
                        .with_corner_radius(style.summary_radius),
                );
            }
            self.icon(
                bounds,
                part.icon,
                style.label.with_alpha(style.label.a * opacity),
            );
            x += icon_size;
            if let Some(count) = count {
                x += style.gap;
                self.label(
                    count,
                    Rect::from_min_max(
                        Vec2::new(x, rect.min.y),
                        Vec2::new(x + count_width, rect.max.y),
                    ),
                    detail,
                    style.count.with_alpha(style.count.a * opacity),
                    Align::Start,
                );
                x += count_width;
            }
            x += style.gap;
        }
    }
}
