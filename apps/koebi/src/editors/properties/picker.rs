//! The row of an object a node reads ([`row`]): a Boolean's operand, an Along Path's content,
//! an instance's source, the object a path object takes its path from. It shows the object
//! field ([`object_field`]): the object in a dropdown listing those that may take its place,
//! those whose link or reference there would close no loop (path objects for [`ops::operands`],
//! groups too for [`ops::contents`] and [`ops::sources`]; any object for [`ops::referable`]),
//! its eyedropper, its select button and, where nothing may stand for it, its cross.
//!
//! - **Each choice is one undo step**, run by the panel showing the row; selecting the object is
//!   one step of the history, run by the row. While a gesture runs, the row waits, and its
//!   eyedropper gives up.
//! - **What a link drives** shows the object the link gives, dimmed; the panel shows the link's
//!   source below it.

use koebi_core::Rect;
use koebi_doc::kinds::path_data;
use koebi_doc::ops::{self, OpError};
use koebi_doc::{Document, NodeId, SocketRef, Value, transforms};
use koebi_i18n::{n_, tr};
use koebi_ui::{MenuState, PropertyGroup, Ui, WidgetId};

use crate::editors::object_field::{self, Listed, Look, Pressed};
use crate::editors::picking::Picking;
use crate::editors::placement::Editing;

/// The object a node reads, as its row shows it and sets it.
#[derive(Debug)]
pub(super) struct Picked {
    /// Its row's label, a message to translate.
    pub(super) label: &'static str,
    /// The object the node reads.
    pub(super) of: fn(&Document, NodeId) -> Option<NodeId>,
    /// The objects that may stand there, sorted by id.
    pub(super) candidates: fn(&Document, NodeId) -> Vec<NodeId>,
    /// Sets the object the node reads; `None` clears it.
    pub(super) set: fn(&mut Document, NodeId, Option<NodeId>) -> Result<(), OpError>,
    /// The name of the step that does it, a message to translate.
    pub(super) step: &'static str,
    /// The dropdown's tip, a message to translate.
    pub(super) tip: &'static str,
    /// The tip, to translate, of the cross clearing it, when the node may read nothing.
    pub(super) clear: Option<&'static str>,
    /// Whether a link drives what the node reads, which the row then shows dimmed.
    pub(super) is_driven: fn(&Document, NodeId) -> bool,
}

/// A Boolean's operand.
pub(super) const OPERAND: Picked = Picked {
    label: n_!("Operand"),
    of: ops::operand_of,
    candidates: ops::operands,
    set: ops::set_operand,
    step: n_!("Set Operand"),
    tip: n_!("The object the geometry is combined with"),
    clear: Some(n_!(
        "Combines the geometry with nothing: it passes unchanged"
    )),
    is_driven: |_, _| false,
};

/// An Along Path's content.
pub(super) const CONTENT: Picked = Picked {
    label: n_!("Content"),
    of: ops::copied_by,
    candidates: ops::contents,
    set: ops::set_copied,
    step: n_!("Set Content"),
    tip: n_!("The object copied along the path"),
    clear: Some(n_!(
        "Copies nothing: what the object draws passes unchanged"
    )),
    is_driven: |_, _| false,
};

/// An instance's source.
pub(super) const SOURCE: Picked = Picked {
    label: n_!("Source"),
    of: ops::source_of,
    candidates: ops::sources,
    set: |document, instance, source| match source {
        Some(source) => ops::set_source(document, instance, source),
        // An instance always shows an object.
        None => Ok(()),
    },
    step: n_!("Set Source"),
    tip: n_!("The object the instance shows"),
    clear: None,
    is_driven: |_, _| false,
};

/// The Object input of the path node making a path object's geometry (ADR 0042), if any.
fn path_input(document: &Document, object: NodeId) -> Option<SocketRef> {
    let node = ops::path_data_of(document, object)?;
    Some(SocketRef::new(node, path_data::OBJECT.index()))
}

/// The object a path object takes its path from (ADR 0042): its path node's Object input, or
/// what the link driving it gives.
pub(super) const PATH: Picked = Picked {
    label: n_!("Object"),
    of: |document, object| {
        let input = path_input(document, object)?;
        let graph = document.graph();
        if !transforms::is_driven(graph, input) {
            return graph.reference(input);
        }
        match transforms::input_value(graph, input) {
            // An object of the top graph, as a reference names one.
            Some(Value::Object(Some(given))) => ops::type_of(document, given).map(|_| given),
            _ => None,
        }
    },
    candidates: |document, object| {
        path_input(document, object).map_or_else(Vec::new, |input| ops::referable(document, input))
    },
    set: |document, object, chosen| {
        let input = path_input(document, object).ok_or(OpError::WrongKind(object))?;
        ops::refer(document, &[], input.node, input.index, chosen)
    },
    step: n_!("Set Object"),
    tip: n_!(
        "The object whose path the path object draws: its own points are kept, unused, while one is set"
    ),
    clear: Some(n_!("Draws the path object's own points")),
    is_driven: |document, object| {
        path_input(document, object)
            .is_some_and(|input| transforms::is_driven(document.graph(), input))
    },
};

/// What the person did with a row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Pick {
    /// Chose this object.
    Object(NodeId),
    /// Cleared it: the node reads nothing.
    Cleared,
}

impl Pick {
    /// The object chosen, `None` when cleared.
    pub(super) const fn object(self) -> Option<NodeId> {
        match self {
            Self::Object(object) => Some(object),
            Self::Cleared => None,
        }
    }
}

/// What a row keeps between frames: its menu, and the objects that may stand in it.
#[derive(Clone, Debug, Default)]
pub(super) struct PickerState {
    menu: MenuState,
    /// The node the row was last shown for: another one's starts closed.
    node: Option<NodeId>,
    listed: Listed,
}

impl PickerState {
    /// The objects its menu lists this frame, while open.
    #[cfg(test)]
    pub(super) fn found(&self) -> Vec<NodeId> {
        self.listed.found()
    }
}

/// The row of what `node` (a path object's modifier, a path object or an instance) reads as
/// `picked` says, in `rows`, under `id`, its menu inside `window`: the object field
/// ([`object_field::show`]), its eyedropper's session in `picking`. What the person chose, in
/// the menu or with the eyedropper; the select button selects the object at once, through
/// `editing`.
pub(super) fn row(
    ui: &mut Ui<'_>,
    (id, rows, window): (WidgetId, &mut PropertyGroup<'_>, Rect),
    editing: &mut Editing<'_>,
    (node, picked): (NodeId, &Picked),
    (state, picking): (&mut PickerState, &mut Picking),
) -> Option<Pick> {
    let session = &*editing.session;
    let document = session.document();
    if state.node != Some(node) {
        state.node = Some(node);
        state.menu.close();
    }
    let current = (picked.of)(document, node);
    let is_driven = (picked.is_driven)(document, node);
    let is_idle = session.owner().is_none() && !is_driven;
    if is_idle {
        state
            .listed
            .find(document, (node, 0), || (picked.candidates)(document, node));
    } else {
        state.menu.close();
    }
    let eyedropper = object_field::eyedropper(picking, (id, node), is_idle);
    let at = rows.row(ui, tr(picked.label));
    let look = Look {
        current: current.map(|current| object_field::shown(document, current)),
        is_enabled: !is_driven,
        is_picking: eyedropper.is_picking,
        tip: picked.tip,
        clear: picked.clear,
    };
    let pressed = object_field::show(ui, id, at, &mut state.menu, look);
    let chosen = state
        .listed
        .menu(ui, (id, &mut state.menu, window), document, current);
    match pressed {
        // While its session lasts, a press on it ends it before it sees it.
        Some(Pressed::Eyedropper) => {
            picking.start(eyedropper.asker, state.listed.allowed());
            None
        }
        Some(Pressed::Clear) => Some(Pick::Cleared),
        Some(Pressed::Select) => {
            if let Some(current) = current {
                object_field::select(editing.session, editing.owner, current);
            }
            None
        }
        None => chosen.or(eyedropper.picked).map(Pick::Object),
    }
}
