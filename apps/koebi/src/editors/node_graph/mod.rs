//! The Node Graph: the document's graph itself (ADR 0028), its nodes and the links between
//! them, on a canvas that pans and zooms ([`super::navigation`]) over a grid of dots, drawn in
//! a zoomable space (ADR 0030).
//!
//! - **Nodes** ([`node`]): a header with the node's name tinted by its family, and a row per
//!   socket, each socket in its type's color; far out, labels too small to read are left out.
//! - **Links** ([`links`]): curves under the nodes; an invalid link, kept in the document, in
//!   the error color, with a tooltip saying why when the pointer rests on it beside the nodes.
//! - **Layout** ([`layout`]): a node no one placed lies left of what it feeds, in columns by
//!   its depth from what nothing reads. The nodes are measured again only when the document,
//!   its structure, the nodes' names, the language, the fonts or the style change, and laid out
//!   again when their places change too.
//! - **Navigation**, each an action of the `node-graph` context: the middle button drags the
//!   canvas; the wheel and a pinch zoom around the pointer; Ctrl and Shift with the wheel, a
//!   sideways wheel and Ctrl with the keypad's arrows pan; Home frames every node, eased. An
//!   editor frames every node when it first shows a document.
//!
//! Showing the graph never edits the document: each editor keeps its camera and its layout.

use koebi_core::input::{Key, ModifierKey, MouseButton};
use koebi_core::{Rect, Space, Vec2};
use koebi_design::DesignSystem;
use koebi_doc::{LinkId, Session};
use koebi_geom::Point;
use koebi_i18n::n_;
use koebi_input::{
    ActionDef, ActionGroup, ActionKind, ButtonTrigger, Context, Hint, PinchDirection, Shortcut,
    Trigger, WheelDirection,
};
use koebi_render::RectPrimitive;
use koebi_ui::{CursorGlyph, Ui, WidgetId};

use super::navigation::{Actions, Camera, Navigation, Steps, ZoomRange};
use node::Shapes;
use style::Style;

mod keys;
mod layout;
mod links;
mod node;
mod style;
#[cfg(test)]
mod tests;

/// The Node Graph: its keys apply where the pointer is over one.
pub(crate) const NODE_GRAPH: Context = Context::new("node-graph");

/// The wheel turned `direction`, without a modifier.
const fn wheel(direction: WheelDirection) -> Shortcut {
    Shortcut::new(Trigger::Wheel(direction))
}

/// Frames every node.
pub(crate) static FRAME_ALL: ActionDef = ActionDef {
    id: "node-graph.frame-all",
    label: n_!("Frame all"),
    description: n_!("Zooms and pans so that every node shows."),
    context: NODE_GRAPH,
    defaults: &[Shortcut::key(Key::Home)],
    repeats: false,
    when: None,
    hint: Some(Hint::new(ActionKind::View, 7)),
};

/// Zooms in: on the middle of the view from a key, around the pointer from the wheel or a
/// pinch.
pub(crate) static ZOOM_IN: ActionDef = ActionDef {
    id: "node-graph.zoom-in",
    label: n_!("Zoom in"),
    description: n_!("Zooms in by one step, around the pointer from the wheel or a pinch."),
    context: NODE_GRAPH,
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
    id: "node-graph.zoom-out",
    label: n_!("Zoom out"),
    description: n_!("Zooms out by one step, around the pointer from the wheel or a pinch."),
    context: NODE_GRAPH,
    defaults: &[
        Shortcut::key(Key::KeypadMinus),
        wheel(WheelDirection::Down),
        Shortcut::new(Trigger::Pinch(PinchDirection::Out)),
    ],
    repeats: true,
    when: None,
    hint: Some(Hint::new(ActionKind::View, 6)),
};

/// Drags the canvas while the button or key that started it stays down.
pub(crate) static PAN: ActionDef = ActionDef {
    id: "node-graph.pan",
    label: n_!("Pan"),
    description: n_!("Drags the canvas with the pointer while the button stays down."),
    context: NODE_GRAPH,
    defaults: &[Shortcut::button(MouseButton::Middle, ButtonTrigger::Press)],
    repeats: false,
    when: None,
    hint: Some(Hint::new(ActionKind::View, 7)),
};

/// Moves the view left.
pub(crate) static PAN_LEFT: ActionDef = ActionDef {
    id: "node-graph.pan-left",
    label: n_!("Pan left"),
    description: n_!("Moves the view to the left."),
    context: NODE_GRAPH,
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
    id: "node-graph.pan-right",
    label: n_!("Pan right"),
    description: n_!("Moves the view to the right."),
    context: NODE_GRAPH,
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
    id: "node-graph.pan-up",
    label: n_!("Pan up"),
    description: n_!("Moves the view up."),
    context: NODE_GRAPH,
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
    id: "node-graph.pan-down",
    label: n_!("Pan down"),
    description: n_!("Moves the view down."),
    context: NODE_GRAPH,
    defaults: &[
        wheel(WheelDirection::Down).with(ModifierKey::Shift),
        Shortcut::key(Key::Keypad2).with(ModifierKey::Ctrl),
    ],
    repeats: true,
    when: None,
    hint: Some(Hint::new(ActionKind::View, 3)),
};

/// The Node Graph's actions, for the keymap.
pub(crate) static ACTIONS: ActionGroup = ActionGroup {
    name: n_!("Node Graph"),
    actions: &[
        &FRAME_ALL, &ZOOM_IN, &ZOOM_OUT, &PAN, &PAN_LEFT, &PAN_RIGHT, &PAN_UP, &PAN_DOWN,
    ],
};

/// The canvas's navigation, through the Node Graph's actions.
static NAVIGATION: Actions = Actions {
    pan: &PAN,
    zoom_in: &ZOOM_IN,
    zoom_out: &ZOOM_OUT,
    pan_left: &PAN_LEFT,
    pan_right: &PAN_RIGHT,
    pan_up: &PAN_UP,
    pan_down: &PAN_DOWN,
};

/// From a twentieth, where a node is a few pixels wide, to four times the nodes' size.
const ZOOM_RANGE: ZoomRange = (0.05, 4.0);

/// What a Node Graph shows: its camera, what moves it, and the nodes laid out.
#[derive(Clone, Debug)]
pub(crate) struct View {
    camera: Camera,
    navigation: Navigation,
    /// Whether it framed every node of the document it shows: done on its first frame.
    is_framed: bool,
    /// The document it shows: another one is framed anew.
    generation: u64,
    shapes: Shapes,
    /// Why the invalid link the pointer rests on is invalid.
    tip: Option<Tip>,
}

/// Why an invalid link is invalid, as its tooltip says.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Tip {
    link: LinkId,
    /// The language it is said in: another one says it again.
    language: &'static str,
    reason: String,
}

impl Default for View {
    fn default() -> Self {
        Self {
            camera: Camera {
                center: Point::ORIGIN,
                zoom: 1.0,
            },
            navigation: Navigation::default(),
            is_framed: false,
            generation: 0,
            shapes: Shapes::default(),
            tip: None,
        }
    }
}

/// What a Node Graph shows of the application.
pub(crate) struct Shown<'a> {
    /// The open document.
    pub(crate) session: &'a Session,
    /// The open document's generation: another document is framed anew.
    pub(crate) generation: u64,
}

/// Shows the Node Graph of `shown` in `rect`.
pub(crate) fn show(
    ui: &mut Ui<'_>,
    id: WidgetId,
    rect: Rect,
    design: &DesignSystem,
    view: &mut View,
    shown: &Shown<'_>,
) {
    let style = Style::resolve(design);
    // Another document: framed anew, and what was said of the last one's links forgotten.
    if view.generation != shown.generation {
        view.generation = shown.generation;
        view.is_framed = false;
        view.navigation.stop();
        view.tip = None;
    }
    let document = shown.session.document();
    view.shapes.update(ui, document, shown.generation, &style);
    if !view.is_framed
        && let Some(camera) = framing(rect, &view.shapes)
    {
        view.camera = camera;
        view.is_framed = true;
    }
    let now = ui.input().time();
    if view.navigation.advance(
        &mut view.camera,
        now,
        style.frame_duration,
        &style.frame_easing,
    ) {
        ui.request_redraw_at(now);
    }
    ui.zone(rect, NODE_GRAPH, |ui| {
        let steps = Steps {
            zoom: style.zoom_step,
            pan: style.pan_step,
            range: ZOOM_RANGE,
        };
        let canvas = (rect, |_| false);
        let free = view
            .navigation
            .navigate(ui, &mut view.camera, canvas, &NAVIGATION, steps);
        if free.is_some()
            && ui.triggered(&FRAME_ALL)
            && let Some(camera) = framing(rect, &view.shapes)
        {
            view.navigation.move_to(view.camera, camera, now);
        }
        ui.clipped(rect, |ui| draw(ui, id, rect, view, &style, shown));
        // The pointer, locked during a pan, is the glyph where the pan's cursor is drawn.
        if let Some(cursor) = view.navigation.grip() {
            ui.cursor_glyph(CursorGlyph::Move, cursor, rect);
        }
    });
}

/// The camera showing every node in `rect`; `None` without nodes.
fn framing(rect: Rect, shapes: &Shapes) -> Option<Camera> {
    let bounds = shapes.bounds()?;
    let wide = |point: Vec2| Point::new(f64::from(point.x), f64::from(point.y));
    let bounds = koebi_geom::Rect::new(wide(bounds.min), wide(bounds.max));
    // A single small node is not blown up: at most the nodes' size.
    Camera::fitted(rect, bounds, (ZOOM_RANGE.0, 1.0))
}

/// The canvas, its dots, and over them the links and the nodes in the graph's space.
fn draw(
    ui: &mut Ui<'_>,
    id: WidgetId,
    rect: Rect,
    view: &mut View,
    style: &Style,
    shown: &Shown<'_>,
) {
    let camera = view.camera;
    let scene = ui.scene();
    scene.push_rect(&RectPrimitive::new(rect, style.canvas));
    if let Some(dots) = style
        .dots
        .fill(rect, camera.screen_wide(rect, Point::ORIGIN), camera.zoom)
    {
        scene.push_fill(&dots);
    }
    #[allow(clippy::cast_possible_truncation, reason = "a zoom within its range")]
    let space = Space::new(camera.zoom as f32, camera.screen(rect, Point::ORIGIN));
    let graph = shown.session.document().graph();
    ui.space(space, |ui| {
        let hovered = links::draw(ui, graph, &view.shapes, style);
        view.shapes.draw(ui, graph, style);
        // The pointer resting on an invalid link, not on a node over it: why, in a tooltip, said
        // again only when it rests on another link or the language changed.
        let Some(pointer) = ui.pointer() else {
            return;
        };
        let Some(link) = hovered.filter(|_| !view.shapes.covers(pointer)) else {
            return;
        };
        let language = koebi_i18n::language().code();
        if view
            .tip
            .as_ref()
            .is_none_or(|tip| tip.link != link || tip.language != language)
        {
            view.tip = links::reason(graph, link).map(|reason| Tip {
                link,
                language,
                reason,
            });
        }
        if let Some(tip) = &view.tip {
            let link_id = id.with(link.0);
            let around =
                Rect::from_center_size(pointer, Vec2::splat(style.socket_size / ui.scale()));
            ui.interact(link_id, around);
            ui.tooltip(link_id, &tip.reason, around);
        }
    });
}
