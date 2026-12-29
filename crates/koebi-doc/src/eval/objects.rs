//! What object inputs give (ADR 0042): the object a reference names, resolved in the scope that
//! holds the reference, and the nodes that read it, Object Info and Path Data.
//!
//! - **Resolved where held:** an object input with no link gives the object's world transform,
//!   its placement, its layer and its geometry, in its own space and in the world, all at once.
//!   A use of a node group passes that data into its group, whose graph holds no reference.
//! - **Read as the object's outputs are:** the node holding the reference reads the object's
//!   world transform, its layer and its geometry's parts: a path object's, each member's of a
//!   group, an instance's source's and the instance's place ([`referred_keys`]). What changes
//!   any of them reaches it, the object hidden or not.
//! - **Resolved once for each change:** while none of those outputs changed, the object
//!   resolved is the same as last time, so that what it passes into a node group's use is seen
//!   unchanged there and evaluates nothing again.
//! - **Geometry:** a path object's path; an instance's source's, placed by the instance; a
//!   group's members', nested groups included, side by side.

use std::sync::Arc;

use koebi_geom::{Affine, Contours, Transform, Vector};

use super::{Context, Evaluator, Key, LayerValue, Out, valid_links};
use crate::graph::{NodeId, SocketRef};
use crate::kinds::{group_object, instance_object, merge, object_info, path_object};
use crate::transforms;
use crate::value::{ObjectSpace, Value};

/// What an object input gives: the object it refers to, as the scope holding the reference
/// evaluates it.
#[derive(Debug)]
pub(super) struct Referred {
    /// The object.
    pub(super) object: NodeId,
    /// Its world transform.
    world: Affine,
    /// Its placement in its parent's space.
    placement: Affine,
    /// What it draws, placed in the world.
    layer: Arc<LayerValue>,
    /// Its geometry in its own space.
    local: Arc<Contours>,
    /// Its geometry placed in the world.
    placed: Arc<Contours>,
}

impl Referred {
    /// Its geometry in `space`.
    pub(super) fn geometry(&self, space: ObjectSpace) -> &Arc<Contours> {
        match space {
            ObjectSpace::Local => &self.local,
            ObjectSpace::World => &self.placed,
        }
    }
}

/// A part of an object's geometry placed in the world: a path object's, or an instance's
/// source's placed by the instance.
#[derive(Clone, Copy)]
enum Placed {
    /// A path object, its world geometry.
    Path(NodeId),
    /// An instance, and the path object it shows, whose own geometry it places.
    Instance { instance: NodeId, source: NodeId },
}

/// What resolving `object` reads ([`Evaluator::referred`]), into `reads`: its world transform
/// and its layer; a path object's own geometry; then each part of its placed geometry, an
/// instance's world among them. A hidden group or instance reads its members or its source
/// for its geometry alone: what changes them reaches what refers to it all the same.
pub(super) fn referred_keys(context: &Context<'_>, object: NodeId, reads: &mut Vec<Key>) {
    let graph = context.graph();
    if let Some(sockets) = transforms::placement(graph, object) {
        reads.extend([(object, sockets.world), (object, sockets.layer)]);
    }
    if transforms::is_kind(graph, object, path_object::KIND.id) {
        reads.push((object, path_object::LOCAL_GEOMETRY.index()));
    }
    let mut parts = Vec::new();
    placed_parts(context, object, &mut parts, &mut Vec::new());
    for part in parts {
        match part {
            Placed::Path(path) => reads.push((path, path_object::WORLD_GEOMETRY.index())),
            Placed::Instance { instance, source } => {
                reads.push((source, path_object::LOCAL_GEOMETRY.index()));
                if let Some(sockets) = transforms::placement(graph, instance) {
                    reads.push((instance, sockets.world));
                }
            }
        }
    }
}

/// The parts of `object`'s geometry placed in the world, into `parts`: a path object, an
/// instance showing a path object, a group's members', nested groups included. `seen` keeps a
/// loop of groups from going round.
fn placed_parts(
    context: &Context<'_>,
    object: NodeId,
    parts: &mut Vec<Placed>,
    seen: &mut Vec<NodeId>,
) {
    if seen.contains(&object) {
        return;
    }
    seen.push(object);
    let graph = context.graph();
    if transforms::is_kind(graph, object, path_object::KIND.id) {
        parts.push(Placed::Path(object));
    } else if transforms::is_kind(graph, object, instance_object::KIND.id) {
        let shown = SocketRef::new(object, instance_object::SOURCE.index());
        let source = valid_links(context, shown)
            .next()
            .map(|(_, from)| from.node);
        if let Some(source) = source
            && transforms::is_kind(graph, source, path_object::KIND.id)
        {
            parts.push(Placed::Instance {
                instance: object,
                source,
            });
        }
    } else if transforms::is_kind(graph, object, group_object::KIND.id) {
        for member in members(context, object) {
            placed_parts(context, member, parts, seen);
        }
    }
}

/// An object as it was last resolved: what it read, and the versions they had then.
#[derive(Clone, Debug)]
pub(super) struct Resolved {
    reads: Vec<(Key, u64)>,
    referred: Arc<Referred>,
}

impl Evaluator {
    /// What object input `index` of `node` refers to, by its own value: the object resolved,
    /// or nothing for none and for what is no object of the graph holding it: anything inside
    /// a group, whose graph holds no object. While nothing it reads changed, the same as last
    /// time: a use of a node group passing it on sees it unchanged.
    pub(super) fn referred(&mut self, context: &Context<'_>, node: NodeId, index: usize) -> Out {
        let Some(object) = context.graph().reference(SocketRef::new(node, index)) else {
            return Out::None;
        };
        let mut reads = Vec::new();
        referred_keys(context, object, &mut reads);
        for &(read, output) in &reads {
            self.pull(context, read, output);
        }
        let version = |this: &Self, key: &Key| this.cache.get(key).map_or(0, |entry| entry.version);
        if let Some(last) = self.resolved.get(&object)
            && last.reads.len() == reads.len()
            && (last.reads.iter().zip(&reads))
                .all(|((was, at), key)| was == key && *at == version(self, key))
        {
            return Out::Object(Arc::clone(&last.referred));
        }
        let referred = Arc::new(self.resolve(context, object));
        let reads = reads.iter().map(|key| (*key, version(self, key))).collect();
        let resolved = Resolved {
            reads,
            referred: Arc::clone(&referred),
        };
        self.resolved.insert(object, resolved);
        Out::Object(referred)
    }

    /// Object `object` resolved: its world transform, its placement, its layer and its
    /// geometry, from the outputs [`referred_keys`] names, pulled already.
    fn resolve(&mut self, context: &Context<'_>, object: NodeId) -> Referred {
        let graph = context.graph();
        let sockets = transforms::placement(graph, object);
        let world = match sockets.map(|sockets| self.pull(context, object, sockets.world).0) {
            Some(Out::Value(Value::Transform(world))) => world,
            _ => Affine::IDENTITY,
        };
        let layer = match sockets.map(|sockets| self.pull(context, object, sockets.layer).0) {
            Some(Out::Layer(layer)) => layer,
            _ => Arc::new(LayerValue::Empty),
        };
        let placement = self.placement(context, object);
        let mut parts = Vec::new();
        placed_parts(context, object, &mut parts, &mut Vec::new());
        // One path object's own geometry, or an instance's source's, kept as it is.
        let placed = if let [Placed::Path(path)] = parts[..] {
            self.geometry(context, path, path_object::WORLD_GEOMETRY.index())
        } else {
            let mut placed = Contours::default();
            for part in &parts {
                self.place(context, *part, &mut placed);
            }
            Arc::new(placed)
        };
        let local = match parts[..] {
            [Placed::Path(path)] if path == object => {
                self.geometry(context, path, path_object::LOCAL_GEOMETRY.index())
            }
            [Placed::Instance { instance, source }] if instance == object => {
                self.geometry(context, source, path_object::LOCAL_GEOMETRY.index())
            }
            // Brought back into its own space, when its transform has an inverse.
            _ => Arc::new(
                world
                    .inverse()
                    .map_or_else(|| (*placed).clone(), |inward| placed.transformed(inward)),
            ),
        };
        Referred {
            object,
            world,
            placement,
            layer,
            local,
            placed,
        }
    }

    /// The geometry output `output` of path object `path` gives; none for anything else.
    fn geometry(&mut self, context: &Context<'_>, path: NodeId, output: usize) -> Arc<Contours> {
        match self.pull(context, path, output).0 {
            Out::Geometry(geometry) => geometry,
            _ => Arc::new(Contours::default()),
        }
    }

    /// Adds the geometry of `part` placed in the world to `into`.
    fn place(&mut self, context: &Context<'_>, part: Placed, into: &mut Contours) {
        match part {
            Placed::Path(path) => {
                let placed = self.geometry(context, path, path_object::WORLD_GEOMETRY.index());
                into.append((*placed).clone());
            }
            Placed::Instance { instance, source } => {
                let local = self.geometry(context, source, path_object::LOCAL_GEOMETRY.index());
                let world = transforms::placement(context.graph(), instance)
                    .map(|sockets| self.pull(context, instance, sockets.world).0);
                let world = match world {
                    Some(Out::Value(Value::Transform(world))) => world,
                    _ => Affine::IDENTITY,
                };
                into.append(local.transformed(world));
            }
        }
    }

    /// The placement of object `node` in its parent's space: its location, rotation and scale,
    /// after its parent's inverse.
    pub(super) fn placement(&mut self, context: &Context<'_>, node: NodeId) -> Affine {
        let graph = context.graph();
        let Some(sockets) = transforms::placement(graph, node) else {
            return Affine::IDENTITY;
        };
        let local = Transform {
            location: self
                .value(context, node, sockets.location)
                .unwrap_or(Vector::ZERO),
            rotation: self.value(context, node, sockets.rotation).unwrap_or(0.0),
            scale: self
                .value(context, node, sockets.scale)
                .unwrap_or(Vector::new(1.0, 1.0)),
        };
        transforms::parent_inverse(graph, node) * local.to_affine()
    }

    /// Output `output` of Object Info `node`.
    pub(super) fn object_info(
        &mut self,
        context: &Context<'_>,
        node: NodeId,
        output: usize,
    ) -> Out {
        let referred = match self.input(context, node, object_info::OBJECT.index()) {
            Out::Object(referred) => Some(referred),
            _ => None,
        };
        let space = self
            .value::<ObjectSpace>(context, node, object_info::SPACE.index())
            .unwrap_or_default();
        let transform = referred
            .as_ref()
            .map_or(Affine::IDENTITY, |referred| match space {
                ObjectSpace::Local => referred.placement,
                ObjectSpace::World => referred.world,
            });
        if output == object_info::GEOMETRY.index() {
            return referred.map_or(Out::None, |referred| {
                Out::Geometry(Arc::clone(referred.geometry(space)))
            });
        }
        if output == object_info::LAYER.index() {
            return referred.map_or(Out::None, |referred| {
                Out::Layer(Arc::clone(&referred.layer))
            });
        }
        object_info::transformed(transform, output).map_or(Out::None, Out::Value)
    }
}

/// The objects group `group` holds: those whose layers enter its stack.
fn members(context: &Context<'_>, group: NodeId) -> Vec<NodeId> {
    let graph = context.graph();
    let content = SocketRef::new(group, group_object::CONTENT.index());
    let mut found = Vec::new();
    for (_, from) in valid_links(context, content) {
        if transforms::is_kind(graph, from.node, merge::KIND.id) {
            let layers = SocketRef::new(from.node, merge::LAYERS.index());
            found.extend(
                valid_links(context, layers)
                    .map(|(_, from)| from.node)
                    .filter(|node| transforms::placement(graph, *node).is_some()),
            );
        } else if transforms::placement(graph, from.node).is_some() {
            found.push(from.node);
        }
    }
    found
}
