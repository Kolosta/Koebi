//! The modifiers of path objects ([ADR 0028], *Objects as clusters*): the nodes of an object's
//! two chains, each feeding the next alone.
//!
//! - **Its geometry chain** runs from its source to its Geometry input: what moves geometry
//!   (Transform, Translate, Rotate and Scale geometry nodes), Boolean and Offset geometry
//!   nodes, the first one its source feeds.
//! - **Its instancing chain** runs from what it draws (its Drawing output) to what it shows in
//!   its place (its Arranged input): Arrays, each copying what the one before gives, and Along
//!   Paths, each adding copies of another object's layer along the object's own geometry (its
//!   Path input linked from the object's Local geometry). Without one, its Arranged input is
//!   empty, and it shows what it draws.
//!
//! The geometry chain applies first. [`modifiers_into`] lists it, then the instancing chain,
//! each in the order it applies; [`add_modifier`] adds one at the end of its chain,
//! [`remove_modifier`] takes one out of it and [`move_modifier`] moves one within it;
//! [`set_operand`] picks the object a Boolean combines its geometry with, [`set_copied`] the
//! object an Along Path copies.
//!
//! A muted modifier passes what it takes on ([`super::set_muted`]): what the Modifiers tab calls
//! enabled. A Boolean reads its operand in its object's space, its Space input linked from the
//! object's world transform, which reads the object's placement alone; an instancing chain reads
//! the object's drawing, which reads its geometry and its paints alone, and an Along Path its
//! local geometry, which reads its geometry alone: no cycle
//! ([`crate::NodeKind::reads`]). [`bake`] keeps both chains' look when the object's transform
//! is applied.
//!
//! [ADR 0028]: https://github.com/Kolosta/Koebi/blob/develop/docs/adr/0028-document-as-a-typed-node-graph.md

mod bake;
mod moving;

pub(super) use bake::{bake_at_source, bake_copies, reads_world};
pub(super) use moving::{follow, insert, take};

use super::{
    Document, Edit, Graph, LinkStatus, NodeId, OpError, SocketRef, add, check_path_object, is_kind,
    link, transaction,
};
use crate::kind::{Family, NodeKind};
use crate::kinds::{
    along_path, array, boolean, offset, path_object, rotate_geometry, scale_geometry,
    transform_geometry, translate_geometry,
};

/// The modifier kinds Add Modifier offers, in its menu's order: the geometry modifiers, what
/// moves geometry first, then the instancing ones. Each takes what it changes at its first
/// input and gives the result at its first output.
pub const KINDS: [&NodeKind; 8] = [
    transform_geometry::KIND,
    translate_geometry::KIND,
    rotate_geometry::KIND,
    scale_geometry::KIND,
    boolean::KIND,
    offset::KIND,
    array::KIND,
    along_path::KIND,
];

/// The input of a modifier that takes what it changes: a geometry, or a layer.
pub(super) const INPUT: usize = 0;

/// The output of a modifier that gives what it makes of it.
pub(super) const RESULT: usize = 0;

const _: () = assert!(
    transform_geometry::GEOMETRY.index() == INPUT
        && translate_geometry::GEOMETRY.index() == INPUT
        && rotate_geometry::GEOMETRY.index() == INPUT
        && scale_geometry::GEOMETRY.index() == INPUT
        && boolean::GEOMETRY.index() == INPUT
        && offset::GEOMETRY.index() == INPUT
        && array::LAYER.index() == INPUT
        && along_path::LAYER.index() == INPUT
        && transform_geometry::RESULT.index() == RESULT
        && translate_geometry::RESULT.index() == RESULT
        && rotate_geometry::RESULT.index() == RESULT
        && scale_geometry::RESULT.index() == RESULT
        && boolean::RESULT.index() == RESULT
        && offset::RESULT.index() == RESULT
        && array::RESULT.index() == RESULT
        && along_path::RESULT.index() == RESULT,
    "a modifier takes what it changes and gives its result at the chain's sockets"
);

/// The longest chain walked: a guard, since a chain closing a loop through a link kept
/// invalid would go round.
pub(super) const MAX_CHAIN: usize = 1024;

/// One of the two chains of a path object's modifiers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Chain {
    /// Its geometry chain, into its Geometry input.
    Geometry,
    /// Its instancing chain, from its Drawing output into its Arranged input.
    Instancing,
}

impl Chain {
    /// The chain nodes of `kind` lie in, by its family; `None` for a kind that is no
    /// modifier's.
    fn of_kind(kind: &NodeKind) -> Option<Self> {
        Self::of_kind_id(kind.id)
    }

    /// The chain `node` lies in, by its kind; `None` for a node that is no modifier.
    pub(super) fn of(graph: &Graph, node: NodeId) -> Option<Self> {
        graph
            .node(node)
            .and_then(|found| Self::of_kind_id(found.kind().id()))
    }

    /// The chain of the kind `id` names: an instancing node's, or a geometry modifier's.
    fn of_kind_id(id: &str) -> Option<Self> {
        let kind = KINDS.iter().find(|kind| kind.id == id)?;
        Some(match kind.family {
            Family::Instancing => Self::Instancing,
            _ => Self::Geometry,
        })
    }

    /// The input of path object `object` the chain ends in.
    pub(super) const fn end(self, object: NodeId) -> SocketRef {
        match self {
            Self::Geometry => SocketRef::new(object, path_object::GEOMETRY.index()),
            Self::Instancing => SocketRef::new(object, path_object::ARRANGED.index()),
        }
    }

    /// What its first modifier copies when the chain is the object's own: the object's
    /// drawing, for an instancing chain. `None` for a geometry chain, whose source is a node.
    pub(super) const fn start(self, object: NodeId) -> Option<SocketRef> {
        match self {
            Self::Geometry => None,
            Self::Instancing => Some(SocketRef::new(object, path_object::DRAWING.index())),
        }
    }
}

/// Whether `node` is a modifier: a node of one of [`KINDS`].
#[must_use]
pub fn is_modifier(graph: &Graph, node: NodeId) -> bool {
    Chain::of(graph, node).is_some()
}

/// Whether `node` is a geometry modifier: what moves geometry, Boolean or Offset geometry.
pub(super) fn is_geometry_modifier(graph: &Graph, node: NodeId) -> bool {
    Chain::of(graph, node) == Some(Chain::Geometry)
}

/// Whether `modifier` gives its result to more than the next step of one chain: a modifier
/// shared by several objects, or read by another node besides. A chain holding one keeps its
/// order ([`move_modifier`]), and removing it from one object keeps it for the others
/// ([`remove_modifier`]).
#[must_use]
pub fn is_shared_modifier(doc: &Document, modifier: NodeId) -> bool {
    doc.graph()
        .links_from(SocketRef::new(modifier, RESULT))
        .nth(1)
        .is_some()
}

/// The node whose output feeds `input`: its first link's, kept invalid or not.
pub(super) fn feeding(graph: &Graph, input: SocketRef) -> Option<SocketRef> {
    let id = graph.links_into(input).first()?;
    graph.link_of(*id).map(|link| link.from)
}

/// The modifiers of `which` chain of path object `object`, walking up from the object: the
/// last one applied first. It stops at the first node that is no modifier of that chain (the
/// source, another object's geometry, the object's drawing), or at a modifier met again.
pub(super) fn chain(
    graph: &Graph,
    object: NodeId,
    which: Chain,
) -> impl Iterator<Item = NodeId> + '_ {
    let start = is_kind(graph, object, path_object::KIND.id).then(|| which.end(object));
    let mut next = start;
    let mut walked = 0;
    core::iter::from_fn(move || {
        let from = feeding(graph, next?)?;
        walked += 1;
        if walked > MAX_CHAIN || from.index != RESULT || Chain::of(graph, from.node) != Some(which)
        {
            next = None;
            return None;
        }
        next = Some(SocketRef::new(from.node, INPUT));
        Some(from.node)
    })
    .filter(move |node| *node != object)
}

/// Pushes the modifiers of `which` chain of `object` onto `out`, in the order they apply.
fn push_chain(graph: &Graph, object: NodeId, which: Chain, out: &mut Vec<NodeId>) {
    let start = out.len();
    for node in chain(graph, object, which) {
        // A loop through the chain: each modifier once.
        if out[start..].contains(&node) {
            break;
        }
        out.push(node);
    }
    out[start..].reverse();
}

/// Fills `out` with path object `object`'s modifiers in the order they apply: its geometry
/// chain's, first the one its source feeds, then its instancing chain's, first the one that
/// copies what it draws. Empty for an object of another kind. `out` is cleared first, and
/// reused without allocating once it is large enough.
pub fn modifiers_into(doc: &Document, object: NodeId, out: &mut Vec<NodeId>) {
    out.clear();
    push_chain(doc.graph(), object, Chain::Geometry, out);
    push_chain(doc.graph(), object, Chain::Instancing, out);
}

/// The modifiers of `which` chain of `object`, in the order they apply.
pub(super) fn chain_order(doc: &Document, object: NodeId, which: Chain) -> Vec<NodeId> {
    let mut out = Vec::new();
    push_chain(doc.graph(), object, which, &mut out);
    out
}

/// Adds a modifier of `kind` (one of [`KINDS`]) to path object `object`, applied last in its
/// chain, just before the object; returns it. The first copying modifier copies what the object
/// draws. A Boolean reads its operand in the object's space: its Space input is linked from the
/// object's world transform. An Along Path follows the object's own geometry, copying nothing
/// until [`set_copied`]. One undo step.
///
/// # Errors
///
/// When `object` is not a path object, `kind` is no modifier kind, or an edit fails.
pub fn add_modifier(
    doc: &mut Document,
    object: NodeId,
    kind: &'static NodeKind,
) -> Result<NodeId, OpError> {
    check_path_object(doc, object)?;
    let which = Chain::of_kind(kind).ok_or(OpError::Customized("no such modifier"))?;
    transaction(doc, "Add Modifier", |doc| {
        let end = which.end(object);
        let source = feeding(doc.graph(), end).or(which.start(object));
        if let Some(&id) = doc.graph().links_into(end).first() {
            doc.apply(Edit::Unlink(id))?;
        }
        let modifier = add(doc, kind)?;
        if let Some(source) = source {
            link(doc, source, SocketRef::new(modifier, INPUT), None, None)?;
        }
        link(doc, SocketRef::new(modifier, RESULT), end, None, None)?;
        if kind.id == boolean::KIND.id {
            let world = SocketRef::new(object, path_object::WORLD.index());
            let space = SocketRef::new(modifier, boolean::SPACE.index());
            link(doc, world, space, None, None)?;
        }
        if kind.id == along_path::KIND.id {
            let geometry = SocketRef::new(object, path_object::LOCAL_GEOMETRY.index());
            let path = SocketRef::new(modifier, along_path::PATH.index());
            link(doc, geometry, path, None, None)?;
        }
        Ok(modifier)
    })
}

/// The link out of `modifier` that continues `object`'s chain: into the next modifier, or the
/// object.
fn link_onward(doc: &Document, object: NodeId, modifier: NodeId) -> Result<crate::LinkId, OpError> {
    let which = Chain::of(doc.graph(), modifier).ok_or(OpError::Customized(
        "the modifier is not in the object's chain",
    ))?;
    let order = chain_order(doc, object, which);
    let at = order
        .iter()
        .position(|node| *node == modifier)
        .ok_or(OpError::Customized(
            "the modifier is not in the object's chain",
        ))?;
    let onward = match order.get(at + 1) {
        Some(next) => SocketRef::new(*next, INPUT),
        None => which.end(object),
    };
    doc.graph()
        .links_into(onward)
        .first()
        .copied()
        .ok_or(OpError::Customized(
            "the modifier is not in the object's chain",
        ))
}

/// Takes `modifier` out of path object `object`'s chain: what fed it feeds what it fed, but for
/// the object's drawing, which its emptied Arranged input shows. The node goes with its links,
/// unless it also feeds something else (a shared modifier), which keeps it. One undo step.
///
/// # Errors
///
/// When `object` is not a path object, `modifier` is not in its chain, or an edit fails.
pub fn remove_modifier(
    doc: &mut Document,
    object: NodeId,
    modifier: NodeId,
) -> Result<(), OpError> {
    check_path_object(doc, object)?;
    let onward = link_onward(doc, object, modifier)?;
    let into = doc
        .graph()
        .link_of(onward)
        .map(|link| link.to)
        .ok_or(OpError::Customized(
            "the modifier is not in the object's chain",
        ))?;
    let drawing = Chain::Instancing.start(object);
    let source = feeding(doc.graph(), SocketRef::new(modifier, INPUT))
        .filter(|source| !(Some(*source) == drawing && into == Chain::Instancing.end(object)));
    let is_shared = is_shared_modifier(doc, modifier);
    transaction(doc, "Remove Modifier", |doc| {
        if is_shared {
            doc.apply(Edit::Unlink(onward))?;
        } else {
            doc.apply(Edit::RemoveNode(modifier))?;
        }
        if let Some(source) = source {
            link(doc, source, into, None, None)?;
        }
        Ok(())
    })
}

/// Moves `modifier` to `position` among path object `object`'s modifiers, in the order
/// [`modifiers_into`] lists them (0: the first, which its source feeds). A modifier stays in
/// its own chain: a position past it ends at that chain's end, before it at its start. One undo
/// step; nothing changes when it is there already.
///
/// # Errors
///
/// When `object` is not a path object, `modifier` is not in its chain, one of the modifiers of
/// that chain also feeds something else (moving it would change what that shows:
/// [`OpError::Shared`]), or an edit fails.
pub fn move_modifier(
    doc: &mut Document,
    object: NodeId,
    modifier: NodeId,
    position: usize,
) -> Result<(), OpError> {
    check_path_object(doc, object)?;
    let not_in_chain = || OpError::Customized("the modifier is not in the object's chain");
    let which = Chain::of(doc.graph(), modifier).ok_or_else(not_in_chain)?;
    // The instancing chain comes after the geometry chain.
    let before = match which {
        Chain::Geometry => 0,
        Chain::Instancing => chain_order(doc, object, Chain::Geometry).len(),
    };
    let mut order = chain_order(doc, object, which);
    let at = order
        .iter()
        .position(|node| *node == modifier)
        .ok_or_else(not_in_chain)?;
    let position = position.saturating_sub(before).min(order.len() - 1);
    if position == at {
        return Ok(());
    }
    if order.iter().any(|node| is_shared_modifier(doc, *node)) {
        return Err(OpError::Shared);
    }
    let graph = doc.graph();
    let source = feeding(graph, SocketRef::new(order[0], INPUT));
    // The chain's links, the object's last: all are made again in the new order.
    let mut links: Vec<_> = order
        .iter()
        .filter_map(|node| graph.links_into(SocketRef::new(*node, INPUT)).first())
        .copied()
        .collect();
    let end = which.end(object);
    links.extend(graph.links_into(end).first().copied());
    let moved = order.remove(at);
    order.insert(position, moved);
    transaction(doc, "Move Modifier", |doc| {
        for id in links {
            doc.apply(Edit::Unlink(id))?;
        }
        let mut from = source;
        for node in &order {
            if let Some(from) = from {
                link(doc, from, SocketRef::new(*node, INPUT), None, None)?;
            }
            from = Some(SocketRef::new(*node, RESULT));
        }
        if let Some(from) = from {
            link(doc, from, end, None, None)?;
        }
        Ok(())
    })
}

/// Sets the object Boolean `modifier` combines its geometry with: `operand`'s world geometry,
/// or nothing (`None`), which leaves the geometry as it is. One undo step.
///
/// # Errors
///
/// When `modifier` is no Boolean, `operand` is no path object, the link would close a cycle
/// (the operand made from the Boolean's own result: [`OpError::Cycle`]), or an edit fails.
pub fn set_operand(
    doc: &mut Document,
    modifier: NodeId,
    operand: Option<NodeId>,
) -> Result<(), OpError> {
    let graph = doc.graph();
    if graph.node(modifier).is_none() {
        return Err(OpError::NoNode(modifier));
    }
    if !is_kind(graph, modifier, boolean::KIND.id) {
        return Err(OpError::WrongKind(modifier));
    }
    if let Some(operand) = operand {
        check_path_object(doc, operand)?;
    }
    let input = SocketRef::new(modifier, boolean::OPERAND.index());
    let from = operand.map(|operand| SocketRef::new(operand, path_object::WORLD_GEOMETRY.index()));
    if feeding(doc.graph(), input) == from {
        return Ok(());
    }
    transaction(doc, "Set Operand", |doc| {
        if let Some(&id) = doc.graph().links_into(input).first() {
            doc.apply(Edit::Unlink(id))?;
        }
        if let Some(from) = from {
            let id = link(doc, from, input, None, None)?;
            if matches!(doc.graph().status(id), Some(LinkStatus::Invalid(_))) {
                return Err(OpError::Cycle);
            }
        }
        Ok(())
    })
}

/// The object Boolean `modifier` combines its geometry with: the path object whose world
/// geometry feeds its operand. `None` without one, or when another node feeds it.
#[must_use]
pub fn operand_of(doc: &Document, modifier: NodeId) -> Option<NodeId> {
    let graph = doc.graph();
    let from = feeding(graph, SocketRef::new(modifier, boolean::OPERAND.index()))?;
    (from.index == path_object::WORLD_GEOMETRY.index()
        && is_kind(graph, from.node, path_object::KIND.id))
    .then_some(from.node)
}

/// Sets the object Along Path `modifier` copies: `content`'s own layer, as an instance shows
/// it, or nothing (`None`), which leaves what its chain gives as it is. One undo step.
///
/// # Errors
///
/// When `modifier` is no Along Path, `content` is no path object, the link would close a cycle
/// (the content made from the Along Path's own result: its object, or an object showing it,
/// [`OpError::Cycle`]), or an edit fails.
pub fn set_copied(
    doc: &mut Document,
    modifier: NodeId,
    content: Option<NodeId>,
) -> Result<(), OpError> {
    let graph = doc.graph();
    if graph.node(modifier).is_none() {
        return Err(OpError::NoNode(modifier));
    }
    if !is_kind(graph, modifier, along_path::KIND.id) {
        return Err(OpError::WrongKind(modifier));
    }
    if let Some(content) = content {
        check_path_object(doc, content)?;
    }
    let input = SocketRef::new(modifier, along_path::CONTENT.index());
    let from = content.map(|content| SocketRef::new(content, path_object::LOCAL_LAYER.index()));
    if feeding(doc.graph(), input) == from {
        return Ok(());
    }
    transaction(doc, "Set Content", |doc| {
        if let Some(&id) = doc.graph().links_into(input).first() {
            doc.apply(Edit::Unlink(id))?;
        }
        if let Some(from) = from {
            let id = link(doc, from, input, None, None)?;
            if matches!(doc.graph().status(id), Some(LinkStatus::Invalid(_))) {
                return Err(OpError::Cycle);
            }
        }
        Ok(())
    })
}

/// The object Along Path `modifier` copies: the path object whose own layer feeds its content.
/// `None` without one, or when another node feeds it.
#[must_use]
pub fn copied_by(doc: &Document, modifier: NodeId) -> Option<NodeId> {
    let graph = doc.graph();
    let from = feeding(graph, SocketRef::new(modifier, along_path::CONTENT.index()))?;
    (from.index == path_object::LOCAL_LAYER.index()
        && is_kind(graph, from.node, path_object::KIND.id))
    .then_some(from.node)
}
