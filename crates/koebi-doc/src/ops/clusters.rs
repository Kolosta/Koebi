//! Clusters and their canonical form ([ADR 0028], *Customized clusters*): what operations make
//! of an object and keep so, input by input.
//!
//! - **Geometry** (a path object): a chain of its own, a source (path data, a rectangle, an
//!   ellipse, a polygon) then geometry modifiers, each node feeding the next alone; or another
//!   object's geometry, driving it.
//! - **Paints** (a path object): fills, strokes, pattern and instanced fills, each painting it
//!   alone.
//! - **Arranged** (a path object): nothing, or an instancing chain of its own, Arrays and Along
//!   Paths each feeding the next alone, the first copying what the object draws; an Along
//!   Path following the object's own geometry, copying nothing or a path object's own layer.
//! - **Content** (a group), **what it clips** (a path or instance object, when it clips
//!   something): a Merge of its own, its stack.
//! - **Masks**: Layer coverages of its own, each of another object's layer.
//! - **Source** (an instance): an object's local layer, which any number of instances show.
//! - **Its layer** enters one holder at most, a stack, a coverage among another object's masks
//!   or a group's content or what an object clips (that object's [`Deviation::Unstacked`]), and
//!   nothing else.
//!
//! Value inputs may be linked anywhere: driving a value from another node, or an object from a
//! parent, is an operation. Every link these inputs take is valid: one kept invalid, closing a
//! loop, is no operation's. [`customization`] lists how a cluster differs ([`Deviation`]);
//! [`reset_to_automatic`] makes it canonical again, every object no parent carries kept where it
//! is in the world.
//!
//! [ADR 0028]: https://github.com/Kolosta/Koebi/blob/develop/docs/adr/0028-document-as-a-typed-node-graph.md

use core::ops::ControlFlow;
use std::collections::BTreeSet;
use std::sync::Arc;

use koebi_geom::{Affine, Path};

use super::copies::ids_in_order;
use super::masks::drop_emptied;
use super::modifiers::Chain;
use super::{
    Document, Edit, LinkId, MergeEntry, NodeId, OpError, Settings, SocketRef, add, group_object,
    is_kind, keep_world, link, link_as, merge, path_data, path_object, placement, transaction,
    transforms,
};
use crate::graph::{Graph, Link, Node};
use crate::kinds::{along_path, layer_coverage, page};

mod walk;

use walk::{holds, valid, walk};

/// How an object's cluster differs from its canonical form, with what [`reset_to_automatic`]
/// does about it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Deviation {
    /// Its layer enters a node that holds no object, or a page's content straight, through
    /// this link, on its way to a stack: Reset puts it in that stack itself, just above where
    /// that way enters it, or only drops the link when it lies in a holder already. A group's
    /// content, a clip stack or a page's content entered straight first goes into a Merge. One
    /// whose way reaches no stack (it meets an object, or ends) lies in none then, as a motif
    /// or an instance's source kept aside does.
    Detour(LinkId),
    /// Its layer enters several holders: Reset keeps it in the first.
    Holders,
    /// This input is empty where its cluster needs a node: the geometry of a path object or of
    /// a geometry modifier, a group's content, which Reset gives an empty one; the layer of an
    /// instancing node, which Reset links to what the object draws; an Along Path's path, which
    /// Reset links to the object's own geometry.
    Missing(SocketRef),
    /// What clips into it or its content, through this link, is no Merge: Reset puts it in a
    /// Merge of its own.
    Unstacked(LinkId),
    /// The node this link comes from, part of its cluster, feeds other nodes too: Reset gives
    /// it its own copy, which takes what that node takes.
    Shared(LinkId),
    /// This link brings in what no operation puts there, a node of another kind or a link
    /// kept invalid: Reset drops it, as no canonical node shows the same.
    Foreign(LinkId),
}

/// How `object`'s cluster differs from its canonical form, its layer first, then its inputs in
/// order. Empty for a canonical cluster, or a node that is no object.
#[must_use]
pub fn customization(doc: &Document, object: NodeId) -> Vec<Deviation> {
    let mut found = Vec::new();
    let _ = walk(doc.graph(), object, &mut |deviation| {
        found.push(deviation);
        ControlFlow::Continue(())
    });
    found
}

/// Whether `object`'s cluster differs from its canonical form ([`customization`]). Allocates
/// nothing for a canonical cluster.
#[must_use]
pub fn is_customized(doc: &Document, object: NodeId) -> bool {
    walk(doc.graph(), object, &mut |_| ControlFlow::Break(())).is_break()
}

/// Makes the clusters of `objects` canonical again (Reset to Automatic), each [`Deviation`] as
/// it says, keeping what they show where a canonical cluster can show it: every object no
/// parent carries stays where it is in the world, one whose space cannot be inverted (a scale of
/// zero up its chain) aside, left as the repair leaves it. Repairing one may
/// customize another, an object whose layer a copied stack or mask takes too entering two
/// holders: those among `objects` are repaired in turn; the others stay so. One undo step, none
/// when all are canonical.
///
/// # Errors
///
/// [`OpError::NoNode`] or [`OpError::WrongKind`] when one is no object;
/// [`OpError::Customized`] when the repairs do not end, and nothing changed; or when an edit
/// fails.
pub fn reset_to_automatic(doc: &mut Document, objects: &[NodeId]) -> Result<(), OpError> {
    let graph = doc.graph();
    for &object in objects {
        if graph.node(object).is_none() {
            return Err(OpError::NoNode(object));
        }
        if placement(graph, object).is_none() {
            return Err(OpError::WrongKind(object));
        }
    }
    if !objects.iter().any(|&object| is_customized(doc, object)) {
        return Ok(());
    }
    transaction(doc, "Reset to Automatic", |doc| {
        // Each repair removes its deviation; what the next reads changed, so read again. No
        // repair reads where objects are: they are placed back once, after the last.
        let worlds = worlds(doc.graph());
        let bound = 2 * (doc.graph().links().count() + doc.graph().nodes().count()) + 16;
        for _ in 0..bound {
            let next = objects.iter().find_map(|&object| {
                let mut first = None;
                let _ = walk(doc.graph(), object, &mut |deviation| {
                    first = Some(deviation);
                    ControlFlow::Break(())
                });
                first.map(|deviation| (object, deviation))
            });
            let Some((object, deviation)) = next else {
                return place_back(doc, worlds);
            };
            repair(doc, object, deviation)?;
        }
        Err(OpError::Customized("the clusters stay customized"))
    })
}

/// Repairs `deviation` of `object`'s cluster, as it says.
fn repair(doc: &mut Document, object: NodeId, deviation: Deviation) -> Result<(), OpError> {
    match deviation {
        Deviation::Detour(link) => detour(doc, object, link),
        Deviation::Holders => first_holder(doc, object),
        // An Along Path follows its object's geometry.
        Deviation::Missing(input)
            if input.index == along_path::PATH.index()
                && is_kind(doc.graph(), input.node, along_path::KIND.id) =>
        {
            let geometry = SocketRef::new(object, path_object::LOCAL_GEOMETRY.index());
            link(doc, geometry, input, None, None)?;
            Ok(())
        }
        // The first instancing node takes what its object draws.
        Deviation::Missing(input)
            if Chain::of(doc.graph(), input.node) == Some(Chain::Instancing) =>
        {
            let drawing = SocketRef::new(object, path_object::DRAWING.index());
            link(doc, drawing, input, None, None)?;
            Ok(())
        }
        Deviation::Missing(input) => {
            let (node, from) = if is_kind(doc.graph(), input.node, group_object::KIND.id) {
                (add(doc, merge::KIND)?, merge::LAYER.index())
            } else {
                let node = add(doc, path_data::KIND)?;
                doc.apply(Edit::SetSettings {
                    node,
                    settings: Box::new(Settings::Path(Arc::new(Path::default()))),
                })?;
                (node, path_data::GEOMETRY.index())
            };
            link(doc, SocketRef::new(node, from), input, None, None)?;
            Ok(())
        }
        Deviation::Unstacked(id) => wrap(doc, id).map(|_| ()),
        Deviation::Shared(id) => own_copy(doc, id),
        Deviation::Foreign(id) => {
            doc.apply(Edit::Unlink(id))?;
            Ok(())
        }
    }
}

/// Puts what link `id` brings into a stack input (a group's content, what an object clips) in
/// a Merge of its own, which then enters that input. Returns the Merge and the link into it.
fn wrap(doc: &mut Document, id: LinkId) -> Result<(NodeId, LinkId), OpError> {
    let entered = *doc
        .graph()
        .link_of(id)
        .ok_or(OpError::Customized("no link"))?;
    let stack = add(doc, merge::KIND)?;
    doc.apply(Edit::Unlink(id))?;
    let layers = SocketRef::new(stack, merge::LAYERS.index());
    let into = link(doc, entered.from, layers, None, Some(MergeEntry::default()))?;
    let out = SocketRef::new(stack, merge::LAYER.index());
    link(doc, out, entered.to, None, None)?;
    Ok((stack, into))
}

/// Whether `object` is an object whose space is what holds it: no valid link into its Parent
/// input ([`transforms::parent_source`]).
fn parentless(graph: &Graph, object: NodeId) -> bool {
    placement(graph, object).is_some() && transforms::parent_source(graph, object).is_none()
}

/// Where each object no parent carries lies in the world: what [`place_back`] keeps.
fn worlds(graph: &Graph) -> Vec<(NodeId, Affine)> {
    graph
        .nodes()
        .map(Node::id)
        .filter(|&id| parentless(graph, id))
        .map(|id| (id, transforms::world(graph, id)))
        .collect()
}

/// Places anew each object of `worlds` the repairs moved (its holder, its space, changed), so
/// that it lies where it was in the world. Those whose world depends on another's come after
/// it: ordered by what they lie under ([`transforms::ancestors`], parents and holders alike),
/// each already back once those above it are passed over. Repairs leave Parent inputs as they
/// are, so those carried by a parent follow it. One whose space cannot be inverted stays as
/// the repairs leave it, as copies do; one whose holders loop is placed as near as its cut
/// loop lets it.
fn place_back(doc: &mut Document, worlds: Vec<(NodeId, Affine)>) -> Result<(), OpError> {
    let graph = doc.graph();
    let mut moved: Vec<(usize, NodeId, Affine)> = worlds
        .into_iter()
        .filter(|&(id, world)| {
            parentless(graph, id) && !transforms::close(transforms::world(graph, id), world, 1e-9)
        })
        .map(|(id, world)| (transforms::ancestors(graph, id).count(), id, world))
        .collect();
    moved.sort_unstable_by_key(|&(depth, id, _)| (depth, id));
    for (_, object, world) in moved {
        if transforms::close(transforms::world(doc.graph(), object), world, 1e-9) {
            continue;
        }
        let space = transforms::space(doc.graph(), object);
        match keep_world(doc, object, world, space) {
            Ok(()) | Err(OpError::Degenerate) => {}
            Err(error) => return Err(error),
        }
    }
    Ok(())
}

/// Drops `object`'s layer's link `id` into a node that holds nothing; one in no holder then
/// enters the stack that way reaches, just above where it enters it ([`Deviation::Detour`]).
fn detour(doc: &mut Document, object: NodeId, id: LinkId) -> Result<(), OpError> {
    let graph = doc.graph();
    let sockets = placement(graph, object).ok_or(OpError::WrongKind(object))?;
    let layer = SocketRef::new(object, sockets.layer);
    let to = graph.link_of(id).ok_or(OpError::Customized("no link"))?.to;
    let entered = to.node;
    let held = graph
        .links_from(layer)
        .any(|link| valid(graph, link) && holds(graph, link.to));
    if !held && is_page_content(graph, to) {
        return wrap(doc, id).map(|_| ());
    }
    let way = if held { None } else { reached(graph, entered) };
    doc.apply(Edit::Unlink(id))?;
    let (stack, through) = match way {
        None => return Ok(()),
        Some(Way::Stack(stack, through)) => (stack, through),
        Some(Way::Input(through)) => wrap(doc, through)?,
    };
    let position = doc.graph().position_of(through).map(|at| at + 1);
    let into = SocketRef::new(stack, merge::LAYERS.index());
    link(doc, layer, into, position, Some(MergeEntry::default()))?;
    Ok(())
}

/// Whether `to` is a page's content input, which takes a Merge.
fn is_page_content(graph: &Graph, to: SocketRef) -> bool {
    to.index == page::CONTENT.index() && is_kind(graph, to.node, page::KIND.id)
}

/// Where a way of links reaches a stack ([`reached`]).
enum Way {
    /// A Merge's layers, through this link.
    Stack(NodeId, LinkId),
    /// A group's content, what an object clips or a page's content, straight through this
    /// link.
    Input(LinkId),
}

/// The first stack downstream of `node`, by links not kept invalid: the way stops at objects,
/// whose own stacks hold other layers, and `node` itself is none.
fn reached(graph: &Graph, node: NodeId) -> Option<Way> {
    if placement(graph, node).is_some() {
        return None;
    }
    let mut seen = BTreeSet::from([node]);
    let mut next = vec![node];
    let mut at = 0;
    while let Some(&current) = next.get(at) {
        at += 1;
        for link in graph
            .links_of(current)
            .filter(|link| link.from.node == current && valid(graph, link))
        {
            let to = link.to;
            if is_kind(graph, to.node, merge::KIND.id) && to.index == merge::LAYERS.index() {
                return Some(Way::Stack(to.node, link.id));
            }
            if transforms::holds_stack(graph, to.node, to.index) || is_page_content(graph, to) {
                return Some(Way::Input(link.id));
            }
            if placement(graph, to.node).is_none() && seen.insert(to.node) {
                next.push(to.node);
            }
        }
    }
    None
}

/// Leaves `object`'s layer in its first holder alone: out of the other stacks and stack inputs,
/// and the other coverages gone. Clip stacks left empty go.
fn first_holder(doc: &mut Document, object: NodeId) -> Result<(), OpError> {
    let graph = doc.graph();
    let sockets = placement(graph, object).ok_or(OpError::WrongKind(object))?;
    let others: Vec<Link> = graph
        .links_from(SocketRef::new(object, sockets.layer))
        .filter(|link| holds(graph, link.to))
        .skip(1)
        .copied()
        .collect();
    let mut left = BTreeSet::new();
    for link in others {
        if is_kind(doc.graph(), link.to.node, layer_coverage::KIND.id) {
            doc.apply(Edit::RemoveNode(link.to.node))?;
        } else {
            doc.apply(Edit::Unlink(link.id))?;
            left.insert(link.to.node);
        }
    }
    drop_emptied(doc, left)
}

/// Gives the input link `id` enters its own copy of the node it comes from, which takes what
/// that node takes, in order.
fn own_copy(doc: &mut Document, id: LinkId) -> Result<(), OpError> {
    let graph = doc.graph();
    let shared = *graph.link_of(id).ok_or(OpError::Customized("no link"))?;
    let node = graph
        .node(shared.from.node)
        .ok_or(OpError::NoNode(shared.from.node))?
        .clone();
    let position = graph.position_of(id);
    let entry = graph.merge_entry(id);
    let inputs = node.kind().input_count();
    let taken: Vec<(Link, Option<MergeEntry>)> = (0..inputs)
        .flat_map(|index| graph.links_into(SocketRef::new(node.id(), index)))
        .filter_map(|&link| graph.link_of(link).map(|l| (*l, graph.merge_entry(link))))
        .collect();
    let copy = doc.graph_mut().copy_node(&node);
    let copied = copy.id();
    doc.apply(Edit::AddNode(Box::new(copy)))?;
    // Ids in the originals' order, so that a loop through the copy keeps the same link
    // invalid; links made in each input's order.
    let originals: Vec<LinkId> = taken.iter().map(|(link, _)| link.id).chain([id]).collect();
    let ids = ids_in_order(doc, &originals);
    for ((taken, entry), &new) in taken.into_iter().zip(&ids) {
        let to = SocketRef::new(copied, taken.to.index);
        link_as(doc, new, taken.from, to, None, entry)?;
    }
    doc.apply(Edit::Unlink(id))?;
    let from = SocketRef::new(copied, shared.from.index);
    let relink = ids.last().copied().ok_or(OpError::Customized("no link"))?;
    link_as(doc, relink, from, shared.to, position, entry)?;
    Ok(())
}
