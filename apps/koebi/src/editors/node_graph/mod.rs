//! The Node Graph: the document's graph itself (ADR 0028), its nodes and the links between
//! them, on a canvas that pans and zooms ([`super::navigation`]) over a grid of dots, drawn in
//! a zoomable space (ADR 0030).
//!
//! - **Nodes** ([`node`]): a header with the node's name tinted by its family, and a row per
//!   socket ([`rows`]), each socket in its type's color; an input no link enters shows its value
//!   in a field ([`fields`]) that edits it, as the Properties editor's do. Far out, labels and
//!   fields too small to read are left out; farther, each node is a block of its header's tint.
//! - **Unused sockets**, those no link uses and no field shows, are left out unless the node
//!   shows them, as Ctrl+H sets for the selected nodes in the document (ADR 0035), or the bar's
//!   switch, or its action, shows every node's: each editor keeps its own switch.
//! - **Links** ([`links`]): curves under the nodes; an invalid link, kept in the document, in
//!   the error color, with a tooltip saying why when the pointer rests on it beside the nodes.
//! - **Layout** ([`layout`]): a node no one placed lies left of what it feeds, in columns by
//!   its depth from what nothing reads. The nodes are measured again only when the document,
//!   its structure, the nodes' names, its unit, the unused sockets shown (by the switch or a
//!   node), the language, the fonts or the style change, and laid out again when their places
//!   change too.
//! - **Selecting and moving** ([`select`], [`moving`]): clicks, Shift+clicks and boxes select
//!   nodes, an object's node its object too, and A, Alt+A and Ctrl+I every node, none or the
//!   others (operations); a drag from a node or G moves the selected nodes, one undo step.
//!   The selection is the session's: every Node Graph shows it, selected nodes over the
//!   others, the active one on top.
//! - **Linking** ([`linking`]): a drag from a socket draws a link, dropped on a socket of the
//!   other side to link them; from a linked input's end, it moves that link to another input,
//!   or removes it dropped on nothing. Each drop is one undo step. Ctrl with the right button
//!   dragged draws a line that cuts the links it crosses ([`cutting`]).
//! - **Adding** ([`adding`]): Shift+A opens the Add menu where the pointer is, every kind of
//!   node by section or found by its name; the node chosen follows the pointer until a click
//!   puts it down, one undo step.
//! - **The context menu** ([`context`]): the right button opens the Node menu while nodes are
//!   selected, the Node Graph menu while none is (the Add menu's sections among its items),
//!   and the Link menu on a link.
//! - **Navigation**, each an action of the `node-graph` context: the middle button drags the
//!   canvas; the wheel and a pinch zoom around the pointer; Ctrl and Shift with the wheel, a
//!   sideways wheel and Ctrl with the keypad's arrows pan; Home frames every node, eased. An
//!   editor frames every node when it first shows a document.
//!
//! Showing the graph edits the document only as the user moves its nodes, links them, cuts
//! their links, deletes or mutes them or shows their unused sockets (X, M and Ctrl+H,
//! operations: [`crate::operations::node_graph`]) or edits their fields: each editor keeps its
//! camera and its layout. A muted node shows its header untinted, its text dimmed and what it
//! passes through drawn across it.

use koebi_core::input::{Key, ModifierKey, MouseButton};
use koebi_core::{Rect, Space, Vec2};
use koebi_design::DesignSystem;
use koebi_doc::session::Owner;
use koebi_doc::{LinkId, Session};
use koebi_geom::Point;
use koebi_i18n::{n_, tr};
use koebi_input::{
    ActionDef, ActionGroup, ActionKind, ButtonTrigger, Context, Hint, PinchDirection, Shortcut,
    Trigger, WheelDirection,
};
use koebi_render::RectPrimitive;
use koebi_ui::{BarLayout, Button, CursorGlyph, Ui, WidgetId};
use koebi_workspace::EditorId;

use super::lengths::Lengths;
use super::navigation::{Actions, Camera, Navigation, Steps, ZoomRange};
use node::Shapes;
use style::Style;

mod adding;
mod context;
mod cutting;
mod fields;
mod keys;
mod layout;
mod linking;
mod links;
mod moving;
mod node;
mod rows;
mod select;
mod style;
#[cfg(test)]
pub(crate) mod tests;

pub(crate) use select::{is_object, objects_of};

/// The Node Graph: its keys apply where the pointer is over one.
pub(crate) const NODE_GRAPH: Context = Context::new("node-graph");

/// The wheel turned `direction`, without a modifier.
const fn wheel(direction: WheelDirection) -> Shortcut {
    Shortcut::new(Trigger::Wheel(direction))
}

/// Frames every node.
pub(crate) static FRAME_ALL: ActionDef = ActionDef {
    id: "node-graph.frame-all",
    label: n_!("Frame All"),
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

/// Shows every node's unused sockets in the editor, or hides them again, without editing the
/// document.
pub(crate) static TOGGLE_UNUSED: ActionDef = ActionDef {
    id: "node-graph.toggle-unused-sockets",
    label: n_!("Toggle All Unused Sockets"),
    description: n_!(
        "Shows every node's sockets no link uses and no field shows in this editor, or hides them \
        again, without changing the document."
    ),
    context: NODE_GRAPH,
    defaults: &[],
    repeats: false,
    when: None,
    hint: Some(Hint::new(ActionKind::View, 4)),
};

/// The Node Graph's actions, for the keymap.
pub(crate) static ACTIONS: ActionGroup = ActionGroup {
    name: n_!("Node Graph"),
    actions: &[
        &FRAME_ALL,
        &ZOOM_IN,
        &ZOOM_OUT,
        &PAN,
        &PAN_LEFT,
        &PAN_RIGHT,
        &PAN_UP,
        &PAN_DOWN,
        &TOGGLE_UNUSED,
        &select::CLICK,
        &select::EXTEND,
        &select::DRAG,
        &select::DRAG_EXTEND,
        &moving::MOVE,
        &adding::ADD,
        &cutting::CUT,
        &crate::operations::node_graph::DELETE,
        &crate::operations::node_graph::MUTE,
        &crate::operations::node_graph::SHOW_UNUSED,
        &crate::operations::node_graph::SELECT_ALL,
        &crate::operations::node_graph::DESELECT_ALL,
        &crate::operations::node_graph::SELECT_INVERT,
        &context::CONTEXT_MENU,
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

/// Under an editor's id: its nodes', and their fields' under them.
const NODES: u64 = 1;
/// Under an editor's id: its links', for their tooltips.
const LINKS: u64 = 2;
/// Under an editor's id: its bar's switch showing the unused sockets.
const UNUSED_BUTTON: u64 = 3;
/// Under an editor's id: its context menu.
const CONTEXT: u64 = 4;
/// Under an editor's id: its Add menu.
const ADDING: u64 = 5;

/// The owner of the gestures and selections a Node Graph makes: they wait while another
/// editor's gesture is in progress.
pub(crate) fn owner(editor: EditorId) -> Owner {
    Owner((6 << 32) | u64::from(editor.get()))
}

/// The owner of the gestures a Node Graph's fields make (a number field dragged, a picker's
/// changes), apart from its moves': each waits for the other.
pub(crate) fn fields_owner(editor: EditorId) -> Owner {
    Owner((7 << 32) | u64::from(editor.get()))
}

/// From a hundredth, where a node is a block a pixel or two high and a graph of hundreds of nodes
/// in tall columns is framed whole, to four times the nodes' size.
const ZOOM_RANGE: ZoomRange = (0.01, 4.0);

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
    /// Whether it shows the sockets no link uses and no field shows.
    is_showing_unused: bool,
    /// What its nodes' fields keep between frames.
    fields: fields::States,
    /// What selecting and moving nodes keep between frames.
    selecting: select::Selecting,
    /// What cutting links keeps between frames.
    cutting: cutting::Cutting,
    /// Its context menu.
    context: context::ContextMenu,
    /// Its Add menu.
    adding: adding::AddMenu,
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
            is_showing_unused: false,
            fields: fields::States::default(),
            selecting: select::Selecting::default(),
            cutting: cutting::Cutting::default(),
            context: context::ContextMenu::default(),
            adding: adding::AddMenu::default(),
            tip: None,
        }
    }
}

/// What a Node Graph shows of the application, and edits.
pub(crate) struct Shown<'a> {
    /// The editor: whose selections and moves they are.
    pub(crate) editor: EditorId,
    /// The open document, its selection and its gestures.
    pub(crate) session: &'a mut Session,
    /// The open document's generation: another document is framed anew.
    pub(crate) generation: u64,
    /// The window, which keeps the context menu inside it.
    pub(crate) window: Rect,
}

/// Shows the Node Graph of `shown` in `rect`. Returns the operation its context menu chose,
/// which runs as its key's would.
pub(crate) fn show(
    ui: &mut Ui<'_>,
    id: WidgetId,
    rect: Rect,
    design: &DesignSystem,
    view: &mut View,
    shown: Shown<'_>,
) -> Option<&'static str> {
    let Shown {
        editor,
        session,
        generation,
        window,
    } = shown;
    let owner = owner(editor);
    let style = Style::resolve(design);
    // Another document: framed anew, what was said of the last one's links forgotten, and what
    // was selecting or moving its nodes or open in their fields ended.
    if view.generation != generation {
        view.generation = generation;
        view.is_framed = false;
        view.navigation.stop();
        view.selecting.stop(session, owner);
        view.cutting.stop();
        view.fields.stop();
        view.context.stop();
        view.adding.stop();
        view.tip = None;
    }
    view.shapes.update(
        ui,
        (session.document(), generation),
        view.is_showing_unused,
        &style,
    );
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
    let mut chosen = None;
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
        // A drag of its own holds the pointer: it goes on all the same.
        if free.is_some() || view.selecting.is_dragging() {
            select::update(ui, view, (session, owner), (rect, &style));
        }
        if free.is_some() || view.cutting.is_cutting() {
            cutting::update(ui, view, session, rect);
        }
        let is_free = free.is_some() && !view.selecting.is_dragging() && !view.cutting.is_cutting();
        if is_free
            && ui.triggered(&FRAME_ALL)
            && let Some(camera) = framing(rect, &view.shapes)
        {
            view.navigation.move_to(view.camera, camera, now);
        }
        // Moved, shown or hidden this frame: the nodes laid out or measured again before they
        // are drawn.
        if is_free && ui.triggered(&TOGGLE_UNUSED) {
            view.is_showing_unused = !view.is_showing_unused;
        }
        view.shapes.update(
            ui,
            (session.document(), generation),
            view.is_showing_unused,
            &style,
        );
        // The fields answer while the nodes are drawn, which only reads the document; what they
        // answered is applied once they are.
        let fields = fields_owner(editor);
        view.fields.begin(session, (fields, owner));
        ui.clipped(rect, |ui| draw(ui, id, rect, view, &style, session));
        view.fields.apply(session, fields);
        context::open(ui, view, rect, &style);
        chosen = context::show(
            ui,
            id.with(CONTEXT),
            (view, rect, &style),
            (session, owner, window),
        );
        adding::open(ui, view, rect);
        adding::show(
            ui,
            id.with(ADDING),
            (view, rect, &style),
            (session, owner, window),
        );
        // The pointer, locked during a pan or wrapped during a move, is the glyph where their
        // cursor is drawn.
        if let Some(cursor) = view.navigation.grip().or(view.selecting.move_cursor()) {
            ui.cursor_glyph(CursorGlyph::Move, cursor, rect);
        }
    });
    chosen
}

/// The Node Graph's bar: at its right, the switch showing the unused sockets.
pub(crate) fn top_bar(ui: &mut Ui<'_>, id: WidgetId, view: &mut View, bar: &mut BarLayout) {
    let id = id.with(UNUSED_BUTTON);
    let rect = bar.right(bar.rect().height());
    let was_showing = view.is_showing_unused;
    Button::new(id)
        .icon(koebi_icons::view::UNUSED_SOCKETS)
        .toggle(&mut view.is_showing_unused)
        .show(ui, rect);
    ui.tooltip(id, tr(context::SHOW_ALL), rect);
    // The graph, drawn before the bar, shows the change on the next frame.
    if view.is_showing_unused != was_showing {
        ui.request_redraw_after(core::time::Duration::ZERO);
    }
}

/// The camera showing every node in `rect`; `None` without nodes.
fn framing(rect: Rect, shapes: &Shapes) -> Option<Camera> {
    let bounds = shapes.bounds()?;
    let wide = |point: Vec2| Point::new(f64::from(point.x), f64::from(point.y));
    let bounds = koebi_geom::Rect::new(wide(bounds.min), wide(bounds.max));
    // A single small node is not blown up: at most the nodes' size.
    Camera::fitted(rect, bounds, (ZOOM_RANGE.0, 1.0))
}

/// The canvas, its dots, over them the links and the nodes of `session`'s document in the
/// graph's space, and the selection box being drawn.
fn draw(
    ui: &mut Ui<'_>,
    id: WidgetId,
    rect: Rect,
    view: &mut View,
    style: &Style,
    session: &Session,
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
    let document = session.document();
    let graph = document.graph();
    // The graph the editor shows. The nodes outside it are skipped as well, whatever holds the
    // input, when no field of theirs can own it: a drag of the editor's own holds it, or no
    // field's menu or picker is open, none holds a gesture and no widget is pressed or edits
    // text (a menu, another editor's operation).
    let corners = (
        select::to_graph(view, rect, rect.min),
        select::to_graph(view, rect, rect.max),
    );
    let seen = Rect::from_min_max(corners.0.min(corners.1), corners.0.max(corners.1));
    let is_own_drag = view.selecting.is_dragging() || view.cutting.is_cutting();
    let is_culling = is_own_drag || !(view.fields.is_holding() || ui.is_widget_holding_input());
    ui.space(space, |ui| {
        let wiring = view.selecting.wiring();
        let detached = wiring.and_then(linking::Wiring::detached);
        let hovered = links::draw(ui, (graph, &view.shapes), style, (detached, seen));
        let fields = (Lengths::of_document(document), &mut view.fields, rect);
        let in_sight = is_culling.then_some(seen);
        let shown = (id.with(NODES), graph, session.selection(), in_sight);
        view.shapes.draw(ui, shown, style, fields);
        // The link being dragged and the line cutting links, over the nodes.
        if let Some(wiring) = view.selecting.wiring() {
            linking::draw(ui, wiring, &view.shapes, style);
        }
        cutting::draw(ui, &view.cutting, style);
        // The pointer resting on an invalid link, not on a node over it nor on a socket, which
        // a press links: why, in a tooltip, said again only when it rests on another link or the
        // language changed.
        let Some(pointer) = ui.pointer() else {
            return;
        };
        let Some(link) = hovered.filter(|_| {
            !view.shapes.covers(pointer)
                && linking::socket_at(ui, view, session, pointer, style).is_none()
        }) else {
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
            let link_id = id.with(LINKS).with(link.0);
            let around =
                Rect::from_center_size(pointer, Vec2::splat(style.socket_size / ui.scale()));
            ui.interact(link_id, around);
            ui.tooltip(link_id, &tip.reason, around);
        }
    });
    if let Some(selection) = view.selecting.selection_box() {
        let edge = RectPrimitive::new(selection, style.box_fill).with_border(1.0, style.box_border);
        ui.scene().push_rect(&edge);
    }
}
