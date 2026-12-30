//! Masks and clips as the graph holds them ([ADR 0028], *Masks and clips*):
//!
//! - **what an object clips** is its clip stack, a Merge linked into its Clipped input, whose
//!   layers are drawn over it, inside what it draws (a group, inside what its own stack draws);
//! - **its masks** are Layer coverages of other objects' layers, linked into its Masks input in
//!   the order they apply;
//! - **a group clips to its first child** when its Clip input is on.
//!
//! What reads them ([`held`], [`clip_stack`], [`masks`], [`mask_object`], [`clips_to_first`])
//! and what changes them ([`clip_inside`], [`use_as_mask`], [`release`], [`set_clip_to_first`])
//! read and change those links alone. A clip stack left empty is removed.
//!
//! [ADR 0028]: https://github.com/Kolosta/Koebi/blob/develop/docs/adr/0028-document-as-a-typed-node-graph.md

use std::collections::BTreeSet;

use super::copies::incoming;
use super::stacks::is_stack;
use super::{
    Document, Edit, Graph, LinkId, LinkStatus, MergeEntry, NodeId, OpError, SocketRef, StackPlace,
    Value, add, group_object, is_kind, keep_world, link, merge, move_to_stack, placement,
    set_input, stack_entry, transaction, transforms,
};
use crate::kinds::layer_coverage;

/// How an object is held ([`transforms::holder`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Held {
    /// In a group's stack.
    Member(NodeId),
    /// In an object's clip stack: clipped inside that object.
    Clipped(NodeId),
    /// Among an object's masks.
    Mask(NodeId),
}

impl Held {
    /// The object that holds it.
    #[must_use]
    pub const fn holder(self) -> NodeId {
        match self {
            Self::Member(holder) | Self::Clipped(holder) | Self::Mask(holder) => holder,
        }
    }
}

/// How `object` is held, by what its layer feeds first: `None` for an object in a page's stack
/// or kept aside, or a node that is no object.
#[must_use]
pub fn held(doc: &Document, object: NodeId) -> Option<Held> {
    let graph = doc.graph();
    let sockets = placement(graph, object)?;
    graph
        .links_from(SocketRef::new(object, sockets.layer))
        .find_map(|link| {
            let to = link.to.node;
            if let Some(entered) = transforms::held_by(graph, to) {
                Some(if transforms::clips(graph, entered) {
                    Held::Clipped(entered.node)
                } else {
                    Held::Member(entered.node)
                })
            } else {
                transforms::masked(graph, to).map(Held::Mask)
            }
        })
}

/// The objects `object` holds, the inverse of [`held`]: a group's members, the objects it clips,
/// its masks. Empty for a node that is no object.
///
/// They are found two links up its own inputs, through the stack or the coverage that brings
/// them, never among every object: what it costs follows its links, not the graph's size. They
/// come in id order.
#[must_use]
pub fn holds(doc: &Document, object: NodeId) -> Vec<NodeId> {
    let graph = doc.graph();
    let mut held = two_up(graph, object);
    held.retain(|&candidate| transforms::holder(graph, candidate) == Some(object));
    held
}

/// The nodes two links up `object`'s inputs, in id order: among them, whatever it holds or
/// comes to hold as links go ([`holds`]), since what holds an object is its layer's first link
/// to a stack or a coverage entering one of the holder's inputs.
pub(super) fn two_up(graph: &Graph, object: NodeId) -> Vec<NodeId> {
    let sources = |node: NodeId| incoming(graph, node).map(|link| link.from.node);
    let mut found: Vec<NodeId> = sources(object).flat_map(sources).collect();
    found.sort_unstable();
    found.dedup();
    found
}

/// What `object` clips: its clip stack, a group's beside its own stack ([`super::stack_in`]).
/// `None` for an object that clips nothing.
#[must_use]
pub fn clip_stack(doc: &Document, object: NodeId) -> Option<NodeId> {
    let graph = doc.graph();
    let clipped = SocketRef::new(object, placement(graph, object)?.clipped);
    let link = *graph.links_into(clipped).first()?;
    graph
        .link_of(link)
        .map(|link| link.from.node)
        .filter(|&stack| is_stack(doc, stack))
}

/// `object`'s masks, in the order they apply: each link into its Masks input with the node it
/// comes from, a Layer coverage on a canonical cluster ([`mask_object`]). None for a node that
/// is no object.
pub fn masks(
    doc: &Document,
    object: NodeId,
) -> impl DoubleEndedIterator<Item = (LinkId, NodeId)> + '_ {
    let graph = doc.graph();
    let links = match placement(graph, object) {
        Some(sockets) => graph.links_into(SocketRef::new(object, sockets.masks)),
        None => &[],
    };
    links
        .iter()
        .filter_map(move |&id| graph.link_of(id).map(|link| (id, link.from.node)))
}

/// The object whose layer `coverage`, a Layer coverage, is of: what masks through it. `None`
/// for another node, or a coverage of no object's layer.
#[must_use]
pub fn mask_object(doc: &Document, coverage: NodeId) -> Option<NodeId> {
    let graph = doc.graph();
    if !is_kind(graph, coverage, layer_coverage::KIND.id) {
        return None;
    }
    let link = *graph
        .links_into(SocketRef::new(coverage, layer_coverage::LAYER.index()))
        .first()?;
    let from = graph.link_of(link)?.from;
    placement(graph, from.node)
        .is_some_and(|sockets| sockets.layer == from.index)
        .then_some(from.node)
}

/// Whether `group` clips to its first child: the bottom layer of its stack clips those above.
#[must_use]
pub fn clips_to_first(doc: &Document, group: NodeId) -> bool {
    is_kind(doc.graph(), group, group_object::KIND.id)
        && matches!(
            doc.graph()
                .node(group)
                .and_then(|node| node.input(group_object::CLIP.index())),
            Some(Value::Bool(true))
        )
}

/// Turns `group`'s clipping to its first child on or off: one undo step, none when it already
/// is so.
///
/// # Errors
///
/// [`OpError::WrongKind`] when `group` is no group object; [`OpError::Driven`] when a link
/// drives its Clip input; or when an edit fails.
pub fn set_clip_to_first(doc: &mut Document, group: NodeId, clip: bool) -> Result<(), OpError> {
    let graph = doc.graph();
    if !is_kind(graph, group, group_object::KIND.id) {
        return Err(OpError::WrongKind(group));
    }
    let input = SocketRef::new(group, group_object::CLIP.index());
    if !graph.links_into(input).is_empty() {
        return Err(OpError::Driven);
    }
    if clips_to_first(doc, group) == clip {
        return Ok(());
    }
    transaction(doc, "Clip to first child", |doc| {
        set_input(doc, group, group_object::CLIP.index(), Value::Bool(clip))
    })
}

/// Clips `objects` inside object `host`: at the top of its clip stack, made when it has none,
/// bottom first in the order given; inside a group, over what its own stack draws. They keep how
/// they composite and their places in the world, and lie under `host` from then on: they move
/// with it. Masks among them are released first ([`move_to_stack`]). One undo step, none for no
/// objects.
///
/// # Errors
///
/// [`OpError::WrongKind`] when `host` is no object or is among `objects`; as [`move_to_stack`]
/// otherwise: an object in no stack, or one that would clip itself ([`OpError::Cycle`]); or
/// when an edit fails.
pub fn clip_inside(doc: &mut Document, objects: &[NodeId], host: NodeId) -> Result<(), OpError> {
    let graph = doc.graph();
    let clipped = placement(graph, host)
        .map(|sockets| SocketRef::new(host, sockets.clipped))
        .ok_or(OpError::WrongKind(host))?;
    if objects.contains(&host) {
        return Err(OpError::WrongKind(host));
    }
    if objects.is_empty() {
        return Ok(());
    }
    transaction(doc, "Clip inside", |doc| {
        let stack = if let Some(stack) = clip_stack(doc, host) {
            stack
        } else {
            let stack = add(doc, merge::KIND)?;
            let from = SocketRef::new(stack, merge::LAYER.index());
            link(doc, from, clipped, None, None)?;
            stack
        };
        move_to_stack(doc, objects, StackPlace::Top(stack))
    })
}

/// Makes `objects` masks of `target`, applied after those it has, in the order given: each
/// leaves its stack, and a Layer coverage of its layer enters `target`'s masks. They keep their
/// places in the world, and lie under `target` from then on: they move with it. Masks of
/// another object move to `target`; those a group among them holds go with it. One undo step,
/// none for no objects.
///
/// # Errors
///
/// [`OpError::WrongKind`] when `target` or one of `objects` is no object, or `target` is among
/// them; [`OpError::Customized`] when one is in no stack; [`OpError::Cycle`] when one holds
/// `target` or what it shows feeds it, and nothing changed; or when an edit fails.
pub fn use_as_mask(doc: &mut Document, objects: &[NodeId], target: NodeId) -> Result<(), OpError> {
    let graph = doc.graph();
    let into = placement(graph, target)
        .map(|sockets| SocketRef::new(target, sockets.masks))
        .ok_or(OpError::WrongKind(target))?;
    let asked: BTreeSet<NodeId> = objects.iter().copied().collect();
    if asked.contains(&target) {
        return Err(OpError::WrongKind(target));
    }
    let mut masking = Vec::with_capacity(objects.len());
    for &object in objects {
        if placement(graph, object).is_none() {
            return Err(OpError::WrongKind(object));
        }
        let within = transforms::holders(graph, object).any(|up| asked.contains(&up));
        if !within && !masking.contains(&object) {
            masking.push(object);
        }
    }
    if masking.is_empty() {
        return Ok(());
    }
    let invalid_before = invalid(graph);
    transaction(doc, "Use as mask", |doc| {
        release_masks(doc, &masking)?;
        let mut left = BTreeSet::new();
        for &object in &masking {
            let graph = doc.graph();
            let world = transforms::world(graph, object);
            let parented = transforms::parent_source(graph, object).is_some();
            let layer = placement(graph, object)
                .map(|sockets| SocketRef::new(object, sockets.layer))
                .ok_or(OpError::WrongKind(object))?;
            let (entered, stack) = stack_entry(doc, object)?;
            doc.apply(Edit::Unlink(entered))?;
            left.insert(stack);
            let coverage = add(doc, layer_coverage::KIND)?;
            let of = SocketRef::new(coverage, layer_coverage::LAYER.index());
            link(doc, layer, of, None, None)?;
            let out = SocketRef::new(coverage, layer_coverage::COVERAGE.index());
            link(doc, out, into, None, None)?;
            if !parented {
                let space = transforms::space(doc.graph(), object);
                keep_world(doc, object, world, space)?;
            }
        }
        let graph = doc.graph();
        let looped = masking.iter().any(|&object| {
            transforms::ancestors(graph, object)
                .any(|above| transforms::above(graph, above) == Some(object))
        });
        if looped || !invalid(graph).is_subset(&invalid_before) {
            return Err(OpError::Cycle);
        }
        drop_emptied(doc, left)
    })
}

/// Releases `objects`, each clipped in an object or masking one: back in the stack of the
/// object that held it, just above that object, keeping its place in the world. An object held
/// by a mask, which lies in no stack, goes above the nearest of the objects holding it that
/// does. Those released above the same object keep their order, top first as they drew: masks
/// in the order they applied, then what was clipped. The others are left as they are. One undo
/// step, none when none is clipped or masks.
///
/// # Errors
///
/// [`OpError::Customized`] when none of the objects holding one lies in a stack; or when an
/// edit fails.
pub fn release(doc: &mut Document, objects: &[NodeId]) -> Result<(), OpError> {
    let releasing = in_order(doc, objects, |_, _| true);
    if releasing.is_empty() {
        return Ok(());
    }
    transaction(doc, "Release", |doc| release_all(doc, releasing))
}

/// Whether a mask among `objects` is held by none of the others, which [`release_masks`]
/// releases.
pub(super) fn has_strays(doc: &Document, objects: &[NodeId]) -> bool {
    !strays(doc, objects).is_empty()
}

/// Releases the masks among `objects` that none of the others holds, as [`release`] does: those
/// one of them holds go with it.
pub(super) fn release_masks(doc: &mut Document, objects: &[NodeId]) -> Result<(), OpError> {
    let releasing = strays(doc, objects);
    release_all(doc, releasing)
}

/// The masks among `objects` that none of the others holds, in the order [`release_all`] takes
/// them.
fn strays(doc: &Document, objects: &[NodeId]) -> Vec<((usize, usize), NodeId, Held)> {
    let graph = doc.graph();
    in_order(doc, objects, |object, how| {
        matches!(how, Held::Mask(_))
            && !transforms::holders(graph, object).any(|up| objects.contains(&up))
    })
}

/// Those of `objects` clipped or masks that `keep` keeps, with how they are held, in the order
/// [`release_all`] takes them: those held by fewer objects first, so that a holder leaves
/// before what it holds, which goes above it then; then top first as they draw ([`rank`]), as
/// each goes just above its anchor, so under those released there before it.
fn in_order(
    doc: &Document,
    objects: &[NodeId],
    keep: impl Fn(NodeId, Held) -> bool,
) -> Vec<((usize, usize), NodeId, Held)> {
    let graph = doc.graph();
    let mut releasing: Vec<((usize, usize), NodeId, Held)> = objects
        .iter()
        .filter_map(|&object| {
            let how = held(doc, object).filter(|&how| keep(object, how))?;
            let depth = transforms::holders(graph, object).count();
            Some(((depth, rank(doc, object, how)?), object, how))
        })
        .collect();
    releasing.sort_unstable_by_key(|&(order, object, _)| (order, object));
    releasing.dedup_by_key(|&mut (_, object, _)| object);
    releasing
}

/// Releases each of `releasing` ([`in_order`]) still held as it was.
fn release_all(
    doc: &mut Document,
    releasing: Vec<((usize, usize), NodeId, Held)>,
) -> Result<(), OpError> {
    for (_, object, how) in releasing {
        // Released already, with a holder released before it.
        if held(doc, object) != Some(how) {
            continue;
        }
        release_one(doc, object, how)?;
    }
    Ok(())
}

/// Where `object`, clipped or a mask, lies among what its holder holds, top first as it draws:
/// its masks in the order they apply, then what it clips, top first. `None` for a member of a
/// group, which [`release`] leaves.
fn rank(doc: &Document, object: NodeId, how: Held) -> Option<usize> {
    match how {
        Held::Member(_) => None,
        Held::Mask(holder) => {
            masks(doc, holder).position(|(_, coverage)| mask_object(doc, coverage) == Some(object))
        }
        Held::Clipped(holder) => {
            let stack = clip_stack(doc, holder)?;
            let below = super::stacks::layers(doc, stack)
                .skip_while(|&(_, layer)| layer != object)
                .count();
            Some(masks(doc, holder).count() + below)
        }
    }
}

/// Releases `object`, held `how`: into the stack of the nearest object holding it that lies in
/// one, just above that object.
fn release_one(doc: &mut Document, object: NodeId, how: Held) -> Result<(), OpError> {
    let holder = how.holder();
    let graph = doc.graph();
    let (stack, anchor) = transforms::holders(graph, object)
        .find_map(|up| Some((transforms::stack_of(graph, up)?, up)))
        .ok_or(OpError::Customized("in no stack"))?;
    let place = StackPlace::Above {
        stack,
        layer: anchor,
    };
    match how {
        Held::Member(_) => Ok(()),
        Held::Clipped(_) => move_to_stack(doc, &[object], place),
        Held::Mask(_) => {
            let graph = doc.graph();
            let world = transforms::world(graph, object);
            let parented = transforms::parent_source(graph, object).is_some();
            let sockets = placement(graph, object).ok_or(OpError::WrongKind(object))?;
            let layer = SocketRef::new(object, sockets.layer);
            // Its coverage among the holder's masks goes, with its links.
            let coverage = graph
                .links_from(layer)
                .map(|link| link.to.node)
                .find(|&node| transforms::masked(graph, node) == Some(holder))
                .ok_or(OpError::Customized("a mask through another node"))?;
            doc.apply(Edit::RemoveNode(coverage))?;
            // Just above its anchor's link.
            let position = super::stacks::layers(doc, stack)
                .position(|(_, layer)| layer == anchor)
                .map_or(usize::MAX, |at| at + 1);
            let into = SocketRef::new(stack, merge::LAYERS.index());
            link(
                doc,
                layer,
                into,
                Some(position),
                Some(MergeEntry::default()),
            )?;
            if !parented {
                let space = transforms::space(doc.graph(), object);
                keep_world(doc, object, world, space)?;
            }
            Ok(())
        }
    }
}

/// Removes the clip stacks among `stacks` that hold no layer any more.
pub(super) fn drop_emptied(
    doc: &mut Document,
    stacks: impl IntoIterator<Item = NodeId>,
) -> Result<(), OpError> {
    for stack in stacks {
        let graph = doc.graph();
        let clips = transforms::held_by(graph, stack)
            .is_some_and(|entered| transforms::clips(graph, entered));
        if clips && super::stacks::layers(doc, stack).next().is_none() {
            doc.apply(Edit::RemoveNode(stack))?;
        }
    }
    Ok(())
}

/// The links a loop keeps invalid.
fn invalid(graph: &Graph) -> BTreeSet<LinkId> {
    graph
        .statuses()
        .iter()
        .filter(|(_, status)| matches!(status, LinkStatus::Invalid(_)))
        .map(|(&id, _)| id)
        .collect()
}
