//! Objects' transforms: `world = space × parent_inverse × local` (ADR 0028), computed from the
//! chain each time, never stored and patched.
//!
//! An object's *space* is its parent's world transform when it has a parent (a valid link into
//! its Parent input from another object's world transform); otherwise its group's world
//! transform when it lies in a group; otherwise the identity. Its *local* transform is its
//! location, rotation and scale: the values its inputs hold (inputs driven by links are
//! evaluated by #261).
//!
//! Each of those three parts can be locked ([`Locks`], in the object's settings): the editors'
//! transforms and fields leave a locked part as it is, as Blender's transform locks do. The
//! operations of [`crate::ops`] still set them: a lock is the editors' policy, not a constraint.

use std::collections::{BTreeMap, BTreeSet};

use koebi_geom::{Affine, Transform, Vector};

use crate::graph::{Graph, KindRef, LinkStatus, NodeId, Settings, SocketRef};
use crate::kinds::{group_object, instance_object, merge, page, path_object};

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
        })
    } else {
        None
    }
}

/// An object's local transform, from its location, rotation and scale.
pub fn local(graph: &Graph, object: NodeId) -> Option<Transform> {
    let sockets = placement(graph, object)?;
    let node = graph.node(object)?;
    let vector = |index: usize| match node.input(index) {
        Some(crate::Value::Vector(v)) => Some(*v),
        _ => None,
    };
    let rotation = match node.input(sockets.rotation) {
        Some(crate::Value::Float(angle)) => *angle,
        _ => return None,
    };
    Some(Transform {
        location: vector(sockets.location)?,
        rotation,
        scale: vector(sockets.scale)?,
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

/// The parts of `object`'s placement locked: none for a node that is not an object.
pub fn locks(graph: &Graph, object: NodeId) -> Locks {
    match graph.node(object).map(|node| &node.settings) {
        Some(Settings::Object { locks, .. }) => *locks,
        _ => Locks::default(),
    }
}

/// The object `object` has as parent: the source of a valid link into its Parent input.
pub fn parent(graph: &Graph, object: NodeId) -> Option<NodeId> {
    let sockets = placement(graph, object)?;
    let statuses = graph.statuses();
    graph
        .links_into(SocketRef::new(object, sockets.parent))
        .iter()
        .filter(|id| matches!(statuses.get(id), Some(LinkStatus::Valid(_))))
        .filter_map(|id| graph.link_of(*id))
        .map(|link| link.from.node)
        .find(|source| placement(graph, *source).is_some())
}

/// The group object whose stack `object`'s layer enters, if any.
pub fn group_of(graph: &Graph, object: NodeId) -> Option<NodeId> {
    let sockets = placement(graph, object)?;
    graph
        .links_from(SocketRef::new(object, sockets.layer))
        .find_map(|link| group_drawing(graph, link.to.node))
}

/// The group object `stack` (a Merge) is the content of, the first one it feeds: what the
/// objects entering it lie under ([`group_of`]). `None` for a page's stack alone, or a node that
/// is no Merge.
pub fn group_drawing(graph: &Graph, stack: NodeId) -> Option<NodeId> {
    if !is_kind(graph, stack, merge::KIND.id) {
        return None;
    }
    graph
        .links_from(SocketRef::new(stack, merge::LAYER.index()))
        .map(|link| link.to.node)
        .find(|group| is_kind(graph, *group, group_object::KIND.id))
}

/// The groups that hold `object`, nearest first. A loop of groups stops before the first met
/// again.
pub fn groups(graph: &Graph, object: NodeId) -> impl Iterator<Item = NodeId> + '_ {
    let mut seen = BTreeSet::from([object]);
    core::iter::successors(Some(object), move |&current| {
        group_of(graph, current).filter(|group| seen.insert(*group))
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

/// The page whose stack holds `object`, directly or through the groups that hold it. `None` for
/// an object in no page's stack: one kept aside to feed others (an instance's source, a
/// pattern's motif), or in a loop of groups. Allocates nothing.
pub fn page_of(graph: &Graph, object: NodeId) -> Option<NodeId> {
    // A loop of groups is found as Brent finds one, as in [`world`].
    let (mut held, mut mark, mut steps, mut power) = (object, object, 0_u32, 1_u32);
    while let Some(group) = group_of(graph, held) {
        if group == mark {
            return None;
        }
        held = group;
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

/// The object `object` lies under directly: its parent, else its group. The first of its
/// [`ancestors`].
pub fn above(graph: &Graph, object: NodeId) -> Option<NodeId> {
    parent(graph, object).or_else(|| group_of(graph, object))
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

/// An object's space: its parent's world transform, else its group's, else the identity
/// ([`world`]).
pub fn space(graph: &Graph, object: NodeId) -> Affine {
    above(graph, object).map_or(Affine::IDENTITY, |up| world(graph, up))
}

/// An object's world transform: `space × parent_inverse × local`, up the objects it lies
/// under ([`above`]) to one in no space, or to one whose location, rotation or scale is not a
/// value. The identity for a node that is not an object. Allocates nothing.
///
/// A chain that loops (a group parented to one of its members) stops before the first object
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
    world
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
/// no object, or its location, rotation or scale is not a value.
fn placed(graph: &Graph, object: NodeId) -> Option<Affine> {
    Some(parent_inverse(graph, object) * local(graph, object)?.to_affine())
}

/// The objects `object` lies under, nearest first: its parent, its parent's parent, or its
/// group when it has no parent, and so on. A cycle of parents ends the walk.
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
