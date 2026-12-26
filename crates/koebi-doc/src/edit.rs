//! Edits: every change to a document, each returning its inverse when applied (ADR 0028).
//!
//! Ids are kept through edits: removing a node and putting it back gives the same node, with
//! the same links at the same places in their inputs' lists. Redoing an undone edit therefore
//! gives the same document, not one with new ids.

use koebi_geom::Point;

use crate::collection::{Collection, CollectionId, Collections};
use crate::graph::{Graph, Link, LinkId, MergeEntry, Node, NodeId, Settings};
use crate::session::{Focus, Mode, Selection};
use crate::setup::Setup;
use crate::swatch::{Swatch, SwatchId, Swatches};
use crate::value::Value;

/// A link with its place in its input's list, and the Merge entry it has when it enters one.
#[derive(Clone, Debug, PartialEq)]
pub struct PlacedLink {
    /// The link, with its id.
    pub link: Link,
    /// Its place among the links of its input.
    pub position: usize,
    /// Its entry in the Merge it enters, if any.
    pub entry: Option<MergeEntry>,
}

/// A change to a document.
#[derive(Clone, Debug, PartialEq)]
pub enum Edit {
    /// Adds a node, with its id, unlinked.
    AddNode(Box<Node>),
    /// Removes a node, with its links.
    RemoveNode(NodeId),
    /// Puts a node back with its links, each at its place: the inverse of removing it.
    RestoreNode {
        /// The node.
        node: Box<Node>,
        /// Its links, in and out.
        links: Vec<PlacedLink>,
    },
    /// Adds a link at its place, with its Merge entry.
    Link(PlacedLink),
    /// Removes a link.
    Unlink(LinkId),
    /// Sets the value of an input, which must be of its type.
    SetInput {
        /// The node.
        node: NodeId,
        /// The input.
        index: usize,
        /// The value.
        value: Value,
    },
    /// Sets a node's settings.
    SetSettings {
        /// The node.
        node: NodeId,
        /// The settings.
        settings: Box<Settings>,
    },
    /// Renames a node.
    Rename {
        /// The node.
        node: NodeId,
        /// Its new name.
        name: String,
    },
    /// Moves a node in the Node Graph editor, or leaves it to the editor's automatic layout.
    Move {
        /// The node.
        node: NodeId,
        /// Its new place, `None` for the automatic layout's.
        position: Option<Point>,
    },
    /// Mutes a node or not ([`crate::Node::is_muted`]): one its kind lets be muted.
    Mute {
        /// The node.
        node: NodeId,
        /// Whether it is muted.
        muted: bool,
    },
    /// Shows a node's unused sockets in the Node Graph editor or hides them
    /// ([`crate::Node::is_showing_unused`]).
    ShowUnused {
        /// The node.
        node: NodeId,
        /// Whether they show.
        is_shown: bool,
    },
    /// Adds a collection, as given.
    AddCollection(Box<Collection>),
    /// Removes a collection, which holds no other collection.
    RemoveCollection(CollectionId),
    /// Sets everything of a collection: name, color, flags, parent and members.
    SetCollection(Box<Collection>),
    /// Sets how the document is set up: its units, color mode and print technique.
    SetSetup(Setup),
    /// Adds a swatch at its place among the swatches (past the end: last).
    AddSwatch {
        /// The swatch, with its id.
        swatch: Box<Swatch>,
        /// Its place.
        position: usize,
    },
    /// Removes a swatch.
    RemoveSwatch(SwatchId),
    /// Sets a swatch's name and color.
    SetSwatch(Box<Swatch>),
    /// Replaces the selection: a step that does not change the document.
    Select(Box<Selection>),
    /// Changes the mode: a step that does not change the document.
    SetMode(Mode),
}

impl Edit {
    /// What the edit changes, for merging the edits of a continuous gesture: two edits with the
    /// same target set the same thing, and only the first one's inverse matters.
    pub(crate) fn target(&self) -> Option<(u8, u64, usize)> {
        match self {
            Self::SetInput { node, index, .. } => Some((0, node.0, *index)),
            Self::SetSettings { node, .. } => Some((1, node.0, 0)),
            Self::Rename { node, .. } => Some((2, node.0, 0)),
            Self::Move { node, .. } => Some((3, node.0, 0)),
            Self::SetCollection(collection) => Some((4, collection.id.0, 0)),
            Self::Select(_) => Some((5, 0, 0)),
            Self::SetMode(_) => Some((6, 0, 0)),
            Self::Mute { node, .. } => Some((7, node.0, 0)),
            Self::SetSetup(_) => Some((8, 0, 0)),
            Self::SetSwatch(swatch) => Some((9, swatch.id.0, 0)),
            Self::ShowUnused { node, .. } => Some((10, node.0, 0)),
            _ => None,
        }
    }

    /// Whether the edit changes the document's outline: the nodes and links that exist, their
    /// names, the collections. Values, settings (but the count of a stroke's marks,
    /// [`Edit::stroke_mark_count`]), places in the Node Graph and the unused sockets it shows,
    /// mutes, the setup, the swatches, the selection and the mode leave it.
    pub(crate) const fn outlines(&self) -> bool {
        match self {
            Self::AddNode(_)
            | Self::RemoveNode(_)
            | Self::RestoreNode { .. }
            | Self::Link(_)
            | Self::Unlink(_)
            | Self::Rename { .. }
            | Self::AddCollection(_)
            | Self::RemoveCollection(_)
            | Self::SetCollection(_) => true,
            Self::SetInput { .. }
            | Self::SetSettings { .. }
            | Self::Move { .. }
            | Self::Mute { .. }
            | Self::ShowUnused { .. }
            | Self::SetSetup(_)
            | Self::AddSwatch { .. }
            | Self::RemoveSwatch(_)
            | Self::SetSwatch(_)
            | Self::Select(_)
            | Self::SetMode(_) => false,
        }
    }

    /// How many marks the stroke settings it sets hold; `None` for any other edit. A stroke's
    /// marks are rows of the Outliner: when their count changes, so does the outline.
    pub(crate) fn stroke_mark_count(&self) -> Option<usize> {
        match self {
            Self::SetSettings { settings, .. } => match settings.as_ref() {
                Settings::Stroke(stroke) => Some(stroke.marks.len()),
                _ => None,
            },
            _ => None,
        }
    }
}

/// Why an edit could not apply. The document is unchanged.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EditError {
    /// No such node.
    NoNode(NodeId),
    /// The node's id is taken.
    NodeTaken(NodeId),
    /// The link does not fit: its id is taken, a node or socket is missing, or its single
    /// input already has a link.
    LinkDoesNotFit(LinkId),
    /// No such link.
    NoLink(LinkId),
    /// No such input, or a value of another type.
    BadInput(NodeId, usize),
    /// No such collection, or its id is taken.
    Collection(CollectionId),
    /// The collection holds other collections, or would lie inside itself.
    CollectionTree(CollectionId),
    /// The node's kind cannot be muted ([`crate::KindRef::can_mute`]).
    NotMutable(NodeId),
    /// No such swatch, or its id is taken.
    Swatch(SwatchId),
}

/// What edits change: a document's content and its focus.
pub(crate) struct Parts<'a> {
    /// Its graph.
    pub(crate) graph: &'a mut Graph,
    /// Its collections.
    pub(crate) collections: &'a mut Collections,
    /// Its setup.
    pub(crate) setup: &'a mut Setup,
    /// Its swatches.
    pub(crate) swatches: &'a mut Swatches,
    /// Its mode and selection.
    pub(crate) focus: &'a mut Focus,
}

/// Applies `edit` to the `parts` of a document, and returns its inverse.
///
/// # Errors
///
/// When the edit does not apply; nothing has changed then.
pub(crate) fn apply(parts: Parts<'_>, edit: Edit) -> Result<Edit, EditError> {
    let Parts {
        graph,
        collections,
        setup,
        swatches,
        focus,
    } = parts;
    match edit {
        Edit::SetSetup(new) => Ok(Edit::SetSetup(core::mem::replace(setup, new))),
        Edit::AddSwatch { swatch, position } => {
            let id = swatch.id;
            if swatches.insert(position, *swatch) {
                // Its id, which the graph's counter gives too, is never given again.
                graph.reserve(id.0);
                Ok(Edit::RemoveSwatch(id))
            } else {
                Err(EditError::Swatch(id))
            }
        }
        Edit::RemoveSwatch(id) => {
            let (position, swatch) = swatches.remove(id).ok_or(EditError::Swatch(id))?;
            Ok(Edit::AddSwatch {
                swatch: Box::new(swatch),
                position,
            })
        }
        Edit::SetSwatch(swatch) => {
            let slot = swatches
                .get_mut(swatch.id)
                .ok_or(EditError::Swatch(swatch.id))?;
            Ok(Edit::SetSwatch(Box::new(core::mem::replace(slot, *swatch))))
        }
        Edit::Select(selection) => {
            let old = core::mem::replace(&mut focus.selection, *selection);
            focus.revision += 1;
            Ok(Edit::Select(Box::new(old)))
        }
        Edit::SetMode(mode) => {
            let old = core::mem::replace(&mut focus.mode, mode);
            focus.revision += 1;
            Ok(Edit::SetMode(old))
        }
        Edit::AddNode(node) => {
            let id = node.id();
            if graph.insert_node(*node) {
                Ok(Edit::RemoveNode(id))
            } else {
                Err(EditError::NodeTaken(id))
            }
        }
        Edit::RemoveNode(id) => {
            if graph.node(id).is_none() {
                return Err(EditError::NoNode(id));
            }
            // Each link's place and entry, read before anything is removed.
            let mut links: Vec<PlacedLink> = graph
                .links_of(id)
                .map(|link| PlacedLink {
                    link: *link,
                    position: graph.position_of(link.id).unwrap_or(0),
                    entry: graph.merge_entry(link.id),
                })
                .collect();
            // A link from the node to itself is both in and out: once.
            links.sort_by_key(|placed| placed.link.id);
            links.dedup_by_key(|placed| placed.link.id);
            // Put back in order of place, so that each lands where it was.
            links.sort_by_key(|placed| placed.position);
            let removed = graph.remove(id).ok_or(EditError::NoNode(id))?;
            Ok(Edit::RestoreNode {
                node: Box::new(removed.node),
                links,
            })
        }
        Edit::RestoreNode { node, links } => {
            let id = node.id();
            if !graph.insert_node(*node) {
                return Err(EditError::NodeTaken(id));
            }
            for placed in links {
                place(graph, &placed).inspect_err(|_| {
                    graph.remove(id);
                })?;
            }
            Ok(Edit::RemoveNode(id))
        }
        Edit::Link(placed) => {
            let id = placed.link.id;
            place(graph, &placed)?;
            Ok(Edit::Unlink(id))
        }
        Edit::Unlink(id) => {
            let position = graph.position_of(id).ok_or(EditError::NoLink(id))?;
            let entry = graph.merge_entry(id);
            let link = graph.unlink(id).ok_or(EditError::NoLink(id))?;
            Ok(Edit::Link(PlacedLink {
                link,
                position,
                entry,
            }))
        }
        Edit::SetInput { node, index, value } => {
            let old = graph
                .set_input(node, index, value)
                .ok_or(EditError::BadInput(node, index))?;
            Ok(Edit::SetInput {
                node,
                index,
                value: old,
            })
        }
        Edit::SetSettings { node, settings } => {
            let target = graph.node_mut(node).ok_or(EditError::NoNode(node))?;
            let old = core::mem::replace(&mut target.settings, *settings);
            graph.touch(node);
            Ok(Edit::SetSettings {
                node,
                settings: Box::new(old),
            })
        }
        Edit::Rename { node, name } => {
            let target = graph.node_mut(node).ok_or(EditError::NoNode(node))?;
            let old = core::mem::replace(&mut target.name, name);
            Ok(Edit::Rename { node, name: old })
        }
        Edit::Move { node, position } => {
            let target = graph.node_mut(node).ok_or(EditError::NoNode(node))?;
            let old = core::mem::replace(&mut target.position, position);
            Ok(Edit::Move {
                node,
                position: old,
            })
        }
        Edit::Mute { node, muted } => {
            if graph.node(node).is_none() {
                return Err(EditError::NoNode(node));
            }
            let was = graph
                .set_muted(node, muted)
                .ok_or(EditError::NotMutable(node))?;
            Ok(Edit::Mute { node, muted: was })
        }
        Edit::ShowUnused { node, is_shown } => {
            let target = graph.node_mut(node).ok_or(EditError::NoNode(node))?;
            let was = core::mem::replace(&mut target.is_showing_unused, is_shown);
            Ok(Edit::ShowUnused {
                node,
                is_shown: was,
            })
        }
        Edit::AddCollection(collection) => {
            let id = collection.id;
            if collections.get(id).is_some() {
                return Err(EditError::Collection(id));
            }
            check_parent(collections, &collection)?;
            collections.insert(*collection);
            Ok(Edit::RemoveCollection(id))
        }
        Edit::RemoveCollection(id) => {
            if collections.children(Some(id)).next().is_some() {
                return Err(EditError::CollectionTree(id));
            }
            let removed = collections.remove(id).ok_or(EditError::Collection(id))?;
            Ok(Edit::AddCollection(Box::new(removed)))
        }
        Edit::SetCollection(collection) => {
            let id = collection.id;
            if collections.get(id).is_none() {
                return Err(EditError::Collection(id));
            }
            check_parent(collections, &collection)?;
            let slot = collections.get_mut(id).ok_or(EditError::Collection(id))?;
            let old = core::mem::replace(slot, *collection);
            Ok(Edit::SetCollection(Box::new(old)))
        }
    }
}

/// Puts a link in at its place, with its Merge entry.
fn place(graph: &mut Graph, placed: &PlacedLink) -> Result<(), EditError> {
    if !graph.insert_link(placed.link, placed.position) {
        return Err(EditError::LinkDoesNotFit(placed.link.id));
    }
    if let Some(entry) = placed.entry
        && let Some(node) = graph.node_mut(placed.link.to.node)
        && let Settings::Merge(entries) = &mut node.settings
    {
        entries.insert(placed.link.id, entry);
    }
    graph.touch(placed.link.to.node);
    Ok(())
}

/// Refuses a parent that is missing, or that lies inside the collection.
fn check_parent(collections: &Collections, collection: &Collection) -> Result<(), EditError> {
    match collection.parent {
        Some(parent) if collections.get(parent).is_none() => Err(EditError::Collection(parent)),
        Some(parent) if collections.contains(collection.id, parent) => {
            Err(EditError::CollectionTree(collection.id))
        }
        None | Some(_) => Ok(()),
    }
}
