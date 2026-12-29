//! The object field of a node's input ([`field`], ADR 0042): the field Properties' object rows
//! show too ([`crate::editors::object_field`]), right of its label.
//!
//! - **It reads** the input's reference, an object of the top graph; one no longer an object
//!   reads as none. Its menu lists what [`ops::referable`] gives, found again only while it is
//!   open, and the eyedropper may pick the same.
//! - **What it answers** waits until the nodes are drawn ([`States::apply`]): an object chosen,
//!   picked or cleared is one step named as the input; the select button's object is selected,
//!   one step of the history.
//! - **One menu opens at a time** among the fields ([`super::Shared`]).

use koebi_core::Rect;
use koebi_doc::{Document, NodeId, SocketRef, ops};
use koebi_i18n::n_;
use koebi_ui::{MenuState, Ui, WidgetId};

use super::{Answered, States};
use crate::editors::object_field::{self, Look, Pressed};
use crate::editors::picking::Picking;

/// What object fields read and pick with: the document, whose top graph holds the objects they
/// list, and the eyedropper's session.
pub(in crate::editors::node_graph) struct Objects<'a> {
    pub(in crate::editors::node_graph) document: &'a Document,
    pub(in crate::editors::node_graph) picking: &'a mut Picking,
}

impl Objects<'_> {
    /// The same, borrowed for a shorter while.
    pub(in crate::editors::node_graph) fn reborrow(&mut self) -> Objects<'_> {
        Objects {
            document: self.document,
            picking: &mut *self.picking,
        }
    }
}

/// Shows object field `id` of input `input` of `node`, in `place`, its menu inside `bounds`,
/// listing and picking the objects through `objects`, and records in `states` what it answered:
/// an object chosen, picked or cleared, or selected.
pub(super) fn field(
    ui: &mut Ui<'_>,
    id: WidgetId,
    (node, input): (NodeId, usize),
    (place, bounds): (Rect, Rect),
    (states, objects): (&mut States, Objects<'_>),
) {
    let Objects { document, picking } = objects;
    // A reference to what is no longer an object reads as none.
    let current = document.graph().reference(SocketRef::new(node, input));
    let is_idle = states.is_idle;
    let eyedropper = object_field::eyedropper(picking, (id, node), is_idle);
    let referable = || ops::referable(document, SocketRef::new(node, input));
    // The open menu is its field's; the others show closed, and cannot open meanwhile: a press
    // outside the menu reaches nothing else.
    let is_its = states.menu.is_its(id);
    let mut spare = None;
    let menu = if is_its {
        &mut states.menu.state
    } else {
        spare.insert(MenuState::default())
    };
    let look = Look {
        current: current.map(|object| object_field::shown(document, object)),
        is_enabled: is_idle,
        is_picking: eyedropper.is_picking,
        tip: n_!("The object the node reads"),
        clear: Some(n_!("Reads no object")),
    };
    let pressed = object_field::show(ui, id, place, menu, look);
    let mut chosen = None;
    if is_its && states.menu.shown(id) {
        states.listed.find(document, (node, input), referable);
        let at = (id, &mut states.menu.state, bounds);
        chosen = states.listed.menu(ui, at, document, current);
    }
    let answered = match pressed {
        Some(Pressed::Eyedropper) => {
            picking.start(eyedropper.asker, &referable());
            None
        }
        Some(Pressed::Select) => {
            states.selected = current;
            None
        }
        Some(Pressed::Clear) => Some(None),
        None => chosen.or(eyedropper.picked).map(Some),
    };
    if let Some(object) = answered.filter(|&object| object != current) {
        states.answer(id, (node, input), Answered::Refer(object));
    }
}
