//! The Modifiers tab of a Properties editor ([`super`]): the modifiers of the active path
//! object, a panel each, top first in the order they apply ([`ops::modifiers_into`]), as
//! Blender's modifier stack shows them: those that shape its geometry, then the arrays that copy
//! what it draws.
//!
//! - **Add Modifier**, above them, adds one of the kind chosen ([`ops::add_modifier`]):
//!   Transform, Boolean or Offset, applied after the other shaping ones, or Array, after the
//!   other arrays.
//! - **A panel** is titled by its modifier's kind, with its icon. At its header's end, the eye
//!   mutes the modifier, what it changes passing through it unchanged, or applies it again
//!   ([`ops::set_muted`]); the cross removes it, what fed it feeding what it fed
//!   ([`ops::remove_modifier`]); the grip drags it up or down among those of its own sort, the
//!   others sliding out of its way, and moves it where it lands ([`ops::move_modifier`]): an
//!   array never shapes the geometry, nor a shaping modifier the copies. A modifier alone of its
//!   sort, and a stack holding a modifier that something else reads too
//!   ([`ops::is_shared_modifier`]), keep their order: their grips are disabled.
//! - **Transform** moves, turns and scales the geometry: its location, rotation and scale (a
//!   skew it holds kept).
//! - **Boolean** combines it with another path object's geometry, where that one lies. Its
//!   operand shows by its kind's icon and its name, a click selecting it; it is taken from the
//!   selection (the other path object selected last) or cleared. Then its operation and the
//!   fill rule both regions are read with. Picking any object comes with the object pickers
//!   (#380, part 6).
//! - **Offset** grows the region by its distance, or shrinks it below zero, its corners joined
//!   as chosen; the miter limit shows for mitered joins.
//! - **Array** copies what the object draws, its fills and strokes with its shaped geometry, in
//!   the object's space: by a step, each copy the one before it moved by it; on a line, at
//!   shares of the object's size, a distance apart or up to an endpoint, each copy turned and
//!   scaled once more than the one before; or round a circle, over all of it, an arc or a fixed
//!   angle apart, turned to face out or not. An array after another copies its copies: a grid.
//! - **Each change is one undo step.** While a gesture runs, the controls wait.
//! - **Folds** are kept by modifier while the object stays shown, not saved with the
//!   workspace: a new modifier opens.

mod kinds;

use kinds::KINDS;

use koebi_core::input::CursorShape;
use koebi_core::{Color, Rect, Vec2};
use koebi_design::DesignSystem;
use koebi_doc::kinds::{boolean, path_object};
use koebi_doc::{Document, Family, NodeId, ops};
use koebi_i18n::{n_, tr, trc};
use koebi_tokens::component;
use koebi_ui::{
    Align, Button, ButtonGroup, CollapsiblePanel, CollapsiblePanelState, Dropdown, GroupCell,
    MenuItem, MenuState, PropertyGroup, Reorder, ReorderState, Response, Track, Ui, WidgetId,
};

use super::{LENGTHS, Stack, UNBOUNDED, group, kind_of};
use crate::editors::fields::Edits;
use crate::editors::inputs;
use crate::editors::placement::Editing;

/// The ids of the tab's parts, under its own.
pub(super) mod ids {
    /// Add Modifier.
    pub(in super::super) const ADD: u64 = 0;
    /// The panels, each under its modifier's node id.
    pub(in super::super) const PANELS: u64 = 1;
}

/// The ids of a modifier's panel's parts, under the panel's.
pub(super) mod part {
    /// Its fields, each under its input's index.
    pub(in super::super) const FIELDS: u64 = 0;
    /// The eye.
    pub(in super::super) const EYE: u64 = 1;
    /// The cross.
    pub(in super::super) const REMOVE: u64 = 2;
    /// The grip.
    pub(in super::super) const GRIP: u64 = 3;
    /// A Boolean's operand: its buttons under it, each by its place.
    pub(in super::super) const OPERAND: u64 = 4;
}

/// The gap between the buttons of a modifier's header and the colors of its grip, from the
/// `component.properties.modifier.*` tokens.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Style {
    gap: f32,
    grip: Color,
    grip_hover: Color,
    grip_disabled: Color,
}

impl Style {
    /// Reads the style from `design`.
    pub(super) fn resolve(design: &DesignSystem) -> Self {
        Self {
            gap: design.get(component::PROPERTIES_MODIFIER_BUTTONS_GAP_DEFAULT),
            grip: design.get(component::PROPERTIES_MODIFIER_GRIP_COLOR_DEFAULT),
            grip_hover: design.get(component::PROPERTIES_MODIFIER_GRIP_COLOR_HOVER),
            grip_disabled: design.get(component::PROPERTIES_MODIFIER_GRIP_COLOR_DISABLED),
        }
    }
}

/// What a Properties editor keeps of a modifier's panel: its fold and its fields' menus.
#[derive(Clone, Debug)]
struct ModifierView {
    node: NodeId,
    panel: CollapsiblePanelState,
    fields: inputs::States,
}

impl ModifierView {
    /// The panel of modifier `node`, open.
    fn new(node: NodeId) -> Self {
        Self {
            node,
            panel: CollapsiblePanelState::new(true),
            fields: inputs::States::default(),
        }
    }
}

/// Lines `views` up with `chain`, by modifier: a modifier keeps its own, a new one opens and
/// those of modifiers gone go. Allocates nothing once it has met as many as the chain holds.
fn line_up(views: &mut Vec<ModifierView>, chain: &[NodeId]) {
    for (place, &node) in chain.iter().enumerate() {
        match views
            .get(place..)
            .and_then(|rest| rest.iter().position(|view| view.node == node))
        {
            Some(0) => {}
            Some(offset) => views.swap(place, place + offset),
            None => views.insert(place.min(views.len()), ModifierView::new(node)),
        }
    }
    views.truncate(chain.len());
}

/// What the tab's controls asked for this frame: done once every panel is drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Asked {
    /// Adds a modifier of the kind at this place of [`KINDS`].
    Add(usize),
    /// Mutes a modifier (`true`) or applies it again.
    Mute(NodeId, bool),
    /// Removes a modifier.
    Remove(NodeId),
    /// Moves a modifier to this place.
    Move(NodeId, usize),
    /// Sets a Boolean's operand, or clears it.
    Operand(NodeId, Option<NodeId>),
    /// Selects this object alone.
    Select(NodeId),
}

/// What a Properties editor keeps of its Modifiers tab between frames: Add Modifier's menu,
/// the stack on the move and the modifier lifted, each panel's fold and fields by modifier, and
/// the object they are of.
#[derive(Clone, Debug)]
pub(super) struct Modifiers {
    add: MenuState,
    reorder: ReorderState,
    /// The modifier lifted: the stack may change under it, its place with it.
    lifted: Option<NodeId>,
    views: Vec<ModifierView>,
    chain: Vec<NodeId>,
    object: Option<NodeId>,
}

impl Default for Modifiers {
    fn default() -> Self {
        Self {
            add: MenuState::new(),
            reorder: ReorderState::new(),
            lifted: None,
            views: Vec::new(),
            chain: Vec::new(),
            object: None,
        }
    }
}

/// What every panel of a frame shares.
struct Frame {
    id: WidgetId,
    /// The path object whose modifiers they are.
    object: NodeId,
    window: Rect,
    left: f32,
    right: f32,
    style: Style,
    is_idle: bool,
    is_movable: bool,
    /// How many modifiers shape the geometry, the first ones; arrays follow, up to `count`.
    shaping: usize,
    count: usize,
    asked: Option<Asked>,
}

impl Modifiers {
    /// Shows the tab down `stack` for path object `object`, under `id`, editing it through
    /// `editing`; its menus open inside `window`.
    pub(super) fn show(
        &mut self,
        ui: &mut Ui<'_>,
        (id, window, style): (WidgetId, Rect, Style),
        stack: &mut Stack,
        editing: &mut Editing<'_>,
        object: NodeId,
    ) {
        let Self {
            add,
            reorder,
            lifted,
            views,
            chain,
            object: shown,
        } = self;
        if *shown != Some(object) {
            reorder.let_go();
            *shown = Some(object);
        }
        let document = editing.session.document();
        ops::modifiers_into(document, object, chain);
        line_up(views, chain);
        // The stack changed under the lifted modifier (an undo, another editor): it is let go.
        if reorder
            .lifted()
            .is_some_and(|place| chain.get(place) != lifted.as_ref())
        {
            reorder.let_go();
        }
        let is_idle = editing.session.owner().is_none();
        let is_movable = is_idle
            && chain.len() > 1
            && !(chain.iter()).any(|&modifier| ops::is_shared_modifier(document, modifier));
        let shaping = (chain.iter())
            .take_while(|&&modifier| !is_array(document, modifier))
            .count();
        let mut frame = Frame {
            id,
            object,
            window,
            left: stack.left,
            right: stack.right,
            style,
            is_idle,
            is_movable,
            shaping,
            count: chain.len(),
            asked: None,
        };
        // Add Modifier, across the column.
        let at = stack.take(ui.styles().property_group.row_height);
        let items = (KINDS.each_ref()).map(|kind| MenuItem::action(tr(kind.name)).icon(kind.icon));
        if let Some(choice) = Dropdown::new(id.with(ids::ADD), add, &items)
            .leading_icon(koebi_icons::interface::PLUS)
            .label(tr("Add Modifier"))
            .enabled(is_idle)
            .show(ui, at, window)
        {
            frame.asked = Some(Asked::Add(choice.index()));
        }
        ui.tooltip(
            id.with(ids::ADD),
            tr("Adds a modifier to the object, applied last: what shapes it before what copies it"),
            at,
        );
        // The panels, each slid out of the lifted one's way; the lifted one over them.
        if !is_movable {
            reorder.let_go();
        }
        reorder.begin(ui.input(), chain.len(), stack.gap);
        // A block lifted during the loop was drawn in its place this frame.
        let was_lifted = reorder.lifted();
        let mut y = stack.y;
        for (place, view) in views.iter_mut().enumerate() {
            match reorder.place(ui, place, y) {
                Some(top) => {
                    let height = frame.panel(ui, editing, view, (&mut *reorder, place), top);
                    reorder.laid(place, height);
                    // A panel that shows nothing takes no gap either.
                    if height > 0.0 {
                        y += height + stack.gap;
                    }
                }
                None => y += reorder.lifted_height().unwrap_or(0.0) + stack.gap,
            }
        }
        if let (Some(place), Some(top)) = (reorder.lifted(), reorder.lifted_top())
            && was_lifted == Some(place)
            && let Some(view) = views.get_mut(place)
        {
            let height = frame.panel(ui, editing, view, (&mut *reorder, place), top);
            reorder.laid(place, height);
        }
        stack.y = y;
        *lifted = reorder.lifted().and_then(|place| chain.get(place).copied());
        if let Some(asked) = frame.asked {
            run(editing, object, asked);
        }
    }
}

impl Frame {
    /// Shows the panel of `view`'s modifier, the block at `place` of `reorder`'s column, its top
    /// at `top`: its height.
    fn panel(
        &mut self,
        ui: &mut Ui<'_>,
        editing: &mut Editing<'_>,
        view: &mut ModifierView,
        (reorder, place): (&mut ReorderState, usize),
        top: f32,
    ) -> f32 {
        let node = view.node;
        let document = editing.session.document();
        let Some(kind) = kinds::of(document, node) else {
            reorder.grip(place, Response::default());
            return 0.0;
        };
        let is_muted = document
            .graph()
            .node(node)
            .is_some_and(koebi_doc::Node::is_muted);
        let key = self.id.with(ids::PANELS).with(node.0);
        // Square buttons, as high as the header's controls.
        let side = {
            let panel = &ui.styles().collapsible_panel;
            (panel.header_height - 2.0 * panel.header_inset).max(0.0)
        };
        let side = ui.whole_pixels(side);
        let gap = self.style.gap;
        let at = Rect::from_min_max(
            Vec2::new(self.left, top),
            Vec2::new(self.right, top + UNBOUNDED),
        );
        let (window, object, asked) = (self.window, self.object, &mut self.asked);
        let ModifierView { panel, fields, .. } = view;
        let shown = CollapsiblePanel::new(key, panel, tr(kind.name))
            .icon(kind.icon)
            .trailing(3.0 * side + 2.0 * gap)
            .show(ui, at, |ui, rect| {
                let mut rows = group(ui, rect);
                if kind.node.id == boolean::KIND.id {
                    // The operand's label in the same column as the fields'.
                    let label = PropertyGroup::label_width(ui, &[tr("Operand")]);
                    let widest = inputs::widest_label(ui, kind.node, kind.fields).max(label);
                    rows = rows.fit_label(widest);
                    let row = (key.with(part::OPERAND), &mut rows);
                    let picked = operand(ui, row, editing, (object, node));
                    if picked.is_some() {
                        *asked = picked;
                    }
                }
                let place = inputs::Place {
                    id: key.with(part::FIELDS),
                    rows: &mut rows,
                    window,
                    lengths: LENGTHS,
                };
                inputs::show(ui, place, editing, fields, (node, kind.fields));
                rows.height()
            });
        let Some(trailing) = shown.trailing else {
            // No room for the grip: a block lifted by it is let go.
            reorder.grip(place, Response::default());
            return shown.height;
        };
        let slot = |at: f32| {
            Rect::from_origin_size(
                Vec2::new(trailing.min.x + at * (side + gap), trailing.min.y),
                Vec2::new(side, trailing.height()),
            )
        };
        // The eye.
        let (eye, at) = (key.with(part::EYE), slot(0.0));
        let icon = if is_muted {
            koebi_icons::actions::EYE_CLOSED
        } else {
            koebi_icons::actions::EYE
        };
        if Button::new(eye)
            .icon(icon)
            .enabled(self.is_idle)
            .show(ui, at)
            .clicked
        {
            self.asked = Some(Asked::Mute(node, !is_muted));
        }
        ui.tooltip(
            eye,
            tr("Applies the modifier, or lets the geometry through it unchanged"),
            at,
        );
        // The cross.
        let (cross, at) = (key.with(part::REMOVE), slot(1.0));
        if Button::new(cross)
            .icon(koebi_icons::interface::CLOSE)
            .enabled(self.is_idle)
            .show(ui, at)
            .clicked
        {
            self.asked = Some(Asked::Remove(node));
        }
        ui.tooltip(cross, tr("Remove Modifier"), at);
        // The grip, moving the modifier among those of its sort.
        let (grip, at) = (key.with(part::GRIP), slot(2.0));
        let among = if place < self.shaping {
            0..self.shaping
        } else {
            self.shaping..self.count
        };
        let is_movable = self.is_movable && among.len() > 1;
        let response = if is_movable {
            ui.interact_with_cursor(grip, at, CursorShape::Move)
        } else {
            Response::default()
        };
        let color = match (is_movable, response.hovered || response.held) {
            (false, _) => self.style.grip_disabled,
            (true, true) => self.style.grip_hover,
            (true, false) => self.style.grip,
        };
        let size = ui.styles().icon.size;
        let half = Vec2::splat(size * 0.5);
        let bounds = Rect::from_min_max(at.center() - half, at.center() + half);
        ui.icon(bounds, koebi_icons::interface::GRIP, color);
        ui.tooltip(
            grip,
            tr("Drag to move the modifier up or down the stack"),
            at,
        );
        if let Some(Reorder { to, .. }) = reorder.grip_among(place, response, among) {
            self.asked = Some(Asked::Move(node, to));
        }
        shown.height
    }
}

/// Whether modifier `node` of `document` is an array, copying what its object draws.
fn is_array(document: &Document, node: NodeId) -> bool {
    kinds::of(document, node).is_some_and(|kind| matches!(kind.node.family, Family::Instancing))
}

/// Whether node `node` of `document` is a path object.
fn is_path_object(document: &Document, node: NodeId) -> bool {
    (document.graph().node(node)).is_some_and(|node| node.kind().id() == path_object::KIND.id)
}

/// The operand row of Boolean `modifier` of path object `object` in `rows`, under `id`: its
/// operand by its kind's icon and its name, selecting it; the other path object selected last,
/// taking its place; clearing it. What it asks for.
fn operand(
    ui: &mut Ui<'_>,
    (id, rows): (WidgetId, &mut PropertyGroup<'_>),
    editing: &Editing<'_>,
    (object, modifier): (NodeId, NodeId),
) -> Option<Asked> {
    let session = &*editing.session;
    let document = session.document();
    let operand = ops::operand_of(document, modifier);
    let is_idle = session.owner().is_none();
    let picked = (session.selection().objects().iter().rev().copied()).find(|&other| {
        other != object && Some(other) != operand && is_path_object(document, other)
    });
    let at = rows.row(ui, tr("Operand"));
    let named = Button::new(id.with(0))
        .align(Align::Start)
        .enabled(is_idle && operand.is_some());
    let named = match operand {
        Some(operand) => named
            .label((document.graph().node(operand)).map_or("", |node| node.name.as_str()))
            .leading_icon(kind_of(session, operand).0),
        // No object: as an object's name reads.
        None => named.label(trc("object", "None")),
    };
    let side = at.height();
    let mut cells = [
        GroupCell::new(named),
        GroupCell::new(
            Button::new(id.with(1))
                .icon(koebi_icons::tools::SELECT)
                .enabled(is_idle && picked.is_some()),
        ),
        GroupCell::new(
            Button::new(id.with(2))
                .icon(koebi_icons::interface::CLOSE)
                .enabled(is_idle && operand.is_some()),
        ),
    ];
    let tracks = [Track::Share(1.0), Track::Fixed(side), Track::Fixed(side)];
    let response = ButtonGroup::horizontal()
        .columns(&tracks)
        .show(ui, at, &mut cells);
    // Under each cell: the name up to the buttons, each button a square at the end.
    let span =
        |from: f32, to: f32| Rect::from_min_max(Vec2::new(from, at.min.y), Vec2::new(to, at.max.y));
    let (select, clear) = (at.max.x - 2.0 * side, at.max.x - side);
    let tips = [
        (
            span(at.min.x, select),
            n_!("Selects the object the geometry is combined with"),
        ),
        (
            span(select, clear),
            n_!("Combines the geometry with the other path object selected"),
        ),
        (
            span(clear, at.max.x),
            n_!("Combines the geometry with nothing: it passes unchanged"),
        ),
    ];
    for (index, (cell, tip)) in tips.into_iter().enumerate() {
        ui.tooltip(id.with(index as u64), tr(tip), cell);
    }
    match response.clicked {
        Some(0) => operand.map(Asked::Select),
        Some(1) => picked.map(|picked| Asked::Operand(modifier, Some(picked))),
        Some(2) => Some(Asked::Operand(modifier, None)),
        _ => None,
    }
}

/// Does what the tab asked for, on path object `object`: one undo step.
fn run(editing: &mut Editing<'_>, object: NodeId, asked: Asked) {
    let session = &mut *editing.session;
    match asked {
        Asked::Add(index) => {
            if let Some(kind) = KINDS.get(index) {
                Edits::once(session, n_!("Add Modifier"), |document| {
                    ops::add_modifier(document, object, kind.node)
                });
            }
        }
        Asked::Mute(modifier, is_muted) => {
            let step = if is_muted {
                n_!("Disable Modifier")
            } else {
                n_!("Enable Modifier")
            };
            Edits::once(session, step, |document| {
                ops::set_muted(document, modifier, is_muted)
            });
        }
        Asked::Remove(modifier) => {
            Edits::once(session, n_!("Remove Modifier"), |document| {
                ops::remove_modifier(document, object, modifier)
            });
        }
        Asked::Move(modifier, to) => {
            Edits::once(session, n_!("Move Modifier"), |document| {
                ops::move_modifier(document, object, modifier, to)
            });
        }
        Asked::Operand(modifier, operand) => {
            Edits::once(session, n_!("Set Operand"), |document| {
                ops::set_operand(document, modifier, operand)
            });
        }
        Asked::Select(operand) => {
            // As the Instance panel's source: the active page stays.
            let mut selection = session.selection().clone();
            selection.clear();
            selection.select(operand);
            if let Err(error) = session.select(editing.owner, selection) {
                koebi_core::warn!("the Properties editor could not select the operand: {error:?}");
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn panels_follow_their_modifiers_as_the_stack_changes() {
        let (a, b, c) = (NodeId(1), NodeId(2), NodeId(3));
        let mut views = Vec::new();
        line_up(&mut views, &[a, b]);
        views[0].panel.set_open(false);
        // Moved: the fold goes with its modifier.
        line_up(&mut views, &[b, a]);
        assert_eq!(
            views.iter().map(|view| view.node).collect::<Vec<_>>(),
            [b, a]
        );
        assert!(views[0].panel.is_open() && !views[1].panel.is_open());
        // One added between, one removed: the others keep theirs.
        line_up(&mut views, &[c, a]);
        assert_eq!(
            views.iter().map(|view| view.node).collect::<Vec<_>>(),
            [c, a]
        );
        assert!(views[0].panel.is_open() && !views[1].panel.is_open());
        line_up(&mut views, &[]);
        assert!(views.is_empty());
    }
}
