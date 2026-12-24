//! The geometry modifiers of path objects ([ADR 0028], *Objects as clusters*): the nodes of an
//! object's geometry chain between its source and the object, each feeding the next alone.
//!
//! - [`modifiers_into`] lists them in the order they apply, the first one its source feeds;
//! - [`add_modifier`] adds one last, just before the object, [`remove_modifier`] takes one out
//!   of the chain and [`move_modifier`] moves one within it;
//! - [`set_operand`] picks the object a Boolean combines its geometry with.
//!
//! A muted modifier passes its geometry on ([`super::set_muted`]): what the Modifiers tab calls
//! enabled. A Boolean reads its operand in its object's space, its Space input linked from the
//! object's world transform, which reads the object's placement alone: no cycle
//! ([`crate::NodeKind::reads`]).
//!
//! [ADR 0028]: https://github.com/Kolosta/Koebi/blob/develop/docs/adr/0028-document-as-a-typed-node-graph.md

use koebi_geom::Affine;

use super::{
    Document, Edit, Graph, LinkStatus, NodeId, OpError, SocketRef, add, bake_into,
    check_path_object, is_kind, link, set_input, transaction,
};
use crate::kind::NodeKind;
use crate::kinds::{boolean, offset, path_object, transform_geometry};
use crate::value::{SocketValue, Value};

/// The modifier kinds Add Modifier offers, in its menu's order. Each takes the geometry it
/// changes at its first input and gives the result at its first output.
pub const KINDS: [&NodeKind; 3] = [transform_geometry::KIND, boolean::KIND, offset::KIND];

/// The input of a modifier that takes the geometry it changes.
pub(super) const GEOMETRY: usize = 0;

/// The output of a modifier that gives what it makes of its geometry.
pub(super) const RESULT: usize = 0;

const _: () = assert!(
    transform_geometry::GEOMETRY.index() == GEOMETRY
        && boolean::GEOMETRY.index() == GEOMETRY
        && offset::GEOMETRY.index() == GEOMETRY
        && transform_geometry::RESULT.index() == RESULT
        && boolean::RESULT.index() == RESULT
        && offset::RESULT.index() == RESULT,
    "a modifier takes its geometry and gives its result at the chain's sockets"
);

/// The longest chain walked: a guard, since a chain closing a loop through a link kept
/// invalid would go round.
pub(super) const MAX_CHAIN: usize = 1024;

/// Whether `node` is a geometry modifier: a node of one of [`KINDS`].
#[must_use]
pub fn is_modifier(graph: &Graph, node: NodeId) -> bool {
    KINDS.iter().any(|kind| is_kind(graph, node, kind.id))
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
fn feeding(graph: &Graph, input: SocketRef) -> Option<SocketRef> {
    let id = graph.links_into(input).first()?;
    graph.link_of(*id).map(|link| link.from)
}

/// The modifiers of path object `object`, walking up its geometry chain from the object: the
/// last one applied first. It stops at the first node that is no modifier's result (the
/// source, another object's geometry), or at a modifier met again.
fn chain(graph: &Graph, object: NodeId) -> impl Iterator<Item = NodeId> + '_ {
    let start = is_kind(graph, object, path_object::KIND.id)
        .then(|| SocketRef::new(object, path_object::GEOMETRY.index()));
    let mut next = start;
    let mut walked = 0;
    core::iter::from_fn(move || {
        let from = feeding(graph, next?)?;
        walked += 1;
        if walked > MAX_CHAIN || from.index != RESULT || !is_modifier(graph, from.node) {
            next = None;
            return None;
        }
        next = Some(SocketRef::new(from.node, GEOMETRY));
        Some(from.node)
    })
    .filter(move |node| *node != object)
}

/// Fills `out` with path object `object`'s modifiers in the order they apply: first the one its
/// source feeds, last the one feeding the object. Empty for an object of another kind. `out` is
/// cleared first, and reused without allocating once it is large enough.
pub fn modifiers_into(doc: &Document, object: NodeId, out: &mut Vec<NodeId>) {
    out.clear();
    let graph = doc.graph();
    for node in chain(graph, object) {
        // A loop through the chain: each modifier once.
        if out.contains(&node) {
            break;
        }
        out.push(node);
    }
    out.reverse();
}

/// The modifiers of `object` in the order they apply ([`modifiers_into`]).
fn modifiers(doc: &Document, object: NodeId) -> Vec<NodeId> {
    let mut out = Vec::new();
    modifiers_into(doc, object, &mut out);
    out
}

/// Adds a modifier of `kind` (one of [`KINDS`]) to path object `object`, applied last, just
/// before the object; returns it. A Boolean reads its operand in the object's space: its Space
/// input is linked from the object's world transform. One undo step.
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
    if !KINDS.iter().any(|known| known.id == kind.id) {
        return Err(OpError::Customized("no such modifier"));
    }
    transaction(doc, "Add Modifier", |doc| {
        let geometry = SocketRef::new(object, path_object::GEOMETRY.index());
        let source = feeding(doc.graph(), geometry);
        if let Some(&id) = doc.graph().links_into(geometry).first() {
            doc.apply(Edit::Unlink(id))?;
        }
        let modifier = add(doc, kind)?;
        if let Some(source) = source {
            link(doc, source, SocketRef::new(modifier, GEOMETRY), None, None)?;
        }
        link(doc, SocketRef::new(modifier, RESULT), geometry, None, None)?;
        if kind.id == boolean::KIND.id {
            let world = SocketRef::new(object, path_object::WORLD.index());
            let space = SocketRef::new(modifier, boolean::SPACE.index());
            link(doc, world, space, None, None)?;
        }
        Ok(modifier)
    })
}

/// The link out of `modifier` that continues `object`'s chain: into the next modifier's
/// geometry, or the object's.
fn link_onward(doc: &Document, object: NodeId, modifier: NodeId) -> Result<crate::LinkId, OpError> {
    let order = modifiers(doc, object);
    let at = order
        .iter()
        .position(|node| *node == modifier)
        .ok_or(OpError::Customized(
            "the modifier is not in the object's chain",
        ))?;
    let onward = match order.get(at + 1) {
        Some(next) => SocketRef::new(*next, GEOMETRY),
        None => SocketRef::new(object, path_object::GEOMETRY.index()),
    };
    doc.graph()
        .links_into(onward)
        .first()
        .copied()
        .ok_or(OpError::Customized(
            "the modifier is not in the object's chain",
        ))
}

/// Takes `modifier` out of path object `object`'s chain: what fed it feeds what it fed. The
/// node goes with its links, unless it also feeds something else (a shared modifier), which
/// keeps it. One undo step.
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
    let source = feeding(doc.graph(), SocketRef::new(modifier, GEOMETRY));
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

/// Moves `modifier` to `position` in path object `object`'s chain, in the order modifiers
/// apply (0: the first, which its source feeds). One undo step; nothing changes when it is
/// there already.
///
/// # Errors
///
/// When `object` is not a path object, `modifier` is not in its chain, one of its modifiers
/// also feeds something else (moving it would change what that shows: [`OpError::Shared`]),
/// or an edit fails.
pub fn move_modifier(
    doc: &mut Document,
    object: NodeId,
    modifier: NodeId,
    position: usize,
) -> Result<(), OpError> {
    check_path_object(doc, object)?;
    let mut order = modifiers(doc, object);
    let at = order
        .iter()
        .position(|node| *node == modifier)
        .ok_or(OpError::Customized(
            "the modifier is not in the object's chain",
        ))?;
    let position = position.min(order.len() - 1);
    if position == at {
        return Ok(());
    }
    if order.iter().any(|node| is_shared_modifier(doc, *node)) {
        return Err(OpError::Shared);
    }
    let graph = doc.graph();
    let source = feeding(graph, SocketRef::new(order[0], GEOMETRY));
    // The chain's links, the object's last: all are made again in the new order.
    let mut links: Vec<_> = order
        .iter()
        .filter_map(|node| graph.links_into(SocketRef::new(*node, GEOMETRY)).first())
        .copied()
        .collect();
    let object_geometry = SocketRef::new(object, path_object::GEOMETRY.index());
    links.extend(graph.links_into(object_geometry).first().copied());
    let moved = order.remove(at);
    order.insert(position, moved);
    transaction(doc, "Move Modifier", |doc| {
        for id in links {
            doc.apply(Edit::Unlink(id))?;
        }
        let mut from = source;
        for node in &order {
            if let Some(from) = from {
                link(doc, from, SocketRef::new(*node, GEOMETRY), None, None)?;
            }
            from = Some(SocketRef::new(*node, RESULT));
        }
        if let Some(from) = from {
            link(doc, from, object_geometry, None, None)?;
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

/// Whether a modifier of path object `object`'s chain reads the object's world transform: a
/// Boolean reading its operand in the object's space.
pub(super) fn reads_world(graph: &Graph, object: NodeId) -> bool {
    let world = SocketRef::new(object, path_object::WORLD.index());
    graph.links_from(world).any(|link| {
        is_modifier(graph, link.to.node) && chain(graph, object).any(|node| node == link.to.node)
    })
}

/// The scale of `affine` when it scales both axes alike, turned or mirrored: what lengths in
/// its space grow by. `None` for a stretch or a skew.
fn uniform_scale(affine: Affine) -> Option<f64> {
    let [a, b, c, d, _, _] = affine.coefficients;
    let size = a.hypot(b);
    let tolerance = 1e-9 * size.max(1.0);
    let is_turned = (a - d).abs() <= tolerance && (b + c).abs() <= tolerance;
    let is_mirrored = (a + d).abs() <= tolerance && (b - c).abs() <= tolerance;
    (is_turned || is_mirrored).then_some(size)
}

/// Moves path object `object`'s geometry by `baked` at its chain's source, for a chain that
/// reads the object's space ([`reads_world`]): that space moves by `baked` too, so what the
/// chain reads in it stays where it is. Each transform modifier is conjugated, so that it moves
/// what it moved as before, and each Offset's distance grows as lengths do. The source takes
/// `baked` when it is the chain's alone and can take it exactly, else a Transform geometry node
/// of its own does, just after it. Returns how many Offsets could not keep their look: under a
/// stretch or a skew, which no distance grows alike, their distance takes the mean scale.
///
/// # Errors
///
/// When a modifier of the chain gives its result to something else too, which would move
/// with it ([`OpError::Shared`]), `baked` cannot be undone ([`OpError::Degenerate`]), a link
/// drives a transform modifier's transform or an Offset's distance ([`OpError::Driven`]), or an
/// edit fails.
pub(super) fn bake_at_source(
    doc: &mut Document,
    object: NodeId,
    baked: Affine,
) -> Result<usize, OpError> {
    let order = modifiers(doc, object);
    if order.iter().any(|node| is_shared_modifier(doc, *node)) {
        return Err(OpError::Shared);
    }
    let inverse = baked.inverse().ok_or(OpError::Degenerate)?;
    let scale = uniform_scale(baked);
    let mean = baked.determinant().abs().sqrt();
    let mut unkept = 0;
    let mut changed = Vec::new();
    let graph = doc.graph();
    for node in &order {
        let is_transform = is_kind(graph, *node, transform_geometry::KIND.id);
        let input = if is_transform {
            transform_geometry::TRANSFORM.index()
        } else if is_kind(graph, *node, offset::KIND.id) {
            offset::DISTANCE.index()
        } else {
            continue;
        };
        if !graph.links_into(SocketRef::new(*node, input)).is_empty() {
            return Err(OpError::Driven);
        }
        let current = graph.node(*node).and_then(|node| node.input(input));
        let value = if is_transform {
            let current = current
                .and_then(Affine::from_value)
                .unwrap_or(Affine::IDENTITY);
            Value::Transform(baked * current * inverse)
        } else {
            unkept += usize::from(scale.is_none());
            let current = current.and_then(f64::from_value).unwrap_or(0.0);
            Value::Float(current * scale.unwrap_or(mean))
        };
        changed.push((*node, input, value));
    }
    for (node, input, value) in changed {
        set_input(doc, node, input, value)?;
    }
    let Some(&first) = order.first() else {
        return Ok(unkept);
    };
    let into = SocketRef::new(first, GEOMETRY);
    let Some(&id) = doc.graph().links_into(into).first() else {
        return Ok(unkept);
    };
    let source = doc
        .graph()
        .link_of(id)
        .map(|link| link.from)
        .ok_or(OpError::Customized("the chain has no source"))?;
    if doc.graph().links_from(source).count() == 1 && bake_into(doc, source.node, baked)? {
        return Ok(unkept);
    }
    doc.apply(Edit::Unlink(id))?;
    let moved = add(doc, transform_geometry::KIND)?;
    let transform = transform_geometry::TRANSFORM.index();
    set_input(doc, moved, transform, Value::Transform(baked))?;
    link(
        doc,
        source,
        SocketRef::new(moved, transform_geometry::GEOMETRY.index()),
        None,
        None,
    )?;
    link(
        doc,
        SocketRef::new(moved, transform_geometry::RESULT.index()),
        into,
        None,
        None,
    )?;
    Ok(unkept)
}
