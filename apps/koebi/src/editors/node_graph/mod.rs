//! The Node Graph: the document's graph itself (ADR 0028), its nodes and the links between
//! them, on a canvas that pans and zooms ([`super::navigation`]) over a grid of dots, drawn in
//! a zoomable space (ADR 0030).
//!
//! - **Nodes** ([`node`]): a header with the node's name tinted by its family, and a row per
//!   socket ([`rows`]), each socket in its type's color; an input no link enters shows its value
//!   in a field ([`fields`]) that edits it, as the Properties editor's do. Nodes are drawn whole
//!   at any scale (ADR 0041); where their labels are too small to read, a press on a field
//!   selects or moves its node instead of editing it.
//! - **Unused sockets**, those no link uses and no field shows, show like the others unless
//!   the node hides them, as Ctrl+H sets for the selected nodes in the document (ADR 0040), or
//!   the bar's switch, or its action, hides every node's: each editor keeps its own switch.
//! - **Previews** ([`preview`], ADR 0037): a Preview node shows what enters it, a picture or a
//!   value; a node showing its live preview, as Shift+H sets for the selected nodes in the
//!   document, shows what its first output of a picture gives. Both read it in the scope of the
//!   uses of node groups the editor entered.
//! - **Links** ([`links`]): curves under the nodes; an invalid link, kept in the document, in
//!   the error color, with a tooltip saying why when the pointer rests on it beside the nodes.
//! - **Layout** ([`layout`]): a node no one placed lies left of what it feeds, in columns by
//!   its depth from what nothing reads. The nodes are measured again only when the document,
//!   its structure, the nodes' names, its unit, the unused sockets hidden (by the switch or a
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
//!   node and the document's node groups by section or found by their names; the node chosen
//!   follows the pointer until a click puts it down, one undo step.
//! - **The context menu** ([`context`]): the right button opens the Node menu while nodes are
//!   selected, the Node Graph menu while none is (the Add menu's sections among its items),
//!   and the Link menu on a link.
//! - **Node groups** ([`levels`]): Tab enters the group the active node uses and leaves it, the
//!   bar's breadcrumb names the uses entered, and each level keeps its camera. The editor shows
//!   and edits the graph at its address; the selection shows there when its nodes lie in it.
//! - **Navigation**, each an action of the `node-graph` context: the middle button drags the
//!   canvas; the wheel and a pinch zoom around the pointer; Ctrl and Shift with the wheel, a
//!   sideways wheel and Ctrl with the keypad's arrows pan; Home frames every node, eased. An
//!   editor frames every node when it first shows a document.
//!
//! Showing the graph edits the document only as the user moves its nodes, links them, cuts
//! their links, deletes or mutes them, hides their unused sockets, shows their previews or arranges
//! them (X, M, Ctrl+H, Shift+H and *Arrange*, operations: [`crate::operations::node_graph`]) or
//! edits their fields:
//! each editor keeps its camera and its layout. A muted node shows its header untinted, its
//! text dimmed and what it passes through drawn across it.

use koebi_core::{Rect, Space, Vec2};
use koebi_design::DesignSystem;
use koebi_doc::session::Owner;
use koebi_doc::{GroupId, LinkId, NodeId, Session};
use koebi_geom::Point;
use koebi_i18n::tr;
use koebi_input::Context;
use koebi_render::RectPrimitive;
use koebi_ui::{BarLayout, Button, CursorGlyph, Ui, WidgetId};
use koebi_workspace::EditorId;

use super::lengths::Lengths;
use super::navigation::{Camera, Navigation, Steps, ZoomRange, grid_spacing};
use super::picking::Picking;
use crate::canvas::Previews;
use node::{Pictures, Shapes, pictures};
use style::Style;

mod actions;
mod adding;
mod context;
mod cutting;
mod data_type;
mod fields;
mod keys;
mod layout;
mod levels;
mod linking;
mod links;
mod moving;
mod node;
mod preview;
mod rows;
mod select;
mod style;
#[cfg(test)]
pub(crate) mod tests;

use actions::NAVIGATION;
pub(crate) use actions::{ACTIONS, FRAME_ALL, TOGGLE_UNUSED};
pub(crate) use select::{is_object, objects_of};

/// The Node Graph: its keys apply where the pointer is over one.
pub(crate) const NODE_GRAPH: Context = Context::new("node-graph");

/// Under an editor's id: its nodes', and their fields' under them.
const NODES: u64 = 1;
/// Under an editor's id: its links', for their tooltips.
const LINKS: u64 = 2;
/// Under an editor's id: its bar's switch hiding the unused sockets.
const UNUSED_BUTTON: u64 = 3;
/// Under an editor's id: its context menu.
const CONTEXT: u64 = 4;
/// Under an editor's id: its Add menu.
const ADDING: u64 = 5;
/// Under an editor's id: its breadcrumb's uses, by depth.
const CRUMBS: u64 = 6;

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

/// From a hundredth, where a node is a pixel or two high and a graph of hundreds of nodes in tall
/// columns is framed whole, to four times the nodes' size.
const ZOOM_RANGE: ZoomRange = (0.01, 4.0);

/// What a Node Graph shows: its camera, what moves it, and the nodes laid out.
#[derive(Clone, Debug)]
pub(crate) struct View {
    camera: Camera,
    navigation: Navigation,
    /// Whether it framed every node of the graph it shows: done on the first frame it shows a
    /// document, and the first time it enters a group.
    is_framed: bool,
    /// The document it shows: another one is framed anew.
    generation: u64,
    shapes: Shapes,
    /// Its nodes' pictures, drawn again where they are too small to edit (ADR 0041).
    pictures: Pictures,
    /// Whether it hides every node's sockets no link uses and no field shows, for a look.
    is_hiding_unused: bool,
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
    /// The uses of node groups it entered from the document's graph, innermost last.
    trail: Vec<levels::Level>,
    /// Their nodes, in order: the scope its nodes' previews are read in.
    uses: Vec<NodeId>,
    /// The address of the graph it shows: the innermost use's, empty for the top graph.
    path: Vec<GroupId>,
    /// The document's revision when its levels were last checked.
    checked: Option<u64>,
    /// The cameras of the graphs it left, by address, for when it enters them again.
    cameras: Vec<(Vec<GroupId>, Camera)>,
}

/// Why a link gives its input nothing, as its tooltip says.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Tip {
    link: LinkId,
    /// The document's revision it is said of, and the language it is said in: another one says
    /// it again.
    said: (u64, &'static str),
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
            pictures: Pictures::default(),
            is_hiding_unused: false,
            fields: fields::States::default(),
            selecting: select::Selecting::default(),
            cutting: cutting::Cutting::default(),
            context: context::ContextMenu::default(),
            adding: adding::AddMenu::default(),
            tip: None,
            trail: Vec::new(),
            uses: Vec::new(),
            path: Vec::new(),
            checked: None,
            cameras: Vec::new(),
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
    /// The window's previews, which show what the nodes' sockets give.
    pub(crate) previews: &'a mut Previews,
    /// The eyedropper's session, which the nodes' object fields start and read.
    pub(crate) picking: &'a mut Picking,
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
        previews,
        picking,
    } = shown;
    let owner = owner(editor);
    let style = Style::resolve(design);
    // Another document: its top graph framed anew, what was said of the last one's links
    // forgotten, and what was selecting or moving its nodes or open in their fields ended.
    if view.generation != generation {
        view.generation = generation;
        view.is_framed = false;
        view.trail.clear();
        view.path.clear();
        view.cameras.clear();
        view.checked = None;
        view.reset_level(session, owner);
    }
    levels::check(view, session, owner);
    let document = session.document();
    view.shapes.update(
        ui,
        (
            document,
            (view.graph(document), view.is_top(document)),
            generation,
        ),
        view.is_hiding_unused,
        &style,
    );
    frame_once(view, rect);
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
            grid: grid_spacing(&style.dots, view.camera.zoom),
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
        if is_free {
            levels::update(ui, view, (session, owner), rect);
        }
        if is_free
            && ui.triggered(&FRAME_ALL)
            && let Some(camera) = framing(rect, &view.shapes)
        {
            view.navigation.move_to(view.camera, camera, now);
        }
        // Moved, shown or hidden this frame: the nodes laid out or measured again before they
        // are drawn.
        if is_free && ui.triggered(&TOGGLE_UNUSED) {
            view.is_hiding_unused = !view.is_hiding_unused;
        }
        let document = session.document();
        view.shapes.update(
            ui,
            (
                document,
                (view.graph(document), view.is_top(document)),
                generation,
            ),
            view.is_hiding_unused,
            &style,
        );
        // A group entered this frame shows framed in it.
        frame_once(view, rect);
        // The fields answer while the nodes are drawn, which only reads the document; what they
        // answered is applied once they are.
        let fields = fields_owner(editor);
        view.fields.begin(session, (fields, owner));
        let context = pictures::Context {
            basis: view.shapes.basis(),
            design: design.revision(),
            scale_factor: ui.scale_factor(),
        };
        view.pictures.keep_for(context, &view.shapes);
        ui.clipped(rect, |ui| {
            draw(
                ui,
                id,
                (rect, window),
                view,
                &style,
                (session, previews, picking),
            );
        });
        view.fields.apply(session, fields, &view.path);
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

/// The Node Graph's bar: at its left inside a node group, the breadcrumb of the uses entered;
/// at its right, the switch hiding the unused sockets.
pub(crate) fn top_bar(
    ui: &mut Ui<'_>,
    id: WidgetId,
    view: &mut View,
    bar: &mut BarLayout,
    (session, editor): (&mut Session, EditorId),
) {
    // The switch first: the breadcrumb takes what room is left.
    let rect = bar.right(bar.rect().height());
    levels::breadcrumb(ui, id, view, bar, (session, owner(editor)));
    let id = id.with(UNUSED_BUTTON);
    let was_hiding = view.is_hiding_unused;
    Button::new(id)
        .icon(koebi_icons::view::UNUSED_SOCKETS)
        .toggle(&mut view.is_hiding_unused)
        .show(ui, rect);
    ui.tooltip(id, tr(context::HIDE_ALL), rect);
    // The graph, drawn before the bar, shows the change on the next frame.
    if view.is_hiding_unused != was_hiding {
        ui.request_redraw_after(core::time::Duration::ZERO);
    }
}

/// Frames every node of `view` in `rect` when it is to be framed and has nodes.
fn frame_once(view: &mut View, rect: Rect) {
    if !view.is_framed
        && let Some(camera) = framing(rect, &view.shapes)
    {
        view.camera = camera;
        view.is_framed = true;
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

/// The canvas in `rect`, its dots, over them the links and the nodes of `session`'s document in
/// the graph's space, the menus of their fields over all of `window`, what they show of their
/// sockets asked from `previews`, their object fields' eyedropper picking in `picking`, and the
/// selection box being drawn.
fn draw(
    ui: &mut Ui<'_>,
    id: WidgetId,
    (rect, window): (Rect, Rect),
    view: &mut View,
    style: &Style,
    (session, previews, picking): (&Session, &mut Previews, &mut Picking),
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
    let graph = view.graph(document);
    let selection = view.selection(session);
    // The graph the editor shows. The nodes outside it are skipped as well, whatever holds the
    // input, when no field of theirs can own it: a drag of the editor's own holds it, or no
    // field's menu or picker is open, none holds a gesture and no widget is pressed or edits
    // text (a menu, another editor's operation). While the eyedropper picks, and until its
    // field reads what it picked, every node is drawn, live: its session lasts while the field
    // that started it is drawn.
    let corners = (
        select::to_graph(view, rect, rect.min),
        select::to_graph(view, rect, rect.max),
    );
    let seen = Rect::from_min_max(corners.0.min(corners.1), corners.0.max(corners.1));
    let is_own_drag = view.selecting.is_dragging() || view.cutting.is_cutting();
    let is_picking = picking.is_busy();
    let is_culling =
        !is_picking && (is_own_drag || !(view.fields.is_holding() || ui.is_widget_holding_input()));
    // The nodes too small to edit are drawn as they were last unless a field of theirs may own
    // the input, whatever else holds it.
    let is_picturing = !is_picking && !view.fields.may_own_input();
    ui.space(space, |ui| {
        let wiring = view.selecting.wiring();
        let detached = wiring.and_then(linking::Wiring::detached);
        let hovered = links::draw(ui, &view.shapes, style, (detached, seen));
        let objects = fields::Objects { document, picking };
        let fields = (
            Lengths::of_document(document),
            &mut view.fields,
            objects,
            window,
        );
        let in_sight = is_culling.then_some(seen);
        let shown = (id.with(NODES), graph, selection, in_sight);
        let pictures = is_picturing.then_some(&mut view.pictures);
        // The scope of the graph shown: the uses entered, outermost first.
        view.uses.clear();
        view.uses.extend(view.trail.iter().map(|level| level.user));
        let inspecting = preview::Inspecting {
            previews,
            uses: &view.uses,
        };
        view.shapes
            .draw(ui, shown, style, fields, inspecting, pictures);
        // The link being dragged and the line cutting links, over the nodes.
        if let Some(wiring) = view.selecting.wiring() {
            linking::draw(ui, wiring, &view.shapes, style);
        }
        cutting::draw(ui, &view.cutting, style);
        // The pointer resting on a link giving nothing, not on a node over it nor on a socket,
        // which a press links: why, in a tooltip, said again only when it rests on another link,
        // or the document or the language changed.
        let Some(pointer) = ui.pointer() else {
            return;
        };
        let Some(link) = hovered.filter(|_| {
            !view.shapes.covers(pointer)
                && linking::socket_at(ui, view, session, pointer, style).is_none()
        }) else {
            return;
        };
        let said = (document.revision(), koebi_i18n::language().code());
        if view
            .tip
            .as_ref()
            .is_none_or(|tip| tip.link != link || tip.said != said)
        {
            view.tip = links::reason(graph, link).map(|reason| Tip { link, said, reason });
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
