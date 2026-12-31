//! Tools ([ADR 0032]): what the pointer does over a Viewport's canvas, in each mode.
//!
//! - **A tool** ([`Tool`]) has an id, a name, an icon, the action that chooses it, the modes it
//!   belongs to, and a shortcut context of its own, which lies over the canvas inside its
//!   mode's ([`crate::editors::viewport::mode_context`]): its keys apply only while it is the
//!   tool. It answers the canvas's input each frame ([`Tool::canvas`]), usually by running
//!   operations on the session.
//! - **The registry** ([`TOOLS`]) is what the palette and the keymap read; the tool in use is
//!   the session's last one for the mode ([`koebi_doc::session::Tools`]), the mode's first
//!   otherwise.
//! - **The palette** ([`palette`]) is a column of tool buttons over the canvas's top left
//!   corner, in groups, the tool in use pressed, each with its name and shortcut in a tooltip.
//! - **A multi-tool** has variants ([`Tool::variants`]): the Shape tool draws rectangles,
//!   ellipses, triangles or free shapes. The session remembers the variant chosen; its palette button shows
//!   it and lists the others on a right click, with the tool's options ([`Tool::options`]).
//! - **The pointer** over the canvas takes the tool's cursor ([`Tool::cursor`]): a crosshair
//!   with the shape a drawing tool draws.
//!
//! What a tool remembers between frames, per viewport, is its [`ToolMemory`]: a pick waiting
//! for the canvas's answer, the press it was asked for, the drag in progress, the curve the
//! pen or a hand ([`freehand`]) draws. What a tool draws ([`Tool::draw`]) lies over the canvas
//! of its viewport alone: the box of a box selection, the pointer of a move, the snapping marks
//! of a placement, the pen's rubber band, where sliding marks began. A curve being drawn when
//! another tool is chosen is kept ([`settle`]).
//!
//! [ADR 0032]: https://github.com/Kolosta/Koebi/blob/develop/docs/adr/0032-editing-across-editors.md

pub(crate) mod cursor;
pub(crate) mod curve;
pub(crate) mod follow;
pub(crate) mod freehand;
pub(crate) mod host;
pub(crate) mod mark;
pub(crate) mod palette;
pub(crate) mod pen;
pub(crate) mod select;
pub(crate) mod shape;

use std::sync::Arc;

use koebi_core::input::{CursorShape, ModifierKey, MouseButton};
use koebi_core::{Color, Rect, Vec2};
use koebi_doc::eval::Program;
use koebi_doc::session::{DefaultStyle, Owner};
use koebi_doc::{Mode, Session};
use koebi_geom::Point;
use koebi_input::{ActionDef, ButtonTrigger, Context, ModifierRule, ModifierState, Shortcut};
use koebi_render::RectPrimitive;
use koebi_ui::{IconId, SidebarResponse, Ui, VirtualCursor};
use koebi_workspace::EditorId;

use crate::canvas::{CanvasViews, Picked};
use crate::cursor_2d::{Placing, Turning};
use crate::elements::{AnchorStyle, Edited, Target};
use crate::line_marks::{Aimed, LineMarkStyle, Lines, Paste, Slide};
use crate::modules::Capabilities;
use crate::snap::{SnapStyle, SnapView, Snapper};
use crate::transform::Gesture;

/// The right button cancelling what a tool draws across clicks (the pen's curve, a paste),
/// whatever modifiers are held but Shift: with it, the button places the 2D cursor under any
/// tool ([`crate::editors::viewport`]), and what is drawn goes on.
pub(crate) const CANCEL_BUTTON: Shortcut =
    Shortcut::button(MouseButton::Right, ButtonTrigger::Press)
        .modifiers(ModifierRule::ANY.with(ModifierKey::Shift, ModifierState::Up));

/// A tool: its definition, and how it answers the canvas's input.
pub(crate) trait Tool: Sync {
    /// Its id, which the session remembers.
    fn id(&self) -> &'static str;

    /// Its name, as the palette's tooltip shows it (a message to translate).
    fn name(&self) -> &'static str;

    /// Its icon in the palette.
    fn icon(&self) -> IconId;

    /// The action that chooses it.
    fn action(&self) -> &'static ActionDef;

    /// The modes it belongs to.
    fn modes(&self) -> &'static [Mode];

    /// Its shortcut context, over the canvas inside its mode's while it is the tool.
    fn context(&self) -> Context;

    /// Its group in the palette: a gap lies between groups.
    fn group(&self) -> u8 {
        0
    }

    /// Its variants, for a multi-tool; none otherwise.
    fn variants(&self) -> &'static [Variant] {
        &[]
    }

    /// Its options, on or off, listed after its variants.
    fn options(&self) -> &'static [ToolOption] {
        &[]
    }

    /// The pointer's shape over the canvas while it is the tool, when it has one.
    fn cursor(&self, _session: &Session) -> Option<CursorShape> {
        None
    }

    /// Answers the canvas's input this frame.
    fn canvas(&self, ui: &mut Ui<'_>, canvas: &mut CanvasInput<'_>);

    /// Draws what the tool shows over the canvas of its viewport, after the canvas.
    fn draw(&self, ui: &mut Ui<'_>, canvas: &CanvasInput<'_>);
}

/// A variant of a multi-tool: one of the things it does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Variant {
    /// Its id, which the session remembers.
    pub(crate) id: &'static str,
    /// Its name, as the palette shows it (a message to translate).
    pub(crate) name: &'static str,
    /// Its icon, on the palette's button while it is chosen.
    pub(crate) icon: IconId,
}

/// An option of a tool, on or off, which the session remembers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct ToolOption {
    /// Its id, `tool.option`.
    pub(crate) id: &'static str,
    /// Its name, as the palette's menu shows it (a message to translate).
    pub(crate) name: &'static str,
    /// What it does, in one sentence (a message to translate).
    pub(crate) description: &'static str,
}

/// How tools draw and reach, from the viewport's tokens.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct ToolStyle {
    /// How near an object's edge a click finds it, in physical pixels.
    pub(crate) reach: f64,
    /// The inside of a selection box.
    pub(crate) box_fill: Color,
    /// Its edge.
    pub(crate) box_border: Color,
    /// How snapping's marks look.
    pub(crate) snap: SnapStyle,
    /// How the pen draws.
    pub(crate) pen: pen::PenStyle,
    /// How Edit mode draws and picks points and handles.
    pub(crate) anchors: AnchorStyle,
    /// How Line Mark mode draws and aims.
    pub(crate) line_marks: LineMarkStyle,
}

/// What a tool works with: the viewport's canvas, its view, and the session.
pub(crate) struct CanvasInput<'a> {
    /// The viewport.
    pub(crate) editor: EditorId,
    /// The canvas's area (local units).
    pub(crate) area: Rect,
    /// What lies over the canvas and takes its clicks.
    pub(crate) blocked: Blocked<'a>,
    /// The physical pixels of the canvas's target at a point of the area.
    pub(crate) pixel_at: &'a dyn Fn(Vec2) -> [f64; 2],
    /// The document point at a point of the area.
    pub(crate) to_document: &'a dyn Fn(Vec2) -> Point,
    /// The point of the area at a document point.
    pub(crate) to_screen: &'a dyn Fn(Point) -> Vec2,
    /// How the tool draws and reaches.
    pub(crate) style: ToolStyle,
    /// What the canvas draws: the programs of the document's pages, without the selection.
    pub(crate) pages: &'a [Arc<Program>],
    /// What snapping reads of the view.
    pub(crate) snap: SnapView,
    /// The window's views of the document: what picking asks.
    pub(crate) views: &'a mut CanvasViews,
    /// The session the tool edits.
    pub(crate) session: &'a mut Session,
    /// The paths Edit mode edits, as the viewport shows them.
    pub(crate) elements: &'a Edited,
    /// The stroked lines and the marks Line Mark mode shows.
    pub(crate) lines: &'a Lines,
    /// What the tool remembers in this viewport.
    pub(crate) memory: &'a mut ToolMemory,
}

/// What lies over a canvas and takes its clicks: the tools' palette, the pages' names, the
/// sidebar, the redo panel.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Blocked<'a> {
    /// The palette.
    pub(crate) palette: Rect,
    /// The pages' names.
    pub(crate) names: &'a [Rect],
    /// The sidebar, as it showed on the last frame.
    pub(crate) sidebar: SidebarResponse,
    /// The redo panel, as it showed on the last frame; empty when it did not.
    pub(crate) redo: Rect,
}

impl Blocked<'_> {
    /// Whether `point` lies on something over the canvas.
    pub(crate) fn contains(&self, point: Vec2) -> bool {
        self.palette.contains(point)
            || self.names.iter().any(|name| name.contains(point))
            || self.sidebar.contains(point)
            || self.redo.contains(point)
    }
}

/// What tools remember between frames, in one viewport.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct ToolMemory {
    /// What the pick asked of the canvas is for, until it is answered.
    pub(crate) pick: Option<PickFor>,
    /// Where the primary button went down on the canvas, and what lies there once known.
    pub(crate) press: Option<Press>,
    /// The drag in progress.
    pub(crate) drag: Option<Drag>,
    /// The point of a curve of the drawing the pen aims at with Shift before its first point:
    /// where that point would go ([`follow`]).
    pub(crate) aimed: Option<follow::Hit>,
    /// The mark or the point of a line the pointer aims at, in Line Mark mode.
    pub(crate) aimed_mark: Option<Aimed>,
}

/// What a pick is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PickFor {
    /// A click, extending the selection or not.
    Click {
        /// Whether Shift was held.
        extend: bool,
    },
    /// A press, which may become a drag.
    Press,
}

/// A press of the primary button on the canvas.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Press {
    /// Where (local units).
    pub(crate) at: Vec2,
    /// What lies there, once the canvas answered.
    pub(crate) found: Option<Picked>,
    /// The point, handle, segment or face there, in Edit mode.
    pub(crate) target: Option<Target>,
}

/// A drag of a tool.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Drag {
    /// A selection box from a corner to the other (local units).
    Box {
        /// Where the press was.
        from: Vec2,
        /// Where the pointer is.
        to: Vec2,
        /// Whether it adds to the selection (Shift).
        extend: bool,
    },
    /// A move of the selection.
    Move {
        /// The gesture.
        translate: Gesture,
        /// Where the press was.
        from: Vec2,
        /// The cursor the move follows, wrapped in the canvas.
        cursor: VirtualCursor,
        /// What the move snaps with, gathered once when the drag starts.
        snapper: Box<Snapper>,
    },
    /// A placement of the 2D cursor, until the button is released.
    Place {
        /// The placement.
        placing: Placing,
        /// Where the press was.
        at: Vec2,
    },
    /// A turn of the 2D cursor.
    Turn(Turning),
    /// A shape being drawn.
    Shape(Box<shape::Drawing>),
    /// A curve being drawn point by point.
    Pen(Box<pen::Pen>),
    /// A curve being drawn by hand.
    Freehand(Box<freehand::Freehand>),
    /// A slide of the selected marks along their lines, in Line Mark mode.
    Slide(Box<Slide>),
    /// A paste of the marks copied, following the pointer until a click, in Line Mark mode.
    Paste(Box<Paste>),
}

/// Every tool, in palette order.
pub(crate) static TOOLS: [&dyn Tool; 5] = [
    &select::SELECT_TOOL,
    &cursor::CURSOR_TOOL,
    &shape::SHAPE_TOOL,
    &curve::CURVE_TOOL,
    &mark::MARK_TOOL,
];

/// The tools of `mode`, in palette order.
pub(crate) fn tools_of(mode: Mode) -> impl Iterator<Item = &'static dyn Tool> {
    TOOLS
        .iter()
        .copied()
        .filter(move |tool| tool.modes().contains(&mode))
}

/// The tools of `mode` the document's module offers (`capabilities`), in palette order.
pub(crate) fn offered(
    mode: Mode,
    capabilities: Capabilities,
) -> impl Iterator<Item = &'static dyn Tool> {
    tools_of(mode).filter(move |tool| capabilities.offers_tool(tool.id()))
}

/// The tool in use in the session's mode among those offered (`capabilities`): the last one
/// chosen, or the mode's first.
pub(crate) fn current(session: &Session, capabilities: Capabilities) -> Option<&'static dyn Tool> {
    let mode = session.mode();
    let last = session.context().tools.last(mode);
    offered(mode, capabilities)
        .find(|tool| Some(tool.id()) == last)
        .or_else(|| offered(mode, capabilities).next())
}

/// Makes `tool` the one in use in the session's mode.
pub(crate) fn choose(session: &mut Session, tool: &'static dyn Tool) {
    let mode = session.mode();
    if tool.modes().contains(&mode) {
        session.context_mut().tools.set_last(mode, tool.id());
    }
}

/// The variant of `tool` in use: the session's, or its first; `None` for a tool without
/// variants.
pub(crate) fn variant_of(tool: &dyn Tool, session: &Session) -> Option<&'static Variant> {
    let chosen = session.context().tools.variant(tool.id());
    let variants = tool.variants();
    variants
        .iter()
        .find(|variant| Some(variant.id) == chosen)
        .or_else(|| variants.first())
}

/// Makes `variant` (an index among `tool`'s variants) the one in use, and `tool` the tool.
pub(crate) fn choose_variant(session: &mut Session, tool: &'static dyn Tool, variant: usize) {
    if let Some(chosen) = tool.variants().get(variant) {
        session
            .context_mut()
            .tools
            .set_variant(tool.id(), chosen.id);
    }
    choose(session, tool);
}

/// Whether `option` of the session's tools is on.
pub(crate) fn option(session: &Session, option: &ToolOption) -> bool {
    session.context().tools.option(option.id)
}

/// Turns `option` of the session's tools on or off.
pub(crate) fn set_option(session: &mut Session, option: &ToolOption, on: bool) {
    session.context_mut().tools.set_option(option.id, on);
}

/// Ends what another tool than `current` left in `memory`: a curve its pen was drawing is kept,
/// as Enter keeps it; a slide of marks is put back; a paste of marks ends, pasting nothing.
/// Other drags hold the pointer, so the tool cannot change during them.
pub(crate) fn settle(
    current: &dyn Tool,
    memory: &mut ToolMemory,
    session: &mut Session,
    editor: EditorId,
) {
    let tool = match &memory.drag {
        Some(Drag::Pen(pen)) => pen.tool(),
        Some(Drag::Freehand(free)) => free.tool(),
        Some(Drag::Slide(_) | Drag::Paste(_)) => mark::MARK_TOOL.id(),
        _ => return,
    };
    if tool == current.id() {
        return;
    }
    match memory.drag.take() {
        Some(Drag::Pen(pen)) => pen.finish(session, editor),
        // A hand drawing and a slide hold the pointer: no other tool is chosen meanwhile, but if
        // one were, neither would be kept half done.
        Some(Drag::Freehand(_) | Drag::Slide(_)) => {
            session.cancel(owner(editor));
        }
        _ => {}
    }
}

/// Draws the box of a box selection from corner `from` to corner `to` (local units).
pub(crate) fn draw_box(ui: &mut Ui<'_>, style: &ToolStyle, from: Vec2, to: Vec2) {
    let rect = Rect::from_min_max(from.min(to), from.max(to));
    ui.scene()
        .push_rect(&RectPrimitive::new(rect, style.box_fill).with_border(1.0, style.box_border));
}

/// How curves are painted: the stroke new objects take, the default one when they take none,
/// and no fill.
pub(crate) fn stroked(style: DefaultStyle) -> DefaultStyle {
    DefaultStyle {
        fill: None,
        stroke: style.stroke.or(DefaultStyle::default().stroke),
    }
}

/// The owner of the gestures and selections an editor starts: its id, past the application's.
pub(crate) fn owner(editor: EditorId) -> Owner {
    Owner(u64::from(editor.get()) + 1)
}

#[cfg(test)]
mod tests {
    use koebi_doc::ops;

    use super::*;

    #[test]
    fn the_tool_in_use_is_the_last_chosen_or_the_modes_first() {
        let (document, _) = ops::new_document().unwrap();
        let mut session = Session::new(document);
        let core = Capabilities::CORE;
        let first = current(&session, core).expect("Object mode has tools");
        assert_eq!(first.id(), select::SELECT_TOOL.id());
        choose(&mut session, &select::SELECT_TOOL);
        assert_eq!(session.context().tools.last(Mode::Object), Some("select"));
        // A tool the document's module leaves out is never the one in use: the first offered.
        choose(&mut session, &shape::SHAPE_TOOL);
        let without = Capabilities {
            hidden_tools: &["shape", "select"],
            ..core
        };
        assert_eq!(current(&session, without).map(Tool::id), Some("cursor"));
        assert_eq!(current(&session, core).map(Tool::id), Some("shape"));
        // Every tool of a mode lists that mode, and ids are unique.
        for (index, tool) in TOOLS.iter().enumerate() {
            assert!(!tool.modes().is_empty(), "{}", tool.id());
            assert!(
                TOOLS[..index].iter().all(|other| other.id() != tool.id()),
                "{}",
                tool.id()
            );
        }
    }

    #[test]
    fn editors_own_their_gestures_apart_from_the_application() {
        assert_ne!(
            owner(EditorId::from_saved(0)),
            crate::operations::APPLICATION
        );
        assert_ne!(
            owner(EditorId::from_saved(1)),
            owner(EditorId::from_saved(2))
        );
    }
}
