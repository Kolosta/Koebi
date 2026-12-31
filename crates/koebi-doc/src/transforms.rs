//! Objects' transforms: `world = space × parent_inverse × local` (ADR 0028), computed from the
//! chain each time, never stored and patched.
//!
//! An object's *space* is its Parent input's value when a valid link drives it, as evaluation
//! takes it: its parent's world transform when the link comes from another object
//! ([`parent`]), else the transform the node it comes from gives (a Transform node, read
//! through the values feeding it). Otherwise its space is the world transform of the object
//! holding it ([`holder`]: its group, the object it is clipped in, or the object it masks);
//! otherwise the identity. Its *local* transform is its location, rotation and scale, read as
//! evaluation reads them: through the valid links into them, else the values their inputs hold
//! ([`local`]).
//!
//! Each of those three parts can be locked ([`Locks`], in the object's settings): the editors'
//! transforms and fields leave a locked part as it is. The
//! operations of [`crate::ops`] still set them: a lock is the editors' policy, not a constraint.
//! A part a link drives ([`driven`]) is left as a locked one, and setting a placement keeps its
//! own value: what shows is the link's.

use std::collections::{BTreeMap, BTreeSet};

use koebi_geom::{Affine, Transform, Vector};

use crate::Value;
use crate::graph::{Graph, KindRef, NodeId, Settings, SocketRef};
use crate::kinds::{group_object, instance_object, layer_coverage, merge, page, path_object};

mod values;

pub use values::input_value;
use values::space_from;
pub(crate) use values::valid_source;

/// The input indexes of an object's placement: location, rotation, scale, parent.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Placement {
    pub(crate) location: usize,
    pub(crate) rotation: usize,
    pub(crate) scale: usize,
    pub(crate) parent: usize,
    /// Its opacity input.
    pub(crate) opacity: usize,
    /// Its visibility input.
    pub(crate) visible: usize,
    /// Its world transform output.
    pub(crate) world: usize,
    /// Its layer output.
    pub(crate) layer: usize,
    /// Its layer output in its own space, which instances show. `None` for an instance, which
    /// gives none: one of it shows its source.
    pub(crate) local_layer: Option<usize>,
    /// Its clip stack input: what it clips.
    pub(crate) clipped: usize,
    /// Its masks input.
    pub(crate) masks: usize,
}

/// The placement sockets of `node`, when it is an object.
pub(crate) fn placement(graph: &Graph, node: NodeId) -> Option<Placement> {
    let KindRef::Static(kind) = graph.node(node)?.kind() else {
        return None;
    };
    if kind.id == path_object::KIND.id {
        Some(Placement {
            location: path_object::LOCATION.index(),
            rotation: path_object::ROTATION.index(),
            scale: path_object::SCALE.index(),
            parent: path_object::PARENT.index(),
            opacity: path_object::OPACITY.index(),
            visible: path_object::VISIBLE.index(),
            world: path_object::WORLD.index(),
            layer: path_object::LAYER.index(),
            local_layer: Some(path_object::LOCAL_LAYER.index()),
            clipped: path_object::CLIPPED.index(),
            masks: path_object::MASKS.index(),
        })
    } else if kind.id == group_object::KIND.id {
        Some(Placement {
            location: group_object::LOCATION.index(),
            rotation: group_object::ROTATION.index(),
            scale: group_object::SCALE.index(),
            parent: group_object::PARENT.index(),
            opacity: group_object::OPACITY.index(),
            visible: group_object::VISIBLE.index(),
            world: group_object::WORLD.index(),
            layer: group_object::LAYER.index(),
            local_layer: Some(group_object::LOCAL_LAYER.index()),
            clipped: group_object::CLIPPED.index(),
            masks: group_object::MASKS.index(),
        })
    } else if kind.id == instance_object::KIND.id {
        Some(Placement {
            location: instance_object::LOCATION.index(),
            rotation: instance_object::ROTATION.index(),
            scale: instance_object::SCALE.index(),
            parent: instance_object::PARENT.index(),
            opacity: instance_object::OPACITY.index(),
            visible: instance_object::VISIBLE.index(),
            world: instance_object::WORLD.index(),
            layer: instance_object::LAYER.index(),
            local_layer: None,
            clipped: instance_object::CLIPPED.index(),
            masks: instance_object::MASKS.index(),
        })
    } else {
        None
    }
}

/// An object's local transform, from its location, rotation and scale as evaluation reads them:
/// through the valid links into them, else their own values. What gives none takes
/// evaluation's default: a location of zero, a rotation of 0, a scale of 1. `None` for a node
/// that is not an object.
pub fn local(graph: &Graph, object: NodeId) -> Option<Transform> {
    let sockets = placement(graph, object)?;
    let read = |index: usize| input_value(graph, SocketRef::new(object, index));
    let vector = |index: usize, default: Vector| match read(index) {
        Some(Value::Vector(v)) => v,
        _ => default,
    };
    let rotation = match read(sockets.rotation) {
        Some(Value::Float(angle)) => angle,
        _ => 0.0,
    };
    Some(Transform {
        location: vector(sockets.location, Vector::ZERO),
        rotation,
        scale: vector(sockets.scale, Vector::new(1.0, 1.0)),
    })
}

/// An object's parent inverse: the inverse of its parent's world transform when it was
/// parented.
pub fn parent_inverse(graph: &Graph, object: NodeId) -> Affine {
    match graph.node(object).map(|node| &node.settings) {
        Some(Settings::Object { parent_inverse, .. }) => *parent_inverse,
        _ => Affine::IDENTITY,
    }
}

/// The parts of an object's placement that transforms leave as they are. The object still
/// follows its space, and parts left free still change: an object whose rotation is locked
/// still goes round a pivot it is turned about, without turning itself.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Locks {
    /// Its location.
    pub location: bool,
    /// Its rotation.
    pub rotation: bool,
    /// Its scale.
    pub scale: bool,
}

impl Locks {
    /// The parts locked in `self` or in `other`.
    #[must_use]
    pub const fn union(self, other: Self) -> Self {
        Self {
            location: self.location || other.location,
            rotation: self.rotation || other.rotation,
            scale: self.scale || other.scale,
        }
    }

    /// `after` with the parts locked kept as they are in `before`, `after` written first as
    /// `before` is ([`Transform::written_as`]): a placement decomposed from a turn or a scale
    /// of a flipped object comes back flipped as it was, and its parts are its own.
    #[must_use]
    pub fn keep(self, before: Transform, after: Transform) -> Transform {
        let after = after.written_as(before);
        Transform {
            location: if self.location {
                before.location
            } else {
                after.location
            },
            rotation: if self.rotation {
                before.rotation
            } else {
                after.rotation
            },
            scale: if self.scale {
                before.scale
            } else {
                after.scale
            },
        }
    }
}

/// The parts of `object`'s placement that a valid link drives: what shows is the link's value
/// ([`local`]). The editors' transforms and fields leave them as they are, as locked parts,
/// and setting a placement keeps their own values. None for a node that is not an object.
pub fn driven(graph: &Graph, object: NodeId) -> Locks {
    let Some(sockets) = placement(graph, object) else {
        return Locks::default();
    };
    let linked = |index: usize| valid_source(graph, SocketRef::new(object, index)).is_some();
    Locks {
        location: linked(sockets.location),
        rotation: linked(sockets.rotation),
        scale: linked(sockets.scale),
    }
}

/// The parts of `object`'s placement locked: none for a node that is not an object.
pub fn locks(graph: &Graph, object: NodeId) -> Locks {
    match graph.node(object).map(|node| &node.settings) {
        Some(Settings::Object { locks, .. }) => *locks,
        _ => Locks::default(),
    }
}

/// The output `object`'s Parent input reads: the source of the valid link into it, another
/// object's world transform ([`parent`]) or any node's transform. `None` when no valid link
/// drives it, or for a node that is not an object: its space is then what holds it.
pub fn parent_source(graph: &Graph, object: NodeId) -> Option<SocketRef> {
    let sockets = placement(graph, object)?;
    valid_source(graph, SocketRef::new(object, sockets.parent)).map(|(from, _)| from)
}

/// The object `object` has as parent: the object its Parent input reads ([`parent_source`]).
/// `None` when that input reads no object.
pub fn parent(graph: &Graph, object: NodeId) -> Option<NodeId> {
    parent_source(graph, object)
        .map(|from| from.node)
        .filter(|&source| placement(graph, source).is_some())
}

/// Whether a valid link drives `input`: evaluation reads the link, not the input's own value,
/// which a property editor then leaves as it is. An invalid link (a cycle, a type that does not
/// convert) drives nothing.
pub fn is_driven(graph: &Graph, input: SocketRef) -> bool {
    valid_source(graph, input).is_some()
}

/// The output the valid link into `input` leaves: where the value of an input a link drives
/// comes from. `None` when no valid link enters it.
pub fn source(graph: &Graph, input: SocketRef) -> Option<SocketRef> {
    valid_source(graph, input).map(|(from, _)| from)
}

/// The object holding `object`, which it lies under when no link drives its Parent input
/// ([`parent_source`]): the group whose stack its layer enters, the object whose clip stack it enters, or the object it
/// masks (its layer's coverage among that object's masks). The first its layer feeds; `None`
/// when none does.
pub fn holder(graph: &Graph, object: NodeId) -> Option<NodeId> {
    let sockets = placement(graph, object)?;
    graph
        .links_from(SocketRef::new(object, sockets.layer))
        .find_map(|link| stack_holder(graph, link.to.node).or_else(|| masked(graph, link.to.node)))
}

/// The object whose objects `stack` (a Merge) holds: the group whose content it is, or the
/// object whose clip stack it is, the first it feeds. `None` for a page's stack alone, or a
/// node that is no Merge.
pub fn stack_holder(graph: &Graph, stack: NodeId) -> Option<NodeId> {
    held_by(graph, stack).map(|to| to.node)
}

/// The input `stack` (a Merge) enters of the object holding its objects ([`stack_holder`]): a
/// group's content, or an object's clip stack ([`clips`]).
pub(crate) fn held_by(graph: &Graph, stack: NodeId) -> Option<SocketRef> {
    if !is_kind(graph, stack, merge::KIND.id) {
        return None;
    }
    graph
        .links_from(SocketRef::new(stack, merge::LAYER.index()))
        .map(|link| link.to)
        .find(|to| holds_stack(graph, *to))
}

/// Whether input `to` holds a stack of objects: a group's content, or an object's clip stack.
pub(crate) fn holds_stack(graph: &Graph, to: SocketRef) -> bool {
    clips(graph, to)
        || (to.index == group_object::CONTENT.index()
            && is_kind(graph, to.node, group_object::KIND.id))
}

/// Whether input `to` holds what an object clips: its clip stack.
pub(crate) fn clips(graph: &Graph, to: SocketRef) -> bool {
    placement(graph, to.node).is_some_and(|sockets| sockets.clipped == to.index)
}

/// `object`'s layer in its own space, which an instance of it shows. `None` for an instance,
/// which gives none, and for a node that is no object.
pub(crate) fn local_layer(graph: &Graph, object: NodeId) -> Option<SocketRef> {
    let output = placement(graph, object)?.local_layer?;
    Some(SocketRef::new(object, output))
}

/// The object whose layer in its own space `from` is ([`local_layer`]).
pub(crate) fn of_local_layer(graph: &Graph, from: SocketRef) -> Option<NodeId> {
    (local_layer(graph, from.node) == Some(from)).then_some(from.node)
}

/// The object `coverage`, a Layer coverage, masks: the first object whose masks it enters.
/// `None` for another node, or a coverage that masks no object.
pub fn masked(graph: &Graph, coverage: NodeId) -> Option<NodeId> {
    if !is_kind(graph, coverage, layer_coverage::KIND.id) {
        return None;
    }
    graph
        .links_from(SocketRef::new(coverage, layer_coverage::COVERAGE.index()))
        .map(|link| link.to)
        .find(|to| placement(graph, to.node).is_some_and(|sockets| sockets.masks == to.index))
        .map(|to| to.node)
}

/// The objects that hold `object` ([`holder`]), nearest first. A loop of holders stops before
/// the first met again.
pub fn holders(graph: &Graph, object: NodeId) -> impl Iterator<Item = NodeId> + '_ {
    let mut seen = BTreeSet::from([object]);
    core::iter::successors(Some(object), move |&current| {
        holder(graph, current).filter(|up| seen.insert(*up))
    })
    .skip(1)
}

/// The stack (a Merge) `object`'s layer enters: its page's or its group's. `None` when it
/// enters none.
pub fn stack_of(graph: &Graph, object: NodeId) -> Option<NodeId> {
    let sockets = placement(graph, object)?;
    graph
        .links_from(SocketRef::new(object, sockets.layer))
        .map(|link| link.to.node)
        .find(|stack| is_kind(graph, *stack, merge::KIND.id))
}

/// The page whose stack holds `object`, directly or through the objects that hold it
/// ([`holder`]). `None` for an object in no page's stack: one kept aside to feed others (an
/// instance's source, a pattern's motif), or in a loop of holders. Allocates nothing.
pub fn page_of(graph: &Graph, object: NodeId) -> Option<NodeId> {
    // A loop of holders is found as Brent finds one, as in [`world`].
    let (mut held, mut mark, mut steps, mut power) = (object, object, 0_u32, 1_u32);
    while let Some(up) = holder(graph, held) {
        if up == mark {
            return None;
        }
        held = up;
        steps += 1;
        if steps == power {
            (mark, steps, power) = (held, 0, power.saturating_mul(2));
        }
    }
    let stack = stack_of(graph, held)?;
    graph
        .links_from(SocketRef::new(stack, merge::LAYER.index()))
        .map(|link| link.to.node)
        .find(|&page| is_kind(graph, page, page::KIND.id))
}

/// The object `object` lies under directly: its parent, else the object holding it
/// ([`holder`]). The first of its [`ancestors`]. `None` when another node drives its Parent
/// input ([`parent_source`]): it lies in that node's space, under no object.
pub fn above(graph: &Graph, object: NodeId) -> Option<NodeId> {
    match parent_source(graph, object) {
        Some(_) => parent(graph, object),
        None => holder(graph, object),
    }
}

/// The objects whose parent is `object` ([`parent`]), in the graph's order: found down the
/// links from its world transform.
pub fn children(graph: &Graph, object: NodeId) -> Vec<NodeId> {
    let Some(sockets) = placement(graph, object) else {
        return Vec::new();
    };
    let linked = graph.links_from(SocketRef::new(object, sockets.world));
    let mut children: Vec<NodeId> = linked
        .map(|link| link.to.node)
        .filter(|&child| parent(graph, child) == Some(object))
        .collect();
    children.sort_unstable();
    children.dedup();
    children
}

/// What every object lies under directly ([`above`]), by object.
pub fn hierarchy(graph: &Graph) -> BTreeMap<NodeId, NodeId> {
    let objects = graph.nodes().map(crate::Node::id);
    objects
        .filter_map(|object| Some((object, above(graph, object)?)))
        .collect()
}

pub(crate) fn is_kind(graph: &Graph, node: NodeId, id: &str) -> bool {
    graph.node(node).is_some_and(|n| n.kind().id() == id)
}

/// An object's space: its Parent input's value when a link drives it ([`parent_source`]),
/// else its group's world transform, else the identity ([`world`]).
pub fn space(graph: &Graph, object: NodeId) -> Affine {
    match parent_source(graph, object) {
        Some(from) => space_from(graph, from),
        None => holder(graph, object).map_or(Affine::IDENTITY, |up| world(graph, up)),
    }
}

/// An object's world transform: `space × parent_inverse × local`, up the objects it lies
/// under ([`above`]) to one in no object's space, then that one's space (the transform a node
/// driving its Parent input gives, or the identity). The identity for a node that is not an
/// object. Allocates nothing, as [`input_value`].
///
/// A chain that loops (two objects each clipped into the other) stops before the first object
/// met again, as evaluation does: those under the loop are drawn where this places them.
pub fn world(graph: &Graph, object: NodeId) -> Affine {
    let Some(mut world) = placed(graph, object) else {
        return Affine::IDENTITY;
    };
    // Brent's walk: a mark left at each power of two steps, which the walk meets again once
    // the mark lies on a loop and the power reaches the loop's length.
    let (mut current, mut mark, mut steps, mut power) = (object, object, 0_usize, 1_usize);
    while let Some(up) = above(graph, current) {
        if up == mark {
            return looping(graph, object, steps + 1);
        }
        let Some(placed) = placed(graph, up) else {
            return world;
        };
        world = placed * world;
        current = up;
        steps += 1;
        if steps == power {
            (mark, steps, power) = (current, 0, power.saturating_mul(2));
        }
    }
    parent_source(graph, current).map_or(world, |from| space_from(graph, from) * world)
}

/// The world transform of `object`, whose chain loops `length` objects long: the objects
/// before the first met again. Two walks a loop apart meet where it starts.
fn looping(graph: &Graph, object: NodeId, length: usize) -> Affine {
    let next = |node: NodeId| above(graph, node).unwrap_or(node);
    let mut ahead = object;
    for _ in 0..length {
        ahead = next(ahead);
    }
    // Before the loop: as many as walk until both meet.
    let (mut behind, mut before) = (object, 0);
    while behind != ahead {
        (behind, ahead, before) = (next(behind), next(ahead), before + 1);
    }
    let mut world = Affine::IDENTITY;
    let mut current = object;
    for _ in 0..before + length {
        let Some(placed) = placed(graph, current) else {
            break;
        };
        world = placed * world;
        current = next(current);
    }
    world
}

/// `parent_inverse × local` of `object`: its world transform in its space. `None` when it is
/// no object.
fn placed(graph: &Graph, object: NodeId) -> Option<Affine> {
    Some(parent_inverse(graph, object) * local(graph, object)?.to_affine())
}

/// The objects `object` lies under, nearest first: its parent, its parent's parent, or its
/// group when no link drives its Parent input, and so on ([`above`]). The walk ends at an
/// object whose Parent another node drives, and at a cycle of parents.
pub fn ancestors(graph: &Graph, object: NodeId) -> impl Iterator<Item = NodeId> + '_ {
    let mut seen = BTreeSet::from([object]);
    core::iter::successors(Some(object), move |&current| {
        above(graph, current).filter(|next| seen.insert(*next))
    })
    .skip(1)
}

/// What moves `object`'s location by a motion in the world: the inverse of the linear part of
/// its space and parent inverse. `None` when that cannot be inverted (a scale of zero up the
/// chain).
pub fn world_to_location(graph: &Graph, object: NodeId) -> Option<Affine> {
    let [a, b, c, d, _, _] = (space(graph, object) * parent_inverse(graph, object)).coefficients;
    Affine::new([a, b, c, d, 0.0, 0.0]).inverse()
}

/// Whether two transforms place everything within `tolerance` of each other.
pub fn close(a: Affine, b: Affine, tolerance: f64) -> bool {
    let probe = |affine: Affine| {
        [
            Vector::new(0.0, 0.0),
            Vector::new(1.0, 0.0),
            Vector::new(0.0, 1.0),
        ]
        .map(|v| affine.apply(v.to_point()))
    };
    probe(a)
        .iter()
        .zip(probe(b))
        .all(|(p, q)| p.distance(q) <= tolerance)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::kinds::{ALL, object_info, transform};
    use crate::value::SocketType;

    /// Every declared output a placement input can take (a number, a vector, a transform, or
    /// what converts to one) is one the static reader computes as evaluation does: a kind
    /// declaring another must teach `values::output_in` its value, or `local` and `world` would place
    /// objects away from where they are drawn.
    #[test]
    fn the_static_reader_reads_every_output_a_placement_can_take() {
        let known = [
            (transform::KIND.id, transform::TRANSFORM.index()),
            (path_object::KIND.id, path_object::WORLD.index()),
            (group_object::KIND.id, group_object::WORLD.index()),
            (instance_object::KIND.id, instance_object::WORLD.index()),
            (
                crate::kinds::swatch::KIND.id,
                crate::kinds::swatch::COLOR.index(),
            ),
            (object_info::KIND.id, object_info::TRANSFORM.index()),
            (object_info::KIND.id, object_info::LOCATION.index()),
            (object_info::KIND.id, object_info::ROTATION.index()),
            (object_info::KIND.id, object_info::SCALE.index()),
        ];
        // What Geometry Info measures, it evaluates.
        let measured = crate::kinds::geometry_info::KIND.id;
        for kind in ALL {
            for output in kind.outputs {
                let placeable = matches!(
                    output.ty,
                    SocketType::Bool
                        | SocketType::Int
                        | SocketType::Float
                        | SocketType::Vector
                        | SocketType::Color
                        | SocketType::Transform
                );
                // What a kind computes from its inputs alone, the reader computes too: from
                // their initial values here.
                let initial = |index: usize| kind.inputs.get(index).map(|i| i.initial.value());
                let computed = crate::kinds::computes(kind)
                    && crate::kinds::computed(kind, output.index, initial).is_some();
                assert!(
                    !placeable
                        || computed
                        || kind.id == measured
                        || known.contains(&(kind.id, output.index)),
                    "{}'s output {} ({:?}) is not read by the static reader",
                    kind.id,
                    output.name,
                    output.ty
                );
            }
        }
    }
}
