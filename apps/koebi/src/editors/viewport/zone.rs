//! The preview zone (ADR 0031): what a `.koebi` file's preview shows, chosen from the canvas's
//! context menu, *Define Preview ▸ Whole Page / Zone…*.
//!
//! *Zone…* starts the zone tool: a rectangle over the canvas, seeded with the zone the document
//! has or with Carto's 60 % of the page, everything outside it shaded. Its inside moves it and
//! its eight handles resize it; Enter keeps it, Escape leaves the zone as it was. While it is
//! edited it takes the keyboard (`PREVIEW_ZONE`) and the canvas's own gestures wait.

use koebi_core::input::Key;
use koebi_core::{Color, Rect, Vec2};
use koebi_doc::file::PreviewZone;
use koebi_geom::{Point, Vector};
use koebi_i18n::{n_, tr};
use koebi_input::{ActionDef, ActionGroup, ActionKind, Context, Hint, Shortcut};
use koebi_render::RectPrimitive;
use koebi_ui::{MenuItem, MenuState, PointerButton, Ui, WidgetId};

use super::View;
use crate::tools::Blocked;

/// The zone tool, while it runs: its keys apply wherever the pointer is.
pub(crate) const PREVIEW_ZONE: Context = Context::new("preview-zone");

/// Keeps the zone edited as the preview's.
pub(crate) static ZONE_CONFIRM: ActionDef = ActionDef {
    id: "preview-zone.confirm",
    label: n_!("Keep the preview zone"),
    description: n_!("Ends the zone tool: the preview shows the zone edited."),
    context: PREVIEW_ZONE,
    defaults: &[Shortcut::key(Key::Enter), Shortcut::key(Key::KeypadEnter)],
    repeats: false,
    when: None,
    hint: Some(Hint::new(ActionKind::Confirm, 9)),
};

/// Leaves the preview zone as it was.
pub(crate) static ZONE_CANCEL: ActionDef = ActionDef {
    id: "preview-zone.cancel",
    label: n_!("Cancel the preview zone"),
    description: n_!("Ends the zone tool, leaving the preview's zone as it was."),
    context: PREVIEW_ZONE,
    defaults: &[Shortcut::key(Key::Escape)],
    repeats: false,
    when: None,
    hint: Some(Hint::new(ActionKind::Confirm, 8)),
};

/// The zone tool's actions, for the keymap.
pub(crate) static ACTIONS: ActionGroup = ActionGroup {
    name: n_!("Preview zone"),
    actions: &[&ZONE_CONFIRM, &ZONE_CANCEL],
};

/// The share of the page a new zone covers, around its middle, as in Carto.
const SEED: f64 = 0.6;

/// Colors and metrics of the zone tool, from the `component.viewport.zone.*` tokens.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct ZoneStyle {
    pub(crate) shade: Color,
    pub(crate) edge: Color,
    /// The side of a handle, which is also how near the pointer must be to take it.
    pub(crate) handle: f32,
}

/// What a press on the zone takes: the whole of it, or the sides of a handle (-1 for the
/// minimum side, 1 for the maximum one, 0 for neither).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Part {
    Move,
    Resize(i8, i8),
}

/// A drag of the zone: what it holds, where it started, and the zone then.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Drag {
    part: Part,
    from: Point,
    start: koebi_geom::Rect,
}

/// The zone being edited.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Edit {
    rect: koebi_geom::Rect,
    drag: Option<Drag>,
}

/// A viewport's context menu and zone tool.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct ZoneTool {
    menu: MenuState,
    edit: Option<Edit>,
}

/// `rect` with its sides in order: a resize may cross them.
fn ordered(rect: koebi_geom::Rect) -> koebi_geom::Rect {
    koebi_geom::Rect::new(
        Point::new(rect.min.x.min(rect.max.x), rect.min.y.min(rect.max.y)),
        Point::new(rect.min.x.max(rect.max.x), rect.min.y.max(rect.max.y)),
    )
}

/// What the context menu's *Define Preview* items define.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Defined {
    WholePage,
    Zone,
}

/// What the context menu's item at `path` defines, if anything.
fn defined(path: &[usize]) -> Option<Defined> {
    match path {
        [0, 0] => Some(Defined::WholePage),
        [0, 1] => Some(Defined::Zone),
        _ => None,
    }
}

/// The zone a new edit starts from: the document's own rectangle, or 60 % of `page` around its
/// middle.
fn seed(current: PreviewZone, page: koebi_geom::Rect) -> koebi_geom::Rect {
    if let PreviewZone::Rect(rect) = current {
        return rect;
    }
    let half = Vector::new(page.width(), page.height()) * (SEED * 0.5);
    let middle = page.center();
    koebi_geom::Rect::new(middle - half, middle + half)
}

impl ZoneTool {
    /// Whether the zone tool runs.
    pub(crate) fn is_editing(&self) -> bool {
        self.edit.is_some()
    }

    /// Starts the zone tool on `rect`.
    fn start(&mut self, rect: koebi_geom::Rect) {
        self.edit = Some(Edit { rect, drag: None });
    }

    /// Starts the zone tool from the document's zone `current`, or from the middle of `page`
    /// (the Page menu's *Define Preview ▸ Zone…*).
    pub(super) fn start_on(&mut self, current: PreviewZone, page: koebi_geom::Rect) {
        self.start(seed(current, page));
    }

    /// The zone on screen, in `area` as `view` shows it.
    fn on_screen(view: &View, area: Rect, rect: koebi_geom::Rect) -> Rect {
        Rect::from_min_max(
            view.to_screen_f32(area, rect.min),
            view.to_screen_f32(area, rect.max),
        )
    }

    /// The handle of sides `(x, y)` of `zone` on screen.
    fn handle(zone: Rect, x: i8, y: i8) -> Vec2 {
        let along = |side: i8, min: f32, max: f32| match side {
            -1 => min,
            1 => max,
            _ => f32::midpoint(min, max),
        };
        Vec2::new(
            along(x, zone.min.x, zone.max.x),
            along(y, zone.min.y, zone.max.y),
        )
    }

    /// The eight handles' sides.
    const HANDLES: [(i8, i8); 8] = [
        (-1, -1),
        (0, -1),
        (1, -1),
        (-1, 0),
        (1, 0),
        (-1, 1),
        (0, 1),
        (1, 1),
    ];

    /// The canvas's context menu: opened by a secondary press on `area` away from what lies
    /// over it (`blocked`: the palette and the pages' names, which have their own), kept inside
    /// `window`. Returns the zone chosen: the whole
    /// page, at once; or a zone, once the tool keeps it ([`ZoneTool::edit`]).
    #[allow(
        clippy::too_many_arguments,
        reason = "where the menu opens, and what its items define"
    )]
    pub(crate) fn menu(
        &mut self,
        ui: &mut Ui<'_>,
        id: WidgetId,
        area: Rect,
        blocked: Blocked<'_>,
        window: Rect,
        page: Option<koebi_geom::Rect>,
        current: PreviewZone,
    ) -> Option<PreviewZone> {
        // Shift and the right button place the 2D cursor instead; what lies over the canvas
        // (the palette, the pages' names) has menus of its own.
        if !self.is_editing()
            && ui.pointer_is_free()
            && !ui.triggered(&super::PLACE_CURSOR)
            && let Some(point) = ui
                .button_press_position(PointerButton::Secondary)
                .filter(|point| area.contains(*point) && !blocked.contains(*point))
        {
            self.menu.open_at_pointer(point);
        }
        let define = [
            MenuItem::action(tr("Whole Page")),
            MenuItem::action(tr("Zone\u{2026}")).enabled(page.is_some()),
        ];
        let items = [MenuItem::submenu(tr("Define Preview"), &define)];
        let choice = ui.menu(id.with(300), &mut self.menu, &items, window)?;
        match defined(choice.path()) {
            Some(Defined::WholePage) => Some(PreviewZone::FirstPage),
            Some(Defined::Zone) => {
                if let Some(page) = page {
                    self.start(seed(current, page));
                }
                None
            }
            None => None,
        }
    }

    /// Whether the canvas's context menu is open.
    #[cfg(test)]
    pub(crate) fn is_menu_open(&self) -> bool {
        self.menu.is_open()
    }

    /// The zone tool's input over `area`, which `view` shows: drags move and resize the zone;
    /// Enter keeps it (and returns it), Escape leaves the zone as it was.
    pub(crate) fn edit(
        &mut self,
        ui: &mut Ui<'_>,
        area: Rect,
        view: &View,
        style: &ZoneStyle,
    ) -> Option<PreviewZone> {
        let edit = self.edit.as_mut()?;
        ui.grab(PREVIEW_ZONE);
        if ui.triggered(&ZONE_CANCEL) {
            ui.consume(&ZONE_CANCEL);
            self.edit = None;
            return None;
        }
        if ui.triggered(&ZONE_CONFIRM) {
            ui.consume(&ZONE_CONFIRM);
            let rect = edit.rect;
            self.edit = None;
            return Some(PreviewZone::Rect(rect));
        }
        let pointer = ui.pointer();
        if let Some(press) = ui
            .button_press_position(PointerButton::Primary)
            .filter(|point| area.contains(*point))
        {
            let zone = Self::on_screen(view, area, edit.rect);
            let near = |at: Vec2| {
                (at - press).x.abs() <= style.handle && (at - press).y.abs() <= style.handle
            };
            let part = Self::HANDLES
                .iter()
                .find(|(x, y)| near(Self::handle(zone, *x, *y)))
                .map(|(x, y)| Part::Resize(*x, *y))
                .or_else(|| zone.contains(press).then_some(Part::Move));
            edit.drag = part.map(|part| Drag {
                part,
                from: view.to_document(area, press),
                start: edit.rect,
            });
        }
        if !ui.input().is_button_down(PointerButton::Primary) {
            edit.drag = None;
        }
        if let (Some(drag), Some(point)) = (edit.drag, pointer) {
            let moved = view.to_document(area, point) - drag.from;
            let mut rect = drag.start;
            match drag.part {
                Part::Move => {
                    rect.min += moved;
                    rect.max += moved;
                }
                Part::Resize(x, y) => {
                    match x {
                        -1 => rect.min.x += moved.x,
                        1 => rect.max.x += moved.x,
                        _ => {}
                    }
                    match y {
                        -1 => rect.min.y += moved.y,
                        1 => rect.max.y += moved.y,
                        _ => {}
                    }
                }
            }
            edit.rect = ordered(rect);
            ui.hold_pointer();
        }
        None
    }

    /// Draws the zone being edited over `area`: the shade outside it, its edge and handles.
    pub(crate) fn draw(&self, ui: &mut Ui<'_>, area: Rect, view: &View, style: &ZoneStyle) {
        let Some(edit) = self.edit else {
            return;
        };
        let zone = Self::on_screen(view, area, edit.rect);
        let inner = Rect::from_min_max(
            Vec2::new(
                zone.min.x.clamp(area.min.x, area.max.x),
                zone.min.y.clamp(area.min.y, area.max.y),
            ),
            Vec2::new(
                zone.max.x.clamp(area.min.x, area.max.x),
                zone.max.y.clamp(area.min.y, area.max.y),
            ),
        );
        let scene = ui.scene();
        // The shade: above, below, then beside the zone.
        for shade in [
            Rect::from_min_max(area.min, Vec2::new(area.max.x, inner.min.y)),
            Rect::from_min_max(Vec2::new(area.min.x, inner.max.y), area.max),
            Rect::from_min_max(
                Vec2::new(area.min.x, inner.min.y),
                Vec2::new(inner.min.x, inner.max.y),
            ),
            Rect::from_min_max(
                Vec2::new(inner.max.x, inner.min.y),
                Vec2::new(area.max.x, inner.max.y),
            ),
        ] {
            if shade.width() > 0.0 && shade.height() > 0.0 {
                scene.push_rect(&RectPrimitive::new(shade, style.shade));
            }
        }
        scene.push_rect(&RectPrimitive::new(zone, Color::TRANSPARENT).with_border(1.5, style.edge));
        for (x, y) in Self::HANDLES {
            let at = Self::handle(zone, x, y);
            scene.push_rect(&RectPrimitive::new(
                Rect::from_center_size(at, Vec2::splat(style.handle)),
                style.edge,
            ));
        }
    }
}

#[cfg(test)]
impl ZoneTool {
    /// Starts the zone tool on `rect`, as *Define Preview ▸ Zone…* does.
    pub(crate) fn start_for_tests(&mut self, rect: koebi_geom::Rect) {
        self.start(rect);
    }

    /// The zone being edited.
    pub(crate) fn edited(&self) -> Option<koebi_geom::Rect> {
        self.edit.map(|edit| edit.rect)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_zones_start_from_the_document_or_the_middle_of_the_page() {
        let page = koebi_geom::Rect::new(Point::ORIGIN, Point::new(300.0, 200.0));
        let seeded = seed(PreviewZone::FirstPage, page);
        assert_eq!(seeded.min, Point::new(60.0, 40.0));
        assert_eq!(seeded.max, Point::new(240.0, 160.0));
        let own = koebi_geom::Rect::new(Point::new(1.0, 2.0), Point::new(3.0, 4.0));
        assert_eq!(seed(PreviewZone::Rect(own), page), own);
        // A resize past a side turns the zone around, its sides kept in order.
        let crossed = koebi_geom::Rect::new(Point::new(5.0, 1.0), Point::new(2.0, 4.0));
        assert_eq!(ordered(crossed).min, Point::new(2.0, 1.0));
    }

    #[test]
    fn the_define_preview_items_define_the_page_or_a_zone() {
        assert_eq!(defined(&[0, 0]), Some(Defined::WholePage));
        assert_eq!(defined(&[0, 1]), Some(Defined::Zone));
        assert_eq!(defined(&[0]), None);
        assert_eq!(defined(&[1, 0]), None);
    }
}
