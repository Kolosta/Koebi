//! The Modifiers tab of a Properties editor ([`super`]): the modifiers of the active path
//! object, a panel each, top first in the order they apply ([`ops::modifiers_into`]): those
//! that shape its geometry, then those that copy what it draws.
//!
//! - **Add Modifier**, above them, adds one of the kind chosen ([`ops::add_modifier`]):
//!   Transform, Translate, Rotate, Scale, Boolean or Offset, applied after the other shaping
//!   ones, or Array or Along Path, after the other copying ones.
//! - **A panel** is titled by its modifier's kind, with its icon. At its header's end, the eye
//!   mutes the modifier, what it changes passing through it unchanged, or applies it again
//!   ([`ops::set_muted`]); the cross removes it, what fed it feeding what it fed
//!   ([`ops::remove_modifier`]); the grip drags it up or down among those of its own sort, the
//!   others sliding out of its way, and moves it where it lands ([`ops::move_modifier`]): a
//!   copying modifier never shapes the geometry, nor a shaping modifier the copies. A modifier
//!   alone of its sort, and a stack holding a modifier that something else reads too
//!   ([`ops::is_shared_modifier`]), keep their order: their grips are disabled.
//! - **Transform** scales, turns and moves the geometry by its translation, rotation and scale,
//!   about its pivot; then, while one is set or linked, by a transform, shown as its location,
//!   rotation and scale (a skew it holds kept). **Translate**, **Rotate** and **Scale** do one
//!   of them each.
//! - **Boolean** combines it with another path object's geometry, where that one lies. Its
//!   operand is picked from a list searched by name, taken from the selection (the other path
//!   object selected last) or cleared ([`picker`]). Then its operation and the fill rule both
//!   regions are read with.
//! - **Offset** grows the region by its distance, or shrinks it below zero, its corners joined
//!   as chosen; the miter limit shows for mitered joins.
//! - **Array** copies what the object draws, its fills and strokes with its shaped geometry, in
//!   the object's space: by a step, each copy the one before it moved by it; on a line, at
//!   shares of the object's size, a distance apart or up to an endpoint, each copy turned and
//!   scaled once more than the one before; or round a circle, over all of it, an arc or a fixed
//!   angle apart, turned to face out or not. An array after another copies its copies: a grid.
//! - **Along Path** copies a path object or a group, as an instance shows it, along the object's
//!   path: its content is picked as a Boolean's operand. Its groups spread by a count, a
//!   spacing, a gap or a density, or one on each point; each copy turns with the path or not,
//!   is turned and scaled further, and lies on the path or beside it, an offset away; groups of
//!   several copies, a phase and trims at the ends; the copies' blend mode and opacity.
//! - **Each change is one undo step.** While a gesture runs, the controls wait.
//! - **Folds** are kept by modifier while the object stays shown, not saved with the
//!   workspace: a new modifier opens.

mod kinds;

use kinds::KINDS;

use koebi_core::input::CursorShape;
use koebi_core::{Color, Rect, Vec2};
use koebi_design::DesignSystem;
use koebi_doc::{Document, Family, NodeId, ops};
use koebi_i18n::{n_, tr};
use koebi_tokens::component;
use koebi_ui::{
    Button, CollapsiblePanel, CollapsiblePanelState, Dropdown, MenuItem, MenuState, PropertyGroup,
    Reorder, ReorderState, Response, Ui, WidgetId,
};

use super::picker::{self, PickerState};
use crate::editors::fields::Edits;
use crate::editors::inputs;
use crate::editors::lengths::Lengths;
use crate::editors::panels::{Stack, UNBOUNDED, group};
use crate::editors::picking::Picking;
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
    /// The object it reads, a Boolean's operand or an Along Path's content: its buttons under
    /// it, each by its place.
    pub(in super::super) const PICKED: u64 = 4;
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

/// What a Properties editor keeps of a modifier's panel: its fold, its fields' menus and the
/// menu of the object it reads.
#[derive(Clone, Debug)]
struct ModifierView {
    node: NodeId,
    panel: CollapsiblePanelState,
    fields: inputs::States,
    picker: PickerState,
}

impl ModifierView {
    /// The panel of modifier `node`, open.
    fn new(node: NodeId) -> Self {
        Self {
            node,
            panel: CollapsiblePanelState::new(true),
            fields: inputs::States::default(),
            picker: PickerState::default(),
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
    /// Sets the object a modifier reads, or clears it.
    Pick(NodeId, Option<NodeId>),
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
struct Frame<'a> {
    id: WidgetId,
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
    /// The eyedropper's session, which an object row starts.
    picking: &'a mut Picking,
}

impl Modifiers {
    /// The objects the menu of `modifier`'s object row lists this frame, while open.
    #[cfg(test)]
    pub(super) fn found(&self, modifier: NodeId) -> Vec<NodeId> {
        (self.views.iter())
            .find(|view| view.node == modifier)
            .map_or_else(Vec::new, |view| view.picker.found())
    }

    /// Shows the tab down `stack` for path object `object`, under `id`, editing it through
    /// `editing`, its object rows' eyedropper picking in `picking`; its menus open inside
    /// `window`.
    pub(super) fn show(
        &mut self,
        ui: &mut Ui<'_>,
        (id, window, style): (WidgetId, Rect, Style),
        stack: &mut Stack,
        editing: &mut Editing<'_>,
        (object, picking): (NodeId, &mut Picking),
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
            .take_while(|&&modifier| !is_copying(document, modifier))
            .count();
        let mut frame = Frame {
            id,
            window,
            left: stack.left,
            right: stack.right,
            style,
            is_idle,
            is_movable,
            shaping,
            count: chain.len(),
            asked: None,
            picking,
        };
        // Add Modifier, across the column.
        let at = stack.take(ui.styles().property_group.row_height);
        let items = (KINDS.each_ref()).map(|kind| MenuItem::action(kind.name()).icon(kind.icon));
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

impl Frame<'_> {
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
        let (window, asked, picking) = (self.window, &mut self.asked, &mut *self.picking);
        let ModifierView {
            panel,
            fields,
            picker,
            ..
        } = view;
        let shown = CollapsiblePanel::new(key, panel, kind.name())
            .icon(kind.icon)
            .trailing(3.0 * side + 2.0 * gap)
            .show(ui, at, |ui, rect| {
                let mut rows = group(ui, rect);
                if let Some(picked) = kind.picked {
                    // Its label in the same column as the fields'.
                    let label = PropertyGroup::label_width(ui, &[tr(picked.label)]);
                    let widest = inputs::widest_label(ui, kind.node, kind.fields).max(label);
                    rows = rows.fit_label(widest);
                    let row = (key.with(part::PICKED), &mut rows, window);
                    let read = (node, picked);
                    let pickers = (&mut *picker, &mut *picking);
                    if let Some(chosen) = picker::row(ui, row, editing, read, pickers) {
                        *asked = Some(Asked::Pick(node, chosen.object()));
                    }
                }
                let place = inputs::Place {
                    id: key.with(part::FIELDS),
                    rows: &mut rows,
                    window,
                    lengths: Lengths::of_document(editing.session.document()),
                };
                let target = inputs::Target::Node(node);
                inputs::show(ui, place, editing, fields, (target, kind.fields));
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

/// Whether modifier `node` of `document` copies what its object draws, or another object.
fn is_copying(document: &Document, node: NodeId) -> bool {
    kinds::of(document, node).is_some_and(|kind| matches!(kind.node.family, Family::Instancing))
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
        Asked::Pick(modifier, picked) => {
            if let Some(how) = kinds::of(session.document(), modifier).and_then(|kind| kind.picked)
            {
                Edits::once(session, how.step, |document| {
                    (how.set)(document, modifier, picked)
                });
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
