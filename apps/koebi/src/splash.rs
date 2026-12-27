//! The splash screen (ADR 0033): a floating panel over the main window, at launch and from the
//! application menu, that starts the work.
//!
//! - **The band** at its top: the logo, the application's name and its version.
//! - **New File:** the workspace presets ([`Preset`]), each with its icon and what it is for;
//!   below them, the page a new document gets: one of the sizes of *Resize*, or the width and
//!   height typed in (*Custom Size*). Choosing a preset starts a new document in it, its page
//!   that size.
//! - **Recent Files:** the documents opened or saved last, the pinned ones first
//!   ([`RecentFile`]), each with its name, its folder and when it was saved. Choosing one opens
//!   it; one whose file was not found shows greyed, and choosing it asks where its file is now.
//!   Beside its name shows the page it was saved with, read on a thread of its own
//!   ([`RecentPreviews`]); its icon until then, or when it has none.
//!   The row highlighted shows its buttons: pin it (or unpin it), remove it from the list;
//!   *Clear*, at the end of the section's title, forgets those not pinned.
//! - **The links** to the project's repository and its documentation, opened in the system's
//!   browser.
//!
//! In a window with room for them, New File and Recent Files are two columns, the list of
//! recent documents scrolling on its own; otherwise they follow each other in one column, which
//! scrolls in a window too small for it. The pointer or the arrows highlight a row (the
//! presets, the recent documents, then the links), and Enter runs the one highlighted. Escape,
//! a press outside the panel or any of its actions but the list's edits closes it. Its keys
//! apply wherever the pointer is, and nothing behind it receives a shortcut while it shows.

mod actions;
mod layout;
mod link;
mod new_file;
mod previews;
mod recent;
mod recent_list;
mod style;

use std::path::Path;

use koebi_core::{Color, Rect, Vec2};
use koebi_geom::Vector;
use koebi_render::RectPrimitive;
use koebi_ui::{Align, Layer, MenuState, ScrollAxes, ScrollState, Ui, WidgetId};

use crate::document::{NEW_PAGE, PAGE_SIZES};
use crate::editors::presets::Preset;
use layout::{Layout, Measures};

pub(crate) use actions::{ACTIONS, SPLASH, SPLASH_CLOSE, SPLASH_NEXT, SPLASH_PREVIOUS, SPLASH_RUN};
pub(crate) use link::Link;
pub(crate) use previews::{RecentAtlas, RecentPreviews};
pub(crate) use recent::{RecentFile, read as read_recent};
pub(crate) use style::SplashStyle;

/// The splash screen's widgets.
const ID: WidgetId = WidgetId::new("splash");

/// What the splash screen asks for. It closes after it, but for the edits of its list.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum SplashChoice {
    /// A new document in this preset, its page of this size (document units).
    New(Preset, Vector),
    /// The recent document at this place in its list, opened.
    OpenRecent(usize),
    /// The recent document at this place, its file not found: where is it now?
    Locate(usize),
    /// The recent document at this place, pinned (`true`) or unpinned.
    Pin(usize, bool),
    /// The recent document at this place, out of the list.
    Remove(usize),
    /// The recent documents not pinned, out of the list.
    ClearRecent,
    /// This link, opened in the system's browser.
    Open(Link),
    /// Nothing more: it closes.
    Close,
}

impl SplashChoice {
    /// Whether the splash screen closes after it: it stays for its list's edits, and while the
    /// person looks for a file.
    pub(crate) fn closes(self) -> bool {
        !matches!(
            self,
            Self::Locate(_) | Self::Pin(..) | Self::Remove(_) | Self::ClearRecent
        )
    }

    /// The place in the list of the recent document it is about, if any: what
    /// [`Splash::recent_file`] gives.
    pub(crate) fn recent(self) -> Option<usize> {
        match self {
            Self::OpenRecent(at) | Self::Locate(at) | Self::Pin(at, _) | Self::Remove(at) => {
                Some(at)
            }
            Self::New(..) | Self::ClearRecent | Self::Open(_) | Self::Close => None,
        }
    }
}

/// A row the arrows move through.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Row {
    Preset(Preset),
    /// The recent document at this place in the list.
    Recent(usize),
    Link(Link),
}

/// The widget of the row at `index`, in the order the arrows go through them.
fn row_id(index: usize) -> WidgetId {
    ID.with(10 + index as u64)
}

/// The buttons of the recent document's row at `index`: its pin, and the one removing it.
fn pin_id(index: usize) -> WidgetId {
    row_id(index).with(1)
}

fn remove_id(index: usize) -> WidgetId {
    row_id(index).with(2)
}

/// The page size *Custom Size* stands for, after the sizes of [`PAGE_SIZES`] and a line.
const CUSTOM: usize = PAGE_SIZES.len() + 1;

/// Whether the splash screen shows at launch: when it is on (`is_on`) and no `document` is
/// given to open (the command line, as the system's "Open with" gives it).
pub(crate) fn shows_at_launch(document: Option<&Path>, is_on: bool) -> bool {
    is_on && document.is_none()
}

/// The splash screen's state, kept between frames while it shows.
#[derive(Debug)]
pub(crate) struct Splash {
    /// The recent documents, as read when it opened or its list last changed.
    recent: Vec<RecentFile>,
    /// Their previews.
    previews: RecentPreviews,
    /// The row the arrows or the pointer highlight, by its place in the arrows' order.
    highlighted: Option<usize>,
    /// Where the rows lay in the last frame, scrolled, in the arrows' order.
    laid: Vec<Rect>,
    /// Where the pointer was in the last frame, in the window: only moving it highlights the
    /// row under it.
    pointer: Option<Vec2>,
    /// The page size chosen: its place in [`PAGE_SIZES`], or [`CUSTOM`].
    size: usize,
    /// The custom size, in document units.
    custom: Vector,
    /// The page size's menu.
    sizes: MenuState,
    /// How far its content is scrolled, in one column.
    scroll: ScrollState,
    /// How far the recent documents are scrolled, in a column of their own.
    list_scroll: ScrollState,
    /// Where their list showed in the last frame, in a column of its own.
    list: Option<Rect>,
    /// Where the panel and the page size's menu lay in the last frame, for the tests.
    #[cfg(test)]
    panel: Rect,
    #[cfg(test)]
    sizes_at: Rect,
    /// The buttons of the recent document highlighted in the last frame: its pin, the one
    /// removing it.
    #[cfg(test)]
    buttons: (Rect, Rect),
    #[cfg(test)]
    clear_at: Rect,
}

impl Default for Splash {
    fn default() -> Self {
        Self::new(Vec::new())
    }
}

impl Splash {
    /// The splash screen showing the `recent` documents.
    pub(crate) fn new(recent: Vec<RecentFile>) -> Self {
        Self::with_previews(recent, RecentPreviews::default())
    }

    /// The splash screen showing the `recent` documents, their previews read into `previews`.
    pub(crate) fn with_previews(recent: Vec<RecentFile>, previews: RecentPreviews) -> Self {
        let mut splash = Self {
            recent: Vec::new(),
            previews,
            highlighted: None,
            laid: Vec::new(),
            pointer: None,
            size: 0,
            custom: NEW_PAGE,
            sizes: MenuState::default(),
            scroll: ScrollState::default(),
            list_scroll: ScrollState::default(),
            list: None,
            #[cfg(test)]
            panel: Rect::ZERO,
            #[cfg(test)]
            sizes_at: Rect::ZERO,
            #[cfg(test)]
            buttons: (Rect::ZERO, Rect::ZERO),
            #[cfg(test)]
            clear_at: Rect::ZERO,
        };
        splash.set_recent(recent);
        splash
    }

    /// Shows the `recent` documents from now on: the list changed. A recent document
    /// highlighted keeps the highlight wherever it went (pinned, unpinned); gone, it gives it
    /// to the one now in its place.
    pub(crate) fn set_recent(&mut self, recent: Vec<RecentFile>) {
        let before = self.highlighted.and_then(|index| self.row_at(index));
        let followed = match before {
            Some(Row::Recent(at)) => {
                let path = self.recent.get(at).map(|file| &file.path);
                let moved = recent.iter().position(|file| Some(&file.path) == path);
                recent
                    .len()
                    .checked_sub(1)
                    .map(|last| Row::Recent(moved.unwrap_or(at).min(last)))
            }
            other => other,
        };
        self.recent = recent;
        let found = self.recent.iter().filter(|file| !file.is_missing);
        (self.previews).set_documents(found.map(|file| (file.path.as_path(), file.modified)));
        // The rows keep where they lay until the next frame lays them out.
        self.laid.resize(self.rows(), Rect::ZERO);
        self.highlighted = followed.and_then(|row| self.index_of(row));
    }

    /// The previews of the recent documents, which the window's GPU uploads.
    pub(crate) fn previews_mut(&mut self) -> &mut RecentPreviews {
        &mut self.previews
    }

    /// Whether a thread still reads the previews of its recent documents.
    pub(crate) fn is_reading(&self) -> bool {
        self.previews.is_reading()
    }

    /// The recent document at `at` in its list, as shown.
    pub(crate) fn recent_file(&self, at: usize) -> Option<&RecentFile> {
        self.recent.get(at)
    }

    /// The size of a new document's page, as chosen.
    pub(crate) fn page(&self) -> Vector {
        PAGE_SIZES
            .get(self.size)
            .map_or(self.custom, |&(_, size)| size)
    }

    /// How many rows the arrows go through.
    fn rows(&self) -> usize {
        Preset::ALL.len() + self.recent.len() + Link::ALL.len()
    }

    /// The row at `index` in the arrows' order: the presets, the recent documents, the links.
    fn row_at(&self, index: usize) -> Option<Row> {
        let presets = Preset::ALL.len();
        let links = presets + self.recent.len();
        if index < presets {
            Some(Row::Preset(Preset::ALL[index]))
        } else if index < links {
            Some(Row::Recent(index - presets))
        } else {
            Link::ALL.get(index - links).copied().map(Row::Link)
        }
    }

    /// The place of `row` in the arrows' order.
    fn index_of(&self, row: Row) -> Option<usize> {
        let presets = Preset::ALL.len();
        match row {
            Row::Preset(preset) => Preset::ALL.iter().position(|known| *known == preset),
            Row::Recent(at) => (at < self.recent.len()).then_some(presets + at),
            Row::Link(link) => Link::ALL
                .iter()
                .position(|known| *known == link)
                .map(|offset| presets + self.recent.len() + offset),
        }
    }

    /// The row highlighted, if any.
    #[cfg(test)]
    fn highlighted(&self) -> Option<Row> {
        self.highlighted.and_then(|index| self.row_at(index))
    }

    /// Where `row` lay in the last frame.
    #[cfg(test)]
    fn laid(&self, row: Row) -> Rect {
        self.index_of(row)
            .and_then(|index| self.laid.get(index).copied())
            .unwrap_or(Rect::ZERO)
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
        // The row under a moving pointer, or under its button, settled before any row is
        // drawn: one highlight a frame.
        if is_pointer_moved
            && let Some(hovered) = ui.hovered()
            && let Some(index) = (0..self.rows())
                .find(|&index| [row_id(index), pin_id(index), remove_id(index)].contains(&hovered))
        {
            self.highlighted = Some(index);
        }
        let (chosen, is_following) = self.keys(ui);
        // Whole pixels within the square: drawn one texel a pixel.
        #[allow(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "a side of a few hundred pixels at most"
        )]
        self.previews
            .ask((style.preview * ui.scale_factor()).floor().max(1.0) as u32);
        let measures = Measures::new(ui, style);
        let layout = Layout::new(&measures, style, window, self.recent.len());
        let margin = style.padding;
        let width = layout.width.min(window.width() - 2.0 * margin);
        let height = (style.band_height + layout.content).min(window.height() - 2.0 * margin);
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
            if is_following && let Some(index) = self.highlighted {
                self.follow(index, body, style.title_height);
            }
            let picked = if layout.is_two_columns {
                // Its content fits: only the list scrolls.
                self.body(
                    ui,
                    body.min,
                    body.width(),
                    &layout,
                    &measures,
                    style,
                    window,
                )
            } else {
                let mut scroll = self.scroll;
                let picked = ui.scroll_area(
                    ID.with(2),
                    body,
                    &mut scroll,
                    Vec2::new(body.width(), layout.content),
                    ScrollAxes::Vertical,
                    |ui, area| {
                        self.body(
                            ui,
                            area.origin,
                            body.width(),
                            &layout,
                            &measures,
                            style,
                            window,
                        )
                    },
                );
                self.scroll = scroll;
                picked
            };
            closed.or(picked)
        });
        chosen.or(picked)
    }

    /// Scrolls the row at `index` into view: in the list of recent documents when it lies in
    /// a column of its own, in the content otherwise (`body`), where the first recent document
    /// brings its section's `title` along.
    fn follow(&mut self, index: usize, body: Rect, title: f32) {
        let row = self.row_at(index);
        if let (Some(Row::Recent(at)), Some(list)) = (row, self.list) {
            let offset = self.offset_showing(index, at == 0, self.list_scroll.offset(), list, 0.0);
            self.list_scroll.set_offset(offset);
        } else {
            let above = if row == Some(Row::Recent(0)) {
                title
            } else {
                0.0
            };
            let offset = self.offset_showing(index, index == 0, self.scroll.offset(), body, above);
            self.scroll.set_offset(offset);
        }
    }

    /// The scroll `offset` that brings the row at `index` into `view`, and `above` it: the top
    /// for the first one (`is_first`), under its section's title.
    fn offset_showing(
        &self,
        index: usize,
        is_first: bool,
        offset: Vec2,
        view: Rect,
        above: f32,
    ) -> Vec2 {
        let mut offset = offset;
        if is_first {
            offset.y = 0.0;
        } else if let Some(row) = self.laid.get(index) {
            let top = row.min.y - above;
            if top < view.min.y {
                offset.y -= view.min.y - top;
            } else if row.max.y > view.max.y {
                offset.y += row.max.y - view.max.y;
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
        let last = self.rows() - 1;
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

    /// What running the row at `index` asks for: a recent document whose file was not found
    /// is looked for.
    fn run(&self, index: usize) -> Option<SplashChoice> {
        Some(match self.row_at(index)? {
            Row::Preset(preset) => SplashChoice::New(preset, self.page()),
            Row::Recent(at) if self.recent.get(at)?.is_missing => SplashChoice::Locate(at),
            Row::Recent(at) => SplashChoice::OpenRecent(at),
            Row::Link(link) => SplashChoice::Open(link),
        })
    }

    /// The content from `origin`, `width` wide: New File, then Recent Files beside it or
    /// below it, then the links.
    #[allow(
        clippy::too_many_arguments,
        reason = "the content's place, its layout and measures, its style and the window its \
                  menu opens in"
    )]
    fn body(
        &mut self,
        ui: &mut Ui<'_>,
        origin: Vec2,
        width: f32,
        layout: &Layout,
        measures: &Measures,
        style: &SplashStyle,
        window: Rect,
    ) -> Option<SplashChoice> {
        let (left, right) = layout.columns(width, style);
        let start = origin + Vec2::splat(style.padding);
        let mut chosen = self.new_file(ui, start, left, measures, style, window);
        let recent = if layout.is_two_columns {
            Rect::from_origin_size(
                Vec2::new(start.x + left + style.column_gap, start.y),
                Vec2::new(right, measures.new_file()),
            )
        } else {
            Rect::from_origin_size(
                Vec2::new(start.x, start.y + measures.new_file() + measures.gap),
                Vec2::new(right, measures.recent_files(self.recent.len())),
            )
        };
        chosen = self
            .recent_files(ui, recent, layout.is_two_columns, measures, style)
            .or(chosen);
        let links = Vec2::new(start.x, recent.max.y + measures.gap);
        self.links(ui, links, measures, style).or(chosen)
    }

    /// The links on a line from `origin`.
    fn links(
        &mut self,
        ui: &mut Ui<'_>,
        origin: Vec2,
        measures: &Measures,
        style: &SplashStyle,
    ) -> Option<SplashChoice> {
        let label = ui.styles().text.label.clone();
        let first = Preset::ALL.len() + self.recent.len();
        let mut x = origin.x;
        let mut chosen = None;
        for (offset, link) in Link::ALL.into_iter().enumerate() {
            let text = ui.text_width(link.label(), &label).ceil() + 2.0 * style.row_padding;
            let rect =
                Rect::from_origin_size(Vec2::new(x, origin.y), Vec2::new(text, measures.link));
            if self.row(ui, first + offset, rect, style) {
                chosen = self.run(first + offset);
            }
            ui.label(link.label(), rect, &label, style.link, Align::Center);
            x += text + style.gap;
        }
        chosen
    }

    /// The row at `index` over `rect`, its background drawn when highlighted. Returns `true`
    /// when it is clicked.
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
}

#[cfg(test)]
mod tests;
