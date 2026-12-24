//! The pages in a Viewport (ADR 0032): each page's frame, the active page's in its own color
//! (`viewport.page.border-active`), and each page's name above its top left corner.
//!
//! - **A press on a name** makes its page the active one, where new objects go; **a drag**
//!   moves the page with what it holds (*Move page*, one undo step; Escape or the right button
//!   put it back); **a double click** renames it.
//! - **The Page menu**, at a secondary press on a name: *Define Preview* ▸ (*Whole Page*,
//!   *Zone…*), *Rename* (the name becomes a field: Enter keeps it, Escape leaves it), *Resize*
//!   ▸ (A4 landscape and portrait, screen and social formats, *Custom…*: a popup of the width
//!   and height), *Clip Contents to Page*, *New Page*. Each change is an operation of
//!   [`koebi_doc::ops`], one undo step.
//! - **Names take the presses** over them: the tools and the canvas's menu leave them alone
//!   ([`Pages::names`]).

use std::sync::Arc;

use koebi_core::{Color, Rect, Vec2};
use koebi_design::DesignSystem;
use koebi_doc::eval::Program;
use koebi_doc::file::PreviewZone;
use koebi_doc::session::Owner;
use koebi_doc::{NodeId, Session, ops};
use koebi_geom::Vector;
use koebi_i18n::{n_, tr};
use koebi_render::RectPrimitive;
use koebi_tokens::component;
use koebi_ui::{
    Align, MenuItem, MenuState, NumberField, OperationEnd, PointerButton, TextField, Ui, WidgetId,
};

use super::{Camera, Shown, View};
use crate::document::active_of;
use crate::editors::lengths::Lengths;
use crate::tools;

/// A pixel, in document units: a 1/96 inch.
const PX: f64 = 25.4 / 96.0;

/// The sizes *Resize* offers, in document units, with their names (messages to translate):
/// the Outliner's Page menu offers them too.
pub(in crate::editors) const SIZES: [(&str, Vector); 6] = [
    (n_!("A4 Landscape"), Vector::new(297.0, 210.0)),
    (n_!("A4 Portrait"), Vector::new(210.0, 297.0)),
    (n_!("1920 × 1080 px"), Vector::new(1920.0 * PX, 1080.0 * PX)),
    (n_!("1280 × 720 px"), Vector::new(1280.0 * PX, 720.0 * PX)),
    (
        n_!("Square, 1080 × 1080 px"),
        Vector::new(1080.0 * PX, 1080.0 * PX),
    ),
    (n_!("1080 × 1350 px"), Vector::new(1080.0 * PX, 1350.0 * PX)),
];

/// The Page menu's items, by index.
mod item {
    pub(super) const DEFINE_PREVIEW: usize = 0;
    pub(super) const RENAME: usize = 1;
    pub(super) const RESIZE: usize = 2;
    pub(super) const CLIP: usize = 3;
    pub(super) const NEW_PAGE: usize = 5;
    /// In *Define Preview*.
    pub(super) const WHOLE_PAGE: usize = 0;
    pub(super) const ZONE: usize = 1;
    /// In *Resize*, after the sizes and a separator.
    pub(super) const CUSTOM: usize = super::SIZES.len() + 1;
}

/// How pages look, from the `component.viewport.page*` tokens.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct PageStyle {
    /// A page's frame.
    pub(super) border: Color,
    /// The active page's frame.
    pub(super) active: Color,
    /// A page's name, and the active page's.
    name: Color,
    name_active: Color,
    /// Behind a name under the pointer.
    hover: Color,
    /// A name's height, its room above the page, on its sides, and its corners.
    height: f32,
    gap: f32,
    padding: f32,
    radius: f32,
}

impl PageStyle {
    /// The room a name takes above its page, in logical pixels.
    pub(super) fn room(&self) -> f32 {
        self.gap + self.height
    }

    /// Reads the style from the design's tokens.
    pub(super) fn resolve(design: &DesignSystem) -> Self {
        Self {
            border: design.get(component::VIEWPORT_PAGE_BORDER),
            active: design.get(component::VIEWPORT_PAGE_BORDER_ACTIVE),
            name: design.get(component::VIEWPORT_PAGE_NAME_COLOR),
            name_active: design.get(component::VIEWPORT_PAGE_NAME_COLOR_ACTIVE),
            hover: design.get(component::VIEWPORT_PAGE_NAME_BACKGROUND_HOVER),
            height: design.get(component::VIEWPORT_PAGE_NAME_HEIGHT),
            gap: design.get(component::VIEWPORT_PAGE_NAME_GAP),
            padding: design.get(component::VIEWPORT_PAGE_NAME_PADDING),
            radius: design.get(component::VIEWPORT_PAGE_NAME_RADIUS),
        }
    }
}

/// What the Page menu's *Define Preview* chose.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Defined {
    /// The preview shows this zone.
    Preview(PreviewZone),
    /// The zone tool starts from the document's zone, or from the middle of this page.
    Zone(koebi_geom::Rect),
}

/// A drag of a page's name.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Drag {
    /// It moves `page`, which lay at `from` when the drag began.
    Moving { page: NodeId, from: Vector },
    /// It ended (put back or kept) before the button came up: nothing moves until it does.
    Ended,
}

/// What a Viewport remembers of its pages. Its storage stays from frame to frame.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Pages {
    /// The pages whose names the last layout placed, in the document's order.
    laid: Vec<NodeId>,
    /// Where their names lie: what takes the presses over them.
    pub(super) names: Vec<Rect>,
    /// A drag of a name in progress.
    drag: Option<Drag>,
    /// The Page menu, and the page it is for.
    menu: MenuState,
    menu_page: Option<NodeId>,
    /// The page being renamed, and its name as typed.
    renaming: Option<(NodeId, String)>,
    /// The popup of a custom size, the page it resizes and its size as edited.
    custom: MenuState,
    custom_page: Option<NodeId>,
    custom_size: (f64, f64),
    /// The popup's changes run as a gesture, from the first one to its closing.
    resizing: bool,
}

#[cfg(test)]
impl Pages {
    /// Whether the Page menu is open.
    pub(super) fn is_menu_open(&self) -> bool {
        self.menu.is_open()
    }

    /// The item of the Page menu highlighted, while it is open.
    pub(super) fn menu_item(&self) -> Option<usize> {
        self.menu.highlighted()
    }

    /// Where `page`'s name lies, once laid out.
    pub(super) fn name(&self, page: NodeId) -> Option<Rect> {
        let index = self.laid.iter().position(|laid| *laid == page)?;
        Some(self.names[index])
    }

    /// The page being renamed.
    pub(super) fn renamed(&self) -> Option<NodeId> {
        self.renaming.as_ref().map(|(page, _)| *page)
    }

    /// Where the popup of a custom size lies, while it is open.
    pub(super) fn custom_size_popup(&self) -> Option<Rect> {
        self.custom.rect()
    }
}

/// The page `page` among `pages`.
fn program_of(pages: &[Arc<Program>], page: NodeId) -> Option<&Arc<Program>> {
    pages.iter().find(|program| program.page() == page)
}

/// Places the names of `pages` over `area` as `camera` shows them, into `memory`: what takes the
/// presses over them, until the next frame lays them out again.
fn layout(
    ui: &mut Ui<'_>,
    area: Rect,
    camera: Camera,
    memory: &mut Pages,
    style: &PageStyle,
    (pages, session): (&[Arc<Program>], &Session),
) {
    let graph = session.document().graph();
    memory.laid.clear();
    memory.names.clear();
    for page in pages {
        let name = graph
            .node(page.page())
            .map_or("", |node| node.name.as_str());
        let corner = camera.screen(area, page.bounds().min);
        let width =
            (ui.text_width(name, &ui.styles().text.label) + 2.0 * style.padding).max(style.height);
        let bottom = corner.y - style.gap;
        memory.laid.push(page.page());
        memory.names.push(Rect::from_min_max(
            Vec2::new(corner.x, bottom - style.height),
            Vec2::new(corner.x + width, bottom),
        ));
    }
}

/// Draws the frames of `pages` in `area` as `camera` shows them, the active page's last, in its
/// color when there are several.
pub(super) fn draw_frames(
    ui: &mut Ui<'_>,
    area: Rect,
    camera: Camera,
    style: &PageStyle,
    pages: &[Arc<Program>],
    active: Option<NodeId>,
) {
    let frame = |page: &Program| {
        let bounds = page.bounds();
        Rect::from_min_max(
            camera.screen(area, bounds.min),
            camera.screen(area, bounds.max),
        )
    };
    let active = active.filter(|_| pages.len() > 1);
    let scene = ui.scene();
    for page in pages.iter().filter(|page| Some(page.page()) != active) {
        scene.push_rect(
            &RectPrimitive::new(frame(page), Color::TRANSPARENT).with_border(1.0, style.border),
        );
    }
    if let Some(page) = pages.iter().find(|page| Some(page.page()) == active) {
        scene.push_rect(
            &RectPrimitive::new(frame(page), Color::TRANSPARENT).with_border(1.0, style.active),
        );
    }
}

/// The active page among those `shown`: the session's, else the first.
pub(super) fn active(shown: &Shown<'_>) -> Option<NodeId> {
    active_of(shown.pages, shown.session.document().selection().page()).map(|page| page.page())
}

/// The pages' names over `area` and, while the canvas is `idle`, what they do; the Page menu
/// and its popup, for the viewport `id`. Returns what *Define Preview* chose, once chosen.
pub(super) fn show(
    ui: &mut Ui<'_>,
    id: WidgetId,
    area: Rect,
    view: &mut View,
    style: &PageStyle,
    shown: &mut Shown<'_>,
    idle: bool,
) -> Option<Defined> {
    let owner = tools::owner(shown.editor);
    layout(
        ui,
        area,
        view.camera,
        &mut view.pages,
        style,
        (shown.pages, shown.session),
    );
    let active = active(shown);
    let hovered = if idle || view.pages.drag.is_some() {
        names(ui, id, view, shown, owner, active)
    } else {
        None
    };
    draw_names(ui, area, view, style, shown, active, hovered);
    rename(ui, id, area, view, style, shown);
    let chosen = menu(ui, id, view, shown);
    custom_size(ui, id, view, shown, owner);
    chosen
}

/// The names' presses, drags and clicks; returns the page whose name is under the pointer.
fn names(
    ui: &mut Ui<'_>,
    id: WidgetId,
    view: &mut View,
    shown: &mut Shown<'_>,
    owner: Owner,
    active: Option<NodeId>,
) -> Option<NodeId> {
    let threshold = ui.styles().input.drag_threshold;
    let zoom = view.camera.zoom;
    // The button came up: a move ends kept.
    if view.pages.drag.is_some() && !ui.input().is_button_down(PointerButton::Primary) {
        if matches!(view.pages.drag, Some(Drag::Moving { .. })) {
            shown.session.commit(owner);
        }
        view.pages.drag = None;
    }
    let mut hovered = None;
    for index in 0..view.pages.laid.len() {
        let (page, rect) = (view.pages.laid[index], view.pages.names[index]);
        let response = ui.interact(id.with(4).with(page.0), rect);
        if response.hovered {
            hovered = Some(page);
        }
        if response.pressed && Some(page) != active {
            // Busy with another editor's change: the page stays as it is.
            shown.session.activate_page(owner, page).ok();
        }
        if response.double_clicked {
            start_renaming(ui, id, view, shown, page);
        }
        if response.secondary_pressed {
            view.pages.menu_page = Some(page);
            if let Some(pointer) = ui.pointer() {
                view.pages.menu.open_at_pointer(pointer);
            }
        }
        let delta = response.drag_delta;
        if view.pages.drag.is_none()
            && response.held
            && delta.length() > threshold
            && view.pages.renaming.is_none()
            && let Some(from) = program_of(shown.pages, page).map(|program| program.position())
            && shown.session.begin(owner, n_!("Move page")).is_ok()
        {
            view.pages.drag = Some(Drag::Moving { page, from });
        }
        let Some(Drag::Moving { page: moving, from }) = view.pages.drag else {
            continue;
        };
        if moving != page {
            continue;
        }
        match ui.operation() {
            Some(OperationEnd::Cancelled) => {
                shown.session.cancel(owner);
                view.pages.drag = Some(Drag::Ended);
            }
            Some(OperationEnd::Confirmed) => {
                shown.session.commit(owner);
                view.pages.drag = Some(Drag::Ended);
            }
            None => {
                ui.hold_pointer();
                let to = from + Vector::new(f64::from(delta.x), f64::from(delta.y)) / zoom;
                if let Some(document) = shown.session.gesture(owner)
                    && let Err(error) = ops::move_page(document, page, to)
                {
                    koebi_core::warn!("page {page:?} cannot move: {error:?}");
                }
            }
        }
    }
    hovered
}

/// Draws the names over `area`, the active page's in its color when there are several, the one
/// under the pointer (or dragged, or whose menu is open) over a light background.
fn draw_names(
    ui: &mut Ui<'_>,
    area: Rect,
    view: &View,
    style: &PageStyle,
    shown: &Shown<'_>,
    active: Option<NodeId>,
    hovered: Option<NodeId>,
) {
    let graph = shown.session.document().graph();
    let active = active.filter(|_| shown.pages.len() > 1);
    let renamed = view.pages.renaming.as_ref().map(|(page, _)| *page);
    let dragged = match view.pages.drag {
        Some(Drag::Moving { page, .. }) => Some(page),
        _ => None,
    };
    let menu = view.pages.menu_page.filter(|_| view.pages.menu.is_open());
    let font = ui.styles().text.label.clone();
    ui.clipped(area, |ui| {
        for (&page, &rect) in view.pages.laid.iter().zip(&view.pages.names) {
            if Some(page) == renamed {
                continue;
            }
            let lit = Some(page) == hovered || Some(page) == dragged || Some(page) == menu;
            if lit {
                ui.scene().push_rect(
                    &RectPrimitive::new(rect, style.hover).with_corner_radius(style.radius),
                );
            }
            let name = graph.node(page).map_or("", |node| node.name.as_str());
            let color = if Some(page) == active {
                style.name_active
            } else {
                style.name
            };
            let text = Rect::from_min_max(
                Vec2::new(rect.min.x + style.padding, rect.min.y),
                Vec2::new(rect.max.x - style.padding, rect.max.y),
            );
            ui.label(name, text, &font, color, Align::Start);
        }
    });
}

/// Makes `page`'s name a field, its text selected.
fn start_renaming(ui: &mut Ui<'_>, id: WidgetId, view: &mut View, shown: &Shown<'_>, page: NodeId) {
    let name = shown
        .session
        .document()
        .graph()
        .node(page)
        .map(|node| node.name.clone())
        .unwrap_or_default();
    view.pages.renaming = Some((page, name));
    ui.edit_text_field(id.with(5));
}

/// The field of a name being renamed: Enter renames the page, Escape leaves it.
fn rename(
    ui: &mut Ui<'_>,
    id: WidgetId,
    area: Rect,
    view: &mut View,
    style: &PageStyle,
    shown: &mut Shown<'_>,
) {
    let Some((page, text)) = view.pages.renaming.as_mut() else {
        return;
    };
    let page = *page;
    let Some(index) = view.pages.laid.iter().position(|shown| *shown == page) else {
        view.pages.renaming = None;
        return;
    };
    let name = view.pages.names[index];
    let rect = Rect::from_min_max(
        name.min,
        Vec2::new(name.max.x.max(name.min.x + 10.0 * style.height), name.max.y),
    );
    let field = ui.clipped(area, |ui| TextField::new(id.with(5), text).show(ui, rect));
    if field.confirmed() {
        let name = text.clone();
        if let Err(error) = shown
            .session
            .run(n_!("Rename"), |document| ops::rename(document, page, &name))
        {
            koebi_core::warn!("page {page:?} cannot be renamed: {error:?}");
        }
    }
    // Ended, or taken by another field: the name is a label again.
    if field.ended.is_some() || !field.editing {
        view.pages.renaming = None;
    }
}

/// The Page menu; returns what *Define Preview* chose.
fn menu(ui: &mut Ui<'_>, id: WidgetId, view: &mut View, shown: &mut Shown<'_>) -> Option<Defined> {
    let page = view.pages.menu_page?;
    let Some(program) = program_of(shown.pages, page) else {
        view.pages.menu.close();
        return None;
    };
    let (size, bounds, clipped) = (program.size(), program.bounds(), program.clip().is_some());
    let define = [
        MenuItem::action(tr("Whole Page")),
        MenuItem::action(tr("Zone\u{2026}")),
    ];
    let sizes: [MenuItem<'_>; SIZES.len() + 2] = core::array::from_fn(|index| match index {
        index if index < SIZES.len() => {
            let (label, preset) = SIZES[index];
            let close = (preset - size).length() < 1e-6;
            MenuItem::action(tr(label)).radio(close)
        }
        index if index == SIZES.len() => MenuItem::Separator,
        _ => MenuItem::action(tr("Custom\u{2026}")),
    });
    let items = [
        MenuItem::submenu(tr("Define Preview"), &define),
        MenuItem::action(tr("Rename")),
        MenuItem::submenu(tr("Resize"), &sizes),
        MenuItem::action(tr("Clip Contents to Page")).checked(clipped),
        MenuItem::Separator,
        MenuItem::action(tr("New Page")),
    ];
    let choice = ui.menu(id.with(6), &mut view.pages.menu, &items, shown.window)?;
    let session = &mut *shown.session;
    let failed = |error: &dyn core::fmt::Debug| {
        koebi_core::warn!("the Page menu could not change page {page:?}: {error:?}");
    };
    match *choice.path() {
        [item::DEFINE_PREVIEW, item::WHOLE_PAGE] => {
            return Some(Defined::Preview(PreviewZone::Page(page)));
        }
        [item::DEFINE_PREVIEW, item::ZONE] => return Some(Defined::Zone(bounds)),
        [item::RENAME] => start_renaming(ui, id, view, shown, page),
        [item::RESIZE, item::CUSTOM] => {
            view.pages.custom_page = Some(page);
            view.pages.custom_size = (size.x, size.y);
            if let Some(index) = view.pages.laid.iter().position(|shown| *shown == page) {
                view.pages.custom.open_below(view.pages.names[index]);
            }
        }
        [item::RESIZE, preset] => {
            if let Some(&(_, preset)) = SIZES.get(preset)
                && let Err(error) = session.run(n_!("Resize page"), |document| {
                    ops::resize_page(document, page, preset)
                })
            {
                failed(&error);
            }
        }
        [item::CLIP] => {
            if let Err(error) = session.run(n_!("Clip Contents to Page"), |document| {
                ops::set_page_clip(document, page, !clipped)
            }) {
                failed(&error);
            }
        }
        [item::NEW_PAGE] => {
            // Added and made active in one step.
            if let Err(error) = session.run(n_!("New Page"), |document| {
                let new = ops::add_page(document)?;
                let mut selection = document.selection().clone();
                selection.set_page(Some(new.page));
                document.select(selection, "Activate page");
                Ok::<_, ops::OpError>(())
            }) {
                failed(&error);
            }
        }
        _ => {}
    }
    None
}

/// The popup of a custom size: the width and height of the page, each change applied, one
/// undo step from the first change to its closing.
fn custom_size(
    ui: &mut Ui<'_>,
    id: WidgetId,
    view: &mut View,
    shown: &mut Shown<'_>,
    owner: Owner,
) {
    let pages = &mut view.pages;
    let Some(page) = pages.custom_page else {
        return;
    };
    if let Some(index) = pages.laid.iter().position(|shown| *shown == page)
        && pages.custom.is_open()
    {
        pages.custom.follow(pages.names[index]);
    }
    let (row, gap) = (
        ui.styles().button.height,
        ui.styles().property_group.row_gap,
    );
    let width = 12.0 * row;
    let size = Vec2::new(width, 2.0 * row + gap);
    // The size counts as the document is set up.
    let lengths = Lengths::of_document(shown.session.document());
    let (mut x, mut y) = (
        lengths.shown(pages.custom_size.0),
        lengths.shown(pages.custom_size.1),
    );
    let (least, most) = (lengths.shown(1.0), lengths.shown(100_000.0));
    // Which side changed: the other keeps its length exactly.
    let changed = ui
        .popup(
            id.with(7),
            &mut pages.custom,
            size,
            shown.window,
            |ui, inside| {
                let line = |at: f32| {
                    Rect::from_min_max(
                        Vec2::new(inside.min.x, at),
                        Vec2::new(inside.max.x, at + row),
                    )
                };
                let width = NumberField::new(id.with(8), &mut x)
                    .range(least, most)
                    .label(tr("Width"));
                let width = lengths.field(width).show(ui, line(inside.min.y)).changed;
                let height = NumberField::new(id.with(9), &mut y)
                    .range(least, most)
                    .label(tr("Height"));
                let below = line(inside.min.y + row + gap);
                let height = lengths.field(height).show(ui, below).changed;
                [width, height]
            },
        )
        .unwrap_or([false; 2]);
    if changed.contains(&true) {
        let (mut x_stored, mut y_stored) = pages.custom_size;
        if changed[0] {
            x_stored = lengths.stored(x);
        }
        if changed[1] {
            y_stored = lengths.stored(y);
        }
        let (x, y) = (x_stored, y_stored);
        pages.custom_size = (x, y);
        if !pages.resizing && shown.session.begin(owner, n_!("Resize page")).is_ok() {
            pages.resizing = true;
        }
        if pages.resizing
            && let Some(document) = shown.session.gesture(owner)
            && let Err(error) = ops::resize_page(document, page, Vector::new(x, y))
        {
            koebi_core::warn!("page {page:?} cannot take that size: {error:?}");
        }
    }
    if !pages.custom.is_open() {
        if pages.resizing {
            shown.session.commit(owner);
            pages.resizing = false;
        }
        pages.custom_page = None;
    }
}
