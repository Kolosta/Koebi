//! A node's data type (ADR 0039): a node of a family of kinds ([`crate::KindFamily`]) takes
//! another type by taking another kind of its family, in one step ([`set_data_type`]).

use super::{Document, Edit, NodeId, OpError, graph_at, transaction};
use crate::edit::placed_links;
use crate::graph::{GroupId, KindRef};
use crate::kinds::family_of;
use crate::value::SocketType;

/// Makes `node`, a node of the graph at `at` whose kind belongs to a family, the kind of type
/// `ty` of its family, as one step (*Type*): the Node Graph's Type row. It stays the node it
/// was: its id, its name, its place, its settings, its mute, its
/// unused sockets and preview shown or not. Its inputs keep their values where the new kind
/// has an input of the same name and type; the others take the new kind's. Its links stay on
/// the sockets of the same names, kept invalid where they no longer fit; those on sockets the
/// new kind lacks go. Whether it changed: not when it is of that type already.
///
/// # Errors
///
/// When `node` is not in the graph at `at` ([`OpError::NoNode`]), its kind belongs to no
/// family or its family has no kind of type `ty` ([`OpError::WrongKind`]), a group of the
/// address is missing, or an edit fails; nothing changes then.
pub fn set_data_type(
    doc: &mut Document,
    at: &[GroupId],
    node: NodeId,
    ty: SocketType,
) -> Result<bool, OpError> {
    let graph = graph_at(doc, at)?;
    let found = graph.node(node).ok_or(OpError::NoNode(node))?;
    let KindRef::Static(kind) = found.kind() else {
        return Err(OpError::WrongKind(node));
    };
    let family = family_of(kind).ok_or(OpError::WrongKind(node))?;
    let target = (family.kind_of(ty)).ok_or(OpError::WrongKind(node))?;
    if target.id == kind.id {
        return Ok(false);
    }
    let input = |index: usize| -> Option<usize> {
        let name = kind.inputs.get(index)?.name;
        target.inputs.iter().position(|input| input.name == name)
    };
    let output = |index: usize| -> Option<usize> {
        let name = kind.output(index)?.0;
        (0..)
            .map_while(|at| target.output(at))
            .position(|(of, _)| of == name)
    };
    // Values move between inputs of the same name and type.
    let moved = (0..kind.inputs.len()).filter_map(|from| {
        let to = input(from)?;
        (kind.inputs[from].ty == target.inputs[to].ty).then_some((from, to))
    });
    let retyped = found.as_kind(target, moved);
    // Each link on a socket the new kind has, at its place.
    let links = placed_links(graph, node, |mut link| {
        if link.to.node == node {
            link.to.index = input(link.to.index)?;
        }
        if link.from.node == node {
            link.from.index = output(link.from.index)?;
        }
        Some(link)
    });
    let references = graph.referrers(node).collect();
    transaction(doc, "Type", |doc| {
        doc.apply(Edit::within(at, Edit::RemoveNode(node)))?;
        doc.apply(Edit::within(
            at,
            Edit::RestoreNode {
                node: Box::new(retyped),
                links,
                references,
            },
        ))?;
        Ok(true)
    })
}
