//! What a panel's fields edit ([`super`]): one node's inputs, or the paints at one place across
//! the selected path objects, the lead's paint showing.
//!
//! - **Reading** gives the lead's value as the graph decides it, and whether another paint shows
//!   another ([`ops::input_of`]): its field then shows mixed. A vector's part is mixed on its
//!   own, the other part may be one value.
//! - **Setting** gives every paint the value ([`ops::set_input_at`]); a vector's part keeps each
//!   paint's other part ([`ops::edit_input_at`]). A color they all follow a swatch for recolors
//!   the swatch, and the colors following another are freed from it first. An input another
//!   link drives keeps its link, until its row unlinks every paint's at once.

use koebi_core::LinearRgba;
use koebi_doc::ops::{self, OpError, PaintPlace, PaintTargets, SharedInput};
use koebi_doc::{Document, NodeId, SocketRef, SwatchId, Value, transforms};

/// The paints at one place across path objects, the lead's first.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Across<'a> {
    targets: PaintTargets<'a>,
    place: PaintPlace,
    lead: NodeId,
    paints: &'a [NodeId],
}

impl<'a> Across<'a> {
    /// The paints `paints` at `place` in `targets`, as [`ops::paints_at`] found them this frame,
    /// the lead's first; `None` when there are none.
    pub(crate) fn new(
        targets: PaintTargets<'a>,
        place: PaintPlace,
        paints: &'a [NodeId],
    ) -> Option<Self> {
        let &lead = paints.first()?;
        Some(Self {
            targets,
            place,
            lead,
            paints,
        })
    }
}

/// What a panel's fields edit.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Target<'a> {
    /// One node's inputs.
    Node(NodeId),
    /// The paints at one place across path objects.
    Across(Across<'a>),
}

impl Target<'_> {
    /// The node whose inputs show: the lead's paint across path objects.
    pub(crate) const fn node(&self) -> NodeId {
        match self {
            Self::Node(node) => *node,
            Self::Across(across) => across.lead,
        }
    }

    /// The nodes it edits, the one shown first.
    fn nodes(&self) -> &[NodeId] {
        match self {
            Self::Node(node) => core::slice::from_ref(node),
            Self::Across(across) => across.paints,
        }
    }

    /// What its nodes show of input `input`; `None` when the node shown has no such input.
    pub(super) fn read(&self, document: &Document, input: usize) -> Option<SharedInput> {
        ops::input_of(document, self.nodes(), input)
    }

    /// Whether its nodes differ in the part `part` reads of input `input`'s value.
    pub(super) fn is_part_mixed(
        &self,
        document: &Document,
        input: usize,
        part: impl Fn(&Value) -> Option<f64>,
    ) -> bool {
        let graph = document.graph();
        // The value each shows, as the graph decides it, without what follows or drives it.
        let shown = |node: NodeId| {
            let socket = SocketRef::new(node, input);
            let value = transforms::input_value(graph, socket)
                .or_else(|| graph.node(node).and_then(|held| held.input(input)).cloned());
            value.as_ref().and_then(&part)
        };
        let (&first, others) = self.nodes().split_first().expect("a target has a node");
        let lead = shown(first);
        others.iter().any(|&node| shown(node) != lead)
    }

    /// Sets input `input` of its nodes to `value`.
    pub(super) fn set(
        &self,
        document: &mut Document,
        input: usize,
        value: Value,
    ) -> Result<(), OpError> {
        match self {
            Self::Node(node) => ops::set_property(document, *node, input, value),
            Self::Across(across) => {
                ops::set_input_at(document, &across.targets, across.place, input, &value).map(drop)
            }
        }
    }

    /// Sets input `input` of each of its nodes to what `edit` makes of the value it shows.
    pub(super) fn edit(
        &self,
        document: &mut Document,
        input: usize,
        edit: impl Fn(&Value) -> Option<Value>,
    ) -> Result<(), OpError> {
        match self {
            Self::Node(node) => {
                let made = ops::input_of(document, core::slice::from_ref(node), input)
                    .and_then(|shared| edit(&shared.value));
                made.map_or(Ok(()), |value| {
                    ops::set_property(document, *node, input, value)
                })
            }
            Self::Across(across) => {
                ops::edit_input_at(document, &across.targets, across.place, input, edit).map(drop)
            }
        }
    }

    /// Sets color input `input` of its nodes to `color`: the swatch they follow, if they all
    /// follow one.
    pub(super) fn set_color(
        &self,
        document: &mut Document,
        input: usize,
        color: LinearRgba,
    ) -> Result<(), OpError> {
        match self {
            Self::Node(node) => ops::set_color(document, *node, input, color),
            Self::Across(_) => self.set(document, input, Value::Color(color)),
        }
    }

    /// Makes color input `input` of its nodes follow swatch `id`.
    pub(super) fn follow(
        &self,
        document: &mut Document,
        input: usize,
        id: SwatchId,
    ) -> Result<(), OpError> {
        match self {
            Self::Node(node) => ops::follow_swatch(document, *node, input, id),
            Self::Across(across) => {
                ops::follow_swatch_at(document, &across.targets, across.place, input, id).map(drop)
            }
        }
    }

    /// Unlinks input `input` of its nodes where a link drives it, but a swatch a color follows:
    /// each keeps the value it showed.
    pub(super) fn unlink(&self, document: &mut Document, input: usize) -> Result<(), OpError> {
        match self {
            Self::Node(node) => ops::unlink_input(document, *node, input),
            Self::Across(across) => {
                ops::unlink_inputs_at(document, &across.targets, across.place, input).map(drop)
            }
        }
    }

    /// Frees color input `input` of its nodes from the swatches they follow, each keeping its
    /// color.
    pub(super) fn free(&self, document: &mut Document, input: usize) -> Result<(), OpError> {
        match self {
            Self::Node(node) => ops::free_color(document, *node, input),
            Self::Across(across) => {
                ops::free_colors_at(document, &across.targets, across.place, input).map(drop)
            }
        }
    }
}
