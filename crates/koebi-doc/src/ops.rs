//! Operations: the application's actions as graph edits (ADR 0028). The Viewport, the Outliner
//! and the property editors call these, never the graph directly, so the user works without
//! seeing the graph and every action is one undo step.
//!
//! Each operation runs in a transaction (nothing changes when it fails) and leaves the clusters
//! it touches canonical: an object's geometry chain and paints wired the standard way, its
//! layer entering one stack. On a customized cluster it changes only what it owns, and says
//! what it cannot do ([`OpError::Customized`]).

mod clusters;
mod copies;
mod deleting;
mod groups;
mod instances;
mod links;
mod masks;
mod modifiers;
mod nodes;
mod pickable;
mod places;
mod references;
mod regions;
mod setup;
mod shapes;
mod stacks;
mod swatches;
mod types;
mod wiring;

use std::collections::BTreeSet;
use std::sync::Arc;

use koebi_core::LinearRgba;
use koebi_geom::{Affine, Path, Point, Rect, Transform, Vector};

use crate::collection::{Collection, CollectionId, ColorTag};
use crate::document::Document;
use crate::edit::{Edit, EditError, PlacedLink};
use crate::eval::Evaluator;
use crate::graph::{
    Graph, GroupId, KindRef, Link, LinkId, LinkStatus, MergeEntry, NodeId, Settings, SocketRef,
};
use crate::kind::NodeKind;
use crate::kinds::{
    along_path, document, ellipse, fill, group_object, instance_object, instanced_fill, merge,
    page, path_data, path_object, pattern_fill, polygon, rectangle, stroke, transform_geometry,
};
use crate::marks::edit::{ObjectList, ObjectPlace};
use crate::marks::{MarkShape, StrokeMark, StrokeSettings};
use crate::session::{DefaultStroke, DefaultStyle, MarkRef};
use crate::transforms::{self, Locks, is_kind, placement};
use crate::value::{BlendMode, PatternAnchor, SocketValue, StrokeUnits, Value};

pub use clusters::{Deviation, customization, is_customized, reset_to_automatic};
pub use copies::{
    COPY_STEP, CopiedObjects, ObjectCopy, copy_objects, duplicate, duplicate_linked, paste_objects,
};
pub use deleting::delete;
pub use groups::{can_group, entered, entered_group, group_nodes, ungroup_nodes};
pub use instances::{
    Copies, can_make_single, copies, instances_of, make_single, set_copies, set_source, source_of,
};
pub use links::{
    LinkSource, PlacementInputs, holding_object, link_source, placement_inputs, unlink_input,
    unlink_inputs_at,
};
pub use masks::{
    Held, clip_inside, clip_stack, clips_to_first, held, holds, mask_object, masks, release,
    set_clip_to_first, use_as_mask,
};
pub use modifiers::{
    KINDS as MODIFIERS, add_modifier, copied_by, is_modifier, is_shared_modifier, modifiers_into,
    move_modifier, operand_of, remove_modifier, set_copied, set_operand,
};
pub use nodes::{
    Reach, Removal, hide_unused, mute_nodes, place_nodes, remove_nodes, show_previews,
};
pub use pickable::{contents, operands, sources};
pub use places::{
    NewPaint, PaintFamily, PaintPlace, PaintTargets, SharedInput, add_paints, edit_input_at,
    family_len, follow_swatch_at, free_colors_at, input_of, move_paints_at, mute_paints_at,
    paint_at, paints_at, place_of, remove_paints_at, set_input_at,
};
pub use references::{may_refer, refer, referable};
pub use regions::{Uncovered, paints_to_object, uncovered};
pub use setup::set_setup;
pub use shapes::{can_edit_paths, make_path, shape_node_of};
pub use stacks::{
    StackPlace, content_of, entry_of, feeding, is_stack, layers, move_to_stack, stack_in,
};
pub use swatches::{
    add_swatch, follow_swatch, followed_swatch, free_color, new_swatch_name, remove_swatch,
    rename_swatch, set_color, set_swatch_color,
};
pub use types::set_data_type;
pub use wiring::{link_into, move_link, remove_links};

/// Why an operation did not apply. The document is unchanged.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OpError {
    /// No such node.
    NoNode(NodeId),
    /// The node is not of a kind the operation acts on.
    WrongKind(NodeId),
    /// The cluster is customized where the operation would act: why.
    Customized(&'static str),
    /// It would close a cycle: an object its own ancestor, or what it shows feeding it.
    Cycle,
    /// A value that cannot be: a transform that cannot be undone (a scale of 0), a size that is
    /// not positive, an opacity that is no number.
    Degenerate,
    /// Links drive what the operation would set: an object's location, rotation or scale, its
    /// opacity, whether it shows, or what its modifiers take.
    Driven,
    /// What the operation would change shows elsewhere and could not follow: an object's
    /// instances or the patterns of it.
    Shared,
    /// No such collection.
    NoCollection(CollectionId),
    /// No such swatch.
    NoSwatch(crate::swatch::SwatchId),
    /// The node holds as many items of a list as can be told apart.
    Full(NodeId),
    /// None of the nodes can go into a node group ([`can_group`]).
    NothingToGroup,
    /// None of the nodes uses a node group.
    NothingToUngroup,
    /// The node group defines node groups of its own: ungrouping a use of it cannot move them
    /// out, and grouping or ungrouping inside it, or at an address deeper than one group, could
    /// make the moved nodes find other groups.
    NestedGroups(GroupId),
    /// None of the object's paints that the operation reads covers a region that the document
    /// decides ([`Uncovered`]), or it has none.
    NothingCovered(NodeId),
    /// The document would not draw the same after the operation: a link would change its
    /// conversion or its validity, a value would be lost, or a modifier could not follow.
    Inexact,
    /// An edit failed.
    Edit(EditError),
}

impl From<EditError> for OpError {
    fn from(error: EditError) -> Self {
        Self::Edit(error)
    }
}

/// Runs `f` in a transaction named `label`: committed when it succeeds, cancelled otherwise.
/// Within a transaction already open (a gesture's), `f` runs from a savepoint instead: its
/// edits join the transaction, or are reverted alone when it fails.
fn transaction<R>(
    doc: &mut Document,
    label: &str,
    f: impl FnOnce(&mut Document) -> Result<R, OpError>,
) -> Result<R, OpError> {
    doc.transaction(label, f)
}

/// [`transaction`], refused with [`OpError::Cycle`] when `f` leaves a link closing a cycle that
/// closed none before it. Of the links closing one, the newest is invalid: maybe another than
/// those `f` made. And an edge no link shows may close it, as an object lies in the space of
/// what holds it, which a measure of that object may place.
fn acyclic_transaction<R>(
    doc: &mut Document,
    label: &str,
    f: impl FnOnce(&mut Document) -> Result<R, OpError>,
) -> Result<R, OpError> {
    let invalid_before = invalid_links(doc.graph());
    transaction(doc, label, |doc| {
        let done = f(doc)?;
        if invalid_links(doc.graph()).is_subset(&invalid_before) {
            Ok(done)
        } else {
            Err(OpError::Cycle)
        }
    })
}

/// The invalid links of `graph`.
fn invalid_links(graph: &Graph) -> BTreeSet<LinkId> {
    (graph.statuses().iter())
        .filter(|(_, status)| matches!(status, LinkStatus::Invalid(_)))
        .map(|(&id, _)| id)
        .collect()
}

/// The graph at `at` (ADR 0036): the document's top graph for an empty address.
///
/// # Errors
///
/// When a group of the address is missing ([`EditError::Group`]).
fn graph_at<'a>(doc: &'a Document, at: &[GroupId]) -> Result<&'a Graph, OpError> {
    let mut graph = doc.graph();
    for &id in at {
        graph = &graph.group(id).ok_or(EditError::Group(id))?.graph;
    }
    Ok(graph)
}

/// The graph at `at`, for its fresh ids ([`graph_at`]).
///
/// # Errors
///
/// When a group of the address is missing ([`EditError::Group`]).
fn graph_mut_at<'a>(doc: &'a mut Document, at: &[GroupId]) -> Result<&'a mut Graph, OpError> {
    let mut graph = doc.graph_mut();
    for &id in at {
        graph = graph.group_graph_mut(id).ok_or(EditError::Group(id))?;
    }
    Ok(graph)
}

/// Adds a node of `kind`; returns its id.
fn add(doc: &mut Document, kind: &'static NodeKind) -> Result<NodeId, OpError> {
    let node = doc.graph_mut().new_node(KindRef::Static(kind), kind.name);
    let id = node.id();
    doc.apply(Edit::AddNode(Box::new(node)))?;
    Ok(id)
}

/// Links `from` to `to` at `position` (appended when past the end), with `entry` for a Merge.
fn link(
    doc: &mut Document,
    from: SocketRef,
    to: SocketRef,
    position: Option<usize>,
    entry: Option<MergeEntry>,
) -> Result<LinkId, OpError> {
    let id = doc.graph_mut().new_link_id();
    link_as(doc, id, from, to, position, entry)
}

/// [`link`], the link's id given ([`crate::Graph::new_link_id`]).
fn link_as(
    doc: &mut Document,
    id: LinkId,
    from: SocketRef,
    to: SocketRef,
    position: Option<usize>,
    entry: Option<MergeEntry>,
) -> Result<LinkId, OpError> {
    let position = position.unwrap_or(usize::MAX);
    doc.apply(Edit::Link(PlacedLink {
        link: Link { id, from, to },
        position,
        entry,
    }))?;
    Ok(id)
}

fn set_input(doc: &mut Document, node: NodeId, index: usize, value: Value) -> Result<(), OpError> {
    Ok(doc.apply(Edit::SetInput { node, index, value })?)
}

fn set_parent_inverse(doc: &mut Document, object: NodeId, inverse: Affine) -> Result<(), OpError> {
    let locks = transforms::locks(doc.graph(), object);
    doc.apply(Edit::SetSettings {
        node: object,
        settings: Box::new(Settings::Object {
            parent_inverse: inverse,
            locks,
        }),
    })?;
    Ok(())
}

/// Sets `object`'s location, rotation and scale to `local`'s, but for the parts a link drives
/// ([`transforms::driven`]): they keep their own values, what shows being the link's.
fn set_local(doc: &mut Document, object: NodeId, local: Transform) -> Result<(), OpError> {
    let sockets = placement(doc.graph(), object).ok_or(OpError::WrongKind(object))?;
    let driven = transforms::driven(doc.graph(), object);
    for (index, value, driven) in [
        (
            sockets.location,
            local.location.into_value(),
            driven.location,
        ),
        (
            sockets.rotation,
            local.rotation.into_value(),
            driven.rotation,
        ),
        (sockets.scale, local.scale.into_value(), driven.scale),
    ] {
        if !driven {
            set_input(doc, object, index, value)?;
        }
    }
    Ok(())
}

/// The links of `object`'s layer into stacks (Merges): one, on a canonical cluster.
fn stack_entry(doc: &Document, object: NodeId) -> Result<(LinkId, NodeId), OpError> {
    let graph = doc.graph();
    let sockets = placement(graph, object).ok_or(OpError::WrongKind(object))?;
    let mut entries = graph
        .links_from(SocketRef::new(object, sockets.layer))
        .filter(|link| is_kind(graph, link.to.node, merge::KIND.id));
    let first = entries
        .next()
        .ok_or(OpError::Customized("the object is in no stack"))?;
    if entries.next().is_some() {
        return Err(OpError::Customized("the object enters several stacks"));
    }
    Ok((first.id, first.to.node))
}

/// A page made by [`add_page`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NewPage {
    /// The page node.
    pub page: NodeId,
    /// Its stack, the Merge objects go into.
    pub stack: NodeId,
}

/// The document's output node, made if missing.
fn output(doc: &mut Document) -> Result<NodeId, OpError> {
    let found = doc
        .graph()
        .nodes()
        .find(|node| node.kind().id() == document::KIND.id)
        .map(crate::Node::id);
    match found {
        Some(id) => Ok(id),
        None => add(doc, document::KIND),
    }
}

/// A new document: one page, A4 landscape on white at the origin, with its stack; nothing to
/// undo, nothing changed.
///
/// # Errors
///
/// When an edit fails (never on an empty document).
pub fn new_document() -> Result<(Document, NewPage), OpError> {
    let mut doc = Document::new();
    let page = add_page(&mut doc)?;
    doc.reset_history();
    Ok((doc, page))
}

/// The room left between a page and the next one [`add_page`] makes, in document units.
pub const PAGE_GAP: f64 = 20.0;

/// Adds a page (A4 landscape on white) after the others, with its stack: at the origin for the
/// first, [`PAGE_GAP`] to the right of the last one otherwise, their tops aligned. It is named
/// *Page* and its number, the first that no page has.
///
/// # Errors
///
/// When an edit fails.
pub fn add_page(doc: &mut Document) -> Result<NewPage, OpError> {
    let after = pages(doc)
        .last()
        .and_then(|last| page_bounds(doc, last))
        .map(|(position, size)| Vector::new(position.x + size.x + PAGE_GAP, position.y));
    let graph = doc.graph();
    let taken =
        |name: &str| pages(doc).any(|page| graph.node(page).is_some_and(|node| node.name == name));
    // The pages hold at most `count` of the `count + 1` names from their count on.
    let count = pages(doc).count();
    let number = (count + 1..=2 * count + 1)
        .find(|number| !taken(&format!("Page {number}")))
        .unwrap_or(2 * count + 1);
    let name = format!("Page {number}");
    transaction(doc, "Add page", |doc| {
        let out = output(doc)?;
        let page = add(doc, page::KIND)?;
        doc.apply(Edit::Rename { node: page, name })?;
        if let Some(position) = after {
            set_input(doc, page, page::POSITION.index(), Value::Vector(position))?;
        }
        let stack = add(doc, merge::KIND)?;
        link(
            doc,
            SocketRef::new(stack, merge::LAYER.index()),
            SocketRef::new(page, page::CONTENT.index()),
            None,
            None,
        )?;
        link(
            doc,
            SocketRef::new(page, page::PAGE.index()),
            SocketRef::new(out, document::PAGES.index()),
            None,
            None,
        )?;
        Ok(NewPage { page, stack })
    })
}

/// The document's pages, in its order: the pages linked into its output.
pub fn pages(doc: &Document) -> impl Iterator<Item = NodeId> + '_ {
    let graph = doc.graph();
    let output = graph
        .nodes()
        .find(|node| node.kind().id() == document::KIND.id)
        .map(crate::Node::id);
    output
        .into_iter()
        .flat_map(move |output| {
            graph
                .links_into(SocketRef::new(output, document::PAGES.index()))
                .iter()
        })
        .filter_map(move |&id| graph.link_of(id))
        .map(|link| link.from.node)
        .filter(move |&node| is_kind(graph, node, page::KIND.id))
}

/// The active page: the selection's while the document holds it among its pages, else the
/// first page.
pub fn active_page(doc: &Document) -> Option<NodeId> {
    let chosen = doc.selection().page();
    let mut first = None;
    for page in pages(doc) {
        if Some(page) == chosen {
            return Some(page);
        }
        first = first.or(Some(page));
    }
    first
}

/// The stack of `page`: the Merge linked into its content, where its objects go ([`stack_in`]).
/// `None` for a node that is no page.
pub fn page_stack(doc: &Document, page: NodeId) -> Option<NodeId> {
    is_kind(doc.graph(), page, page::KIND.id)
        .then(|| stack_in(doc, page))
        .flatten()
}

/// The position and size `page` holds (its own values, whatever links into them).
fn page_bounds(doc: &Document, page: NodeId) -> Option<(Vector, Vector)> {
    let node = doc.graph().typed::<page::Page>(page)?;
    Some((node.get(page::POSITION), node.get(page::SIZE)))
}

/// `page`, checked: a page whose input `input` is its own value, not a link's.
fn own_page_input(doc: &Document, page: NodeId, input: usize) -> Result<(), OpError> {
    let graph = doc.graph();
    if graph.node(page).is_none() {
        return Err(OpError::NoNode(page));
    }
    if !is_kind(graph, page, page::KIND.id) {
        return Err(OpError::WrongKind(page));
    }
    if graph.links_into(SocketRef::new(page, input)).is_empty() {
        Ok(())
    } else {
        Err(OpError::Customized("the page's input is linked"))
    }
}

/// Renames `node`: a page, an object.
///
/// # Errors
///
/// When there is no such node, or the edit fails.
pub fn rename(doc: &mut Document, node: NodeId, name: &str) -> Result<(), OpError> {
    rename_in(doc, &[], node, name)
}

/// Renames `node`, a node of the graph at `at` (ADR 0036), as [`rename`] does at the top.
///
/// # Errors
///
/// When a group of the address is missing, `node` does not exist there, or the edit fails.
pub fn rename_in(
    doc: &mut Document,
    at: &[GroupId],
    node: NodeId,
    name: &str,
) -> Result<(), OpError> {
    let current = graph_at(doc, at)?.node(node).ok_or(OpError::NoNode(node))?;
    if current.name == name {
        return Ok(());
    }
    transaction(doc, "Rename", |doc| {
        let renamed = Edit::Rename {
            node,
            name: name.to_owned(),
        };
        doc.apply(Edit::within(at, renamed))?;
        Ok(())
    })
}

/// Sets the size of `page`, its top left corner staying where it is.
///
/// # Errors
///
/// When `page` is not a page, its size is linked, `size` is not positive both ways
/// ([`OpError::Degenerate`]), or the edit fails.
pub fn resize_page(doc: &mut Document, page: NodeId, size: Vector) -> Result<(), OpError> {
    own_page_input(doc, page, page::SIZE.index())?;
    if !(size.x > 0.0 && size.y > 0.0 && size.x.is_finite() && size.y.is_finite()) {
        return Err(OpError::Degenerate);
    }
    transaction(doc, "Resize page", |doc| {
        set_input(doc, page, page::SIZE.index(), Value::Vector(size))
    })
}

/// Shows `page`'s content only inside it, or everywhere.
///
/// # Errors
///
/// When `page` is not a page, its clipping is linked, or the edit fails.
pub fn set_page_clip(doc: &mut Document, page: NodeId, clip: bool) -> Result<(), OpError> {
    own_page_input(doc, page, page::CLIP.index())?;
    transaction(doc, "Clip contents to page", |doc| {
        set_input(doc, page, page::CLIP.index(), Value::Bool(clip))
    })
}

/// Moves `page`'s top left corner to `position`, with what its stack holds: each object whose
/// layer enters the stack moves by the same motion in the world, unless one of its ancestors
/// does (it follows). An object whose space cannot be inverted (a scale of zero) stays. Within
/// a gesture's transaction, moving it again keeps one step.
///
/// # Errors
///
/// When `page` is not a page, its position is linked, or an edit fails.
pub fn move_page(doc: &mut Document, page: NodeId, position: Vector) -> Result<(), OpError> {
    own_page_input(doc, page, page::POSITION.index())?;
    let Some((current, _)) = page_bounds(doc, page) else {
        return Err(OpError::WrongKind(page));
    };
    let motion = position - current;
    let graph = doc.graph();
    let held: Vec<NodeId> = page_stack(doc, page)
        .map(|stack| {
            graph
                .links_into(SocketRef::new(stack, merge::LAYERS.index()))
                .iter()
                .filter_map(|&id| graph.link_of(id))
                .map(|link| link.from.node)
                .filter(|&node| placement(graph, node).is_some())
                .collect()
        })
        .unwrap_or_default();
    let mut moves = Vec::with_capacity(held.len());
    for &object in &held {
        let follows = transforms::ancestors(graph, object).any(|ancestor| held.contains(&ancestor));
        if follows || moves.iter().any(|(moved, _)| *moved == object) {
            continue;
        }
        let (Some(local), Some(to_location)) = (
            transforms::local(graph, object),
            transforms::world_to_location(graph, object),
        ) else {
            continue;
        };
        moves.push((object, local.location + to_location.apply_vector(motion)));
    }
    transaction(doc, "Move page", |doc| {
        set_input(doc, page, page::POSITION.index(), Value::Vector(position))?;
        moves
            .iter()
            .try_for_each(|&(object, location)| set_location(doc, object, location))
    })
}

/// The shapes [`add_shape`] makes.
#[derive(Clone, Debug, PartialEq)]
pub enum Shape {
    /// A rectangle of that size.
    Rectangle(Vector),
    /// An ellipse of those radii.
    Ellipse(Vector),
    /// An equilateral triangle of that radius.
    Triangle(f64),
    /// A path.
    Path(Path),
}

impl Shape {
    /// The name of the step that adds it.
    #[must_use]
    pub const fn label(&self) -> &'static str {
        match self {
            Self::Rectangle(_) => "Add rectangle",
            Self::Ellipse(_) => "Add ellipse",
            Self::Triangle(_) => "Add triangle",
            Self::Path(_) => "Add path",
        }
    }
}

/// Adds a path object of `shape` painted in `style`, as the drawing tools do: [`add_shape`],
/// then [`set_fill`] and [`set_stroke`], in one step; returns the object.
///
/// # Errors
///
/// When `stack` is not a Merge, or an edit fails.
pub fn add_styled_shape(
    doc: &mut Document,
    stack: NodeId,
    shape: Shape,
    style: &DefaultStyle,
) -> Result<NodeId, OpError> {
    transaction(doc, shape.label(), |doc| {
        let object = add_shape(doc, stack, shape)?;
        set_fill(doc, object, style.fill)?;
        set_stroke(doc, object, style.stroke)?;
        Ok(object)
    })
}

/// Gives path object `object` the shape `shape` (the size of its rectangle, the radii of its
/// ellipse, the radius of its triangle or its path), as a drawing tool does while the pointer
/// moves. The object keeps its kind of geometry.
///
/// # Errors
///
/// When `object` is not a path object, [`OpError::Customized`] when its geometry is not a
/// node of `shape`'s kind, or an edit fails.
pub fn reshape(doc: &mut Document, object: NodeId, shape: Shape) -> Result<(), OpError> {
    check_path_object(doc, object)?;
    let graph = doc.graph();
    let source =
        geometry_of(doc, object).ok_or(OpError::Customized("the object has no geometry"))?;
    let (kind, edit) = match shape {
        Shape::Rectangle(size) => (
            rectangle::KIND,
            Edit::SetInput {
                node: source,
                index: rectangle::SIZE.index(),
                value: size.into_value(),
            },
        ),
        Shape::Ellipse(radii) => (
            ellipse::KIND,
            Edit::SetInput {
                node: source,
                index: ellipse::RADII.index(),
                value: radii.into_value(),
            },
        ),
        Shape::Triangle(radius) => (
            polygon::KIND,
            Edit::SetInput {
                node: source,
                index: polygon::RADIUS.index(),
                value: radius.into_value(),
            },
        ),
        Shape::Path(path) => (
            path_data::KIND,
            Edit::SetSettings {
                node: source,
                settings: Box::new(Settings::Path(Arc::new(path))),
            },
        ),
    };
    if !is_kind(graph, source, kind.id) {
        return Err(OpError::Customized(
            "the object's geometry is of another kind",
        ));
    }
    transaction(doc, "Reshape", |doc| Ok(doc.apply(edit)?))
}

/// The path of path object `object`, when its geometry is a path node: what the pen draws and
/// Edit mode edits, shared with the node. `None` for another object or another kind of
/// geometry, and for a path node giving the path of an object it refers to (ADR 0042): that
/// object's is edited.
#[must_use]
pub fn path_of(doc: &Document, object: NodeId) -> Option<&Arc<Path>> {
    let source = path_data_of(doc, object)?;
    if references::reads_another(doc.graph(), source) {
        return None;
    }
    match &doc.graph().node(source)?.settings {
        Settings::Path(path) => Some(path),
        _ => None,
    }
}

/// The path node making path object `object`'s geometry, whatever points it gives: its own, or
/// those of an object it refers to (ADR 0042). `None` for another object or another kind of
/// geometry.
#[must_use]
pub fn path_data_of(doc: &Document, object: NodeId) -> Option<NodeId> {
    if !is_kind(doc.graph(), object, path_object::KIND.id) {
        return None;
    }
    geometry_of(doc, object).filter(|&source| is_kind(doc.graph(), source, path_data::KIND.id))
}

/// The objects Edit mode edits: the selected path objects whose geometry is a path
/// ([`path_of`]), in the order they were selected.
pub fn edited_paths(doc: &Document) -> impl Iterator<Item = NodeId> + '_ {
    doc.selection()
        .objects()
        .iter()
        .copied()
        .filter(|&object| path_of(doc, object).is_some())
}

/// An object's type, as the id of a node kind: for a path object, the kind of the node that
/// makes its geometry (a path, a rectangle, an ellipse…), through its modifiers (the transforms
/// [`apply_transform`] adds among them); for another object, its own kind (a group, an
/// instance). `None` when `object` is not an object.
#[must_use]
pub fn type_of(doc: &Document, object: NodeId) -> Option<&str> {
    let graph = doc.graph();
    placement(graph, object)?;
    let mut made_by = object;
    if is_kind(graph, object, path_object::KIND.id) {
        let source = |node: NodeId, input: usize| {
            graph
                .links_into(SocketRef::new(node, input))
                .first()
                .and_then(|id| graph.link_of(*id))
                .map(|link| link.from.node)
        };
        let mut next = source(object, path_object::GEOMETRY.index());
        // Down the modifiers, a step per node at most: a cycle ends the walk.
        for _ in 0..graph.nodes().count() {
            let Some(node) = next else { break };
            made_by = node;
            if !modifiers::is_geometry_modifier(graph, node) {
                break;
            }
            next = source(node, modifiers::INPUT);
        }
    }
    Some(graph.node(made_by)?.kind().id())
}

/// Whether `object` can be selected by what selects many objects at once (Select All, Invert):
/// it lies on a page ([`transforms::page_of`]; not an object kept aside to feed others), it is
/// shown, its Visible input on and no collection hiding it, and no collection locks it.
#[must_use]
pub fn selectable(doc: &Document, object: NodeId) -> bool {
    let graph = doc.graph();
    let Some(sockets) = placement(graph, object) else {
        return false;
    };
    let hidden = graph
        .node(object)
        .is_some_and(|node| matches!(node.input(sockets.visible), Some(Value::Bool(false))));
    let collections = doc.collections();
    !hidden
        && !collections.hides(object)
        && !collections.locks(object)
        && transforms::page_of(graph, object).is_some()
}

/// The node linked into the geometry of `object`.
fn geometry_of(doc: &Document, object: NodeId) -> Option<NodeId> {
    let graph = doc.graph();
    graph
        .links_into(SocketRef::new(object, path_object::GEOMETRY.index()))
        .first()
        .and_then(|id| graph.link_of(*id))
        .map(|link| link.from.node)
}

/// Adds a path object of `shape` with a fill, on top of `stack`; returns the object.
///
/// # Errors
///
/// When `stack` is not a Merge, or an edit fails.
pub fn add_shape(doc: &mut Document, stack: NodeId, shape: Shape) -> Result<NodeId, OpError> {
    if !is_kind(doc.graph(), stack, merge::KIND.id) {
        return Err(OpError::WrongKind(stack));
    }
    transaction(doc, shape.label(), |doc| {
        let (source, output) = match shape {
            Shape::Rectangle(size) => {
                let node = add(doc, rectangle::KIND)?;
                set_input(doc, node, rectangle::SIZE.index(), size.into_value())?;
                (node, rectangle::GEOMETRY.index())
            }
            Shape::Ellipse(radii) => {
                let node = add(doc, ellipse::KIND)?;
                set_input(doc, node, ellipse::RADII.index(), radii.into_value())?;
                (node, ellipse::GEOMETRY.index())
            }
            Shape::Triangle(radius) => {
                let node = add(doc, polygon::KIND)?;
                set_input(doc, node, polygon::RADIUS.index(), radius.into_value())?;
                set_input(doc, node, polygon::SIDES.index(), Value::Int(3))?;
                (node, polygon::GEOMETRY.index())
            }
            Shape::Path(path) => {
                let node = add(doc, path_data::KIND)?;
                doc.apply(Edit::SetSettings {
                    node,
                    settings: Box::new(Settings::Path(Arc::new(path))),
                })?;
                (node, path_data::GEOMETRY.index())
            }
        };
        let shape = SocketRef::new(source, output);
        let (object, _) = add_filled(doc, shape, stack, None, MergeEntry::default())?;
        Ok(object)
    })
}

/// Adds a path object of the geometry `shape` gives, with a fill, entering `stack` at `position`
/// (on top when `None`) with `entry`; returns the object and the fill.
fn add_filled(
    doc: &mut Document,
    shape: SocketRef,
    stack: NodeId,
    position: Option<usize>,
    entry: MergeEntry,
) -> Result<(NodeId, NodeId), OpError> {
    let object = add(doc, path_object::KIND)?;
    let geometry = SocketRef::new(object, path_object::GEOMETRY.index());
    link(doc, shape, geometry, None, None)?;
    let paint = add(doc, fill::KIND)?;
    let from = SocketRef::new(paint, fill::PAINT.index());
    let paints = SocketRef::new(object, path_object::PAINTS.index());
    link(doc, from, paints, None, None)?;
    let layer = SocketRef::new(object, path_object::LAYER.index());
    let layers = SocketRef::new(stack, merge::LAYERS.index());
    link(doc, layer, layers, position, Some(entry))?;
    Ok((object, paint))
}

fn check_path_object(doc: &Document, object: NodeId) -> Result<(), OpError> {
    if doc.graph().node(object).is_none() {
        return Err(OpError::NoNode(object));
    }
    if is_kind(doc.graph(), object, path_object::KIND.id) {
        Ok(())
    } else {
        Err(OpError::WrongKind(object))
    }
}

/// Adds a fill on top of `object`'s paints; returns it.
///
/// # Errors
///
/// When `object` is not a path object, or an edit fails.
pub fn add_fill(doc: &mut Document, object: NodeId) -> Result<NodeId, OpError> {
    add_paint(doc, object, fill::KIND, fill::PAINT.index(), "Add fill")
}

/// Adds a stroke on top of `object`'s paints; returns it.
///
/// # Errors
///
/// When `object` is not a path object, or an edit fails.
pub fn add_stroke(doc: &mut Document, object: NodeId) -> Result<NodeId, OpError> {
    add_paint(
        doc,
        object,
        stroke::KIND,
        stroke::PAINT.index(),
        "Add stroke",
    )
}

/// The layer in its own space of `object`, a path or group object: what an instance of it
/// shows.
///
/// # Errors
///
/// When `object` is not in the document, or is not one of those.
fn own_layer(doc: &Document, object: NodeId) -> Result<SocketRef, OpError> {
    let graph = doc.graph();
    if graph.node(object).is_none() {
        return Err(OpError::NoNode(object));
    }
    transforms::local_layer(graph, object).ok_or(OpError::WrongKind(object))
}

/// Adds a pattern fill to `object` whose motif is `motif`'s own layer, on top of its paints.
/// Returns the fill.
///
/// # Errors
///
/// When `object` is not a path object or `motif` not a path or group object;
/// [`OpError::Cycle`] when `motif` draws `object`, as a group holding it does; or when an edit
/// fails.
pub fn add_pattern_fill(
    doc: &mut Document,
    object: NodeId,
    motif: NodeId,
) -> Result<NodeId, OpError> {
    check_path_object(doc, object)?;
    let motif = own_layer(doc, motif)?;
    transaction(doc, "Add pattern fill", |doc| {
        let paint = add(doc, pattern_fill::KIND)?;
        link(
            doc,
            motif,
            SocketRef::new(paint, pattern_fill::MOTIF.index()),
            None,
            None,
        )?;
        let painted = link(
            doc,
            SocketRef::new(paint, pattern_fill::PAINT.index()),
            SocketRef::new(object, path_object::PAINTS.index()),
            None,
            None,
        )?;
        match doc.graph().status(painted) {
            Some(LinkStatus::Valid(_)) => Ok(paint),
            _ => Err(OpError::Cycle),
        }
    })
}

/// Adds an instanced fill to `object`, on top of its paints: circles of radius 2 on a lattice
/// of 24, cut at its outline. Returns the fill.
///
/// # Errors
///
/// When `object` is not a path object, or an edit fails.
pub fn add_instanced_fill(doc: &mut Document, object: NodeId) -> Result<NodeId, OpError> {
    add_paint(
        doc,
        object,
        instanced_fill::KIND,
        instanced_fill::PAINT.index(),
        "Add instanced fill",
    )
}

fn add_paint(
    doc: &mut Document,
    object: NodeId,
    kind: &'static NodeKind,
    output: usize,
    label: &str,
) -> Result<NodeId, OpError> {
    check_path_object(doc, object)?;
    transaction(doc, label, |doc| {
        let paint = add(doc, kind)?;
        link(
            doc,
            SocketRef::new(paint, output),
            SocketRef::new(object, path_object::PAINTS.index()),
            None,
            None,
        )?;
        Ok(paint)
    })
}

/// The link of paint `paint` into `object`'s paints.
fn paint_link(doc: &Document, object: NodeId, paint: NodeId) -> Result<LinkId, OpError> {
    let paints = SocketRef::new(object, path_object::PAINTS.index());
    doc.graph()
        .links_into(paints)
        .iter()
        .copied()
        .find(|id| {
            doc.graph()
                .link_of(*id)
                .is_some_and(|l| l.from.node == paint)
        })
        .ok_or(OpError::Customized("the paint does not feed the object"))
}

/// Removes `paint` from `object`: the paint node, or only its link when it also feeds
/// something else (a shared paint).
///
/// # Errors
///
/// When the paint does not feed the object, or an edit fails.
pub fn remove_paint(doc: &mut Document, object: NodeId, paint: NodeId) -> Result<(), OpError> {
    check_path_object(doc, object)?;
    let id = paint_link(doc, object, paint)?;
    let shared = (doc.graph().links_of(paint))
        .filter(|l| l.from.node == paint)
        .count()
        > 1;
    transaction(doc, "Remove paint", |doc| {
        if shared {
            doc.apply(Edit::Unlink(id))?;
        } else {
            doc.apply(Edit::RemoveNode(paint))?;
        }
        Ok(())
    })
}

/// Mutes `node` or not, as one step: a muted paint paints nothing, a muted modifier passes its
/// geometry through ([`crate::Node::is_muted`]). Nothing changes when it already is so.
///
/// # Errors
///
/// When there is no such node, its kind cannot be muted ([`crate::KindRef::can_mute`]), or an
/// edit fails.
pub fn set_muted(doc: &mut Document, node: NodeId, muted: bool) -> Result<(), OpError> {
    let current = doc.graph().node(node).ok_or(OpError::NoNode(node))?;
    if !current.kind().can_mute() {
        return Err(OpError::WrongKind(node));
    }
    if current.is_muted() == muted {
        return Ok(());
    }
    let label = if muted { "Mute" } else { "Unmute" };
    transaction(doc, label, |doc| Ok(doc.apply(Edit::Mute { node, muted })?))
}

/// Moves `paint` to `position` among `object`'s paints (0: painted first, at the bottom).
///
/// # Errors
///
/// When the paint does not feed the object, or an edit fails.
pub fn move_paint(
    doc: &mut Document,
    object: NodeId,
    paint: NodeId,
    position: usize,
) -> Result<(), OpError> {
    check_path_object(doc, object)?;
    let id = paint_link(doc, object, paint)?;
    transaction(doc, "Move paint", |doc| relink_at(doc, id, position))
}

/// Puts `object`'s paints in `order`, bottom first (painted first), as one step: the same
/// paints, each keeping its link and its stack entry. A paint feeding the object twice comes
/// twice in `order`. Nothing changes when they are in that order already.
///
/// # Errors
///
/// When `object` is not a path object, `order` is not its paints in some order, or an edit
/// fails.
pub fn order_paints(doc: &mut Document, object: NodeId, order: &[NodeId]) -> Result<(), OpError> {
    check_path_object(doc, object)?;
    let mut held: Vec<NodeId> = paints(doc, object).collect();
    let mut asked = order.to_vec();
    held.sort_unstable();
    asked.sort_unstable();
    if held != asked {
        return Err(OpError::Customized("not the object's paints"));
    }
    let socket = SocketRef::new(object, path_object::PAINTS.index());
    transaction(doc, "Order paints", |doc| {
        // Each in its place in turn, from a link among those not placed yet: those before it
        // are in theirs, a paint linked twice the same.
        for (position, &paint) in order.iter().enumerate() {
            let graph = doc.graph();
            let links = graph.links_into(socket);
            let found = links.iter().skip(position).position(|id| {
                graph
                    .link_of(*id)
                    .is_some_and(|link| link.from.node == paint)
            });
            match found {
                Some(0) => {}
                Some(offset) => {
                    let id = links[position + offset];
                    relink_at(doc, id, position)?;
                }
                None => return Err(OpError::Customized("not the object's paints")),
            }
        }
        Ok(())
    })
}

/// Puts link `id` back at `position` of its input's list, keeping its id and entry.
fn relink_at(doc: &mut Document, id: LinkId, position: usize) -> Result<(), OpError> {
    let entry = doc.graph().merge_entry(id);
    let link = *doc.graph().link_of(id).ok_or(EditError::NoLink(id))?;
    doc.apply(Edit::Unlink(id))?;
    doc.apply(Edit::Link(PlacedLink {
        link,
        position,
        entry,
    }))?;
    Ok(())
}

/// `object`'s paints, bottom first (painted first): its fills and strokes of every kind, their
/// nodes; none when it is not a path object.
pub fn paints(doc: &Document, object: NodeId) -> impl DoubleEndedIterator<Item = NodeId> + '_ {
    let graph = doc.graph();
    let links = if is_kind(graph, object, path_object::KIND.id) {
        graph.links_into(SocketRef::new(object, path_object::PAINTS.index()))
    } else {
        &[]
    };
    links
        .iter()
        .filter_map(|id| graph.link_of(*id))
        .map(|link| link.from.node)
}

/// `object`'s plain paints of `kind` (fills or strokes) that paint, bottom first: their nodes.
/// A muted one is left aside: what reads and sets an object's style reads and sets what it is
/// painted with, and leaves a muted paint as it is.
fn plain_paints<'a>(
    doc: &'a Document,
    object: NodeId,
    kind: &'static NodeKind,
) -> impl Iterator<Item = NodeId> + 'a {
    let graph = doc.graph();
    paints(doc, object).filter(move |paint| {
        is_kind(graph, *paint, kind.id) && graph.node(*paint).is_some_and(|node| !node.is_muted())
    })
}

/// The strokes of `object` that draw marks, bottom first: its plain strokes measured in
/// document units and not muted, as one measured in the view's pixels draws none, nor does a
/// muted one. Line Mark mode places new marks on the top one. None when `object` is not a path
/// object.
pub fn mark_strokes(doc: &Document, object: NodeId) -> impl Iterator<Item = NodeId> + '_ {
    let graph = doc.graph();
    check_path_object(doc, object)
        .ok()
        .into_iter()
        .flat_map(move |()| plain_paints(doc, object, stroke::KIND))
        .filter(move |paint| {
            graph
                .typed::<stroke::Stroke>(*paint)
                .is_some_and(|node| node.get(stroke::UNITS) == StrokeUnits::Document)
        })
}

/// The dashes, repeats and marks of stroke `stroke`; `None` when it is no stroke.
pub fn stroke_settings(doc: &Document, stroke: NodeId) -> Option<&Arc<StrokeSettings>> {
    match &doc.graph().node(stroke)?.settings {
        Settings::Stroke(settings) => Some(settings),
        _ => None,
    }
}

/// Sets the marks of stroke `stroke`, its dashes and repeats staying: one step, as every
/// edit of marks in Line Mark mode.
///
/// # Errors
///
/// When `stroke` is no stroke, or the edit fails.
pub fn set_marks(
    doc: &mut Document,
    stroke: NodeId,
    marks: Vec<StrokeMark>,
) -> Result<(), OpError> {
    let settings = stroke_settings(doc, stroke).ok_or(OpError::WrongKind(stroke))?;
    let settings = StrokeSettings {
        dashes: settings.dashes.clone(),
        repeats: settings.repeats.clone(),
        marks,
    };
    transaction(doc, "Set marks", |doc| {
        doc.apply(Edit::SetSettings {
            node: stroke,
            settings: Box::new(Settings::Stroke(Arc::new(settings))),
        })?;
        Ok(())
    })
}

/// Adds `mark` after the marks of stroke `stroke`: one step. The mark added.
///
/// # Errors
///
/// When `stroke` is no stroke, holds as many marks as can be told apart, or the edit fails.
pub fn add_mark(doc: &mut Document, stroke: NodeId, mark: StrokeMark) -> Result<MarkRef, OpError> {
    let marks = &stroke_settings(doc, stroke)
        .ok_or(OpError::WrongKind(stroke))?
        .marks;
    let index = u32::try_from(marks.len()).map_err(|_| OpError::Full(stroke))?;
    let mut marks = marks.clone();
    marks.push(mark);
    set_marks(doc, stroke, marks)?;
    Ok(MarkRef { stroke, index })
}

/// Adds `added` after the marks of stroke `stroke`, in order: one step, none when `added` is
/// empty. The marks added.
///
/// # Errors
///
/// When `stroke` is no stroke, would hold more marks than can be told apart, or the edit fails.
pub fn add_marks(
    doc: &mut Document,
    stroke: NodeId,
    added: impl IntoIterator<Item = StrokeMark>,
) -> Result<Vec<MarkRef>, OpError> {
    let marks = &stroke_settings(doc, stroke)
        .ok_or(OpError::WrongKind(stroke))?
        .marks;
    let first = marks.len();
    let mut marks = marks.clone();
    marks.extend(added);
    if marks.len() == first {
        return Ok(Vec::new());
    }
    let refs = (first..marks.len())
        .map(|index| {
            let index = u32::try_from(index).map_err(|_| OpError::Full(stroke))?;
            Ok(MarkRef { stroke, index })
        })
        .collect::<Result<Vec<_>, OpError>>()?;
    set_marks(doc, stroke, marks)?;
    Ok(refs)
}

/// Changes each of `marks` with `change`, given the mark and its settings: one step, the strokes
/// whose marks stay as they were left untouched. Marks no longer there are passed over; each
/// must be listed once. How many marks changed.
///
/// # Errors
///
/// When an edit fails; nothing changes then.
pub fn update_marks(
    doc: &mut Document,
    marks: &[MarkRef],
    mut change: impl FnMut(MarkRef, &mut StrokeMark),
) -> Result<usize, OpError> {
    transaction(doc, "Change marks", |doc| {
        let mut changed = 0;
        for group in marks.chunk_by(|a, b| a.stroke == b.stroke) {
            let Some(stroke) = group.first().map(|mark| mark.stroke) else {
                continue;
            };
            let Some(settings) = stroke_settings(doc, stroke).map(Arc::clone) else {
                continue;
            };
            let mut edited = settings.marks.clone();
            for &mark in group {
                if let Some(settings) = usize::try_from(mark.index)
                    .ok()
                    .and_then(|index| edited.get_mut(index))
                {
                    change(mark, settings);
                }
            }
            let count = edited
                .iter()
                .zip(&settings.marks)
                .filter(|(after, before)| after != before)
                .count();
            if count > 0 {
                set_marks(doc, stroke, edited)?;
                changed += count;
            }
        }
        Ok(changed)
    })
}

/// Counts each of `marks` in shares of its stroke's width in percent (`percent`), or in lengths
/// as that width counts: its distance from the line and its objects' sizes, shifts and own
/// distances, the drawing staying as it was. One step; marks counted that way already, and
/// marks no longer there, are passed over; each must be listed once. The width is the one the
/// stroke draws with ([`stroke_width`]), a link's included: on a stroke without width, the
/// numbers stay and only count the other way.
/// How many marks changed.
///
/// # Errors
///
/// When an edit fails; nothing changes then.
pub fn count_marks_in(
    doc: &mut Document,
    marks: &[MarkRef],
    percent: bool,
) -> Result<usize, OpError> {
    update_marks_on_widths(doc, marks, |mark, width| mark.count_in(percent, width))
}

/// Adds an object of `shape` after those of `list` in each of `marks` that has it, counted as its
/// mark or its gap counts and sized on its stroke's width ([`StrokeMark::add_object`]): one step.
/// Marks no longer there are passed over; each must be listed once. How many marks changed.
///
/// # Errors
///
/// When an edit fails; nothing changes then.
pub fn add_mark_objects(
    doc: &mut Document,
    marks: &[MarkRef],
    list: ObjectList,
    shape: MarkShape,
) -> Result<usize, OpError> {
    update_marks_on_widths(doc, marks, |mark, width| {
        mark.add_object(list, shape, width);
    })
}

/// Removes the object at `place` from each of `marks` that has one there
/// ([`StrokeMark::remove_object`]): one step. Marks no longer there are passed over; each must be
/// listed once. How many marks changed.
///
/// # Errors
///
/// When an edit fails; nothing changes then.
pub fn remove_mark_objects(
    doc: &mut Document,
    marks: &[MarkRef],
    place: ObjectPlace,
) -> Result<usize, OpError> {
    update_marks_on_widths(doc, marks, |mark, width| mark.remove_object(place, width))
}

/// The width stroke `stroke` draws with, which its marks' shares count on: what the link into
/// its Width input gives, as evaluation reads it ([`transforms::input_value`]), else its own
/// (#348); `None` when it is no stroke.
pub fn stroke_width(doc: &Document, stroke: NodeId) -> Option<f64> {
    let graph = doc.graph();
    let node = graph.typed::<stroke::Stroke>(stroke)?;
    let width = SocketRef::new(stroke, stroke::WIDTH.index());
    let read = transforms::input_value(graph, width).and_then(|value| f64::from_value(&value));
    Some(read.unwrap_or_else(|| node.get(stroke::WIDTH)))
}

/// [`update_marks`], `change` given each mark and the width of its stroke ([`stroke_width`]).
///
/// # Errors
///
/// When an edit fails; nothing changes then.
pub fn update_marks_on_widths(
    doc: &mut Document,
    marks: &[MarkRef],
    mut change: impl FnMut(&mut StrokeMark, f64),
) -> Result<usize, OpError> {
    // Each stroke's width, read before its marks change.
    let mut widths: Vec<(NodeId, f64)> = marks
        .chunk_by(|a, b| a.stroke == b.stroke)
        .filter_map(|group| group.first())
        .map(|mark| (mark.stroke, stroke_width(doc, mark.stroke).unwrap_or(0.0)))
        .collect();
    widths.sort_unstable_by_key(|&(stroke, _)| stroke);
    widths.dedup_by_key(|&mut (stroke, _)| stroke);
    update_marks(doc, marks, |mark, settings| {
        let width = widths
            .binary_search_by_key(&mark.stroke, |&(stroke, _)| stroke)
            .ok()
            .and_then(|place| widths.get(place))
            .map_or(0.0, |&(_, width)| width);
        change(settings, width);
    })
}

/// Deletes `marks`, in any order, and deselects them: one step. The selected marks after them
/// on their strokes move down, still selecting the same marks. Marks no longer there are passed
/// over. How many marks were deleted.
///
/// # Errors
///
/// When an edit fails; nothing changes then.
pub fn delete_marks(doc: &mut Document, marks: &[MarkRef]) -> Result<usize, OpError> {
    let mut deleted: Vec<MarkRef> = marks
        .iter()
        .copied()
        .filter(|mark| {
            stroke_settings(doc, mark.stroke).is_some_and(|settings| {
                usize::try_from(mark.index).is_ok_and(|index| index < settings.marks.len())
            })
        })
        .collect();
    deleted.sort_unstable();
    deleted.dedup();
    if deleted.is_empty() {
        return Ok(0);
    }
    transaction(doc, "Delete marks", |doc| {
        for group in deleted.chunk_by(|a, b| a.stroke == b.stroke) {
            let Some(stroke) = group.first().map(|mark| mark.stroke) else {
                continue;
            };
            let Some(settings) = stroke_settings(doc, stroke) else {
                continue;
            };
            let kept = (0..)
                .zip(&settings.marks)
                .filter(|(index, _)| {
                    group
                        .binary_search(&MarkRef {
                            stroke,
                            index: *index,
                        })
                        .is_err()
                })
                .map(|(_, mark)| mark.clone())
                .collect();
            set_marks(doc, stroke, kept)?;
        }
        let mut selection = doc.selection().clone();
        selection.remove_marks(&deleted);
        doc.select(selection, "Select");
        Ok(deleted.len())
    })
}

/// What path object `object` is painted with, as a style: its top fill's color, and its top
/// stroke's color and width, of those not muted. Pattern and instanced fills are not part of
/// it. `None` when `object` is not a path object.
pub fn style_of(doc: &Document, object: NodeId) -> Option<DefaultStyle> {
    check_path_object(doc, object).ok()?;
    let graph = doc.graph();
    let fill = plain_paints(doc, object, fill::KIND)
        .last()
        .and_then(|paint| graph.typed::<fill::Fill>(paint))
        .map(|paint| paint.get(fill::COLOR));
    let stroke = plain_paints(doc, object, stroke::KIND)
        .last()
        .and_then(|paint| graph.typed::<stroke::Stroke>(paint))
        .map(|paint| DefaultStroke {
            color: paint.get(stroke::COLOR),
            width: paint.get(stroke::WIDTH),
        });
    Some(DefaultStyle { fill, stroke })
}

/// Removes `object`'s plain paints of `kind` not muted: each node, or only its link when it also
/// feeds something else.
fn remove_plain_paints(
    doc: &mut Document,
    object: NodeId,
    kind: &'static NodeKind,
) -> Result<(), OpError> {
    let paints: Vec<NodeId> = plain_paints(doc, object, kind).collect();
    for paint in paints {
        let id = paint_link(doc, object, paint)?;
        let shared = (doc.graph().links_of(paint))
            .filter(|l| l.from.node == paint)
            .count()
            > 1;
        if shared {
            doc.apply(Edit::Unlink(id))?;
        } else {
            doc.apply(Edit::RemoveNode(paint))?;
        }
    }
    Ok(())
}

/// `object`'s top plain paint of `kind` not muted, or a new one linked from its `output` at
/// `position` among the object's paints (on top when `None`).
fn top_or_new(
    doc: &mut Document,
    object: NodeId,
    kind: &'static NodeKind,
    output: usize,
    position: Option<usize>,
) -> Result<NodeId, OpError> {
    if let Some(paint) = plain_paints(doc, object, kind).last() {
        return Ok(paint);
    }
    let paint = add(doc, kind)?;
    link(
        doc,
        SocketRef::new(paint, output),
        SocketRef::new(object, path_object::PAINTS.index()),
        position,
        None,
    )?;
    Ok(paint)
}

/// Sets `object`'s fill, as the header's fill chip does: the color of its top fill not muted,
/// or of one added below its other paints when it has none; `None` removes those fills. Muted
/// fills, pattern and instanced fills stay.
///
/// # Errors
///
/// When `object` is not a path object, or an edit fails.
pub fn set_fill(
    doc: &mut Document,
    object: NodeId,
    color: Option<LinearRgba>,
) -> Result<(), OpError> {
    check_path_object(doc, object)?;
    transaction(doc, "Set fill", |doc| {
        let Some(color) = color else {
            return remove_plain_paints(doc, object, fill::KIND);
        };
        let paint = top_or_new(doc, object, fill::KIND, fill::PAINT.index(), Some(0))?;
        set_input(doc, paint, fill::COLOR.index(), Value::Color(color))
    })
}

/// Sets `object`'s stroke, as the header's stroke chip does: the color and width of its top
/// stroke not muted, or of one added on top of its paints when it has none; `None` removes
/// those strokes. Muted strokes stay.
///
/// # Errors
///
/// When `object` is not a path object, or an edit fails.
pub fn set_stroke(
    doc: &mut Document,
    object: NodeId,
    stroke: Option<DefaultStroke>,
) -> Result<(), OpError> {
    check_path_object(doc, object)?;
    transaction(doc, "Set stroke", |doc| {
        let Some(DefaultStroke { color, width }) = stroke else {
            return remove_plain_paints(doc, object, stroke::KIND);
        };
        let paint = top_or_new(doc, object, stroke::KIND, stroke::PAINT.index(), None)?;
        set_input(doc, paint, stroke::COLOR.index(), Value::Color(color))?;
        set_input(doc, paint, stroke::WIDTH.index(), Value::Float(width))
    })
}

/// Sets input `index` of `node` to `value` (a property, from the property editors).
///
/// # Errors
///
/// When the input does not exist or the value is not of its type.
pub fn set_property(
    doc: &mut Document,
    node: NodeId,
    index: usize,
    value: Value,
) -> Result<(), OpError> {
    set_property_in(doc, &[], node, index, value)
}

/// Sets input `index` of `node`, a node of the graph at `at` (ADR 0036), to `value`: a field of
/// the Node Graph, inside a node group as at the top ([`set_property`]). Within a gesture's
/// transaction, setting it again keeps one step.
///
/// # Errors
///
/// When a group of the address is missing, the input does not exist or the value is not of its
/// type. For an object input, as [`refer`] refuses it: an object inside a node group
/// ([`OpError::Customized`]), what is no object ([`OpError::WrongKind`]), one that would close a
/// cycle ([`OpError::Cycle`]).
pub fn set_property_in(
    doc: &mut Document,
    at: &[GroupId],
    node: NodeId,
    index: usize,
    value: Value,
) -> Result<(), OpError> {
    graph_at(doc, at)?;
    // A reference is checked as one (ADR 0042).
    if let Value::Object(object) = value {
        return refer(doc, at, node, index, object);
    }
    transaction(doc, "Set property", |doc| {
        let set = Edit::SetInput { node, index, value };
        Ok(doc.apply(Edit::within(at, set))?)
    })
}

/// Sets `object`'s location, in its space: a move. A location a link drives keeps its own
/// value ([`transforms::driven`]): what shows is the link's. Within a gesture's transaction,
/// setting it again keeps one step.
///
/// # Errors
///
/// When `object` is not an object, or the edit fails.
pub fn set_location(doc: &mut Document, object: NodeId, location: Vector) -> Result<(), OpError> {
    let sockets = placement(doc.graph(), object).ok_or(OpError::WrongKind(object))?;
    if transforms::driven(doc.graph(), object).location {
        return Ok(());
    }
    transaction(doc, "Move", |doc| {
        set_input(doc, object, sockets.location, Value::Vector(location))
    })
}

/// Sets `object`'s location, rotation and scale, in its space: a rotation or a scale. A part a
/// link drives keeps its own value ([`transforms::driven`]). Within a gesture's transaction,
/// setting them again keeps one step.
///
/// # Errors
///
/// When `object` is not an object, or an edit fails.
pub fn set_transform(doc: &mut Document, object: NodeId, local: Transform) -> Result<(), OpError> {
    if placement(doc.graph(), object).is_none() {
        return Err(OpError::WrongKind(object));
    }
    transaction(doc, "Transform", |doc| set_local(doc, object, local))
}

/// Locks the parts of `object`'s placement that `locks` names, and unlocks the others: what
/// the editors' transforms leave as it is ([`Locks`]). Locks as they were already edit
/// nothing.
///
/// # Errors
///
/// When `object` is not there or not an object, or the edit fails.
pub fn set_locks(doc: &mut Document, object: NodeId, locks: Locks) -> Result<(), OpError> {
    let node = doc.graph().node(object).ok_or(OpError::NoNode(object))?;
    let Settings::Object {
        parent_inverse,
        locks: before,
    } = node.settings
    else {
        return Err(OpError::WrongKind(object));
    };
    if before == locks {
        return Ok(());
    }
    let settings = Box::new(Settings::Object {
        parent_inverse,
        locks,
    });
    transaction(doc, "Lock", |doc| {
        doc.apply(Edit::SetSettings {
            node: object,
            settings,
        })?;
        Ok(())
    })
}

/// Sets how `object` composites in its stack.
///
/// # Errors
///
/// When the object is not in exactly one stack, or an edit fails.
pub fn set_entry(doc: &mut Document, object: NodeId, entry: MergeEntry) -> Result<(), OpError> {
    let (id, stack) = stack_entry(doc, object)?;
    let Some(Settings::Merge(entries)) = doc.graph().node(stack).map(|n| n.settings.clone()) else {
        return Err(OpError::Customized("the stack has no entries"));
    };
    let mut entries = entries;
    entries.insert(id, entry);
    transaction(doc, "Set blending", |doc| {
        doc.apply(Edit::SetSettings {
            node: stack,
            settings: Box::new(Settings::Merge(entries)),
        })?;
        Ok(())
    })
}

/// Sets `object`'s blend mode in its stack.
///
/// # Errors
///
/// As [`set_entry`].
pub fn set_blend(doc: &mut Document, object: NodeId, blend: BlendMode) -> Result<(), OpError> {
    let (id, _) = stack_entry(doc, object)?;
    let entry = doc.graph().merge_entry(id).unwrap_or_default();
    set_entry(doc, object, MergeEntry { blend, ..entry })
}

/// Sets `object`'s opacity in its stack: its entry's, which the stack blends it with. Its own
/// opacity is another ([`set_opacity`]).
///
/// # Errors
///
/// As [`set_entry`].
pub fn set_entry_opacity(doc: &mut Document, object: NodeId, opacity: f64) -> Result<(), OpError> {
    let (id, _) = stack_entry(doc, object)?;
    let entry = doc.graph().merge_entry(id).unwrap_or_default();
    set_entry(doc, object, MergeEntry { opacity, ..entry })
}

/// How an object shows by its own Visible input.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Visibility {
    /// What the input shows: the value of the link driving it, else its own.
    pub visible: bool,
    /// Whether a link drives it: its own value, which setting changes, then does not show.
    pub linked: bool,
}

/// The value `input` shows: the value of the valid link driving it, else its own (a link
/// from what only evaluation computes leaves it its own).
fn shown_input(graph: &Graph, input: SocketRef) -> Option<Value> {
    transforms::input_value(graph, input)
        .or_else(|| graph.node(input.node)?.input(input.index).cloned())
}

/// How `object` shows by its Visible input; `None` when it is not an object. Collections may
/// hide it still ([`Collections::hides`](crate::collection::Collections::hides)).
#[must_use]
pub fn visibility(doc: &Document, object: NodeId) -> Option<Visibility> {
    let graph = doc.graph();
    let sockets = placement(graph, object)?;
    let input = SocketRef::new(object, sockets.visible);
    Some(Visibility {
        visible: !matches!(shown_input(graph, input), Some(Value::Bool(false))),
        linked: transforms::is_driven(graph, input),
    })
}

/// Shows or hides `object` by its Visible input, as the Outliner's eye does.
///
/// # Errors
///
/// When `object` is not an object, a link drives its Visible input ([`OpError::Driven`]), or
/// the edit fails.
pub fn set_visible(doc: &mut Document, object: NodeId, visible: bool) -> Result<(), OpError> {
    let current = visibility(doc, object).ok_or(OpError::WrongKind(object))?;
    if current.linked {
        return Err(OpError::Driven);
    }
    if current.visible == visible {
        return Ok(());
    }
    let sockets = placement(doc.graph(), object).ok_or(OpError::WrongKind(object))?;
    let label = if visible { "Show" } else { "Hide" };
    transaction(doc, label, |doc| {
        set_input(doc, object, sockets.visible, Value::Bool(visible))
    })
}

/// `object`'s own opacity, from 0 to 1: its Opacity input, which what it draws, clips and masks
/// takes before a stack blends it (ADR 0028), as a mask's says where it shows what it masks.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Opacity {
    /// What the input shows: the value of the link driving it, else its own.
    pub value: f64,
    /// Whether a link drives it: its own value, which setting changes, then does not show.
    pub linked: bool,
}

/// `object`'s own opacity ([`Opacity`]); `None` when it is not an object.
#[must_use]
pub fn opacity(doc: &Document, object: NodeId) -> Option<Opacity> {
    let graph = doc.graph();
    let sockets = placement(graph, object)?;
    let input = SocketRef::new(object, sockets.opacity);
    Some(Opacity {
        value: match shown_input(graph, input) {
            Some(Value::Float(value)) => value,
            _ => 1.0,
        },
        linked: transforms::is_driven(graph, input),
    })
}

/// Sets `object`'s own opacity ([`Opacity`]), clamped from 0 to 1. Within a gesture's
/// transaction, setting it again keeps one step.
///
/// # Errors
///
/// When `object` is not an object, a link drives its Opacity input ([`OpError::Driven`]),
/// `opacity` is no number ([`OpError::Degenerate`]), or the edit fails.
pub fn set_opacity(doc: &mut Document, object: NodeId, opacity: f64) -> Result<(), OpError> {
    let current = self::opacity(doc, object).ok_or(OpError::WrongKind(object))?;
    if current.linked {
        return Err(OpError::Driven);
    }
    if opacity.is_nan() {
        return Err(OpError::Degenerate);
    }
    let opacity = opacity.clamp(0.0, 1.0);
    if current.value.to_bits() == opacity.to_bits() {
        return Ok(());
    }
    let sockets = placement(doc.graph(), object).ok_or(OpError::WrongKind(object))?;
    transaction(doc, "Opacity", |doc| {
        set_input(doc, object, sockets.opacity, Value::Float(opacity))
    })
}

/// Moves `object` to `position` in its stack (0: at the bottom).
///
/// # Errors
///
/// When the object is not in exactly one stack, or an edit fails.
pub fn move_in_stack(doc: &mut Document, object: NodeId, position: usize) -> Result<(), OpError> {
    let (id, _) = stack_entry(doc, object)?;
    transaction(doc, "Move in stack", |doc| relink_at(doc, id, position))
}

/// Groups `objects` into a new group object; returns the group. Those a group among them holds
/// go with it, and so do the masks one among them holds; the other masks are released first
/// ([`release`]). The group takes the place of the topmost of the others in its stack; those of
/// other stacks leave theirs for it. They keep their order, how they composite and their places
/// in the world; those with a parent of their own follow it still. The group's origin is the
/// center of what they show ([`Evaluator::bounds`]), or the middle of their origins when they
/// show nothing.
///
/// # Errors
///
/// When one of them is not an object, or not in one stack; [`OpError::Cycle`] when the group
/// would feed one of them (an instance among them showing what the group would lie in) or lie
/// under one of them (the group it would go in parented to one), and nothing changed; or when
/// an edit fails.
pub fn group(doc: &mut Document, objects: &[NodeId]) -> Result<NodeId, OpError> {
    if !masks::has_strays(doc, objects) {
        return group_layers(doc, objects);
    }
    acyclic_transaction(doc, "Group", |doc| {
        masks::release_masks(doc, objects)?;
        group_layers(doc, objects)
    })
}

/// [`group`], once the masks none of the others holds are released.
fn group_layers(doc: &mut Document, objects: &[NodeId]) -> Result<NodeId, OpError> {
    let members = Member::gather(doc, objects)?;
    let top = members
        .last()
        .ok_or(OpError::Customized("nothing to group"))?;
    let (top_entered, stack) = stack_entry(doc, top.object)?;
    let mut evaluator = Evaluator::new();
    let bounds = members
        .iter()
        .filter_map(|member| evaluator.bounds(doc, member.object))
        .reduce(Rect::union);
    let origin = bounds.map_or_else(|| Member::middle(&members), Rect::center);
    // Nor a loop of transforms: the group under one of its members, through the parent of the
    // group it goes in.
    acyclic_transaction(doc, "Group", |doc| {
        let content = add(doc, merge::KIND)?;
        let group = add(doc, group_object::KIND)?;
        link(
            doc,
            SocketRef::new(content, merge::LAYER.index()),
            SocketRef::new(group, group_object::CONTENT.index()),
            None,
            None,
        )?;
        // Just above the topmost: where it lay, once the members leave.
        let above = doc.graph().position_of(top_entered).map(|top| top + 1);
        link(
            doc,
            SocketRef::new(group, group_object::LAYER.index()),
            SocketRef::new(stack, merge::LAYERS.index()),
            above,
            Some(MergeEntry::default()),
        )?;
        let to_space = transforms::space(doc.graph(), group)
            .inverse()
            .ok_or(OpError::Degenerate)?;
        let location = (to_space * origin).to_vector();
        set_input(
            doc,
            group,
            group_object::LOCATION.index(),
            location.into_value(),
        )?;
        let group_world = transforms::world(doc.graph(), group);
        for member in &members {
            let entry = doc.graph().merge_entry(member.entered);
            doc.apply(Edit::Unlink(member.entered))?;
            let layer = placement(doc.graph(), member.object)
                .ok_or(OpError::WrongKind(member.object))?
                .layer;
            link(
                doc,
                SocketRef::new(member.object, layer),
                SocketRef::new(content, merge::LAYERS.index()),
                None,
                entry,
            )?;
            if !member.parented {
                keep_world(doc, member.object, member.world, group_world)?;
            }
        }
        Ok(group)
    })
}

/// An object to group, as it was.
struct Member {
    object: NodeId,
    /// Its link into its stack.
    entered: LinkId,
    world: Affine,
    /// Whether a link drives its Parent input ([`transforms::parent_source`]): its space is
    /// that link's, whatever holds it.
    parented: bool,
}

impl Member {
    /// The members of a group of `objects`, bottom first: those no group among them holds.
    fn gather(doc: &Document, objects: &[NodeId]) -> Result<Vec<Self>, OpError> {
        let graph = doc.graph();
        if let Some(&other) = objects
            .iter()
            .find(|&&object| placement(graph, object).is_none())
        {
            return Err(OpError::WrongKind(other));
        }
        let asked: BTreeSet<NodeId> = objects.iter().copied().collect();
        let pages: Vec<NodeId> = pages(doc).collect();
        let mut members = Vec::with_capacity(asked.len());
        for &object in &asked {
            if transforms::holders(graph, object).any(|group| asked.contains(&group)) {
                continue;
            }
            let (entered, _) = stack_entry(doc, object)?;
            let member = Self {
                object,
                entered,
                world: transforms::world(graph, object),
                parented: transforms::parent_source(graph, object).is_some(),
            };
            members.push((place_in(graph, &pages, object), member));
        }
        members.sort_by(|(a, _), (b, _)| a.cmp(b));
        Ok(members.into_iter().map(|(_, member)| member).collect())
    }

    /// The middle of the members' origins in the world.
    fn middle(members: &[Self]) -> Point {
        let sum = members
            .iter()
            .fold(Vector::ZERO, |sum, member| sum + member.world.translation());
        #[allow(clippy::cast_precision_loss, reason = "a count of objects")]
        let count = members.len().max(1) as f64;
        (sum / count).to_point()
    }
}

/// Where `object` draws among all ([`place_in`]): a place in a stack for each object it lies
/// in, whether that is a clip stack first, which draws over a group's own.
type Place = Vec<(bool, usize)>;

/// Where `object` draws among all: its page's place in `pages`, then those of the groups that
/// hold it in their stacks, from the outermost, then its own. Ordered so, objects go bottom
/// first.
fn place_in(graph: &Graph, pages: &[NodeId], object: NodeId) -> Place {
    let mut places: Place = core::iter::once(object)
        .chain(transforms::holders(graph, object))
        .filter_map(|held| {
            let sockets = placement(graph, held)?;
            let link = graph
                .links_from(SocketRef::new(held, sockets.layer))
                .find(|link| is_kind(graph, link.to.node, merge::KIND.id))?;
            let clips = transforms::held_by(graph, link.to.node)
                .is_some_and(|entered| transforms::clips(graph, entered));
            Some((clips, graph.position_of(link.id)?))
        })
        .collect();
    let page = transforms::page_of(graph, object);
    let page = pages.iter().position(|&held| Some(held) == page);
    places.push((false, page.unwrap_or(pages.len())));
    places.reverse();
    places
}

/// Puts `object` at `world`: in its location, rotation and scale, and what those cannot tell, a
/// skew, in its parent inverse. A scale of zero of its own cannot carry a skew, which is lost.
///
/// # Errors
///
/// [`OpError::Degenerate`] when its space cannot be inverted (a scale of zero up its chain),
/// and nothing changed; or when an edit fails.
fn put_at(doc: &mut Document, object: NodeId, world: Affine) -> Result<(), OpError> {
    let to_space = transforms::space(doc.graph(), object)
        .inverse()
        .ok_or(OpError::Degenerate)?;
    let local = (to_space * world).decompose().transform;
    set_parent_inverse(doc, object, Affine::IDENTITY)?;
    set_local(doc, object, local)?;
    if transforms::close(transforms::world(doc.graph(), object), world, 1e-9) {
        return Ok(());
    }
    // The parent inverse makes up for what the local transform could not take: a skew, and the
    // parts links drive, which kept their values.
    let local = transforms::local(doc.graph(), object).unwrap_or(local);
    match local.to_affine().inverse() {
        Some(to_local) => set_parent_inverse(doc, object, to_space * world * to_local),
        None => Ok(()),
    }
}

/// Sets `object`'s parent inverse so that its world transform stays `world` in a new `space`.
fn keep_world(
    doc: &mut Document,
    object: NodeId,
    world: Affine,
    space: Affine,
) -> Result<(), OpError> {
    let local = transforms::local(doc.graph(), object).ok_or(OpError::WrongKind(object))?;
    let inverse = space.inverse().ok_or(OpError::Degenerate)?
        * world
        * local.to_affine().inverse().ok_or(OpError::Degenerate)?;
    set_parent_inverse(doc, object, inverse)
}

/// Ungroups `group`: its members take its place in its stack, their world placements kept, and
/// the group goes. What it clips and its masks are released first ([`release`]), just above
/// them: nothing it held is lost. Its children, members or not, keep their places, their parent
/// cleared (*Keep Transform*). Returns the members, then what was released, bottom first.
///
/// A group used elsewhere stays: what shows it (its instances, the Along Paths and the patterns
/// repeating it) and the nodes reading it, by a link or a reference, would be left with nothing.
///
/// # Errors
///
/// [`OpError::Shared`] when something else shows `group` or reads it; [`OpError::Cycle`] when
/// what one of its children gives places what would hold it then ([`clear_parent`]), and nothing
/// changed; when it is not a group object with a stack of its own, or an edit fails.
pub fn ungroup(doc: &mut Document, group: NodeId) -> Result<Vec<NodeId>, OpError> {
    if !is_kind(doc.graph(), group, group_object::KIND.id) {
        return Err(OpError::WrongKind(group));
    }
    let (entry_id, stack) = stack_entry(doc, group)?;
    let content_links = doc
        .graph()
        .links_into(SocketRef::new(group, group_object::CONTENT.index()))
        .to_vec();
    let content = content_links
        .first()
        .and_then(|id| doc.graph().link_of(*id))
        .map(|link| link.from.node)
        .filter(|node| is_kind(doc.graph(), *node, merge::KIND.id))
        .ok_or(OpError::Customized("the group's content is not a stack"))?;
    // Its place in its stack and the space of its children are what ungrouping gives them.
    let graph = doc.graph();
    let is_child =
        |to: SocketRef| placement(graph, to.node).is_some_and(|sockets| sockets.parent == to.index);
    let is_read = (graph.links_of(group))
        .any(|link| link.from.node == group && link.id != entry_id && !is_child(link.to));
    if is_read || graph.referrers(group).next().is_some() {
        return Err(OpError::Shared);
    }
    acyclic_transaction(doc, "Ungroup", |doc| {
        // Its children keep their place in the world, members among them.
        release_children(doc, group)?;
        let mut released = holds(doc, group);
        released.retain(|&object| !matches!(held(doc, object), Some(Held::Member(_))));
        release(doc, &released)?;
        let position = doc.graph().position_of(entry_id).unwrap_or(0);
        let members_links = doc
            .graph()
            .links_into(SocketRef::new(content, merge::LAYERS.index()))
            .to_vec();
        let mut members = Vec::new();
        for (offset, id) in members_links.iter().enumerate() {
            let link_value = *doc.graph().link_of(*id).ok_or(EditError::NoLink(*id))?;
            let object = link_value.from.node;
            let entry = doc.graph().merge_entry(*id);
            let world_before = transforms::world(doc.graph(), object);
            // A layer that is no object keeps no place.
            let placed = placement(doc.graph(), object).is_some()
                && transforms::parent_source(doc.graph(), object).is_none();
            doc.apply(Edit::Unlink(*id))?;
            link(
                doc,
                link_value.from,
                SocketRef::new(stack, merge::LAYERS.index()),
                Some(position + offset),
                entry,
            )?;
            if placed {
                // In the space of the stack it went to: its group's, not the group's parent's.
                let space = transforms::space(doc.graph(), object);
                keep_world(doc, object, world_before, space)?;
            }
            members.push(object);
        }
        for collection in doc
            .collections()
            .of(group)
            .map(|c| c.id)
            .collect::<Vec<_>>()
        {
            edit_collection(doc, collection, |c| {
                c.members.remove(&group);
            })?;
        }
        doc.apply(Edit::RemoveNode(group))?;
        doc.apply(Edit::RemoveNode(content))?;
        members.extend(
            layers(doc, stack)
                .map(|(_, layer)| layer)
                .filter(|layer| released.contains(layer)),
        );
        Ok(members)
    })
}

/// Parents `child` to `parent` (Ctrl+P): the child keeps its place, its own
/// location, rotation and scale unchanged, through its parent inverse.
///
/// # Errors
///
/// When either is not an object; [`OpError::Cycle`] when the parent lies under the child (as
/// under a parent or a group), holds it already (its group: its space), or its world would
/// read itself, and nothing changed; or when an edit fails.
///
/// A parent may show the child (an instance of it) or be made from it (a Boolean cutting it
/// with the child): its world reads its placement alone, so their transforms do not loop.
pub fn parent(doc: &mut Document, child: NodeId, parent: NodeId) -> Result<(), OpError> {
    let sockets = placement(doc.graph(), child).ok_or(OpError::WrongKind(child))?;
    let parent_sockets = placement(doc.graph(), parent).ok_or(OpError::WrongKind(parent))?;
    // No cycle: the child must not lie above the parent, as its parent or its group. Its own
    // holder is its space already.
    let graph = doc.graph();
    if parent == child
        || transforms::ancestors(graph, parent).any(|above| above == child)
        || transforms::holder(graph, child) == Some(parent)
    {
        return Err(OpError::Cycle);
    }
    // Nor through what drives the parent's placement.
    acyclic_transaction(doc, "Parent", |doc| {
        let world_before = transforms::world(doc.graph(), child);
        for id in doc
            .graph()
            .links_into(SocketRef::new(child, sockets.parent))
            .to_vec()
        {
            doc.apply(Edit::Unlink(id))?;
        }
        link(
            doc,
            SocketRef::new(parent, parent_sockets.world),
            SocketRef::new(child, sockets.parent),
            None,
            None,
        )?;
        let parent_world = transforms::world(doc.graph(), parent);
        keep_world(doc, child, world_before, parent_world)
    })
}

/// The ways of clearing a parent (Alt+P).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClearParent {
    /// The child takes its local transform in its new space (its group's, or none).
    Clear,
    /// The child keeps its world placement, baked into its location, rotation and scale; what
    /// those cannot tell, a skew, stays in its parent inverse.
    KeepTransform,
    /// The parent stays; its inverse goes, so the child moves by its parent's transform.
    Inverse,
}

/// Clears `child`'s parent in the way `mode` says.
///
/// # Errors
///
/// When `child` is not an object; [`OpError::Cycle`] when it would lie in the space of a group
/// that what `child` gives places (a measure of its geometry in the world), and nothing changed;
/// or when an edit fails.
pub fn clear_parent(doc: &mut Document, child: NodeId, mode: ClearParent) -> Result<(), OpError> {
    acyclic_transaction(doc, "Clear parent", |doc| unparent(doc, child, mode))
}

/// Clears the parent of `object`'s children, which keep their place in the world: what deleting
/// `object` or ungrouping it does. Never refused, as the parent goes: a link that closes a cycle
/// then stays, invalid.
fn release_children(doc: &mut Document, object: NodeId) -> Result<(), OpError> {
    for child in transforms::children(doc.graph(), object) {
        unparent(doc, child, ClearParent::KeepTransform)?;
    }
    Ok(())
}

/// [`clear_parent`], a link that closes a cycle then staying, invalid.
fn unparent(doc: &mut Document, child: NodeId, mode: ClearParent) -> Result<(), OpError> {
    let sockets = placement(doc.graph(), child).ok_or(OpError::WrongKind(child))?;
    transaction(doc, "Clear parent", |doc| {
        let world_before = transforms::world(doc.graph(), child);
        if mode != ClearParent::Inverse {
            for id in doc
                .graph()
                .links_into(SocketRef::new(child, sockets.parent))
                .to_vec()
            {
                doc.apply(Edit::Unlink(id))?;
            }
        }
        if mode == ClearParent::KeepTransform {
            put_at(doc, child, world_before)
        } else {
            set_parent_inverse(doc, child, Affine::IDENTITY)
        }
    })
}

/// What [`apply_transform`] bakes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Apply {
    /// The location.
    Location,
    /// The rotation.
    Rotation,
    /// The scale.
    Scale,
    /// All three.
    All,
}

/// What [`apply_transform`] and [`set_origin`] could not keep as it looked, all else of the
/// object looking the same.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Unkept {
    /// The object's paints that could not follow: strokes or patterns that other objects share
    /// or that links drive; instanced fills laid out anew from its origin; patterns and instanced
    /// fills that a turn or a skew lays out anew, as the bounds they fill change.
    pub paints: usize,
    /// The modifiers of its geometry that could not follow: Offsets of a chain baked at its
    /// source under a stretch or a skew, which no distance grows alike, their distance taking
    /// the mean scale.
    pub modifiers: usize,
    /// Its copying modifiers (Arrays, Along Paths) whose copies could not keep their places:
    /// their layout follows as closely as it can say it.
    pub copies: usize,
}

/// Bakes `what` of `object`'s transform into what it holds and resets it (Ctrl+A):
/// the object looks the same, and its children keep their world placements ([`set_transform`]
/// would move them). A mirror stays in the transform, a scale of -1 on its axis: baked, it would
/// swap the sides of the object's strokes and marks. Nothing changes, and no step is made, when
/// there is nothing to bake.
///
/// - **A path object's geometry** takes what was baked exactly: a path node's points move, a
///   rectangle's or an ellipse's size scales, a polygon's radius and turn change, a Transform
///   geometry node composes it; a geometry of another kind, or one other objects share, gets a
///   Transform geometry node of its own.
/// - **Its paints follow** ([`Unkept`] counts those that cannot): strokes measured in document
///   units scale their lengths by the object's mean scale (the square root of how it scales
///   areas), their widths, tapers, dashes, repeats and marks ([`StrokeSettings::scaled`]), so
///   that they stay as thick; patterns pinned to the object take the bake into their lattices.
///   Under a scale that is not uniform, neither can stay exactly as drawn, stretched. Instanced
///   fills pinned to the object are laid out anew, and so are patterns and instanced fills under
///   a turn: they fill the bounds of the object's own geometry, which a turn changes.
/// - **A group** bakes into its members that follow it.
///
/// # Errors
///
/// When `object` is not a path or group object; [`OpError::Driven`] when links drive its
/// location, rotation or scale, or the moves or distances of a geometry chain baked at its
/// source, where they have to change; [`OpError::Inexact`] when a Rotate or a Scale of such a
/// chain cannot follow (a turn of what a stretch made is no turn); [`OpError::Degenerate`] when
/// what it would bake flattens it (a scale of zero); [`OpError::Shared`] when instances or
/// patterns show what it holds, or other objects read its geometry in its own space, or a
/// geometry chain baked at its source: baking would change them; or when an edit fails.
pub fn apply_transform(doc: &mut Document, object: NodeId, what: Apply) -> Result<Unkept, OpError> {
    let local = holder(doc, object)?;
    // A mirror stays, on the axis that has it: when one alone does.
    let mirror = if local.scale.x * local.scale.y < 0.0 {
        Vector::new(local.scale.x.signum(), local.scale.y.signum())
    } else {
        Vector::new(1.0, 1.0)
    };
    let mut kept = local;
    match what {
        Apply::Location => kept.location = Vector::ZERO,
        Apply::Rotation => kept.rotation = 0.0,
        Apply::Scale => kept.scale = mirror,
        Apply::All => {
            kept = Transform {
                scale: mirror,
                ..Transform::IDENTITY
            };
        }
    }
    if kept == local {
        return Ok(Unkept::default());
    }
    // kept × baked = local.
    let baked = kept
        .to_affine()
        .inverse()
        .map(|undone| undone * local.to_affine())
        .filter(|baked| baked.inverse().is_some())
        .ok_or(OpError::Degenerate)?;
    if users(doc.graph(), object).any() {
        return Err(OpError::Shared);
    }
    transaction(doc, "Apply transform", |doc| {
        rebase(doc, object, baked, kept)
    })
}

/// Where [`set_origin`] puts an object's origin, or its geometry.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SetOrigin {
    /// The origin to the center of the geometry's bounds, the object staying where it is.
    ToGeometry,
    /// The geometry onto the origin, the center of its bounds there: the object moves, its
    /// origin and its children stay.
    GeometryToOrigin,
    /// The origin to a point of the world (the 2D cursor), the object staying where it is.
    ToPoint(Point),
}

impl SetOrigin {
    /// The name of its step.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::ToGeometry => "Origin to geometry",
            Self::GeometryToOrigin => "Geometry to origin",
            Self::ToPoint(_) => "Origin to point",
        }
    }
}

/// Moves `object`'s origin, or its geometry onto its origin (*Set Origin*). Its
/// geometry is a path object's own, in its own space (its bounds before its transform, strokes
/// left out); a group's, what its members show, as [`group`] centers it. `evaluator` measures
/// it: one for many objects evaluates the document once.
///
/// Moving the origin keeps the object and its children where they lie, and the instances and
/// patterns that show it: each motif stays
/// where it lay, though at the edges of a pattern's region, which the motifs' points decide,
/// some may come or go. Moving the geometry moves the object alone, and what shows it. Nothing
/// changes, and no step is made, when the object shows nothing to center or the origin lies
/// there already.
///
/// # Errors
///
/// When `object` is not a path or group object; [`OpError::Driven`] when links drive its
/// location, rotation or scale, or, where they have to change, the inputs of its modifiers;
/// [`OpError::Degenerate`] when the point, or a group's center, cannot be told in its own space
/// (a scale of zero up its chain); [`OpError::Shared`] when what shows it elsewhere cannot follow
/// its origin (an instance placed by links, an Along Path copying it, its geometry linked out or
/// read by a reference in its own space); or when an edit fails.
pub fn set_origin(
    doc: &mut Document,
    evaluator: &mut Evaluator,
    object: NodeId,
    how: SetOrigin,
) -> Result<Unkept, OpError> {
    let local = holder(doc, object)?;
    let to_own = |doc: &Document| {
        transforms::world(doc.graph(), object)
            .inverse()
            .ok_or(OpError::Degenerate)
    };
    let center = match how {
        SetOrigin::ToPoint(point) => Some(to_own(doc)? * point),
        SetOrigin::ToGeometry | SetOrigin::GeometryToOrigin => {
            if is_kind(doc.graph(), object, path_object::KIND.id) {
                evaluator.geometry_bounds(doc, object).map(Rect::center)
            } else {
                evaluator
                    .bounds(doc, object)
                    .map(|bounds| to_own(doc).map(|to_own| to_own * bounds.center()))
                    .transpose()?
            }
        }
    };
    // Within rounding of where it lies: nothing to move.
    let Some(offset) = center
        .map(Point::to_vector)
        .filter(|offset| offset.length() > 1e-9)
    else {
        return Ok(Unkept::default());
    };
    let moved = Affine::translate(-offset);
    if how == SetOrigin::GeometryToOrigin {
        return transaction(doc, how.label(), |doc| bake(doc, object, moved, false));
    }
    let users = users(doc.graph(), object);
    if users.others {
        return Err(OpError::Shared);
    }
    transaction(doc, how.label(), |doc| {
        let unkept = rebase(doc, object, moved, about(local, offset))?;
        // What shows it moves the other way, by as much in its own space.
        for &instance in &users.instances {
            let local =
                transforms::local(doc.graph(), instance).ok_or(OpError::WrongKind(instance))?;
            rebase(doc, instance, moved, about(local, offset))?;
        }
        for &pattern in &users.patterns {
            follow_motif(doc, pattern, offset)?;
        }
        Ok(unkept)
    })
}

/// `local` about a new origin at `offset` in the space it maps, the same transform once what it
/// maps moves by `-offset`: its location where that point lies.
fn about(local: Transform, offset: Vector) -> Transform {
    Transform {
        location: (local.to_affine() * offset.to_point()).to_vector(),
        ..local
    }
}

/// `object`'s local transform, when it is an object whose transform can be baked into what it
/// holds (a path object or a group) and that transform is its own, driven by no link.
fn holder(doc: &Document, object: NodeId) -> Result<Transform, OpError> {
    let graph = doc.graph();
    if !is_kind(graph, object, path_object::KIND.id)
        && !is_kind(graph, object, group_object::KIND.id)
    {
        return Err(OpError::WrongKind(object));
    }
    if !placed_freely(graph, object) {
        return Err(OpError::Driven);
    }
    transforms::local(graph, object).ok_or(OpError::WrongKind(object))
}

/// Whether no valid link drives `object`'s location, rotation or scale: its transform is what
/// it stores ([`transforms::driven`]).
fn placed_freely(graph: &Graph, object: NodeId) -> bool {
    placement(graph, object).is_some() && transforms::driven(graph, object) == Locks::default()
}

/// What shows an object's own layer or geometry elsewhere.
#[derive(Debug, Default)]
struct Users {
    /// Its instances placed by no link: they can follow a move of its origin.
    instances: Vec<NodeId>,
    /// The patterns showing it as their motif whose lattices no link drives: they can too.
    patterns: Vec<NodeId>,
    /// Whether anything else shows it: instances or patterns that cannot follow, Along Paths
    /// copying it, a link of its geometry but to its own Along Paths' paths, or of its drawing
    /// to another node than the first of its instancing chain, a reference to it or to such an
    /// instance giving its geometry in its own space.
    others: bool,
}

impl Users {
    /// Whether anything shows it.
    fn any(&self) -> bool {
        self.others || !self.instances.is_empty() || !self.patterns.is_empty()
    }
}

/// What shows `object`'s own layer or geometry elsewhere: a path or a group object's layer, a
/// path object's geometry and drawing, what a reference reads of them.
fn users(graph: &Graph, object: NodeId) -> Users {
    let mut users = Users::default();
    let lattice = [
        pattern_fill::PHASE.index(),
        pattern_fill::ROTATION.index(),
        pattern_fill::MOTIF_ROTATION.index(),
        pattern_fill::SCALE.index(),
    ];
    let layer = transforms::local_layer(graph, object);
    for link in layer.into_iter().flat_map(|layer| graph.links_from(layer)) {
        let user = link.to.node;
        let free = |index: usize| graph.links_into(SocketRef::new(user, index)).is_empty();
        if is_kind(graph, user, instance_object::KIND.id) && placed_freely(graph, user) {
            users.instances.push(user);
        } else if is_kind(graph, user, pattern_fill::KIND.id) && lattice.into_iter().all(free) {
            users.patterns.push(user);
        } else {
            users.others = true;
        }
    }
    // The space of an instance following it moves as its own does.
    users.others |= core::iter::once(&object)
        .chain(&users.instances)
        .any(|&read| references::reads_own_space(graph, read));
    if !is_kind(graph, object, path_object::KIND.id) {
        return users;
    }
    // Its own Along Paths follow its geometry, and its own Arrays copy its drawing, in its
    // space: they follow it ([`modifiers::bake_copies`]).
    let own = |node: NodeId| {
        modifiers::chain(graph, object, modifiers::Chain::Instancing).any(|own| own == node)
    };
    let geometry = SocketRef::new(object, path_object::LOCAL_GEOMETRY.index());
    users.others |= graph.links_from(geometry).any(|link| {
        !(own(link.to.node)
            && link.to.index == along_path::PATH.index()
            && is_kind(graph, link.to.node, along_path::KIND.id))
    });
    let first = modifiers::chain(graph, object, modifiers::Chain::Instancing).last();
    let drawing = SocketRef::new(object, path_object::DRAWING.index());
    users.others |= graph
        .links_from(drawing)
        .any(|link| Some(link.to) != first.map(|first| SocketRef::new(first, modifiers::INPUT)));
    users
}

/// Keeps pattern fill `pattern`'s motifs where they lie when the origin of the object it shows
/// moves by `offset` in that object's space, what it shows the other way: its lattice moves by
/// `offset` mapped as each motif is.
fn follow_motif(doc: &mut Document, pattern: NodeId, offset: Vector) -> Result<(), OpError> {
    let node = doc.graph().node(pattern).ok_or(OpError::NoNode(pattern))?;
    let float = |index: usize| node.input(index).and_then(f64::from_value);
    let index = pattern_fill::PHASE.index();
    let (Some(phase), Some(rotation), Some(turn), Some(scale)) = (
        node.input(index).and_then(Vector::from_value),
        float(pattern_fill::ROTATION.index()),
        float(pattern_fill::MOTIF_ROTATION.index()),
        float(pattern_fill::SCALE.index()),
    ) else {
        return Err(OpError::WrongKind(pattern));
    };
    // What maps a motif, as the evaluator lays the lattice.
    let motif = Affine::rotate(rotation + turn) * Affine::scale(scale, scale);
    let moved = phase + motif.apply_vector(offset);
    set_input(doc, pattern, index, moved.into_value())
}

/// Gives `object`, whose local transform is `kept × baked`, the local transform `kept`, its look
/// unchanged: `baked` goes into what it holds and into its children ([`bake`]).
fn rebase(
    doc: &mut Document,
    object: NodeId,
    baked: Affine,
    kept: Transform,
) -> Result<Unkept, OpError> {
    let unkept = bake(doc, object, baked, true)?;
    set_local(doc, object, kept)?;
    Ok(unkept)
}

/// Moves what `object` holds by `baked`, in its own space: a path object's geometry, its paints
/// following ([`follow_paints`]); a group's members that follow it; nothing of an instance's,
/// whose source holds it. With `children`, its children's parent inverses take `baked` too: the
/// object's transform loses what its contents gain, and they stay where they lie.
fn bake(
    doc: &mut Document,
    object: NodeId,
    baked: Affine,
    children: bool,
) -> Result<Unkept, OpError> {
    let graph = doc.graph();
    let mut dependents = if children {
        transforms::children(graph, object)
    } else {
        Vec::new()
    };
    // What it holds follows it, but those whose Parent input a link drives: a group's members,
    // what an object clips, its masks.
    dependents.extend(
        holds(doc, object)
            .into_iter()
            .filter(|&node| transforms::parent_source(graph, node).is_none()),
    );
    let mut unkept = Unkept::default();
    if is_kind(graph, object, path_object::KIND.id) {
        let modifiers = bake_geometry(doc, object, baked)?;
        let copies = modifiers::bake_copies(doc, object, baked)?;
        unkept = follow_paints(doc, object, baked)?;
        unkept.modifiers = modifiers;
        unkept.copies = copies;
    }
    for dependent in dependents {
        let inverse = transforms::parent_inverse(doc.graph(), dependent);
        set_parent_inverse(doc, dependent, baked * inverse)?;
    }
    Ok(unkept)
}

/// Moves path object `object`'s geometry by `baked`: into the node that feeds the object when
/// that node is the object's alone and can take it exactly ([`bake_into`]), else through a
/// Transform geometry node of its own. A chain with a modifier reading the object's space (a
/// Boolean's operand) takes it at its source instead ([`modifiers::bake_at_source`]). Returns
/// how many of its modifiers could not keep their look.
fn bake_geometry(doc: &mut Document, object: NodeId, baked: Affine) -> Result<usize, OpError> {
    // A chain reading the object's space moves with it: baked at its source.
    if modifiers::reads_world(doc.graph(), object) {
        return modifiers::bake_at_source(doc, object, baked);
    }
    let geometry = SocketRef::new(object, path_object::GEOMETRY.index());
    let Some(&id) = doc.graph().links_into(geometry).first() else {
        return Ok(0);
    };
    let source = doc.graph().link_of(id).ok_or(EditError::NoLink(id))?.from;
    if doc.graph().links_from(source).count() == 1 && bake_into(doc, source.node, baked)? {
        return Ok(0);
    }
    modifiers::insert(doc, id, baked)?;
    Ok(0)
}

/// Moves the geometry that geometry node `node` makes by `baked`, through its own inputs, when
/// it can exactly: a path's points, any transform; a Transform geometry node's own values, or its
/// transform, any ([`modifiers::take`]); a rectangle's size and an ellipse's radii, by scales
/// along the axes alone (a rectangle with round corners, by a uniform one); a polygon's radius
/// and turn, by a uniform scale and a turn. Each without a mirror (its contours would start and run otherwise) nor a move, and
/// through inputs no link drives; never into a muted node, which does not read them. Returns
/// whether it did.
fn bake_into(doc: &mut Document, node: NodeId, baked: Affine) -> Result<bool, OpError> {
    let graph = doc.graph();
    // A muted node does not read what it would be baked into: a node after it takes it, so
    // that the geometry is right muted or not.
    let Some(current) = graph.node(node).filter(|current| !current.is_muted()) else {
        return Ok(false);
    };
    let free = |index: usize| graph.links_into(SocketRef::new(node, index)).is_empty();
    let float = |index: usize| current.input(index).and_then(f64::from_value);
    let vector = |index: usize| current.input(index).and_then(Vector::from_value);
    // The images of the axes, then the move.
    let [xx, xy, yx, yy, tx, ty] = baked.coefficients;
    let reach = xx.abs().max(yy.abs()).max(xy.abs()).max(yx.abs());
    // Up to rounding: what applying a scale under a turn leaves of the turn.
    let still = tx.abs().max(ty.abs()) <= 1e-9;
    let along_axes = still && xy.abs().max(yx.abs()) <= 1e-12 * reach && xx > 0.0 && yy > 0.0;
    let uniform = along_axes && (xx - yy).abs() <= 1e-12 * reach;
    let edit = if is_kind(graph, node, path_data::KIND.id) {
        let Settings::Path(path) = &current.settings else {
            return Ok(false);
        };
        // Points another object's path stands in for take nothing (ADR 0042).
        if references::reads_another(graph, node) {
            return Ok(false);
        }
        Edit::SetSettings {
            node,
            settings: Box::new(Settings::Path(Arc::new(path.transformed(baked)))),
        }
    } else if is_kind(graph, node, transform_geometry::KIND.id) {
        return modifiers::take(doc, node, baked);
    } else if is_kind(graph, node, rectangle::KIND.id) {
        let (size, corner) = (rectangle::SIZE.index(), rectangle::CORNER_RADIUS.index());
        let (Some(extent), Some(radius)) = (vector(size), float(corner)) else {
            return Ok(false);
        };
        // A linked radius may round the corners whatever it stores.
        let round = radius != 0.0 || !free(corner);
        if !along_axes || !free(size) || !free(corner) || (round && !uniform) {
            return Ok(false);
        }
        if round {
            set_input(doc, node, corner, (radius * xx).into_value())?;
        }
        Edit::SetInput {
            node,
            index: size,
            value: Vector::new(extent.x * xx, extent.y * yy).into_value(),
        }
    } else if is_kind(graph, node, ellipse::KIND.id) {
        let index = ellipse::RADII.index();
        let Some(radii) = vector(index) else {
            return Ok(false);
        };
        if !along_axes || !free(index) {
            return Ok(false);
        }
        Edit::SetInput {
            node,
            index,
            value: Vector::new(radii.x * xx, radii.y * yy).into_value(),
        }
    } else if is_kind(graph, node, polygon::KIND.id) {
        let (radius, rotation) = (polygon::RADIUS.index(), polygon::ROTATION.index());
        let (Some(length), Some(turn)) = (float(radius), float(rotation)) else {
            return Ok(false);
        };
        let turning = still && baked.is_conformal() && baked.determinant() > 0.0;
        if !turning || !free(radius) || !free(rotation) {
            return Ok(false);
        }
        set_input(doc, node, rotation, (turn + xy.atan2(xx)).into_value())?;
        Edit::SetInput {
            node,
            index: radius,
            value: (length * xx.hypot(xy)).into_value(),
        }
    } else {
        return Ok(false);
    };
    doc.apply(edit)?;
    Ok(true)
}

/// Makes path object `object`'s paints follow `baked`, which moved its geometry in its own
/// space: strokes measured in document units scale their lengths by its mean scale
/// ([`scale_stroke`]), patterns pinned to it take it into their lattices ([`follow_lattice`]).
/// Counts those that cannot: instanced fills pinned to it, laid out anew from its origin; and
/// under a bake that turns or skews, every pattern and instanced fill, as they fill the bounds
/// of the object's own geometry, which then change.
fn follow_paints(doc: &mut Document, object: NodeId, baked: Affine) -> Result<Unkept, OpError> {
    let factor = baked.determinant().abs().sqrt();
    let axis = baked.apply_vector(Vector::new(1.0, 0.0));
    let turn = axis.y.atan2(axis.x);
    // Along the axes, the bounds of what the bake moves are the bounds it moves.
    let [xx, xy, yx, yy, ..] = baked.coefficients;
    let reach = xx.abs().max(yy.abs());
    let bounds_kept = xy.abs().max(yx.abs()) <= 1e-12 * reach;
    let graph = doc.graph();
    let mut paints: Vec<NodeId> = graph
        .links_into(SocketRef::new(object, path_object::PAINTS.index()))
        .iter()
        .filter_map(|&id| graph.link_of(id))
        .map(|link| link.from.node)
        .collect();
    paints.sort_unstable();
    paints.dedup();
    let mut unkept = Unkept::default();
    for paint in paints {
        let graph = doc.graph();
        let followed = if is_kind(graph, paint, stroke::KIND.id) {
            (factor - 1.0).abs() <= 1e-12 || scale_stroke(doc, paint, factor)?
        } else if is_kind(graph, paint, pattern_fill::KIND.id) {
            follow_lattice(doc, paint, baked, factor, turn)? && bounds_kept
        } else if is_kind(graph, paint, instanced_fill::KIND.id) {
            pinned_to_document(graph, paint, instanced_fill::ANCHOR.index()) && bounds_kept
        } else {
            true
        };
        if !followed {
            unkept.paints += 1;
        }
    }
    Ok(unkept)
}

/// Whether paint `paint`'s layout is pinned to the document by its input `anchor`, which no link
/// drives: the object's transform leaves it where it lies.
fn pinned_to_document(graph: &Graph, paint: NodeId, anchor: usize) -> bool {
    graph.links_into(SocketRef::new(paint, anchor)).is_empty()
        && graph
            .node(paint)
            .and_then(|node| node.input(anchor))
            .and_then(PatternAnchor::from_value)
            .unwrap_or_default()
            == PatternAnchor::Document
}

/// Scales by `factor` every length of stroke `paint`: its width and taper, its dashes, repeats
/// and marks. Returns whether it is as thick as before: always when measured in the view's
/// pixels; never when other objects share it or links drive its units, width or taper.
fn scale_stroke(doc: &mut Document, paint: NodeId, factor: f64) -> Result<bool, OpError> {
    let graph = doc.graph();
    let Some(node) = graph.node(paint) else {
        return Ok(false);
    };
    let free = |index: usize| graph.links_into(SocketRef::new(paint, index)).is_empty();
    let float = |index: usize| node.input(index).and_then(f64::from_value);
    let units = stroke::UNITS.index();
    if !free(units) {
        return Ok(false);
    }
    let measure = node.input(units).and_then(StrokeUnits::from_value);
    if measure.unwrap_or_default() == StrokeUnits::Viewport {
        return Ok(true);
    }
    let (width, taper) = (stroke::WIDTH.index(), stroke::TAPER.index());
    let alone = graph
        .links_from(SocketRef::new(paint, stroke::PAINT.index()))
        .count()
        == 1;
    let (Some(wide), Some(long)) = (float(width), float(taper)) else {
        return Ok(false);
    };
    if !alone || !free(width) || !free(taper) {
        return Ok(false);
    }
    let settings = match &node.settings {
        Settings::Stroke(settings) => Some(settings.scaled(factor)),
        _ => None,
    };
    set_input(doc, paint, width, (wide * factor).into_value())?;
    set_input(doc, paint, taper, (long * factor).into_value())?;
    if let Some(scaled) = settings {
        doc.apply(Edit::SetSettings {
            node: paint,
            settings: Box::new(Settings::Stroke(Arc::new(scaled))),
        })?;
    }
    Ok(true)
}

/// Makes pattern fill `paint`'s lattice follow `baked` when it is pinned to the object: its
/// origin moves with it, its axes turn by `turn`, its pitch and its motifs scale by `factor`;
/// exactly so when `baked` keeps angles. Returns whether it looks as before: always when pinned
/// to the document; never when other objects share it or links drive its lattice.
fn follow_lattice(
    doc: &mut Document,
    paint: NodeId,
    baked: Affine,
    factor: f64,
    turn: f64,
) -> Result<bool, OpError> {
    let graph = doc.graph();
    let anchor = pattern_fill::ANCHOR.index();
    if pinned_to_document(graph, paint, anchor) {
        return Ok(true);
    }
    let Some(node) = graph.node(paint) else {
        return Ok(false);
    };
    let free = |index: usize| graph.links_into(SocketRef::new(paint, index)).is_empty();
    let float = |index: usize| node.input(index).and_then(f64::from_value);
    let vector = |index: usize| node.input(index).and_then(Vector::from_value);
    let phase = pattern_fill::PHASE.index();
    let rotation = pattern_fill::ROTATION.index();
    let spacing = pattern_fill::SPACING.index();
    let scale = pattern_fill::SCALE.index();
    let alone = graph
        .links_from(SocketRef::new(paint, pattern_fill::PAINT.index()))
        .count()
        == 1;
    let lattice = (
        vector(phase),
        float(rotation),
        vector(spacing),
        float(scale),
    );
    let (Some(origin), Some(angle), Some(pitch), Some(size)) = lattice else {
        return Ok(false);
    };
    if !alone
        || ![anchor, phase, rotation, spacing, scale]
            .into_iter()
            .all(free)
    {
        return Ok(false);
    }
    let followed = [
        (phase, (baked * origin.to_point()).to_vector().into_value()),
        (rotation, (angle + turn).into_value()),
        (spacing, (pitch * factor).into_value()),
        (scale, (size * factor).into_value()),
    ];
    for (index, value) in followed {
        // What the bake leaves as it was makes no edit.
        if doc.graph().node(paint).and_then(|node| node.input(index)) != Some(&value) {
            set_input(doc, paint, index, value)?;
        }
    }
    Ok(true)
}

/// Applies `change` to a copy of collection `id`, as one edit.
fn edit_collection(
    doc: &mut Document,
    id: CollectionId,
    change: impl FnOnce(&mut Collection),
) -> Result<(), OpError> {
    let mut collection = doc
        .collections()
        .get(id)
        .cloned()
        .ok_or(OpError::NoCollection(id))?;
    change(&mut collection);
    doc.apply(Edit::SetCollection(Box::new(collection)))?;
    Ok(())
}

/// Adds a collection named `name` inside `parent` (`None`: at the top); returns it.
///
/// # Errors
///
/// When `parent` does not exist.
pub fn add_collection(
    doc: &mut Document,
    name: &str,
    parent: Option<CollectionId>,
) -> Result<CollectionId, OpError> {
    transaction(doc, "Add collection", |doc| {
        let id = doc.new_collection_id();
        let mut collection = Collection::new(id, name);
        collection.parent = parent;
        doc.apply(Edit::AddCollection(Box::new(collection)))?;
        Ok(id)
    })
}

/// Removes collection `id`: the collections and objects inside it move up to its parent; at
/// the top, its objects stay in the document, in the collections they are in
/// besides.
///
/// # Errors
///
/// When it does not exist, or an edit fails; nothing changes then.
pub fn remove_collection(doc: &mut Document, id: CollectionId) -> Result<(), OpError> {
    let removed = doc.collections().get(id).ok_or(OpError::NoCollection(id))?;
    let (parent, members) = (removed.parent, removed.members.clone());
    transaction(doc, "Remove collection", |doc| {
        let inside: Vec<CollectionId> =
            doc.collections().children(Some(id)).map(|c| c.id).collect();
        for child in inside {
            edit_collection(doc, child, |c| c.parent = parent)?;
        }
        if let Some(parent) = parent
            && !members.is_empty()
        {
            edit_collection(doc, parent, |c| c.members.extend(&members))?;
        }
        doc.apply(Edit::RemoveCollection(id))?;
        Ok(())
    })
}

/// Deletes collection `id` with what it holds (*Delete Hierarchy*): the
/// collections inside it, and the objects in them that no collection outside it holds
/// ([`delete`]); the others only leave them, and so do the groups holding one of them (a
/// group deleted takes its members). An instance's source kept aside in no page goes with
/// the instance, as [`delete`] says.
///
/// # Errors
///
/// When it does not exist, or an edit fails; nothing changes then.
pub fn delete_collection_hierarchy(doc: &mut Document, id: CollectionId) -> Result<(), OpError> {
    let collections = doc.collections();
    if collections.get(id).is_none() {
        return Err(OpError::NoCollection(id));
    }
    let graph = doc.graph();
    // What a collection outside it holds, and the groups above each.
    let mut kept = BTreeSet::new();
    let outside = collections
        .iter()
        .filter(|c| !collections.contains(id, c.id));
    for &member in outside.flat_map(|c| c.members.iter()) {
        let mut next = Some(member);
        while let Some(object) = next.filter(|&object| kept.insert(object)) {
            next = transforms::holder(graph, object);
        }
    }
    // The collections inside it and itself, the deepest first: each goes once it holds no
    // other.
    let mut inside: Vec<(usize, CollectionId)> = collections
        .iter()
        .filter(|c| collections.contains(id, c.id))
        .map(|c| (depth_below(collections, id, c.id), c.id))
        .collect();
    inside.sort_unstable_by(|a, b| b.cmp(a));
    let mut objects: Vec<NodeId> = inside
        .iter()
        .filter_map(|&(_, c)| collections.get(c))
        .flat_map(|c| c.members.iter().copied())
        .filter(|object| !kept.contains(object))
        .collect();
    objects.sort_unstable();
    objects.dedup();
    transaction(doc, "Delete hierarchy", |doc| {
        for object in objects {
            // A member of a group deleted before is gone already.
            if doc.graph().node(object).is_some() {
                delete(doc, object)?;
            }
        }
        for (_, collection) in inside {
            doc.apply(Edit::RemoveCollection(collection))?;
        }
        Ok(())
    })
}

/// How many steps up from `id` reach `top`, which holds it.
fn depth_below(
    collections: &crate::collection::Collections,
    top: CollectionId,
    id: CollectionId,
) -> usize {
    let mut depth = 0;
    let mut current = id;
    while current != top {
        // `top` holds it: the walk ends there (edits refuse loops).
        let Some(parent) = collections.get(current).and_then(|c| c.parent) else {
            break;
        };
        current = parent;
        depth += 1;
    }
    depth
}

/// The first of *Collection 1*, *Collection 2*… no collection of `doc` is named: the name of a
/// new collection.
pub fn new_collection_name(doc: &Document) -> String {
    let collections = doc.collections();
    let taken = |name: &str| collections.iter().any(|collection| collection.name == name);
    // Of the count + 1 first numbers, one at least is free.
    (1..=collections.iter().count() + 1)
        .map(|number| format!("Collection {number}"))
        .find(|name| !taken(name))
        .unwrap_or_default()
}

/// Moves `object` to collection `to`, out of every other (*Move to Collection*; `None`: out of
/// every collection). Where it is already alone, nothing changes.
///
/// # Errors
///
/// When `to` does not exist, or an edit fails; nothing changes then.
pub fn move_to_collection(
    doc: &mut Document,
    object: NodeId,
    to: Option<CollectionId>,
) -> Result<(), OpError> {
    if let Some(to) = to
        && doc.collections().get(to).is_none()
    {
        return Err(OpError::NoCollection(to));
    }
    let from: Vec<CollectionId> = doc
        .collections()
        .of(object)
        .map(|collection| collection.id)
        .filter(|&collection| Some(collection) != to)
        .collect();
    transaction(doc, "Move to collection", |doc| {
        for collection in from {
            unlink_from_collection(doc, collection, object)?;
        }
        if let Some(to) = to
            && doc
                .collections()
                .of(object)
                .all(|collection| collection.id != to)
        {
            link_to_collection(doc, to, object)?;
        }
        Ok(())
    })
}

/// Renames collection `id`.
///
/// # Errors
///
/// When it does not exist.
pub fn rename_collection(doc: &mut Document, id: CollectionId, name: &str) -> Result<(), OpError> {
    transaction(doc, "Rename collection", |doc| {
        edit_collection(doc, id, |c| name.clone_into(&mut c.name))
    })
}

/// Shows or hides collection `id` (and so its members, and the collections inside it).
///
/// # Errors
///
/// When it does not exist.
pub fn set_collection_visible(
    doc: &mut Document,
    id: CollectionId,
    visible: bool,
) -> Result<(), OpError> {
    transaction(doc, "Show or hide collection", |doc| {
        edit_collection(doc, id, |c| c.visible = visible)
    })
}

/// Lets collection `id`'s members be selected or not.
///
/// # Errors
///
/// When it does not exist.
pub fn set_collection_selectable(
    doc: &mut Document,
    id: CollectionId,
    selectable: bool,
) -> Result<(), OpError> {
    transaction(doc, "Collection selectability", |doc| {
        edit_collection(doc, id, |c| c.selectable = selectable)
    })
}

/// Tags collection `id` with `color`.
///
/// # Errors
///
/// When it does not exist.
pub fn set_collection_color(
    doc: &mut Document,
    id: CollectionId,
    color: ColorTag,
) -> Result<(), OpError> {
    transaction(doc, "Collection color", |doc| {
        edit_collection(doc, id, |c| c.color = color)
    })
}

/// Moves collection `id` inside `parent` (`None`: to the top).
///
/// # Errors
///
/// When either does not exist, or `parent` lies inside `id`.
pub fn move_collection(
    doc: &mut Document,
    id: CollectionId,
    parent: Option<CollectionId>,
) -> Result<(), OpError> {
    transaction(doc, "Move collection", |doc| {
        edit_collection(doc, id, |c| c.parent = parent)
    })
}

/// Puts `object` in collection `id` (it stays in its others).
///
/// # Errors
///
/// When the collection does not exist.
pub fn link_to_collection(
    doc: &mut Document,
    id: CollectionId,
    object: NodeId,
) -> Result<(), OpError> {
    transaction(doc, "Link to collection", |doc| {
        edit_collection(doc, id, |c| {
            c.members.insert(object);
        })
    })
}

/// Takes `object` out of collection `id`.
///
/// # Errors
///
/// When the collection does not exist.
pub fn unlink_from_collection(
    doc: &mut Document,
    id: CollectionId,
    object: NodeId,
) -> Result<(), OpError> {
    transaction(doc, "Unlink from collection", |doc| {
        edit_collection(doc, id, |c| {
            c.members.remove(&object);
        })
    })
}
