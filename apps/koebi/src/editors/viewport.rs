//! The Viewport: the document on an unbounded canvas, drawn by `koebi-canvas`, over a grid of
//! dots that keeps its spacing on screen, with optional rulers on each side.
//!
//! - **Camera:** the document point at the middle of the canvas area and a zoom, in f64, with
//!   no limit but what f64 holds: screen and document map exactly at every zoom.
//! - **Navigation**, each an action with its shortcuts: the wheel and a pinch zoom around the
//!   pointer, by the `viewport.zoom-step` token a notch; Ctrl and Shift with the wheel, a
//!   sideways wheel and Ctrl with the keypad's arrows pan; the middle button drags the canvas;
//!   two fingers on a touch screen drag and spread it.
//!   Fit Document, Frame Selected and Reset View move the camera in an eased motion of the
//!   `viewport.frame.*` tokens.
//! - **The canvas image:** each viewport asks its window for a view of the document
//!   ([`CanvasViews`]); the window's GPU draws it into a target of the area's physical pixels,
//!   which the area shows texel for pixel, cut at its rounded corners.
//! - **The header** ([`header`]): the mode, the fill and stroke chips, Transform Orientation,
//!   Pivot Point, snapping, and the overlays (the grid, the selection's origins and lines,
//!   each ruler ([`rulers`]) and their unit, the 2D cursor).
//! - **The pages** ([`pages`]): each one's frame and name, the active page's in their own
//!   color; a name activates, moves, renames its page and opens the Page menu.
//! - **Menus over the canvas:** the Add menu (Shift+A, [`add`]) adds shapes and curves at the
//!   2D cursor; the right button opens the context menu of the mode and the selection
//!   ([`context`]).
//! - **The sidebar** (N, [`sidebar`]): tabs at the canvas's right side, over it, that show and
//!   edit the active object.

use std::time::Duration;

use koebi_core::input::{Key, ModifierKey, MouseButton};
use koebi_core::{Color, Extent, Rect, Vec2};
use koebi_design::DesignSystem;
use koebi_design::value::CubicBezier;
use koebi_geom::{Point, Vector};
use koebi_i18n::{n_, tr};
use koebi_input::{
    ActionDef, ActionGroup, ActionKind, ButtonTrigger, Context, Hint, PinchDirection, Shortcut,
    Trigger, WheelDirection,
};
use koebi_render::{DotGrid, ImagePrimitive, RectPrimitive};
use koebi_tokens::component;
use koebi_ui::{
    Amount, BarLayout, CursorGlyph, MenuState, PieItem, PieState, PointerButton, Ui, VirtualCursor,
    WidgetId,
};
use koebi_workspace::EditorId;

use crate::canvas::CanvasViews;
use crate::editors::lengths::Lengths;
use crate::editors::picking::{self, Picking};
use crate::elements::{AnchorStyle, Edited};
use crate::line_marks::{LineMarkStyle, Lines};
use crate::selection::Mark;
use crate::tools::palette::{self, Palette, PaletteStyle};
use crate::tools::{self, Blocked, CanvasInput, Tool, ToolMemory, ToolStyle};
use koebi_core::expr::DEGREE;
use koebi_ui::NumberField;
use modal::{Done, End, Maps, MarkModal, Modal, ModalStyle, Transform};

use crate::cursor_2d::{self, CursorStyle, Placing};
use crate::snap::SnapView;
use snap_pie::{Around, PIE, SNAP_PIE};

use crate::transform::{self, Change};

mod add;
mod context;
pub(crate) mod header;
pub(crate) mod modal;
pub(super) mod pages;
mod rulers;
mod sidebar;
pub(crate) mod snap_pie;
mod zone;

use koebi_doc::file::PreviewZone;
use koebi_doc::{Mode, Session};
use pages::{PageStyle, Pages};
use rulers::{RulerStyle, Units};
pub(crate) use zone::{ACTIONS as ZONE_ACTIONS, PREVIEW_ZONE};
use zone::{ZoneStyle, ZoneTool};

/// The viewport's canvas: its keys apply where the pointer is over one.
pub(crate) const VIEWPORT: Context = Context::new("viewport");

/// The canvas in Object mode: the keys that select, transform and add objects.
pub(crate) const OBJECT_MODE: Context = Context::new("viewport.object-mode");

/// The canvas in Edit mode: the keys that edit the points and handles of paths.
pub(crate) const EDIT_MODE: Context = Context::new("viewport.edit-mode");

/// The canvas in Line Mark mode: the keys that place and edit marks along lines.
pub(crate) const LINE_MARK_MODE: Context = Context::new("viewport.line-mark-mode");

/// The context of the canvas in `mode`, inside [`VIEWPORT`]: the mode's keys apply over the
/// canvas, and its tools' within it.
pub(crate) const fn mode_context(mode: Mode) -> Context {
    match mode {
        Mode::Object => OBJECT_MODE,
        Mode::Edit => EDIT_MODE,
        Mode::LineMark => LINE_MARK_MODE,
    }
}

/// The wheel turned `direction`, without a modifier.
const fn wheel(direction: WheelDirection) -> Shortcut {
    Shortcut::new(Trigger::Wheel(direction))
}

/// Edits the points and handles of the selected paths, or goes back to Object mode.
pub(crate) static TOGGLE_EDIT_MODE: ActionDef = ActionDef {
    id: "viewport.toggle-edit-mode",
    label: n_!("Toggle Edit Mode"),
    description: n_!(
        "Edits the points and handles of the selected paths, or goes back to Object mode."
    ),
    context: VIEWPORT,
    defaults: &[Shortcut::key(Key::Tab)],
    repeats: false,
    when: None,
    hint: Some(Hint::new(ActionKind::Edit, 1)),
};

/// Goes into Line Mark mode, or back to Object mode.
pub(crate) static TOGGLE_LINE_MARK_MODE: ActionDef = ActionDef {
    id: "viewport.toggle-line-mark-mode",
    label: n_!("Toggle Line Mark Mode"),
    description: n_!(
        "Places and edits the marks along the stroked lines, or goes back to Object mode."
    ),
    context: VIEWPORT,
    defaults: &[Shortcut::key(Key::Tab).with(ModifierKey::Shift)],
    repeats: false,
    when: None,
    hint: Some(Hint::new(ActionKind::Edit, 2)),
};

/// Frames the whole document.
pub(crate) static FIT_DOCUMENT: ActionDef = ActionDef {
    id: "viewport.fit-document",
    label: n_!("Fit document"),
    description: n_!("Zooms and pans so that the whole document shows."),
    context: VIEWPORT,
    defaults: &[
        Shortcut::key(Key::C).with(ModifierKey::Shift),
        Shortcut::key(Key::Home),
    ],
    repeats: false,
    when: None,
    hint: Some(Hint::new(ActionKind::View, 7)),
};

/// Frames the selection.
pub(crate) static FRAME_SELECTED: ActionDef = ActionDef {
    id: "viewport.frame-selected",
    label: n_!("Frame selected"),
    description: n_!("Zooms and pans so that the selection shows, or the document without one."),
    context: VIEWPORT,
    defaults: &[Shortcut::key(Key::KeypadPeriod)],
    repeats: false,
    when: None,
    hint: Some(Hint::new(ActionKind::View, 6)),
};

/// Shows the page at its real size, centered.
pub(crate) static RESET_VIEW: ActionDef = ActionDef {
    id: "viewport.reset-view",
    label: n_!("Reset view"),
    description: n_!("Shows the page at its real size, centered."),
    context: VIEWPORT,
    defaults: &[Shortcut::key(Key::Keypad0).primary()],
    repeats: false,
    when: None,
    hint: Some(Hint::new(ActionKind::View, 5)),
};

/// Zooms in: on the middle of the view from a key, around the pointer from the wheel or a
/// pinch.
pub(crate) static ZOOM_IN: ActionDef = ActionDef {
    id: "viewport.zoom-in",
    label: n_!("Zoom in"),
    description: n_!("Zooms in by one step, around the pointer from the wheel or a pinch."),
    context: VIEWPORT,
    defaults: &[
        Shortcut::key(Key::KeypadPlus),
        wheel(WheelDirection::Up),
        Shortcut::new(Trigger::Pinch(PinchDirection::In)),
    ],
    repeats: true,
    when: None,
    hint: Some(Hint::new(ActionKind::View, 6)),
};

/// Zooms out: from the middle of the view from a key, around the pointer from the wheel or a
/// pinch.
pub(crate) static ZOOM_OUT: ActionDef = ActionDef {
    id: "viewport.zoom-out",
    label: n_!("Zoom out"),
    description: n_!("Zooms out by one step, around the pointer from the wheel or a pinch."),
    context: VIEWPORT,
    defaults: &[
        Shortcut::key(Key::KeypadMinus),
        wheel(WheelDirection::Down),
        Shortcut::new(Trigger::Pinch(PinchDirection::Out)),
    ],
    repeats: true,
    when: None,
    hint: Some(Hint::new(ActionKind::View, 6)),
};

/// Shows the document at its real size.
pub(crate) static ACTUAL_SIZE: ActionDef = ActionDef {
    id: "viewport.actual-size",
    label: n_!("Actual size"),
    description: n_!("Zooms to 100 %: a millimetre of the document is one on the screen."),
    context: VIEWPORT,
    defaults: &[Shortcut::key(Key::Keypad1)],
    repeats: false,
    when: None,
    hint: Some(Hint::new(ActionKind::View, 4)),
};

/// Drags the canvas while the button or key that started it stays down.
pub(crate) static PAN: ActionDef = ActionDef {
    id: "viewport.pan",
    label: n_!("Pan"),
    description: n_!("Drags the canvas with the pointer while the button stays down."),
    context: VIEWPORT,
    defaults: &[Shortcut::button(MouseButton::Middle, ButtonTrigger::Press)],
    repeats: false,
    when: None,
    hint: Some(Hint::new(ActionKind::View, 7)),
};

/// Moves the view left.
pub(crate) static PAN_LEFT: ActionDef = ActionDef {
    id: "viewport.pan-left",
    label: n_!("Pan left"),
    description: n_!("Moves the view to the left."),
    context: VIEWPORT,
    defaults: &[
        wheel(WheelDirection::Left),
        wheel(WheelDirection::Up).with(ModifierKey::Ctrl),
        Shortcut::key(Key::Keypad4).with(ModifierKey::Ctrl),
    ],
    repeats: true,
    when: None,
    hint: Some(Hint::new(ActionKind::View, 3)),
};

/// Moves the view right.
pub(crate) static PAN_RIGHT: ActionDef = ActionDef {
    id: "viewport.pan-right",
    label: n_!("Pan right"),
    description: n_!("Moves the view to the right."),
    context: VIEWPORT,
    defaults: &[
        wheel(WheelDirection::Right),
        wheel(WheelDirection::Down).with(ModifierKey::Ctrl),
        Shortcut::key(Key::Keypad6).with(ModifierKey::Ctrl),
    ],
    repeats: true,
    when: None,
    hint: Some(Hint::new(ActionKind::View, 3)),
};

/// Moves the view up.
pub(crate) static PAN_UP: ActionDef = ActionDef {
    id: "viewport.pan-up",
    label: n_!("Pan up"),
    description: n_!("Moves the view up."),
    context: VIEWPORT,
    defaults: &[
        wheel(WheelDirection::Up).with(ModifierKey::Shift),
        Shortcut::key(Key::Keypad8).with(ModifierKey::Ctrl),
    ],
    repeats: true,
    when: None,
    hint: Some(Hint::new(ActionKind::View, 3)),
};

/// Moves the view down.
pub(crate) static PAN_DOWN: ActionDef = ActionDef {
    id: "viewport.pan-down",
    label: n_!("Pan down"),
    description: n_!("Moves the view down."),
    context: VIEWPORT,
    defaults: &[
        wheel(WheelDirection::Down).with(ModifierKey::Shift),
        Shortcut::key(Key::Keypad2).with(ModifierKey::Ctrl),
    ],
    repeats: true,
    when: None,
    hint: Some(Hint::new(ActionKind::View, 3)),
};

/// Shows or hides the rulers.
pub(crate) static TOGGLE_RULERS: ActionDef = ActionDef {
    id: "viewport.toggle-rulers",
    label: n_!("Toggle rulers"),
    description: n_!("Hides every ruler, or shows the top and left ones."),
    context: VIEWPORT,
    defaults: &[Shortcut::key(Key::R).primary()],
    repeats: false,
    when: None,
    hint: Some(Hint::new(ActionKind::View, 3)),
};

/// Shows or hides the grid.
pub(crate) static TOGGLE_GRID: ActionDef = ActionDef {
    id: "viewport.toggle-grid",
    label: n_!("Toggle grid"),
    description: n_!("Shows or hides the grid of dots behind the document."),
    context: VIEWPORT,
    defaults: &[],
    repeats: false,
    when: None,
    hint: Some(Hint::new(ActionKind::View, 2)),
};

/// Places the 2D cursor under the pointer, under any tool; it follows until the button is
/// released.
pub(crate) static PLACE_CURSOR: ActionDef = ActionDef {
    id: "viewport.place-cursor",
    label: n_!("Place 2D Cursor"),
    description: n_!(
        "Places the 2D cursor under the pointer, whatever the tool; it follows the pointer until \
        the button is released, snapped with the magnet."
    ),
    context: VIEWPORT,
    defaults: &[Shortcut::button(MouseButton::Right, ButtonTrigger::Press).with(ModifierKey::Shift)],
    repeats: false,
    when: None,
    hint: Some(Hint::new(ActionKind::Edit, 6)),
};

/// The viewport's actions, for the keymap.
pub(crate) static ACTIONS: ActionGroup = ActionGroup {
    name: n_!("Viewport"),
    actions: &[
        &TOGGLE_EDIT_MODE,
        &TOGGLE_LINE_MARK_MODE,
        &FIT_DOCUMENT,
        &FRAME_SELECTED,
        &RESET_VIEW,
        &ZOOM_IN,
        &ZOOM_OUT,
        &ACTUAL_SIZE,
        &PAN,
        &PAN_LEFT,
        &PAN_RIGHT,
        &PAN_UP,
        &PAN_DOWN,
        &TOGGLE_RULERS,
        &TOGGLE_GRID,
        &PLACE_CURSOR,
        &sidebar::TOGGLE_SIDEBAR,
        &add::ADD,
    ],
};

/// Logical pixels per document unit (a millimetre) at 100 %: a logical pixel is 1/96 inch.
pub(crate) const ACTUAL: f64 = 96.0 / 25.4;

/// Zoom limits, in logical pixels per document unit: far beyond any use, within what f64
/// keeps exact for a document a kilometre wide.
const ZOOM_RANGE: (f64, f64) = (1e-9, 1e12);

/// Colors, metrics and motion of the viewport, from the `component.viewport.*` tokens.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Style {
    canvas: Color,
    /// The dots of the canvas grid.
    dots: DotGrid,
    /// The pages' frames and names.
    pages: PageStyle,
    origin: Color,
    rulers: RulerStyle,
    zoom_step: f64,
    pan_step: f64,
    frame_duration: Duration,
    frame_easing: CubicBezier,
    zone: ZoneStyle,
    modal: ModalStyle,
    palette: PaletteStyle,
    /// How the pen draws.
    pen: tools::pen::PenStyle,
    /// How Edit mode draws and picks points and handles.
    anchors: AnchorStyle,
    /// How Line Mark mode draws and aims.
    line_marks: LineMarkStyle,
    /// How near an object's edge a click finds it, in logical pixels.
    reach: f32,
    /// How near a target a snapping transform lands on it, in logical pixels.
    snap_reach: f32,
    /// The inside and the edge of a selection box.
    box_fill: Color,
    box_border: Color,
    /// The marks of the active object and of the others.
    active: Color,
    selected: Color,
    /// The dashes of the dashed marks, and the diameter of origin dots.
    dash: f32,
    origin_dot: f32,
    /// The 2D cursor.
    cursor: CursorStyle,
}

impl Style {
    fn resolve(design: &DesignSystem) -> Self {
        Self {
            canvas: design.get(component::VIEWPORT_CANVAS_BACKGROUND),
            dots: DotGrid {
                step: 1.0,
                // A whole number from 2 to 10, as the token's range says.
                #[allow(
                    clippy::cast_possible_truncation,
                    clippy::cast_sign_loss,
                    reason = "a small whole number"
                )]
                subdivisions: design
                    .get(component::VIEWPORT_GRID_SUBDIVISIONS)
                    .round()
                    .clamp(2.0, 10.0) as u32,
                min_distance: design.get(component::VIEWPORT_GRID_SPACING).max(1.0),
                size: design.get(component::VIEWPORT_GRID_DOT_SIZE).max(1.0),
                color: design.get(component::VIEWPORT_GRID_COLOR),
            },
            pages: PageStyle::resolve(design),
            origin: design.get(component::VIEWPORT_ORIGIN_OUTLINE),
            rulers: RulerStyle {
                size: design.get(component::VIEWPORT_RULER_SIZE),
                background: design.get(component::VIEWPORT_RULER_BACKGROUND),
                tick: design.get(component::VIEWPORT_RULER_TICK),
                label: design.get(component::VIEWPORT_RULER_LABEL),
                cursor: design.get(component::VIEWPORT_RULER_CURSOR),
                minor: design.get(component::VIEWPORT_RULER_MINOR).clamp(0.0, 1.0),
                // Major ticks three grid spaces apart.
                spacing: 3.0 * design.get(component::VIEWPORT_GRID_SPACING).max(1.0),
            },
            zoom_step: f64::from(design.get(component::VIEWPORT_ZOOM_STEP).max(1.01)),
            pan_step: f64::from(design.get(component::VIEWPORT_PAN_STEP).max(1.0)),
            frame_duration: design.get(component::VIEWPORT_FRAME_DURATION),
            frame_easing: design.get(component::VIEWPORT_FRAME_EASING),
            palette: PaletteStyle::resolve(design),
            pen: tools::pen::PenStyle::resolve(design),
            anchors: AnchorStyle::resolve(design),
            line_marks: LineMarkStyle::resolve(design),
            reach: design.get(component::VIEWPORT_SELECTION_REACH),
            snap_reach: design.get(component::VIEWPORT_SNAP_REACH),
            box_fill: design.get(component::VIEWPORT_BOX_FILL),
            box_border: design.get(component::VIEWPORT_BOX_BORDER),
            active: design.get(component::VIEWPORT_SELECTION_ACTIVE),
            selected: design.get(component::VIEWPORT_SELECTION_SELECTED),
            dash: design.get(component::VIEWPORT_SELECTION_DASH).max(1.0),
            origin_dot: design.get(component::VIEWPORT_SELECTION_ORIGIN),
            cursor: CursorStyle::resolve(design),
            modal: ModalStyle {
                guide: design.get(component::VIEWPORT_CROSSHAIR),
                outline: design.get(component::VIEWPORT_ORIGIN_OUTLINE),
                axes: [
                    design.get(component::VIEWPORT_CURSOR_AXIS_X),
                    design.get(component::VIEWPORT_CURSOR_AXIS_Y),
                ],
                dash: design.get(component::VIEWPORT_SELECTION_DASH).max(1.0),
            },
            zone: ZoneStyle {
                shade: design.get(component::VIEWPORT_ZONE_SHADE),
                edge: design.get(component::VIEWPORT_ZONE_EDGE),
                handle: design.get(component::VIEWPORT_ZONE_HANDLE),
            },
        }
    }
}

/// A camera: the document point at the middle of the canvas area, and logical pixels per
/// document unit.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Camera {
    center: Point,
    zoom: f64,
}

impl Camera {
    /// The screen point of document `point` with this camera over `area`, held to a few
    /// million pixels around it: drawing clips it.
    fn screen(self, area: Rect, point: Point) -> Vec2 {
        let at = wide(area.center()) + (point - self.center) * self.zoom;
        #[allow(
            clippy::cast_possible_truncation,
            reason = "clamped to what f32 holds exactly enough for a clipped edge"
        )]
        Vec2::new(at.x.clamp(-1e7, 1e7) as f32, at.y.clamp(-1e7, 1e7) as f32)
    }

    /// The document point under screen point `point`.
    fn document(self, area: Rect, point: Vec2) -> Point {
        self.center + (wide(point) - wide(area.center())) * (1.0 / self.zoom)
    }
}

/// A camera moving to another, eased.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Motion {
    from: Camera,
    to: Camera,
    /// When it started, on the interface's clock.
    start: Duration,
}

/// What holds the canvas while it is dragged: the buttons down and the key held when the drag
/// started, and the cursor it follows, wrapped in the canvas (ADR 0032): the pan never stops
/// at an edge.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Grip {
    cursor: VirtualCursor,
    buttons: [bool; 3],
    key: Option<Key>,
}

const BUTTONS: [PointerButton; 3] = [
    PointerButton::Primary,
    PointerButton::Secondary,
    PointerButton::Middle,
];

/// What a viewport shows over its canvas, each from the overlays menu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "each is a toggle of the overlays menu, on its own"
)]
struct Overlays {
    /// The grid of dots.
    grid: bool,
    /// The 2D cursor, which the session holds.
    cursor: bool,
    /// The selection's origins.
    origins: bool,
    /// The dashed lines from the selected objects to their parents.
    relations: bool,
}

impl Default for Overlays {
    fn default() -> Self {
        Self {
            grid: true,
            cursor: true,
            origins: true,
            relations: true,
        }
    }
}

/// What a viewport shows: its camera, its overlays, and what moves or holds it.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct View {
    camera: Camera,
    /// Rulers on the top, left, bottom and right sides.
    rulers: [bool; 4],
    /// What the rulers count in.
    units: Units,
    /// What it shows over the canvas besides the rulers.
    overlays: Overlays,
    /// Fits the document on the first frame it is drawn.
    framed: bool,
    /// The document it framed: another one is framed anew.
    generation: u64,
    /// The drag in progress.
    grip: Option<Grip>,
    /// An eased move of the camera in progress.
    motion: Option<Motion>,
    /// The header's menus and pickers.
    header: header::Header,
    /// The canvas area of the last frame: the area without its rulers.
    area: Rect,
    /// The canvas's context menu and the preview zone tool.
    zone: ZoneTool,
    /// The modal transform in progress (G, R, S), of the selection or of the selected marks.
    modal: Option<Transform>,
    /// The last transform confirmed here, and the document's revision just after it: what
    /// the redo panel adjusts while nothing else changed the document.
    last: Option<(Done, u64)>,
    /// What the tools remember in this viewport.
    tools: ToolMemory,
    /// The paths Edit mode edits, and their points and handles.
    elements: Edited,
    /// The stroked lines and the marks Line Mark mode shows.
    lines: Lines,
    /// The tool palette's menu of variants.
    palette: Palette,
    /// The snap pie (Shift+S).
    pie: PieState,
    /// A placement of the 2D cursor under any tool (Shift+right button) in progress.
    placing: Option<Placing>,
    /// The pages' names, their menu and what they do.
    pages: Pages,
    /// The canvas's context menu.
    context: context::ContextMenu,
    /// The Add menu (Shift+A).
    adding: MenuState,
    /// The sidebar (N).
    sidebar: sidebar::SidebarView,
}

impl Default for View {
    fn default() -> Self {
        Self {
            camera: Camera {
                center: Point::ORIGIN,
                zoom: ACTUAL,
            },
            rulers: [true, true, false, false],
            units: Units::default(),
            overlays: Overlays::default(),
            framed: false,
            generation: 0,
            grip: None,
            motion: None,
            header: header::Header::default(),
            area: Rect::ZERO,
            zone: ZoneTool::default(),
            modal: None,
            last: None,
            tools: ToolMemory::default(),
            elements: Edited::default(),
            lines: Lines::default(),
            palette: Palette::default(),
            pie: PieState::new(),
            placing: None,
            pages: Pages::default(),
            context: context::ContextMenu::default(),
            adding: MenuState::new(),
            sidebar: sidebar::SidebarView::default(),
        }
    }
}

/// The owners of the gestures a viewport `editor` runs: its canvas's (its tools and its
/// transforms), its header's and its sidebar's. They end with it.
pub(crate) fn owners(editor: EditorId) -> [koebi_doc::session::Owner; 3] {
    [
        tools::owner(editor),
        header::owner(editor),
        sidebar::owner(editor),
    ]
}

/// What lies over the canvas: the palette at `palette`, and the pages' names and the sidebar as
/// they showed on the last frame. The canvas leaves the pointer to them.
fn over_canvas<'a>(palette: Rect, pages: &'a Pages, sidebar: &sidebar::SidebarView) -> Blocked<'a> {
    Blocked {
        palette,
        names: &pages.names,
        sidebar: sidebar.covered(),
    }
}

/// `point` in f64.
fn wide(point: Vec2) -> Vector {
    Vector::new(f64::from(point.x), f64::from(point.y))
}

impl View {
    /// The screen point (logical pixels, f64) of document point `point` in a canvas area
    /// `area`.
    fn to_screen(&self, area: Rect, point: Point) -> [f64; 2] {
        let at = wide(area.center()) + (point - self.camera.center) * self.camera.zoom;
        [at.x, at.y]
    }

    /// The same, in f32, held to a few million pixels around the area: drawing clips it.
    fn to_screen_f32(&self, area: Rect, point: Point) -> Vec2 {
        let [x, y] = self.to_screen(area, point);
        #[allow(
            clippy::cast_possible_truncation,
            reason = "clamped to what f32 holds exactly enough for a clipped edge"
        )]
        Vec2::new(x.clamp(-1e7, 1e7) as f32, y.clamp(-1e7, 1e7) as f32)
    }

    /// The document point under screen point `point`.
    fn to_document(&self, area: Rect, point: Vec2) -> Point {
        self.camera.center + (wide(point) - wide(area.center())) * (1.0 / self.camera.zoom)
    }

    /// The part of the document the canvas showed in its last frame; `None` before one.
    pub(crate) fn shown(&self) -> Option<koebi_geom::Rect> {
        let area = self.area;
        (!area.is_empty()).then(|| {
            let corner = |point| self.to_document(area, point);
            koebi_geom::Rect::new(corner(area.min), corner(area.max))
        })
    }

    /// Zooms by `factor`, keeping the document point under `anchor` (a screen point) in place.
    fn zoom_at(&mut self, area: Rect, anchor: Vec2, factor: f64) {
        if !(factor.is_finite() && factor > 0.0) {
            return;
        }
        let held = self.to_document(area, anchor);
        self.camera.zoom = (self.camera.zoom * factor).clamp(ZOOM_RANGE.0, ZOOM_RANGE.1);
        self.camera.center = held - (wide(anchor) - wide(area.center())) * (1.0 / self.camera.zoom);
    }

    /// Moves the view by `delta` logical pixels on screen: the canvas moves the other way.
    fn pan(&mut self, delta: Vector) {
        self.camera.center += delta * (1.0 / self.camera.zoom);
    }

    /// The camera fitting `bounds` (document units) in `area` with a margin.
    fn fitted(area: Rect, bounds: koebi_geom::Rect) -> Option<Camera> {
        let fit = (f64::from(area.width()) / bounds.width())
            .min(f64::from(area.height()) / bounds.height())
            * 0.9;
        (fit.is_finite() && fit > 0.0).then(|| Camera {
            center: bounds.center(),
            zoom: fit.clamp(ZOOM_RANGE.0, ZOOM_RANGE.1),
        })
    }

    /// The camera fitting pages of `bounds` in `area` with a margin, and `room` logical pixels
    /// more above them, for their names.
    fn fitted_pages(area: Rect, bounds: koebi_geom::Rect, room: f32) -> Option<Camera> {
        let below = Rect::from_min_max(
            Vec2::new(area.min.x, (area.min.y + room).min(area.max.y)),
            area.max,
        );
        let camera = Self::fitted(below, bounds)?;
        // The pages lie in the middle of the area below the names.
        let shift = Vector::new(0.0, f64::from(room) * 0.5) * (1.0 / camera.zoom);
        Some(Camera {
            center: camera.center - shift,
            ..camera
        })
    }

    /// Starts an eased move to `to` at `now`.
    fn move_to(&mut self, to: Camera, now: Duration) {
        self.motion = Some(Motion {
            from: self.camera,
            to,
            start: now,
        });
    }

    /// Advances the move in progress to `now`; whether it goes on.
    fn advance(&mut self, now: Duration, duration: Duration, easing: &CubicBezier) -> bool {
        let Some(motion) = self.motion else {
            return false;
        };
        let elapsed = now.saturating_sub(motion.start);
        if duration.is_zero() || elapsed >= duration {
            self.camera = motion.to;
            self.motion = None;
            return false;
        }
        #[allow(clippy::cast_possible_truncation, reason = "a share from 0 to 1")]
        let t = (elapsed.as_secs_f64() / duration.as_secs_f64()) as f32;
        let eased = f64::from(easing.ease(t));
        // The zoom moves evenly in its logarithm: each step looks the same.
        let (from, to) = (motion.from.zoom.ln(), motion.to.zoom.ln());
        self.camera.zoom = (from + (to - from) * eased).exp();
        self.camera.center = motion.from.center + (motion.to.center - motion.from.center) * eased;
        true
    }

    /// The canvas area of `rect`: without the rulers shown, `ruler` thick on the top and
    /// bottom and `side` thick on the left and right (where numbers lie across them).
    fn canvas_area(&self, rect: Rect, ruler: f32, side: f32) -> Rect {
        let size = |index: usize, thickness: f32| if self.rulers[index] { thickness } else { 0.0 };
        let (top, left, bottom, right) =
            (size(0, ruler), size(1, side), size(2, ruler), size(3, side));
        Rect::from_min_max(
            rect.min + Vec2::new(left, top),
            Vec2::new(
                (rect.max.x - right).max(rect.min.x + left),
                (rect.max.y - bottom).max(rect.min.y + top),
            ),
        )
    }

    /// The physical pixel of the canvas's target at `point` of the last frame's area, at
    /// `scale` physical pixels per logical one: what the canvas picks at.
    pub(crate) fn pixel_at(&self, point: Vec2, scale: f32) -> Option<[f64; 2]> {
        let (_, snapped) = self.canvas(self.area, scale)?;
        Some([
            f64::from((point.x - snapped.min.x) * scale),
            f64::from((point.y - snapped.min.y) * scale),
        ])
    }

    /// The canvas's view of `area` at `scale` physical pixels per logical one, and the area
    /// snapped to whole physical pixels, which its image fills texel for pixel.
    fn canvas(&self, area: Rect, scale: f32) -> Option<(koebi_canvas::View, Rect)> {
        let snap = |value: f32| (value * scale).round();
        let (x0, y0, x1, y1) = (
            snap(area.min.x),
            snap(area.min.y),
            snap(area.max.x),
            snap(area.max.y),
        );
        #[allow(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "a whole number of physical pixels of a window"
        )]
        let extent = Extent::new((x1 - x0).max(0.0) as u32, (y1 - y0).max(0.0) as u32);
        let snapped = Rect::from_min_max(
            Vec2::new(x0 / scale, y0 / scale),
            Vec2::new(x1 / scale, y1 / scale),
        );
        // The middle of the whole pixels, in f64: the image's texels lie exactly on them.
        let middle = Vector::new(
            f64::midpoint(f64::from(x0), f64::from(x1)),
            f64::midpoint(f64::from(y0), f64::from(y1)),
        ) * (1.0 / f64::from(scale));
        let view = koebi_canvas::View {
            center: self.camera.center + (middle - wide(area.center())) * (1.0 / self.camera.zoom),
            zoom: self.camera.zoom * f64::from(scale),
            extent,
        };
        view.is_valid().then_some((view, snapped))
    }
}

/// The header of a viewport's top bar ([`header`]).
pub(crate) fn top_bar(
    ui: &mut Ui<'_>,
    id: WidgetId,
    view: &mut View,
    bar: &mut BarLayout,
    edited: header::Edited<'_>,
) {
    header::show(ui, id, view, bar, edited);
}

/// What a viewport shows besides its own state: the document's pages, and the window's views.
pub(crate) struct Shown<'a> {
    /// The viewport.
    pub(crate) editor: EditorId,
    /// The document's active page, in document units, if it has one.
    pub(crate) page: Option<koebi_geom::Rect>,
    /// The document's generation: another document is framed anew.
    pub(crate) generation: u64,
    /// The session: its mode's and tool's keys apply over the canvas, and tools edit it.
    pub(crate) session: &'a mut Session,
    /// The programs of the document's pages, without the selection: what box selections and
    /// snapping test, and where the pages' frames lie.
    pub(crate) pages: &'a [std::sync::Arc<koebi_doc::eval::Program>],
    /// The selection's origins, parent lines and bounds, drawn in every viewport.
    pub(crate) marks: &'a [Mark],
    /// What the document's preview shows.
    pub(crate) zone: PreviewZone,
    /// The window, where the canvas's context menu may open.
    pub(crate) window: Rect,
    /// The window's views of the document.
    pub(crate) views: &'a mut CanvasViews,
    /// The eyedropper's session: while it lasts, the canvas picks for it, and its tools rest.
    pub(crate) picking: &'a mut Picking,
}

/// What a viewport's menus chose, for the window to carry out after its frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Chosen {
    /// The document's preview zone.
    Zone(PreviewZone),
    /// An operation, by its action's id: the application runs it as it runs a key's, and the
    /// Info editor says what it tells (a refusal, a count).
    Operation(&'static str),
}

/// Draws a viewport in `rect` and applies its input. Returns what its menus chose: a preview
/// zone, an operation.
pub(crate) fn show(
    ui: &mut Ui<'_>,
    id: WidgetId,
    rect: Rect,
    design: &DesignSystem,
    view: &mut View,
    mut shown: Shown<'_>,
) -> Option<Chosen> {
    let style = Style::resolve(design);
    // Side rulers are as wide as four digits and a sign.
    let digits = ui.text_width("-8888", &ui.styles().text.detail);
    let ruler = style.rulers.size;
    let area = view.canvas_area(rect, ruler, ruler.max(digits + 6.0));
    view.area = area;
    if view.generation != shown.generation {
        view.generation = shown.generation;
        view.framed = false;
        view.motion = None;
    }
    if !view.framed
        && let Some(camera) = all_pages(shown.pages)
            .and_then(|pages| View::fitted_pages(area, pages, style.pages.room()))
    {
        view.camera = camera;
        view.framed = true;
    }
    if view.advance(ui.input().time(), style.frame_duration, &style.frame_easing) {
        ui.request_redraw_at(ui.input().time());
    }
    picking::answer(shown.editor, shown.views, shown.picking);
    ui.zone(rect, VIEWPORT, |ui| {
        // The zone tool, while it runs, takes the canvas's gestures.
        let mut tool = core::mem::take(&mut view.zone);
        let mut chosen = None;
        // A curve being drawn, or marks being pasted, hold the canvas: they take the right
        // button, and its menus and transforms wait for them to end.
        let held = matches!(
            view.tools.drag,
            Some(tools::Drag::Pen(_) | tools::Drag::Freehand(_) | tools::Drag::Paste(_))
        );
        // N: the sidebar.
        if ui.triggered(&sidebar::TOGGLE_SIDEBAR) {
            view.sidebar.toggle();
        }
        // Tab: Edit mode over the selected paths, or back to Object mode.
        if ui.triggered(&TOGGLE_EDIT_MODE) {
            toggle_edit_mode(shown.session);
        }
        // Shift+Tab: Line Mark mode, or back to Object mode.
        if ui.triggered(&TOGGLE_LINE_MARK_MODE) {
            toggle_line_mark_mode(shown.session);
        }
        // The canvas, where the mode's keys apply, and inside them the tool's.
        let mode = shown.session.mode();
        view.elements.refresh(shown.session, shown.generation);
        view.lines
            .refresh(shown.session, shown.generation, shown.pages);
        // A tool's shortcut, over the canvas in its mode, makes it the tool in use.
        for candidate in tools::tools_of(mode) {
            if ui.triggered(candidate.action()) {
                tools::choose(shown.session, candidate);
            }
        }
        let current = tools::current(shown.session);
        let palette_rect = palette::rect(area, mode, style.palette);
        ui.zone(area, mode_context(mode), |ui| {
            // Everything over the canvas lies in the tool's zone, so that its keys apply there:
            // its input, the canvas, what it draws over the canvas, the palette.
            let mut content = |ui: &mut Ui<'_>| {
                // The eyedropper's session leaves the canvas to its clicks, and to navigation.
                let is_picking = shown.picking.is_picking();
                // What the pages' names may do: nothing while another gesture holds the canvas.
                let idle = !tool.is_editing()
                    && view.modal.is_none()
                    && view.placing.is_none()
                    && !view.pie.is_open()
                    && !is_picking;
                let camera = view.camera;
                let to_document = move |point: Vec2| camera.document(area, point);
                let to_screen = move |point: Point| camera.screen(area, point);
                let maps = Maps {
                    to_document: &to_document,
                    to_screen: &to_screen,
                };
                // What snapping reads of the view: its reach, and the grid's dots shown.
                let snap_view = SnapView {
                    reach: f64::from(style.snap_reach) / camera.zoom,
                    grid: grid_spacing(&style.dots, camera.zoom),
                };
                // Shift and the right button place the 2D cursor under any tool; the snap pie
                // takes the input while it is open.
                if !is_picking {
                    place_cursor(
                        ui,
                        area,
                        palette_rect,
                        view,
                        &mut shown,
                        &to_document,
                        snap_view,
                    );
                }
                let busy = view.placing.is_some() || view.pie.is_open();
                if tool.is_editing() {
                    chosen = tool.edit(ui, area, view, &style.zone).map(Chosen::Zone);
                } else if busy {
                    // Nothing else reads the canvas's input meanwhile.
                } else if let Some(modal) = &mut view.modal {
                    // A transform in progress takes the input until it ends.
                    let end = modal.update(ui, shown.session, area, maps, snap_view);
                    ended(view, end, shown.session);
                } else {
                    let framed = (shown.page, all_pages(shown.pages));
                    handle_input(ui, rect, area, view, &style, framed);
                    // The eyedropper's session leaves the canvas to navigation and its clicks.
                    if !is_picking {
                        snap(ui, area, palette_rect, view, &style, &mut shown);
                        // Shift+A opens the Add menu where the pointer is.
                        let blocked = over_canvas(palette_rect, &view.pages, &view.sidebar);
                        if !held
                            && ui.triggered(&add::ADD)
                            && let Some(pointer) = ui
                                .pointer()
                                .filter(|point| area.contains(*point) && !blocked.contains(*point))
                        {
                            view.adding.open_at_pointer(pointer);
                        }
                        // Shift+G, V, M and X open their mode's menus where the pointer is.
                        if !held {
                            view.context.open_keyed(ui, area, blocked);
                            // A transform takes its keys from the frame it starts.
                            view.modal =
                                start_transform(ui, area, blocked, &view.lines, &mut shown, maps);
                        }
                        if let Some(modal) = &mut view.modal {
                            // What the tool aimed at no longer shows: the transform has the pointer.
                            view.tools.aimed_mark = None;
                            let end = modal.update(ui, shown.session, area, maps, snap_view);
                            ended(view, end, shown.session);
                        }
                    }
                }
                let busy = view.placing.is_some() || view.pie.is_open();
                let using = current
                    .filter(|_| !tool.is_editing() && view.modal.is_none() && !busy && !is_picking);
                // The tool's pointer over the canvas, under the names and the palette.
                if let Some(cursor) = using.and_then(|current| current.cursor(shown.session)) {
                    ui.cursor_over(area, cursor);
                }
                if let Some(current) = using {
                    use_tool(
                        ui,
                        current,
                        area,
                        palette_rect,
                        view,
                        &style,
                        &mut shown,
                        false,
                    );
                } else if is_picking && !busy && !tool.is_editing() && view.modal.is_none() {
                    let scale = ui.scale_factor();
                    let pixel_at = |point| view.pixel_at(point, scale);
                    let reach = f64::from(style.reach * scale);
                    picking::canvas(
                        ui,
                        (id, shown.editor),
                        (area, &pixel_at),
                        (&mut *shown.views, reach),
                        shown.picking,
                    );
                }
                draw_canvas(ui, area, view, &style, &mut shown);
                draw_marks(ui, area, view, &style, shown.marks);
                if mode == Mode::Edit {
                    let to_screen = |point| view.to_screen_f32(area, point);
                    let selection = shown.session.selection();
                    view.elements
                        .draw(ui.scene(), selection, &to_screen, &style.anchors);
                }
                if mode == Mode::LineMark {
                    // Again after the tool: its click shows this frame, not the next.
                    view.lines
                        .refresh(shown.session, shown.generation, shown.pages);
                    let to_screen = |point| view.to_screen_f32(area, point);
                    let aimed = view.tools.aimed_mark.as_ref();
                    let selection = shown.session.selection();
                    view.lines
                        .draw(ui.scene(), selection, aimed, &to_screen, &style.line_marks);
                }
                if view.overlays.cursor {
                    let cursor = shown.session.context().cursor;
                    let center = view.to_screen_f32(area, cursor.position);
                    cursor_2d::draw(ui.scene(), style.cursor, &cursor, center);
                }
                match pages::show(ui, id, area, view, &style.pages, &mut shown, idle) {
                    Some(pages::Defined::Preview(zone)) => chosen = Some(Chosen::Zone(zone)),
                    Some(pages::Defined::Zone(page)) => tool.start_on(shown.zone, page),
                    None => {}
                }
                if let Some(placing) = &view.placing {
                    placing.draw(ui.scene(), style.modal.snap(), &to_screen);
                }
                tool.draw(ui, area, view, &style.zone);
                if let Some(modal) = &view.modal {
                    modal.draw(ui, area, style.modal, &style.line_marks, &to_screen);
                }
                if let Some(current) = using {
                    use_tool(
                        ui,
                        current,
                        area,
                        palette_rect,
                        view,
                        &style,
                        &mut shown,
                        true,
                    );
                    palette::show(
                        ui,
                        id.with(1),
                        (area, shown.window),
                        shown.session,
                        &mut view.palette,
                        style.palette,
                    );
                    redo_panel(ui, id.with(2), area, view, &mut shown);
                }
            };
            match current {
                Some(current) => ui.zone(area, current.context(), content),
                None => content(ui),
            }
        });
        // Over the canvas, outside its mode's and tool's zones: their keys do not apply there.
        let scale = rulers::Scale::new(
            view.units,
            shown.session.document().setup().units,
            view.camera.zoom,
            f64::from(style.rulers.spacing),
        );
        sidebar::show(ui, id.with(400), area, &mut view.sidebar, scale, &mut shown);
        rulers::draw(ui, id, (rect, area), view, &style.rulers, scale);
        // The snap pie, above everything.
        if view.pie.is_open() {
            let session = &*shown.session;
            let items =
                PIE.map(|snap| PieItem::new(tr(snap.action().label)).enabled(snap.poll(session)));
            if let Some(index) = ui.pie(id.with(3), &mut view.pie, &items, shown.window) {
                let around = around(view, &style, &shown);
                PIE[index].run(shown.session, around);
            }
        }
        // The Add menu, once Shift+A opened it.
        if let Some(choice) = ui.menu(id.with(7), &mut view.adding, &add::items(), shown.window)
            && let Some(chosen) = add::chosen(choice.index())
        {
            let middle = shown.page.map_or(Point::ORIGIN, koebi_geom::Rect::center);
            add::pick(shown.session, chosen, middle);
        }
        if chosen.is_none() {
            let blocked = over_canvas(palette_rect, &view.pages, &view.sidebar);
            // A secondary press ends the eyedropper's session instead.
            if !held && !shown.picking.is_picking() {
                view.context.open(ui, area, blocked, &tool);
            }
            chosen = context::show(ui, id, view, &mut tool, &style, &mut shown);
        }
        // The pointer, locked during a pan, is the glyph where the pan's cursor is drawn.
        if let Some(grip) = view.grip {
            ui.cursor_glyph(CursorGlyph::Move, grip.cursor, area);
        }
        view.zone = tool;
        chosen
    })
}

/// What the snap operations read of the viewport: the grid it shows (else the move increment),
/// the selection's bounds, the page's corner.
fn around(view: &View, style: &Style, shown: &Shown<'_>) -> Around {
    let increment = shown.session.context().snapping.move_increment;
    Around {
        grid: grid_spacing(&style.dots, view.camera.zoom).unwrap_or(increment),
        bounds: crate::selection::selected_bounds(shown.session.document(), shown.pages)
            .map(|bounds| bounds.min.midpoint(bounds.max)),
        page: shown.page.map_or(Point::ORIGIN, |page| page.min),
    }
}

/// The snap pie and its operations: Shift+S over the canvas opens the pie where the pointer is,
/// held by the key pressed; the operations' own shortcuts run them at once.
fn snap(
    ui: &mut Ui<'_>,
    area: Rect,
    palette: Rect,
    view: &mut View,
    style: &Style,
    shown: &mut Shown<'_>,
) {
    for snap in PIE {
        if ui.triggered(snap.action()) && snap.poll(shown.session) {
            let around = around(view, style, shown);
            snap.run(shown.session, around);
        }
    }
    let blocked = over_canvas(palette, &view.pages, &view.sidebar);
    if ui.triggered(&SNAP_PIE)
        && let Some(pointer) = ui
            .pointer()
            .filter(|point| area.contains(*point) && !blocked.contains(*point))
    {
        let held = ui.input().keys_pressed().find(|key| !key.is_modifier());
        view.pie.open(pointer, held);
    }
}

/// A placement of the 2D cursor under any tool: Shift and the right button over the canvas
/// start it, and the cursor follows the pointer, snapped, until the button is released.
fn place_cursor(
    ui: &mut Ui<'_>,
    area: Rect,
    palette: Rect,
    view: &mut View,
    shown: &mut Shown<'_>,
    to_document: &dyn Fn(Vec2) -> Point,
    snap_view: SnapView,
) {
    let blocked = over_canvas(palette, &view.pages, &view.sidebar);
    if view.placing.is_none()
        && view.modal.is_none()
        && !view.pie.is_open()
        && ui.triggered(&PLACE_CURSOR)
        && ui
            .button_press_position(PointerButton::Secondary)
            .is_some_and(|at| area.contains(at) && !blocked.contains(at))
    {
        view.placing = Some(Placing::new(shown.pages));
    }
    let Some(placing) = &mut view.placing else {
        return;
    };
    if !ui.input().is_button_down(PointerButton::Secondary) {
        view.placing = None;
        return;
    }
    if let Some(pointer) = ui.pointer() {
        let invert = ui.input().modifiers().ctrl();
        placing.follow(
            shown.session,
            to_document(pointer),
            snap_view,
            invert,
            false,
        );
    }
    ui.hold_pointer();
}

/// Draws the selection's marks over the canvas: bounds of groups and instances and lines to
/// parents, dashed; origins as dots, the active object's in its color. The overlays menu hides
/// the lines and the origins.
fn draw_marks(ui: &mut Ui<'_>, area: Rect, view: &View, style: &Style, marks: &[Mark]) {
    let scene = ui.scene();
    for mark in marks {
        let color = if mark.active {
            style.active
        } else {
            style.selected
        };
        let origin = view.to_screen_f32(area, mark.origin);
        if let Some(bounds) = mark.bounds {
            let (min, max) = (
                view.to_screen_f32(area, bounds.min),
                view.to_screen_f32(area, bounds.max),
            );
            let corners = [
                min,
                Vec2::new(max.x, min.y),
                max,
                Vec2::new(min.x, max.y),
                min,
            ];
            for side in corners.windows(2) {
                dashed(scene, side[0], side[1], style.dash, color);
            }
        }
        if let Some(parent) = mark.parent.filter(|_| view.overlays.relations) {
            dashed(
                scene,
                origin,
                view.to_screen_f32(area, parent),
                style.dash,
                color,
            );
        }
        if !view.overlays.origins {
            continue;
        }
        let dot = style.origin_dot;
        scene.push_rect(
            &RectPrimitive::new(Rect::from_center_size(origin, Vec2::splat(dot)), color)
                .with_corner_radius(dot / 2.0)
                .with_border(1.0, style.origin),
        );
    }
}

/// A dashed line from `from` to `to`, dashes and gaps `dash` long, its first dash at `from`.
fn dashed(scene: &mut koebi_render::Scene, from: Vec2, to: Vec2, dash: f32, color: Color) {
    let line = to - from;
    let length = line.length();
    if length <= 0.0 {
        return;
    }
    let along = line / length;
    let mut at = 0.0;
    while at < length {
        let end = (at + dash).min(length);
        scene.push_line(&koebi_render::LinePrimitive::new(
            from + along * at,
            from + along * end,
            1.0,
            color,
        ));
        at += 2.0 * dash;
    }
}

/// Once a transform ended, forgets it, keeping what it did for the redo panel when confirmed
/// with values to adjust.
fn ended(view: &mut View, end: Option<End>, session: &Session) {
    let Some(end) = end else {
        return;
    };
    view.modal = None;
    match end {
        End::Done(done) => view.last = Some((done, session.document().revision())),
        // A new step the panel does not adjust: the last transform's is no longer the last.
        End::Kept => view.last = None,
        End::Cancelled => {}
    }
}

/// The redo panel at the canvas's bottom left, after a transform: its values, which a change
/// does again in place of the transform, until anything else changes the document.
fn redo_panel(ui: &mut Ui<'_>, id: WidgetId, area: Rect, view: &mut View, shown: &mut Shown<'_>) {
    let Some((done, revision)) = view.last else {
        return;
    };
    if revision != shown.session.document().revision() {
        view.last = None;
        return;
    }
    let (row, gap, inset) = (
        ui.styles().button.height,
        ui.styles().property_group.row_gap,
        ui.styles().panel.padding,
    );
    // The values, in the document's unit of length, degrees or factors.
    let lengths = Lengths::of_document(shown.session.document());
    let (mut values, (unit, decimals), count) = match done.change {
        Change::Move(motion) => (
            [lengths.shown(motion.x), lengths.shown(motion.y)],
            (Some(lengths.unit), lengths.decimals),
            2,
        ),
        Change::Rotate(angle) => ([angle.to_degrees(), 0.0], (Some(&DEGREE), 2), 1),
        Change::Scale(factors) => ([factors.x, factors.y], (None, 2), 2),
    };
    let names = if count == 1 {
        [tr("Angle"), ""]
    } else {
        ["X", "Y"]
    };
    let field = |index: usize, value| {
        redo_field(id.with(index as u64), value, names[index], (unit, decimals))
    };
    let title_font = ui.styles().text.label.clone();
    // Wide enough for a value of a few thousand millimeters or degrees, its name and unit.
    let field_font = ui.styles().text.label.clone();
    let width = (ui.text_width("Angle  -00000.00 mm", &field_font) + 2.0 * inset)
        .max(ui.text_width(tr(done.label()), &title_font));
    #[allow(clippy::cast_precision_loss, reason = "one or two rows")]
    let rows = count as f32;
    let height = row * (rows + 1.0) + gap * rows;
    let panel = Rect::from_min_max(
        Vec2::new(area.min.x + inset, area.max.y - 3.0 * inset - height),
        Vec2::new(area.min.x + 3.0 * inset + width, area.max.y - inset),
    );
    let inside = ui.panel(panel, koebi_ui::PanelLevel::Second);
    let title = Rect::from_origin_size(inside.min, Vec2::new(inside.width(), row));
    let color = ui.styles().text.primary;
    ui.label(
        tr(done.label()),
        title,
        &title_font,
        color,
        koebi_ui::Align::Start,
    );
    let mut changed = [false; 2];
    for (index, value) in values.iter_mut().enumerate().take(count) {
        #[allow(clippy::cast_precision_loss, reason = "two rows")]
        let y = title.max.y + gap + (row + gap) * index as f32;
        let rect =
            Rect::from_origin_size(Vec2::new(inside.min.x, y), Vec2::new(inside.width(), row));
        changed[index] = field(index, value).show(ui, rect).changed;
    }
    if !changed.contains(&true) {
        return;
    }
    let change = match done.change {
        // An axis not edited keeps its length exactly.
        Change::Move(motion) => Change::Move(Vector::new(
            if changed[0] {
                lengths.stored(values[0])
            } else {
                motion.x
            },
            if changed[1] {
                lengths.stored(values[1])
            } else {
                motion.y
            },
        )),
        Change::Rotate(_) => Change::Rotate(values[0].to_radians()),
        Change::Scale(_) => Change::Scale(Vector::new(values[0], values[1])),
    };
    let owner = tools::owner(shown.editor);
    let (label, bounds) = (done.label(), done.bounds);
    if transform::redo(shown.session, owner, label, bounds, done.added, change) {
        view.last = Some((Done { change, ..done }, shown.session.document().revision()));
    }
}

/// A field of the redo panel: `value`, named `name`, in `unit` with `decimals`.
fn redo_field<'a>(
    id: WidgetId,
    value: &'a mut f64,
    name: &'a str,
    (unit, decimals): (Option<&'a koebi_core::expr::Unit>, usize),
) -> NumberField<'a, f64> {
    let field = NumberField::new(id, value).decimals(decimals).label(name);
    match unit {
        Some(unit) => field.unit(unit),
        None => field,
    }
}

/// The spacing of the grid's dots shown at `zoom`, in world units: the finer level's once it
/// shows more than half.
fn grid_spacing(dots: &DotGrid, zoom: f64) -> Option<f64> {
    dots.levels(zoom).map(|levels| {
        if levels.fine > 0.5 {
            levels.spacing / f64::from(dots.subdivisions)
        } else {
            levels.spacing
        }
    })
}

/// Starts G, R or S when its key comes with the pointer over the canvas, or E, Shift+D or Alt+D,
/// which add what they move: a transform owned by this viewport, of the selection, or in Line
/// Mark mode of the selected marks `lines` show. `maps` go from the area to the document and
/// back.
fn start_transform(
    ui: &mut Ui<'_>,
    area: Rect,
    blocked: Blocked<'_>,
    lines: &Lines,
    shown: &mut Shown<'_>,
    maps: Maps<'_>,
) -> Option<Transform> {
    let marks = modal::MARK_KINDS
        .into_iter()
        .find_map(|(action, kind)| ui.triggered(action).then_some(kind));
    if let Some(kind) = marks {
        let at = free_pointer(ui, area, blocked)?;
        let owner = tools::owner(shown.editor);
        return MarkModal::begin(kind, shown.session, owner, at, lines, maps.to_screen)
            .map(|modal| Transform::Marks(Box::new(modal)));
    }
    let start = modal::STARTS
        .iter()
        .find_map(|(action, start)| ui.triggered(action).then_some(*start))?;
    let at = free_pointer(ui, area, blocked)?;
    let owner = tools::owner(shown.editor);
    let bounds = crate::selection::selected_bounds(shown.session.document(), shown.pages)
        .map(|bounds| bounds.min.midpoint(bounds.max));
    let (session, to_document) = (&mut *shown.session, maps.to_document);
    Modal::begin(start, session, owner, at, bounds, to_document, shown.pages)
        .map(|modal| Transform::Selection(Box::new(modal)))
}

/// The pointer, when it is over the canvas `area`, free, and on nothing `blocked`.
fn free_pointer(ui: &Ui<'_>, area: Rect, blocked: Blocked<'_>) -> Option<Vec2> {
    ui.pointer()
        .filter(|at| area.contains(*at) && !blocked.contains(*at) && ui.pointer_is_free())
}

/// Shift+Tab: Line Mark mode, where every stroked line shows its marks; Object mode from Line
/// Mark mode. Refused, the mode staying, while a gesture is in progress.
fn toggle_line_mark_mode(session: &mut Session) {
    let mode = match session.mode() {
        Mode::LineMark => Mode::Object,
        Mode::Object | Mode::Edit => Mode::LineMark,
    };
    if session.set_mode(mode).is_err() {
        koebi_core::debug!("the mode waits for a gesture to end");
    }
}

/// Tab: Edit mode when a selected path can be edited, Object mode from Edit mode. Refused, the
/// mode staying, while a gesture is in progress.
fn toggle_edit_mode(session: &mut Session) {
    let mode = match session.mode() {
        Mode::Edit => Mode::Object,
        Mode::Object | Mode::LineMark
            if koebi_doc::ops::edited_paths(session.document())
                .next()
                .is_some() =>
        {
            Mode::Edit
        }
        Mode::Object | Mode::LineMark => return,
    };
    if session.set_mode(mode).is_err() {
        koebi_core::debug!("the mode waits for a gesture to end");
    }
}

/// Lets the tool in use answer the canvas's input, or draw over it once it is drawn.
#[allow(
    clippy::too_many_arguments,
    reason = "the viewport's parts a tool works with, borrowed apart"
)]
fn use_tool(
    ui: &mut Ui<'_>,
    current: &'static dyn Tool,
    area: Rect,
    palette: Rect,
    view: &mut View,
    style: &Style,
    shown: &mut Shown<'_>,
    drawing: bool,
) {
    let scale = ui.scale_factor();
    let Some((_, snapped)) = view.canvas(area, scale) else {
        return;
    };
    // The target's pixels start at the snapped area's corner.
    let pixel_at = |point: Vec2| {
        [
            f64::from((point.x - snapped.min.x) * scale),
            f64::from((point.y - snapped.min.y) * scale),
        ]
    };
    let camera = view.camera;
    let to_document = move |point: Vec2| camera.document(area, point);
    let to_screen = move |point: Point| camera.screen(area, point);
    let mut canvas = CanvasInput {
        editor: shown.editor,
        area,
        blocked: over_canvas(palette, &view.pages, &view.sidebar),
        pixel_at: &pixel_at,
        to_document: &to_document,
        to_screen: &to_screen,
        style: ToolStyle {
            reach: f64::from(style.reach * scale),
            box_fill: style.box_fill,
            box_border: style.box_border,
            snap: style.modal.snap(),
            pen: style.pen,
            anchors: style.anchors,
            line_marks: style.line_marks,
        },
        pages: shown.pages,
        snap: SnapView {
            reach: f64::from(style.snap_reach) / camera.zoom,
            grid: grid_spacing(&style.dots, camera.zoom),
        },
        views: shown.views,
        session: shown.session,
        elements: &view.elements,
        lines: &view.lines,
        memory: &mut view.tools,
    };
    if drawing {
        current.draw(ui, &canvas);
    } else {
        tools::settle(current, canvas.memory, canvas.session, canvas.editor);
        current.canvas(ui, &mut canvas);
    }
}

/// The zoom factor of one trigger of Zoom In (`inward`) or Zoom Out.
fn zoom_factor(amount: Amount, step: f64, inward: bool) -> f64 {
    let notches = match amount {
        // A pinch zooms by its own scale, whichever way.
        Amount::Scale(scale) => return f64::from(scale),
        Amount::Once => 1.0,
        Amount::Notches(notches) => f64::from(notches),
    };
    step.powf(if inward { notches } else { -notches })
}

/// The logical pixels one trigger of a pan moves.
fn pan_length(amount: Amount, step: f64) -> f64 {
    match amount {
        Amount::Notches(notches) => f64::from(notches) * step,
        Amount::Once | Amount::Scale(_) => step,
    }
}

/// The canvas's navigation and view actions. `framed` holds the active page and the bounds of
/// all pages, in document units: what Reset View and Fit Document show.
fn handle_input(
    ui: &mut Ui<'_>,
    rect: Rect,
    area: Rect,
    view: &mut View,
    style: &Style,
    framed: (Option<koebi_geom::Rect>, Option<koebi_geom::Rect>),
) {
    let (page, all) = framed;
    let input = ui.input();
    let pointer = ui.pointer();
    let now = input.time();
    // A drag holds the canvas while a button or the key that started it stays down.
    if let Some(grip) = view.grip {
        let held = BUTTONS
            .iter()
            .zip(grip.buttons)
            .any(|(button, down)| down && input.is_button_down(*button))
            || grip
                .key
                .is_some_and(|key| input.keys_held().any(|held| held == key));
        if held {
            let mut cursor = grip.cursor;
            let motion = ui.wrap_pointer(&mut cursor, area);
            view.pan(-wide(motion));
            view.grip = Some(Grip { cursor, ..grip });
            ui.hold_pointer();
        } else {
            view.grip = None;
        }
    }
    // What the sidebar covers is not the canvas's.
    let covered = view.sidebar.covered();
    // Two fingers or more on the canvas: it follows their middle and their spread.
    if ui.input().touch_count() >= 2
        && let Some(middle) = ui
            .touch_middle()
            .filter(|middle| area.contains(*middle) && !covered.contains(*middle))
    {
        let moved = ui.touch_moved();
        let spread = f64::from(ui.input().touch_spread());
        if moved != Vec2::ZERO || (spread - 1.0).abs() > f64::EPSILON {
            view.motion = None;
            view.pan(-wide(moved));
            view.zoom_at(area, middle, spread);
        }
    }
    // During another action, or over the sidebar, these gestures are not the canvas's.
    let Some(point) = pointer
        .filter(|point| ui.pointer_is_free() && area.contains(*point) && !covered.contains(*point))
    else {
        return;
    };
    if view.grip.is_none() && ui.triggered(&PAN) {
        view.motion = None;
        let buttons = BUTTONS.map(|button| input.is_button_down(button));
        view.grip = Some(Grip {
            cursor: VirtualCursor::new(point),
            buttons,
            // A key starts the drag only when no button is down.
            key: if buttons.contains(&true) {
                None
            } else {
                input.keys_held().last()
            },
        });
        ui.hold_pointer();
    }
    for (action, inward) in [(&ZOOM_IN, true), (&ZOOM_OUT, false)] {
        for amount in ui.amounts(action) {
            view.motion = None;
            // From a key, on the middle of the view; from the wheel or a pinch, the pointer.
            let anchor = if amount == Amount::Once {
                area.center()
            } else {
                point
            };
            view.zoom_at(area, anchor, zoom_factor(amount, style.zoom_step, inward));
        }
    }
    for (action, direction) in [
        (&PAN_LEFT, Vector::new(-1.0, 0.0)),
        (&PAN_RIGHT, Vector::new(1.0, 0.0)),
        (&PAN_UP, Vector::new(0.0, -1.0)),
        (&PAN_DOWN, Vector::new(0.0, 1.0)),
    ] {
        for amount in ui.amounts(action) {
            view.motion = None;
            view.pan(direction * pan_length(amount, style.pan_step));
        }
    }
    if !rect.contains(point) {
        return;
    }
    if (ui.triggered(&FIT_DOCUMENT) || ui.triggered(&FRAME_SELECTED))
        // Without a selection yet, Frame Selected frames the document.
        && let Some(camera) = all.and_then(|all| View::fitted_pages(area, all, style.pages.room()))
    {
        view.move_to(camera, now);
    }
    if ui.triggered(&RESET_VIEW)
        && let Some(page) = page
    {
        let camera = Camera {
            center: page.center(),
            zoom: ACTUAL,
        };
        view.move_to(camera, now);
    }
    if ui.triggered(&ACTUAL_SIZE) {
        view.motion = None;
        view.zoom_at(area, area.center(), ACTUAL / view.camera.zoom);
    }
    if ui.triggered(&TOGGLE_RULERS) {
        let shown = view.rulers.iter().any(|on| *on);
        view.rulers = [!shown, !shown, false, false];
    }
    if ui.triggered(&TOGGLE_GRID) {
        view.overlays.grid = !view.overlays.grid;
    }
}

fn draw_canvas(ui: &mut Ui<'_>, area: Rect, view: &View, style: &Style, shown: &mut Shown<'_>) {
    let scale = ui.scale_factor();
    let scene = ui.scene();
    scene.push_rect(&RectPrimitive::new(area, style.canvas));
    // The grid: dots every power of its subdivisions, the finer level fading in as it nears
    // the smallest space (ADR 0029).
    if view.overlays.grid
        && let Some(dots) =
            style
                .dots
                .fill(area, view.to_screen(area, Point::ORIGIN), view.camera.zoom)
    {
        scene.push_fill(&dots);
    }
    // The document, drawn by the window's GPU into an image of the area's pixels.
    if let Some((camera, snapped)) = view.canvas(area, scale)
        && let Some(image) = shown.views.show(shown.editor, camera)
    {
        scene.push_image(&ImagePrimitive::new(image, snapped));
    }
    // The pages' frames, and a mark at the origin.
    let active = pages::active(&*shown);
    pages::draw_frames(ui, area, view.camera, &style.pages, shown.pages, active);
    let origin = view.to_screen_f32(area, Point::ORIGIN);
    ui.scene().push_rect(
        &RectPrimitive::new(
            Rect::from_center_size(origin, Vec2::splat(9.0)),
            Color::TRANSPARENT,
        )
        .with_corner_radius(4.5)
        .with_border(1.5, style.origin),
    );
}

/// The bounds of all `pages`, in document units: what Fit Document shows.
fn all_pages(pages: &[std::sync::Arc<koebi_doc::eval::Program>]) -> Option<koebi_geom::Rect> {
    pages
        .iter()
        .map(|page| page.bounds())
        .reduce(koebi_geom::Rect::union)
}

#[cfg(test)]
mod tests;
