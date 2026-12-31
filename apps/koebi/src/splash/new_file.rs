//! The splash screen's band, New File (the workspace presets, each with its icon and what it is
//! for, then the page a new document gets) and Modules (each with its icon and what it is for).

use koebi_core::{Rect, Vec2};
use koebi_doc::UnitSystem;
use koebi_i18n::tr;
use koebi_icons::IconId;
use koebi_render::{Corners, RectPrimitive};
use koebi_ui::{Align, Dropdown, IconPaint, MenuItem, NumberField, Ui, icon_bounds, paint_icon};

use super::layout::Measures;
use super::{CUSTOM, FIRST_MODULE, ID, Splash, SplashChoice, SplashStyle};
use crate::document::PAGE_SIZES;
use crate::editors::lengths::Lengths;
use crate::editors::presets::Preset;
use crate::modules;

impl Splash {
    /// The `band` at the top of the panel: the logo, the name, the version at the end.
    pub(super) fn band(ui: &mut Ui<'_>, band: Rect, style: &SplashStyle) {
        // Its top follows the panel's corners; the content goes on below it.
        let corners = Corners {
            top_left: style.radius,
            top_right: style.radius,
            bottom_right: 0.0,
            bottom_left: 0.0,
        };
        ui.scene()
            .push_rect(&RectPrimitive::new(band, style.band).with_corner_radii(corners));
        let logo = Rect::from_origin_size(
            Vec2::new(
                band.min.x + style.padding,
                band.center().y - style.logo * 0.5,
            ),
            Vec2::splat(style.logo),
        );
        paint_icon(
            ui.scene(),
            icon_bounds(logo, style.logo),
            koebi_icons::app::LOGO,
            IconPaint::Original,
            0.0,
        );
        let mut name_font = ui.styles().text.label.clone();
        name_font.size = style.name_size;
        let version_font = ui.styles().text.detail.clone();
        let left = logo.max.x + style.row_gap;
        let right = band.max.x - style.padding;
        let name = Rect::from_min_max(Vec2::new(left, band.min.y), Vec2::new(right, band.max.y));
        ui.label("Koebi", name, &name_font, style.name, Align::Start);
        ui.label(
            env!("CARGO_PKG_VERSION"),
            name,
            &version_font,
            style.version,
            Align::End,
        );
    }

    /// New File in the column from `origin`, `width` wide: its presets, then Page Size, whose
    /// menu opens in `window`. Returns the preset chosen, if any.
    pub(super) fn new_file(
        &mut self,
        ui: &mut Ui<'_>,
        origin: Vec2,
        width: f32,
        measures: &Measures,
        style: &SplashStyle,
        window: Rect,
    ) -> Option<SplashChoice> {
        let line = |y: f32, height: f32| {
            Rect::from_min_max(
                Vec2::new(origin.x, y),
                Vec2::new(origin.x + width, y + height),
            )
        };
        let mut y = origin.y;
        ui.section_title(line(y, measures.title), tr("New File"));
        y += measures.title;
        let mut chosen = None;
        for (index, preset) in Preset::ALL.into_iter().enumerate() {
            let rect = line(y, measures.row);
            if self.row(ui, index, rect, style) {
                chosen = self.run(index);
            }
            let texts = (preset.name(), preset.description());
            Self::choice(ui, (preset.icon(), texts), rect, measures, style);
            y += measures.row;
        }
        y += measures.gap;
        ui.section_title(line(y, measures.title), tr("Page Size"));
        y += measures.title;
        self.page_size(ui, line(y, measures.menu), measures, window);
        chosen
    }

    /// Modules in the column from `origin`, `width` wide: each module's icon, name and what it
    /// is for. Returns the module chosen, if any.
    pub(super) fn modules(
        &mut self,
        ui: &mut Ui<'_>,
        origin: Vec2,
        width: f32,
        measures: &Measures,
        style: &SplashStyle,
    ) -> Option<SplashChoice> {
        let line = |y: f32, height: f32| {
            Rect::from_min_max(
                Vec2::new(origin.x, y),
                Vec2::new(origin.x + width, y + height),
            )
        };
        let mut y = origin.y;
        ui.section_title(line(y, measures.title), tr("Modules"));
        y += measures.title;
        let mut chosen = None;
        for (at, module) in modules::ALL.into_iter().enumerate() {
            let rect = line(y, measures.row);
            let index = FIRST_MODULE + at;
            if self.row(ui, index, rect, style) {
                chosen = self.run(index);
            }
            let info = module.info();
            Self::choice(
                ui,
                (info.icon, (info.name(), info.description())),
                rect,
                measures,
                style,
            );
            y += measures.row;
        }
        chosen
    }

    /// A choice's icon, name and description in its row `rect`: a preset's, a module's.
    fn choice(
        ui: &mut Ui<'_>,
        (icon, (name, description)): (IconId, (&str, &str)),
        rect: Rect,
        measures: &Measures,
        style: &SplashStyle,
    ) {
        let (label, body) = {
            let text = &ui.styles().text;
            (text.label.clone(), text.body.clone())
        };
        let side = ui.styles().icon.size;
        let slot = Rect::from_origin_size(
            Vec2::new(rect.min.x + style.row_padding, rect.center().y - side * 0.5),
            Vec2::splat(side),
        );
        ui.icon(slot, icon, style.row_name);
        let left = slot.max.x + style.row_gap;
        let right = rect.max.x - style.row_padding;
        let top = rect.min.y + style.row_padding;
        let first = Rect::from_min_max(Vec2::new(left, top), Vec2::new(right, top + measures.name));
        ui.label(name, first, &label, style.row_name, Align::Start);
        let second = Rect::from_min_max(
            Vec2::new(left, first.max.y),
            Vec2::new(right, first.max.y + measures.description),
        );
        ui.label(
            description,
            second,
            &body,
            style.row_description,
            Align::Start,
        );
    }

    /// The page size: its menu over `menu`, opening in `window`, then its width and height
    /// below it, each on a line of its own. Typing either makes it a custom size.
    fn page_size(&mut self, ui: &mut Ui<'_>, menu: Rect, measures: &Measures, window: Rect) {
        let chosen = self.size;
        let items: [MenuItem<'_>; PAGE_SIZES.len() + 2] =
            core::array::from_fn(|index| match index {
                index if index < PAGE_SIZES.len() => {
                    MenuItem::action(tr(PAGE_SIZES[index].0)).selected(index == chosen)
                }
                index if index == PAGE_SIZES.len() => MenuItem::Separator,
                _ => MenuItem::action(tr("Custom Size")).selected(chosen == CUSTOM),
            });
        let shown = PAGE_SIZES
            .get(chosen)
            .map_or_else(|| tr("Custom Size"), |&(name, _)| tr(name));
        #[cfg(test)]
        {
            self.sizes_at = menu;
        }
        let dropdown = Dropdown::new(ID.with(3), &mut self.sizes, &items).label(shown);
        if let Some(choice) = dropdown.show(ui, menu, window)
            && (choice.index() < PAGE_SIZES.len() || choice.index() == CUSTOM)
        {
            // Custom starts from the size chosen until then.
            if choice.index() == CUSTOM {
                self.custom = self.page();
            }
            self.size = choice.index();
        }
        // A new document counts lengths in millimetres.
        let lengths = Lengths::system(UnitSystem::default());
        let size = self.page();
        let (mut x, mut y) = (lengths.shown(size.x), lengths.shown(size.y));
        let (least, most) = (lengths.shown(1.0), lengths.shown(100_000.0));
        let field = |line: f32| {
            let top = menu.max.y + line * measures.between + (line - 1.0) * measures.field;
            Rect::from_min_max(
                Vec2::new(menu.min.x, top),
                Vec2::new(menu.max.x, top + measures.field),
            )
        };
        let width = NumberField::new(ID.with(4), &mut x)
            .range(least, most)
            .label(tr("Width"));
        let width = lengths.field(width).show(ui, field(1.0)).changed;
        let height = NumberField::new(ID.with(5), &mut y)
            .range(least, most)
            .label(tr("Height"));
        let height = lengths.field(height).show(ui, field(2.0)).changed;
        if width || height {
            // The side not typed keeps its length exactly.
            let mut custom = size;
            if width {
                custom.x = lengths.stored(x);
            }
            if height {
                custom.y = lengths.stored(y);
            }
            self.custom = custom;
            self.size = CUSTOM;
        }
    }
}
