//! Swatches ([`crate::swatch`]): the document's named colors, and the color inputs following
//! them through Swatch nodes ([`crate::kinds::swatch`]).
//!
//! - **Following** a swatch links a Swatch node into a color input. The node keeps the
//!   swatch's color in its settings: the graph alone decides what the input shows. The input
//!   keeps it too, as its own value: what shows once the link goes, and to a reader that does
//!   not know Swatch nodes.
//! - **Recoloring** a swatch recolors its nodes and the inputs following it with it, as one
//!   step.
//! - **Freeing** an input keeps the color it shows as its own value, and drops its Swatch node
//!   when that fed nothing else. Removing a swatch frees every input following it.
//! - **A Swatch node following no swatch** of the document (added in the Node Graph) drives
//!   its inputs as any node does: setting one sets its own value, which the link hides.

use koebi_core::LinearRgba;

use super::{Document, Edit, OpError, link, set_input, transaction};
use crate::graph::{Graph, KindRef, LinkId, NodeId, Settings, SocketRef};
use crate::kinds::swatch;
use crate::swatch::{Swatch, SwatchId};
use crate::value::{SocketType, Value};

/// The name of a new swatch: the first `named` gives, for 1, 2 and on, that no swatch has
/// (`Swatch N`, in the interface's language).
pub fn new_swatch_name(doc: &Document, named: impl Fn(usize) -> String) -> String {
    let swatches = doc.swatches();
    let taken = |name: &str| swatches.iter().any(|swatch| swatch.name == name);
    // Of the count + 1 first numbers, one at least is free.
    (1..=swatches.len() + 1)
        .map(named)
        .find(|name| !taken(name))
        .unwrap_or_default()
}

/// Adds a swatch of `color` named `name`, last; returns its id.
///
/// # Errors
///
/// When an edit fails; nothing changes then.
pub fn add_swatch(doc: &mut Document, name: &str, color: LinearRgba) -> Result<SwatchId, OpError> {
    transaction(doc, "Add swatch", |doc| {
        let id = doc.new_swatch_id();
        doc.apply(Edit::AddSwatch {
            swatch: Box::new(Swatch::new(id, name, color)),
            position: usize::MAX,
        })?;
        Ok(id)
    })
}

/// Recolors swatch `id`, its Swatch nodes and the inputs following it with it. Within a
/// gesture's transaction, recoloring it again keeps one step.
///
/// # Errors
///
/// When the document holds no such swatch, or an edit fails; nothing changes then.
pub fn set_swatch_color(
    doc: &mut Document,
    id: SwatchId,
    color: LinearRgba,
) -> Result<(), OpError> {
    let swatch = doc.swatches().get(id).ok_or(OpError::NoSwatch(id))?;
    if swatch.color == color {
        return Ok(());
    }
    let recolored = Swatch {
        color,
        ..swatch.clone()
    };
    let nodes = swatch_nodes(doc.graph(), id);
    let followers = followers(doc.graph(), &nodes);
    transaction(doc, "Set swatch color", |doc| {
        doc.apply(Edit::SetSwatch(Box::new(recolored)))?;
        for node in nodes {
            doc.apply(Edit::SetSettings {
                node,
                settings: Box::new(Settings::Swatch {
                    swatch: Some(id),
                    color,
                }),
            })?;
        }
        for input in followers {
            set_input(doc, input.node, input.index, Value::Color(color))?;
        }
        Ok(())
    })
}

/// Renames swatch `id`.
///
/// # Errors
///
/// When the document holds no such swatch, or an edit fails; nothing changes then.
pub fn rename_swatch(doc: &mut Document, id: SwatchId, name: &str) -> Result<(), OpError> {
    let swatch = doc.swatches().get(id).ok_or(OpError::NoSwatch(id))?;
    if swatch.name == name {
        return Ok(());
    }
    let renamed = Swatch {
        name: name.to_owned(),
        ..swatch.clone()
    };
    transaction(doc, "Rename swatch", |doc| {
        doc.apply(Edit::SetSwatch(Box::new(renamed)))?;
        Ok(())
    })
}

/// Removes swatch `id`: every color input following it keeps its color as its own value, and
/// the Swatch nodes naming it go.
///
/// # Errors
///
/// When the document holds no such swatch, or an edit fails; nothing changes then.
pub fn remove_swatch(doc: &mut Document, id: SwatchId) -> Result<(), OpError> {
    let color = doc.swatches().get(id).ok_or(OpError::NoSwatch(id))?.color;
    let nodes = swatch_nodes(doc.graph(), id);
    let followers = followers(doc.graph(), &nodes);
    transaction(doc, "Remove swatch", |doc| {
        for input in followers {
            set_input(doc, input.node, input.index, Value::Color(color))?;
        }
        for node in nodes {
            doc.apply(Edit::RemoveNode(node))?;
        }
        doc.apply(Edit::RemoveSwatch(id))?;
        Ok(())
    })
}

/// The swatch color input `index` of `node` follows, when the document holds it; `None` for
/// an input of another type, which a Swatch node drives (a number by its luminance) without
/// following.
pub fn followed_swatch(doc: &Document, node: NodeId, index: usize) -> Option<SwatchId> {
    let to = SocketRef::new(node, index);
    check_color_input(doc.graph(), to).ok()?;
    let (_, source) = swatch_link_into(doc.graph(), to)?;
    match doc.graph().node(source)?.settings {
        Settings::Swatch {
            swatch: Some(id), ..
        } => doc.swatches().get(id).map(|swatch| swatch.id),
        _ => None,
    }
}

/// Makes color input `index` of `node` follow swatch `id`, the swatch's color its own value
/// too; nothing when it follows it already. An input following another swatch follows this one
/// instead.
///
/// # Errors
///
/// When the document holds no such swatch, the input is not a color input of the node
/// ([`OpError::WrongKind`]), another node drives it ([`OpError::Driven`]), or an edit fails;
/// nothing changes then.
pub fn follow_swatch(
    doc: &mut Document,
    node: NodeId,
    index: usize,
    id: SwatchId,
) -> Result<(), OpError> {
    let color = doc.swatches().get(id).ok_or(OpError::NoSwatch(id))?.color;
    let to = SocketRef::new(node, index);
    check_color_input(doc.graph(), to)?;
    if followed_swatch(doc, node, index) == Some(id) {
        return Ok(());
    }
    let followed = swatch_link_into(doc.graph(), to);
    if followed.is_none() && !doc.graph().links_into(to).is_empty() {
        return Err(OpError::Driven);
    }
    let settings = Settings::Swatch {
        swatch: Some(id),
        color,
    };
    transaction(doc, "Follow swatch", |doc| {
        match followed {
            // Its own Swatch node names the swatch instead.
            Some((_, source)) if feeds_only(doc.graph(), source, to) => {
                doc.apply(Edit::SetSettings {
                    node: source,
                    settings: Box::new(settings),
                })?;
            }
            followed => {
                if let Some((link, _)) = followed {
                    doc.apply(Edit::Unlink(link))?;
                }
                let mut added = doc
                    .graph_mut()
                    .new_node(KindRef::Static(swatch::KIND), swatch::KIND.name);
                added.settings = settings;
                let source = added.id();
                doc.apply(Edit::AddNode(Box::new(added)))?;
                link(
                    doc,
                    SocketRef::new(source, swatch::COLOR.index()),
                    to,
                    None,
                    None,
                )?;
            }
        }
        set_input(doc, node, index, Value::Color(color))
    })
}

/// Frees color input `index` of `node` from the Swatch node linked into it: the input keeps
/// the color it shows as its own value, and the node goes when it fed nothing else. Nothing
/// when no Swatch node is linked into it.
///
/// # Errors
///
/// When an edit fails; nothing changes then.
pub fn free_color(doc: &mut Document, node: NodeId, index: usize) -> Result<(), OpError> {
    let to = SocketRef::new(node, index);
    let Some((link, source)) = swatch_link_into(doc.graph(), to) else {
        return Ok(());
    };
    let shown = crate::transforms::input_value(doc.graph(), to);
    let alone = feeds_only(doc.graph(), source, to);
    transaction(doc, "Free color", |doc| {
        if let Some(color @ Value::Color(_)) = shown {
            set_input(doc, node, index, color)?;
        }
        doc.apply(if alone {
            Edit::RemoveNode(source)
        } else {
            Edit::Unlink(link)
        })?;
        Ok(())
    })
}

/// Sets color input `index` of `node` as its row edits it: the swatch it follows, which
/// recolors every input following it too, or else its own value (which a link from another
/// node, a Swatch node following no swatch included, hides). Within a gesture's transaction,
/// setting it again keeps one step.
///
/// # Errors
///
/// When the input does not exist or takes no color, or an edit fails; nothing changes then.
pub fn set_color(
    doc: &mut Document,
    node: NodeId,
    index: usize,
    color: LinearRgba,
) -> Result<(), OpError> {
    match followed_swatch(doc, node, index) {
        Some(id) => set_swatch_color(doc, id, color),
        None => super::set_property(doc, node, index, Value::Color(color)),
    }
}

/// The Swatch node link `id` into `to` leaves, when it feeds `to` and nothing else: what goes
/// with the link.
pub(super) fn lone_swatch(graph: &Graph, id: LinkId, to: SocketRef) -> Option<NodeId> {
    let link = graph.link_of(id)?;
    let source = graph.node(link.from.node)?;
    let is_swatch = matches!(source.kind(), KindRef::Static(kind) if kind.id == swatch::KIND.id);
    (is_swatch && feeds_only(graph, link.from.node, to)).then_some(link.from.node)
}

/// The link into `to` from a Swatch node, with that node.
fn swatch_link_into(graph: &Graph, to: SocketRef) -> Option<(LinkId, NodeId)> {
    let link = graph.link_of(*graph.links_into(to).first()?)?;
    let source = graph.node(link.from.node)?;
    let is_swatch = matches!(source.kind(), KindRef::Static(kind) if kind.id == swatch::KIND.id);
    is_swatch.then_some((link.id, link.from.node))
}

/// The inputs Swatch node `source` feeds.
fn fed(graph: &Graph, source: NodeId) -> impl Iterator<Item = SocketRef> + '_ {
    graph
        .links_from(SocketRef::new(source, swatch::COLOR.index()))
        .map(|link| link.to)
}

/// Whether Swatch node `source` feeds `to` and nothing else.
fn feeds_only(graph: &Graph, source: NodeId, to: SocketRef) -> bool {
    let mut fed = fed(graph, source);
    fed.next() == Some(to) && fed.next().is_none()
}

/// The color inputs the Swatch nodes `nodes` feed.
fn followers(graph: &Graph, nodes: &[NodeId]) -> Vec<SocketRef> {
    nodes
        .iter()
        .flat_map(|&node| fed(graph, node))
        .filter(|&to| check_color_input(graph, to).is_ok())
        .collect()
}

/// Gives input `to` the color of the Swatch node linked into it as its own value, as following
/// its swatch does, when that node follows a swatch of `doc`: for a copy pasted
/// ([`super::copies`]).
pub(super) fn settle_input(doc: &mut Document, to: SocketRef) -> Result<(), OpError> {
    let graph = doc.graph();
    let Some((_, source)) = swatch_link_into(graph, to) else {
        return Ok(());
    };
    let color = match graph.node(source).map(|node| &node.settings) {
        Some(&Settings::Swatch {
            swatch: Some(id),
            color,
        }) if doc.swatches().get(id).is_some() => color,
        _ => return Ok(()),
    };
    if check_color_input(graph, to).is_err() {
        return Ok(());
    }
    set_input(doc, to.node, to.index, Value::Color(color))
}

/// The Swatch nodes naming swatch `id`.
fn swatch_nodes(graph: &Graph, id: SwatchId) -> Vec<NodeId> {
    graph
        .nodes()
        .filter(|node| {
            matches!(node.settings, Settings::Swatch { swatch: Some(named), .. } if named == id)
        })
        .map(crate::Node::id)
        .collect()
}

/// `Ok` when `to` is a color input of its node.
fn check_color_input(graph: &Graph, to: SocketRef) -> Result<(), OpError> {
    let node = graph.node(to.node).ok_or(OpError::NoNode(to.node))?;
    match node.kind().input(to.index) {
        Some((SocketType::Color, false)) => Ok(()),
        _ => Err(OpError::WrongKind(to.node)),
    }
}
