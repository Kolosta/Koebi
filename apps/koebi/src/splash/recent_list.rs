//! The splash screen's Recent Files: its title, then a row for each recent document (its
//! preview or its icon, its name, its folder and when it was saved, and its buttons while
//! highlighted), or a line saying there are none.

use koebi_core::{Rect, Vec2};
use koebi_i18n::tr;
use koebi_render::{Corners, ImagePrimitive};
use koebi_ui::{Align, Button, ScrollAxes, Ui};

use super::layout::Measures;
use super::{ID, Splash, SplashChoice, SplashStyle, pin_id, remove_id, row_id};
use crate::editors::presets::Preset;
use crate::files::recent::PINNED;

impl Splash {
    /// Recent Files over `rect`: its title, *Clear* at its end, then its documents. In a column
    /// of its own (`is_scrolled`) its list scrolls within `rect`; otherwise `rect` holds every
    /// row. Returns what a row or a button asked for, if anything.
    pub(super) fn recent_files(
        &mut self,
        ui: &mut Ui<'_>,
        rect: Rect,
        is_scrolled: bool,
        measures: &Measures,
        style: &SplashStyle,
    ) -> Option<SplashChoice> {
        let title =
            Rect::from_min_max(rect.min, Vec2::new(rect.max.x, rect.min.y + measures.title));
        let list = Rect::from_min_max(Vec2::new(rect.min.x, title.max.y), rect.max);
        self.list = None;
        if self.recent.is_empty() {
            ui.section_title(title, tr("Recent Files"));
            let body = ui.styles().text.body.clone();
            let line = Rect::from_min_max(
                Vec2::new(list.min.x + style.row_padding, list.min.y),
                Vec2::new(list.max.x - style.row_padding, list.min.y + measures.row),
            );
            ui.label(
                tr("No recent documents"),
                line,
                &body,
                style.row_description,
                Align::Start,
            );
            return None;
        }
        // Clear, at the end of the title: off when every document is pinned.
        let clear = Button::new(ID.with(7))
            .label(tr("Clear"))
            .enabled(self.recent.iter().any(|file| !file.is_pinned));
        let size = clear.size(ui);
        let button = Rect::from_origin_size(
            Vec2::new(title.max.x - size.x, title.center().y - size.y * 0.5),
            size,
        );
        let named = Rect::from_min_max(
            title.min,
            Vec2::new((button.min.x - style.row_gap).max(title.min.x), title.max.y),
        );
        ui.section_title(named, tr("Recent Files"));
        let cleared = clear
            .show(ui, button)
            .clicked
            .then_some(SplashChoice::ClearRecent);
        ui.tooltip(ID.with(7), tr("Forget the documents not pinned"), button);
        #[cfg(test)]
        {
            self.clear_at = button;
        }
        if !is_scrolled {
            return self
                .recent_rows(ui, list.min, list.width(), measures, style)
                .or(cleared);
        }
        self.list = Some(list);
        let content = Vec2::new(list.width(), self.recent.len() as f32 * measures.recent_row);
        let mut scroll = self.list_scroll;
        let chosen = ui.scroll_area(
            ID.with(6),
            list,
            &mut scroll,
            content,
            ScrollAxes::Vertical,
            |ui, area| self.recent_rows(ui, area.origin, list.width(), measures, style),
        );
        self.list_scroll = scroll;
        chosen.or(cleared)
    }

    /// The rows of the recent documents from `origin`, `width` wide.
    fn recent_rows(
        &mut self,
        ui: &mut Ui<'_>,
        origin: Vec2,
        width: f32,
        measures: &Measures,
        style: &SplashStyle,
    ) -> Option<SplashChoice> {
        let is_pins_full = self.recent.iter().filter(|file| file.is_pinned).count() >= PINNED;
        let mut chosen = None;
        for at in 0..self.recent.len() {
            let rect = Rect::from_origin_size(
                Vec2::new(origin.x, origin.y + at as f32 * measures.recent_row),
                Vec2::new(width, measures.recent_row),
            );
            chosen = self
                .recent_row(ui, at, rect, is_pins_full, measures, style)
                .or(chosen);
        }
        chosen
    }

    /// The row of the recent document at `at` over `rect`: its preview (its icon until it is
    /// read, or without one), its name and when it was saved (or that its file was not found),
    /// its folder below them, then its buttons while it is highlighted, the pin of a pinned one
    /// always. Pinning is off when `is_pins_full`.
    fn recent_row(
        &mut self,
        ui: &mut Ui<'_>,
        at: usize,
        rect: Rect,
        is_pins_full: bool,
        measures: &Measures,
        style: &SplashStyle,
    ) -> Option<SplashChoice> {
        let index = Preset::ALL.len() + at;
        let is_clicked = self.row(ui, index, rect, style);
        let mut chosen = if is_clicked { self.run(index) } else { None };
        let is_lit = self.highlighted == Some(index);
        let file = self.recent.get(at)?;
        let (label, body) = {
            let text = &ui.styles().text;
            (text.label.clone(), text.body.clone())
        };
        let icon = ui.styles().icon.size;
        let (name_color, folder_color) = if file.is_missing {
            (style.row_disabled, style.row_disabled)
        } else {
            (style.row_name, style.row_description)
        };
        let square = Rect::from_origin_size(
            Vec2::new(
                rect.min.x + style.row_padding,
                rect.center().y - style.preview * 0.5,
            ),
            Vec2::splat(style.preview),
        );
        if let Some(preview) = self.previews.preview(&file.path) {
            // One texel a pixel, on whole pixels: read at the side the square has on screen.
            let scale = ui.scale_factor();
            let size = preview.size / scale;
            let fit = (style.preview / size.x.max(size.y)).min(1.0);
            let size = size * fit;
            let corner = square.center() - size * 0.5;
            let corner = Vec2::new(
                (corner.x * scale).round() / scale,
                (corner.y * scale).round() / scale,
            );
            ui.scene().push_image(&ImagePrimitive {
                uv: preview.uv,
                corner_radii: Corners::all(style.preview_radius),
                ..ImagePrimitive::new(preview.image, Rect::from_origin_size(corner, size))
            });
        } else {
            let slot = Rect::from_center_size(square.center(), Vec2::splat(icon));
            ui.icon(slot, koebi_icons::objects::DOCUMENT, name_color);
        }
        // The buttons' room is kept whether they show or not: the texts stay put.
        let pin_icon = if file.is_pinned {
            koebi_icons::actions::PINNED
        } else {
            koebi_icons::actions::PIN
        };
        let side = Button::new(pin_id(index)).icon(pin_icon).size(ui);
        let remove = Rect::from_origin_size(
            Vec2::new(
                rect.max.x - style.row_padding - side.x,
                rect.center().y - side.y * 0.5,
            ),
            side,
        );
        let pin = remove.translate(Vec2::new(-(side.x + style.actions_gap), 0.0));
        #[cfg(test)]
        if is_lit {
            self.buttons = (pin, remove);
        }
        if is_lit {
            let tip = if file.is_pinned {
                tr("Unpin")
            } else {
                tr("Pin")
            };
            let pinned = Button::new(pin_id(index))
                .icon(pin_icon)
                .enabled(file.is_pinned || !is_pins_full)
                .show(ui, pin);
            ui.tooltip(pin_id(index), tip, pin);
            if pinned.clicked {
                chosen = Some(SplashChoice::Pin(at, !file.is_pinned));
            }
            let removed = Button::new(remove_id(index))
                .icon(koebi_icons::interface::CLOSE)
                .show(ui, remove);
            ui.tooltip(remove_id(index), tr("Remove from the List"), remove);
            if removed.clicked {
                chosen = Some(SplashChoice::Remove(at));
            }
        } else if file.is_pinned {
            let mark = Rect::from_center_size(pin.center(), Vec2::splat(icon));
            ui.icon(mark, pin_icon, style.row_description);
        }
        let left = square.max.x + style.row_gap;
        let right = (pin.min.x - style.row_gap).max(left);
        // The texts centered beside a preview taller than they are.
        let texts = measures.name + measures.description;
        let top = rect.center().y - texts * 0.5;
        // The name and when it was saved share the first line, the date only where it fits
        // whole beside the name: in a narrow window, the name comes first. The folder has the
        // second line.
        let first = Rect::from_min_max(Vec2::new(left, top), Vec2::new(right, top + measures.name));
        let when = if file.is_missing {
            tr("Not found")
        } else {
            file.saved.as_str()
        };
        let when_width = ui.text_width(when, &body).ceil();
        let name_width = ui.text_width(&file.name, &label).ceil();
        let mut name = first;
        if name_width + style.row_gap + when_width <= first.width() {
            ui.label(when, first, &body, style.row_description, Align::End);
            name.max.x = right - when_width - style.row_gap;
        }
        ui.label(&file.name, name, &label, name_color, Align::Start);
        let folder = Rect::from_min_max(
            Vec2::new(left, first.max.y),
            Vec2::new(right, first.max.y + measures.description),
        );
        ui.label(&file.folder, folder, &body, folder_color, Align::Start);
        ui.tooltip(row_id(index), &file.tip, rect);
        chosen
    }
}
