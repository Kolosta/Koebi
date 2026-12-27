//! The splash screen (ADR 0033): a floating panel over the main window, at launch and from the
//! application menu, that starts the work.
//!
//! - **The band** at its top: the logo, the application's name and its version.
//! - **New File:** the workspace presets ([`Preset`]), each with its icon and what it is for;
//!   below them, the page a new document gets: one of the sizes of *Resize*, or the width and
//!   height typed in (*Custom Size*). Choosing a preset starts a new document in it, its page
//!   that size.
//! - **The links** to the project's repository and its documentation, opened in the system's
//!   browser.
//!
//! The pointer or the arrows highlight a row (the presets, then the links), and Enter runs the
//! one highlighted. Escape, a press outside the panel or any of its actions closes it. Its keys
//! apply wherever the pointer is, and nothing behind it receives a shortcut while it shows. The
//! panel is as wide as its texts measure, and scrolls in a window too small for it.

mod actions;
mod link;
mod style;

use std::path::Path;

use koebi_core::{Color, Rect, Vec2};
use koebi_doc::UnitSystem;
use koebi_geom::Vector;
use koebi_i18n::tr;
use koebi_render::{Corners, RectPrimitive};
use koebi_ui::{
    Align, Dropdown, IconPaint, Layer, MenuItem, MenuState, NumberField, ScrollAxes, ScrollState,
    Ui, WidgetId, icon_bounds, paint_icon,
};

use crate::document::{NEW_PAGE, PAGE_SIZES};
use crate::editors::lengths::Lengths;
use crate::editors::presets::Preset;

pub(crate) use actions::{ACTIONS, SPLASH, SPLASH_CLOSE, SPLASH_NEXT, SPLASH_PREVIOUS, SPLASH_RUN};
pub(crate) use link::Link;
pub(crate) use style::SplashStyle;

/// The splash screen's widgets.
const ID: WidgetId = WidgetId::new("splash");

/// What the splash screen asks for, after which it closes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum SplashChoice {
    /// A new document in this preset, its page of this size (document units).
    New(Preset, Vector),
    /// This link, opened in the system's browser.
    Open(Link),
    /// Nothing more: it closes.
    Close,
}

/// A row the arrows move through.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Row {
    Preset(Preset),
    Link(Link),
}

/// The rows, in the order the arrows go through them: the presets, then the links.
const ROWS: [Row; Preset::ALL.len() + Link::ALL.len()] = {
    let mut rows = [Row::Link(Link::Repository); Preset::ALL.len() + Link::ALL.len()];
    let mut index = 0;
    while index < Preset::ALL.len() {
        rows[index] = Row::Preset(Preset::ALL[index]);
        index += 1;
    }
    let mut offset = 0;
    while offset < Link::ALL.len() {
        rows[Preset::ALL.len() + offset] = Row::Link(Link::ALL[offset]);
        offset += 1;
    }
    rows
};

/// The widget of the row at `index` of [`ROWS`].
fn row_id(index: usize) -> WidgetId {
    ID.with(10 + index as u64)
}

/// The page size *Custom Size* stands for, after the sizes of [`PAGE_SIZES`] and a line.
const CUSTOM: usize = PAGE_SIZES.len() + 1;

/// Whether the splash screen shows at launch: when it is on (`is_on`) and no `document` is
/// given to open (the command line, as the system's "Open with" gives it).
pub(crate) fn shows_at_launch(document: Option<&Path>, is_on: bool) -> bool {
    is_on && document.is_none()
}

/// The splash screen's state, kept between frames while it shows.
#[derive(Clone, Debug)]
pub(crate) struct Splash {
    /// The row the arrows or the pointer highlight, by its place in [`ROWS`].
    highlighted: Option<usize>,
    /// Where the rows lay in the last frame, scrolled.
    laid: [Rect; ROWS.len()],
    /// Where the pointer was in the last frame, in the window: only moving it highlights the
    /// row under it.
    pointer: Option<Vec2>,
    /// The page size chosen: its place in [`PAGE_SIZES`], or [`CUSTOM`].
    size: usize,
    /// The custom size, in document units.
    custom: Vector,
    /// The page size's menu.
    sizes: MenuState,
    /// How far its content is scrolled.
    scroll: ScrollState,
    /// Where the panel and the page size's menu lay in the last frame, for the tests.
    #[cfg(test)]
    panel: Rect,
    #[cfg(test)]
    sizes_at: Rect,
}

impl Default for Splash {
    fn default() -> Self {
        Self {
            highlighted: None,
            laid: [Rect::ZERO; ROWS.len()],
            pointer: None,
            size: 0,
            custom: NEW_PAGE,
            sizes: MenuState::default(),
            scroll: ScrollState::default(),
            #[cfg(test)]
            panel: Rect::ZERO,
            #[cfg(test)]
            sizes_at: Rect::ZERO,
        }
    }
}

/// How tall the content's parts are, and how wide its column, measured.
struct Measures {
    /// A section's title.
    title: f32,
    /// A row's name and description.
    name: f32,
    description: f32,
    /// A row.
    row: f32,
    /// The page size's menu.
    menu: f32,
    /// Its width or height.
    field: f32,
    /// Between the page size's menu and its fields.
    between: f32,
    /// A link.
    link: f32,
    /// The column.
    width: f32,
}

impl Measures {
    /// The page size's title, its menu and its width and height below it.
    fn page_size(&self) -> f32 {
        self.title + self.menu + 2.0 * (self.between + self.field)
    }
}

impl Splash {
    /// The size of a new document's page, as chosen.
    pub(crate) fn page(&self) -> Vector {
        PAGE_SIZES
            .get(self.size)
            .map_or(self.custom, |&(_, size)| size)
    }

    /// The row highlighted, if any.
    #[cfg(test)]
    fn highlighted(&self) -> Option<Row> {
        self.highlighted.and_then(|index| ROWS.get(index).copied())
    }

    /// Where `row` lay in the last frame.
    #[cfg(test)]
    fn laid(&self, row: Row) -> Rect {
        ROWS.iter()
            .position(|known| *known == row)
            .map_or(Rect::ZERO, |index| self.laid[index])
    }

    /// Shows the splash screen centered in `window` (the window, in its logical pixels) and
    /// returns what was chosen this frame, if anything. Show it every frame while it is open.
    pub(crate) fn show(
        &mut self,
        ui: &mut Ui<'_>,
        window: Rect,
        style: &SplashStyle,
    ) -> Option<SplashChoice> {
        ui.grab(SPLASH);
        // Read here, in the window's units: a scroll moves the content, not the pointer.
        let pointer = ui.pointer();
        let is_pointer_moved = pointer.is_some() && pointer != self.pointer;
        if pointer.is_some() {
            self.pointer = pointer;
        }
        // The row under a moving pointer, settled before any row is drawn: one highlight a
        // frame.
        if is_pointer_moved
            && let Some(index) = (0..ROWS.len()).find(|&index| ui.hovered() == Some(row_id(index)))
        {
            self.highlighted = Some(index);
        }
        let (chosen, is_following) = self.keys(ui);
        let measures = Self::measure(ui, style);
        let content = Self::content_height(&measures, style);
        let margin = style.padding;
        let width = (measures.width + 2.0 * style.padding).min(window.width() - 2.0 * margin);
        let height = (style.band_height + content).min(window.height() - 2.0 * margin);
        let size = Vec2::new(width.round(), height.round()).max(Vec2::ZERO);
        // On whole pixels, for crisp edges.
        let corner = window.center() - size * 0.5;
        let panel = Rect::from_origin_size(Vec2::new(corner.x.round(), corner.y.round()), size);
        #[cfg(test)]
        {
            self.panel = panel;
        }
        let split = panel.min.y + style.band_height.min(panel.height());
        let band = Rect::from_min_max(panel.min, Vec2::new(panel.max.x, split));
        let body = Rect::from_min_max(Vec2::new(panel.min.x, split), panel.max);
        let picked = ui.on_layer(Layer::FLOATING, |ui| {
            // A press outside closes it; nothing behind it reacts.
            let outside = ui.interact(ID.with(0), window);
            let closed =
                (outside.pressed || outside.secondary_pressed).then_some(SplashChoice::Close);
            ui.scene().push_rect(
                &RectPrimitive::new(panel, style.background).with_corner_radius(style.radius),
            );
            ui.interact(ID.with(1), panel);
            Self::band(ui, band, style);
            // The border goes round the band too.
            ui.scene().push_rect(
                &RectPrimitive::new(panel, Color::TRANSPARENT)
                    .with_corner_radius(style.radius)
                    .with_border(style.border_width, style.border),
            );
            let mut scroll = self.scroll;
            if is_following && let Some(index) = self.highlighted {
                scroll.set_offset(self.offset_showing(index, scroll.offset(), body));
            }
            let picked = ui.scroll_area(
                ID.with(2),
                body,
                &mut scroll,
                Vec2::new(body.width(), content),
                ScrollAxes::Vertical,
                |ui, area| self.body(ui, area.origin, body.width(), &measures, style, window),
            );
            self.scroll = scroll;
            closed.or(picked)
        });
        chosen.or(picked)
    }

    /// The scroll `offset` that brings the row at `index` into view in `body`: the top for
    /// the first, under its section's title.
    fn offset_showing(&self, index: usize, offset: Vec2, body: Rect) -> Vec2 {
        let mut offset = offset;
        if index == 0 {
            offset.y = 0.0;
        } else if let Some(row) = self.laid.get(index) {
            if row.min.y < body.min.y {
                offset.y -= body.min.y - row.min.y;
            } else if row.max.y > body.max.y {
                offset.y += row.max.y - body.max.y;
            }
        }
        offset
    }

    /// What the keys ask for: the arrows move the highlight (and then whether they did), Enter
    /// runs its row, Escape closes. The arrows are a field's while it is typed in.
    fn keys(&mut self, ui: &mut Ui<'_>) -> (Option<SplashChoice>, bool) {
        if ui.triggered(&SPLASH_CLOSE) {
            ui.consume(&SPLASH_CLOSE);
            return (Some(SplashChoice::Close), false);
        }
        if ui.triggered(&SPLASH_RUN) {
            ui.consume(&SPLASH_RUN);
            return (self.highlighted.and_then(|index| self.run(index)), false);
        }
        if ui.is_widget_holding_input() {
            return (None, false);
        }
        let last = ROWS.len() - 1;
        let mut is_moved = false;
        if ui.triggered(&SPLASH_NEXT) {
            ui.consume(&SPLASH_NEXT);
            self.highlighted = Some(self.highlighted.map_or(0, |index| (index + 1).min(last)));
            is_moved = true;
        }
        if ui.triggered(&SPLASH_PREVIOUS) {
            ui.consume(&SPLASH_PREVIOUS);
            self.highlighted = Some(
                self.highlighted
                    .map_or(last, |index| index.saturating_sub(1)),
            );
            is_moved = true;
        }
        (None, is_moved)
    }

    /// What running the row at `index` asks for.
    fn run(&self, index: usize) -> Option<SplashChoice> {
        Some(match *ROWS.get(index)? {
            Row::Preset(preset) => SplashChoice::New(preset, self.page()),
            Row::Link(link) => SplashChoice::Open(link),
        })
    }

    /// The heights of the content's parts, and the width of its column: the widest of its
    /// texts, at least the column's own.
    fn measure(ui: &mut Ui<'_>, style: &SplashStyle) -> Measures {
        let (label, body) = {
            let text = &ui.styles().text;
            (text.label.clone(), text.body.clone())
        };
        let icon = ui.styles().icon.size;
        let dropdown = ui.styles().dropdown;
        let (name, description) = (ui.line_height(&label), ui.line_height(&body));
        let mut width = style.column;
        for preset in Preset::ALL {
            let text = ui
                .text_width(preset.name(), &label)
                .max(ui.text_width(preset.description(), &body));
            width = width.max(2.0 * style.row_padding + icon + style.row_gap + text.ceil());
        }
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
        Measures {
            title: style.title_height,
            name,
            description,
            row: 2.0 * style.row_padding + name + description,
            menu: dropdown.height,
            field: ui.styles().number_field.height,
            between: style.field_gap,
            link: style.link_height,
            width: width.max(menu).max(links),
        }
    }

    /// The content's height below the band: New File's title and its rows, Page Size's title,
    /// its menu, width and height, the links.
    fn content_height(measures: &Measures, style: &SplashStyle) -> f32 {
        let rows = Preset::ALL.len() as f32 * measures.row;
        style.padding
            + measures.title
            + rows
            + style.gap
            + measures.page_size()
            + style.gap
            + measures.link
            + style.padding
    }

    /// The `band` at the top of the panel: the logo, the name, the version at the end.
    fn band(ui: &mut Ui<'_>, band: Rect, style: &SplashStyle) {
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

    /// The content from `origin`, `width` wide: New File, Page Size, the links.
    fn body(
        &mut self,
        ui: &mut Ui<'_>,
        origin: Vec2,
        width: f32,
        measures: &Measures,
        style: &SplashStyle,
        window: Rect,
    ) -> Option<SplashChoice> {
        let left = origin.x + style.padding;
        let right = origin.x + width - style.padding;
        let line = |y: f32, height: f32| {
            Rect::from_min_max(Vec2::new(left, y), Vec2::new(right, y + height))
        };
        let mut y = origin.y + style.padding;
        ui.section_title(line(y, measures.title), tr("New File"));
        y += measures.title;
        let mut chosen = None;
        for (index, row) in ROWS.iter().enumerate() {
            let Row::Preset(preset) = *row else {
                continue;
            };
            let rect = line(y, measures.row);
            if self.row(ui, index, rect, style) {
                chosen = self.run(index);
            }
            Self::preset(ui, preset, rect, measures, style);
            y += measures.row;
        }
        y += style.gap;
        ui.section_title(line(y, measures.title), tr("Page Size"));
        y += measures.title;
        self.page_size(ui, line(y, measures.menu), measures, window);
        y += measures.page_size() - measures.title + style.gap;
        let label = ui.styles().text.label.clone();
        let mut x = left;
        for (index, row) in ROWS.iter().enumerate() {
            let Row::Link(link) = *row else {
                continue;
            };
            let text = ui.text_width(link.label(), &label).ceil() + 2.0 * style.row_padding;
            let rect = Rect::from_origin_size(Vec2::new(x, y), Vec2::new(text, measures.link));
            if self.row(ui, index, rect, style) {
                chosen = self.run(index);
            }
            ui.label(link.label(), rect, &label, style.link, Align::Center);
            x += text + style.gap;
        }
        chosen
    }

    /// The row at `index` of [`ROWS`] over `rect`, its background drawn when highlighted.
    /// Returns `true` when it is clicked.
    fn row(&mut self, ui: &mut Ui<'_>, index: usize, rect: Rect, style: &SplashStyle) -> bool {
        let response = ui.interact(row_id(index), rect);
        if let Some(laid) = self.laid.get_mut(index) {
            *laid = rect;
        }
        if self.highlighted == Some(index) {
            ui.scene().push_rect(
                &RectPrimitive::new(rect, style.row_hover).with_corner_radius(style.row_radius),
            );
        }
        response.clicked
    }

    /// A preset's icon, name and description in its row `rect`.
    fn preset(
        ui: &mut Ui<'_>,
        preset: Preset,
        rect: Rect,
        measures: &Measures,
        style: &SplashStyle,
    ) {
        let (label, body) = {
            let text = &ui.styles().text;
            (text.label.clone(), text.body.clone())
        };
        let icon = ui.styles().icon.size;
        let slot = Rect::from_origin_size(
            Vec2::new(rect.min.x + style.row_padding, rect.center().y - icon * 0.5),
            Vec2::splat(icon),
        );
        ui.icon(slot, preset.icon(), style.row_name);
        let left = slot.max.x + style.row_gap;
        let right = rect.max.x - style.row_padding;
        let top = rect.min.y + style.row_padding;
        let name = Rect::from_min_max(Vec2::new(left, top), Vec2::new(right, top + measures.name));
        ui.label(preset.name(), name, &label, style.row_name, Align::Start);
        let description = Rect::from_min_max(
            Vec2::new(left, name.max.y),
            Vec2::new(right, name.max.y + measures.description),
        );
        ui.label(
            preset.description(),
            description,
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
                    MenuItem::action(tr(PAGE_SIZES[index].0)).radio(index == chosen)
                }
                index if index == PAGE_SIZES.len() => MenuItem::Separator,
                _ => MenuItem::action(tr("Custom Size")).radio(chosen == CUSTOM),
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

#[cfg(test)]
mod tests;
