//! How the splash screen lays out: the heights of its parts and the width of a column, measured
//! from its texts, and whether its sections go in one column or two.

use koebi_core::{Rect, Vec2};
use koebi_i18n::tr;
use koebi_ui::Ui;

use super::{Link, SplashStyle};
use crate::document::PAGE_SIZES;
use crate::editors::presets::Preset;
use crate::modules;

/// How tall the content's parts are, and how wide a column, measured.
pub(super) struct Measures {
    /// A section's title.
    pub(super) title: f32,
    /// A row's name and its second line.
    pub(super) name: f32,
    pub(super) description: f32,
    /// A row.
    pub(super) row: f32,
    /// A recent document's row: its texts, or its preview when taller.
    pub(super) recent_row: f32,
    /// The page size's menu.
    pub(super) menu: f32,
    /// Its width or height.
    pub(super) field: f32,
    /// Between the page size's menu and its fields.
    pub(super) between: f32,
    /// Between the sections.
    pub(super) gap: f32,
    /// A link.
    pub(super) link: f32,
    /// The column of New File and Modules: the widest of their texts, at least the column's own
    /// width.
    pub(super) width: f32,
    /// Recent Files' column: at least its own width, and that of New File and Modules.
    pub(super) recent: f32,
}

impl Measures {
    /// Measures the content's parts in `ui`.
    pub(super) fn new(ui: &mut Ui<'_>, style: &SplashStyle) -> Self {
        let (label, body) = {
            let text = &ui.styles().text;
            (text.label.clone(), text.body.clone())
        };
        let icon = ui.styles().icon.size;
        let dropdown = ui.styles().dropdown;
        let (name, description) = (ui.line_height(&label), ui.line_height(&body));
        let mut width = style.column;
        let presets = Preset::ALL.map(|preset| (preset.name(), preset.description()));
        let modules =
            modules::ALL.map(|module| (module.info().name(), module.info().description()));
        for (name, description) in presets.into_iter().chain(modules) {
            let text = ui
                .text_width(name, &label)
                .max(ui.text_width(description, &body));
            width = width.max(2.0 * style.row_padding + icon + style.row_gap + text.ceil());
        }
        // The line an empty list of recent documents shows.
        let empty = ui.text_width(tr("No recent documents"), &body).ceil();
        width = width.max(2.0 * style.row_padding + empty);
        // The page size's menu, showing its longest choice.
        let mut sizes = ui.text_width(tr("Custom Size"), &body);
        for &(size, _) in &PAGE_SIZES {
            sizes = sizes.max(ui.text_width(tr(size), &body));
        }
        let menu = 2.0 * dropdown.padding + sizes.ceil() + dropdown.gap + dropdown.chevron_size;
        let links: f32 = Link::ALL
            .iter()
            .map(|link| ui.text_width(link.label(), &label).ceil() + 2.0 * style.row_padding)
            .sum::<f32>()
            + style.gap;
        let width = width.max(menu).max(links);
        Self {
            title: style.title_height,
            name,
            description,
            row: 2.0 * style.row_padding + name + description,
            recent_row: 2.0 * style.row_padding + (name + description).max(style.preview),
            menu: dropdown.height,
            field: ui.styles().number_field.height,
            between: style.field_gap,
            gap: style.gap,
            link: style.link_height,
            width,
            recent: style.recent_width.max(width),
        }
    }

    /// The page size's title, its menu and its width and height below it.
    pub(super) fn page_size(&self) -> f32 {
        self.title + self.menu + 2.0 * (self.between + self.field)
    }

    /// New File: its title and its presets, then the page size.
    pub(super) fn new_file(&self) -> f32 {
        self.title + Preset::ALL.len() as f32 * self.row + self.gap + self.page_size()
    }

    /// Modules: its title and its modules.
    pub(super) fn modules(&self) -> f32 {
        self.title + modules::ALL.len() as f32 * self.row
    }

    /// The column of New File and Modules, the gap between them.
    pub(super) fn left(&self) -> f32 {
        self.new_file() + self.gap + self.modules()
    }

    /// Recent Files with `count` documents, all shown: its title and their rows, or the line
    /// saying there are none.
    pub(super) fn recent_files(&self, count: usize) -> f32 {
        if count == 0 {
            self.title + self.row
        } else {
            self.title + count as f32 * self.recent_row
        }
    }
}

/// Where the content goes: in one column or two, and how big it is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Layout {
    /// Recent Files is a column beside New File and Modules, its list scrolling on its own;
    /// otherwise it follows them, and the whole content scrolls.
    pub(super) is_two_columns: bool,
    /// The panel's width, its padding included.
    pub(super) width: f32,
    /// The width of New File and Modules, in two columns.
    left: f32,
    /// The content's height below the band, its padding included.
    pub(super) content: f32,
}

impl Layout {
    /// The layout of content `measures`, `count` recent documents, in `window`: two columns
    /// when the window has room for them whole, one otherwise.
    pub(super) fn new(
        measures: &Measures,
        style: &SplashStyle,
        window: Rect,
        count: usize,
    ) -> Self {
        let room = window.size() - Vec2::splat(2.0 * style.padding);
        let ends = 2.0 * style.padding + measures.gap + measures.link;
        let two = Self {
            is_two_columns: true,
            width: 2.0 * style.padding + measures.width + style.column_gap + measures.recent,
            left: measures.width,
            content: ends + measures.left(),
        };
        if two.width <= room.x && style.band_height + two.content <= room.y {
            return two;
        }
        Self {
            is_two_columns: false,
            width: 2.0 * style.padding + measures.recent,
            left: measures.recent,
            content: ends + measures.left() + measures.gap + measures.recent_files(count),
        }
    }

    /// The widths of the column of New File and Modules and of Recent Files' in a `body` that
    /// wide, its padding off: in one column, both are as wide as it.
    pub(super) fn columns(&self, body: f32, style: &SplashStyle) -> (f32, f32) {
        let inner = (body - 2.0 * style.padding).max(0.0);
        if self.is_two_columns {
            let left = self.left.min(inner);
            (left, (inner - left - style.column_gap).max(0.0))
        } else {
            (inner, inner)
        }
    }
}
