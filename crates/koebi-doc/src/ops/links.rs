//! Value inputs a link drives, as the property editors show them (ADR 0028, *the Properties,
//! Fill, Stroke and Strokes & Fills editors*): where the value comes from ([`link_source`]), the
//! object holding the node it comes from ([`holding_object`]), and freeing the input
//! ([`unlink_input`]), or the inputs of the paints at one place across path objects
//! ([`unlink_inputs_at`]).
//!
//! - **The source** of an input is the output its valid link leaves. A link kept invalid drives
//!   nothing (evaluation takes the input's own value): the input then has no source.
//! - **The holding object** of a node is the object whose cluster holds it: the object itself,
//!   or the object its geometry, paint, layer or mask goes to, through the first valid link of
//!   each node on the way into what makes up a node (an inspector reading it, which any data
//!   enters, is no way). A node group's use and a kind this version does not know are ways
//!   like any node. A node that only drives values (a Transform node, a Swatch node) belongs
//!   to no object.
//! - **Unlinking** gives the input the value it showed as its own, so that nothing moves; a
//!   Swatch node goes with its link when it fed nothing else, as freeing a color does
//!   ([`super::free_color`]). Another node stays, linked or not: it may be linked again. An
//!   object's parent is no value to unlink: *Clear Parent* keeps it where it is in the world.

use super::places::{PaintPlace, PaintTargets, paints_at};
use super::swatches::lone_swatch;
use super::{Document, Edit, OpError, check_path_object, followed_swatch, set_input, transaction};
use crate::graph::{Graph, KindRef, LinkStatus, NodeId, SocketRef};
use crate::kind::Family;
use crate::transforms::{self, placement};
use crate::value::SocketType;

/// Where the value of an input a link drives comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LinkSource {
    /// The output the link leaves.
    pub output: SocketRef,
    /// The object holding that output's node ([`holding_object`]), if one does.
    pub object: Option<NodeId>,
}

/// Where the value of `input` comes from, when a valid link drives it.
#[must_use]
pub fn link_source(doc: &Document, input: SocketRef) -> Option<LinkSource> {
    let output = transforms::source(doc.graph(), input)?;
    Some(LinkSource {
        output,
        object: holding_object(doc, output.node),
    })
}

/// The object whose cluster holds `node`: the object itself, or the one its geometry, paint,
/// layer or mask goes to. `None` for a node that only drives values, and for one whose way
/// ends before an object.
#[must_use]
pub fn holding_object(doc: &Document, node: NodeId) -> Option<NodeId> {
    let graph = doc.graph();
    let mut current = node;
    // The structural links close no cycle: the way ends within as many steps as there are
    // nodes.
    for _ in 0..=graph.node_count() {
        let kind = graph.node(current)?.kind();
        if matches!(kind, KindRef::Static(kind) if kind.family == Family::Object) {
            return Some(current);
        }
        current = (0..kind.output_count())
            .filter(|&index| kind.output(index).is_some_and(is_structural))
            .find_map(|index| next_on_way(graph, SocketRef::new(current, index)))?;
    }
    None
}

/// Whether what a socket of type `ty` carries makes up an object (its geometry, paints, layer
/// or masks) rather than drives a value.
const fn is_structural(ty: SocketType) -> bool {
    matches!(
        ty,
        SocketType::Geometry | SocketType::Paint | SocketType::Layer | SocketType::Coverage
    )
}

/// The node the first valid link out of `output` into a structural input enters: what that
/// output makes up. An input of any type (an inspector's) only reads it.
fn next_on_way(graph: &Graph, output: SocketRef) -> Option<NodeId> {
    let statuses = graph.statuses();
    graph
        .links_from(output)
        .filter(|link| matches!(statuses.get(&link.id), Some(LinkStatus::Valid(_))))
        .find(|link| {
            graph
                .node(link.to.node)
                .and_then(|node| node.kind().input(link.to.index))
                .is_some_and(|(ty, _)| is_structural(ty))
        })
        .map(|link| link.to.node)
}

/// The inputs of an object's placement and compositing that links may drive.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PlacementInputs {
    /// Its location.
    pub location: SocketRef,
    /// Its rotation.
    pub rotation: SocketRef,
    /// Its scale.
    pub scale: SocketRef,
    /// Its space: a parent's world transform, or any transform a link gives.
    pub parent: SocketRef,
    /// Its own opacity.
    pub opacity: SocketRef,
    /// Whether it shows.
    pub visible: SocketRef,
}

/// The inputs of `object`'s placement and compositing; `None` for a node that is not an
/// object.
#[must_use]
pub fn placement_inputs(doc: &Document, object: NodeId) -> Option<PlacementInputs> {
    let sockets = placement(doc.graph(), object)?;
    let input = |index: usize| SocketRef::new(object, index);
    Some(PlacementInputs {
        location: input(sockets.location),
        rotation: input(sockets.rotation),
        scale: input(sockets.scale),
        parent: input(sockets.parent),
        opacity: input(sockets.opacity),
        visible: input(sockets.visible),
    })
}

/// Unlinks input `index` of `node`, a value input: it keeps the value it showed as its own, and
/// a Swatch node linked into it goes when it fed nothing else. Nothing when no link enters it.
///
/// # Errors
///
/// When `node` does not exist ([`OpError::NoNode`]), the input holds no value (a geometry, a
/// paint, a layer, a mask) or is an object's parent ([`OpError::WrongKind`]), or an edit
/// fails; nothing changes then.
pub fn unlink_input(doc: &mut Document, node: NodeId, index: usize) -> Result<(), OpError> {
    let graph = doc.graph();
    let to = SocketRef::new(node, index);
    let held = graph.node(node).ok_or(OpError::NoNode(node))?;
    let is_value = match held.kind().input(index) {
        Some((ty, false)) => !is_structural(ty) && ty != SocketType::Any,
        _ => false,
    };
    let is_parent = placement(graph, node).is_some_and(|sockets| sockets.parent == index);
    if !is_value || is_parent {
        return Err(OpError::WrongKind(node));
    }
    // Each link goes, or the Swatch node it leaves when that fed nothing else.
    let edits: Vec<Edit> = (graph.links_into(to).iter())
        .map(|&id| lone_swatch(graph, id, to).map_or(Edit::Unlink(id), Edit::RemoveNode))
        .collect();
    if edits.is_empty() {
        return Ok(());
    }
    let shown = transforms::input_value(graph, to);
    transaction(doc, "Unlink input", |doc| {
        if let Some(value) = shown {
            set_input(doc, node, index, value)?;
        }
        for edit in edits {
            doc.apply(edit)?;
        }
        Ok(())
    })
}

/// Unlinks input `index` of the paints at `place` in `targets` that a link drives, but the
/// swatch a color follows, as one step: each keeps the value it showed ([`unlink_input`]).
/// Returns how many it unlinked.
///
/// # Errors
///
/// When the lead does not exist ([`OpError::NoNode`]), is no path object or holds no paint
/// there, the input holds no value ([`OpError::WrongKind`]), or an edit fails; nothing changes
/// then.
pub fn unlink_inputs_at(
    doc: &mut Document,
    targets: &PaintTargets<'_>,
    place: PaintPlace,
    index: usize,
) -> Result<usize, OpError> {
    check_path_object(doc, targets.lead)?;
    let found: Vec<NodeId> = paints_at(doc, targets, place)
        .map(|(_, paint)| paint)
        .collect();
    if found.is_empty() {
        return Err(OpError::WrongKind(targets.lead));
    }
    transaction(doc, "Unlink inputs", |doc| {
        let mut unlinked = 0;
        for paint in found {
            // A paint two objects share comes twice: unlinked once.
            let is_driven = transforms::is_driven(doc.graph(), SocketRef::new(paint, index));
            if is_driven && followed_swatch(doc, paint, index).is_none() {
                unlink_input(doc, paint, index)?;
                unlinked += 1;
            }
        }
        Ok(unlinked)
    })
}
