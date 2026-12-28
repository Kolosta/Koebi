//! Edits that reach node groups (ADR 0036): which new groups and nodes may come where, and edits
//! applied inside a group's graph.

use super::{Edit, EditError, apply_to_graph};
use crate::graph::{Graph, GroupId, KindRef, Node, NodeGroup};

/// Whether `group` is a new node group that edits could have made, to add under the free id
/// `id` of `graph` ([`Edit::AddGroup`]).
pub(super) fn can_add_group(graph: &Graph, id: GroupId, group: &NodeGroup) -> bool {
    if graph.group(id).is_some() || group.graph.groups().next().is_some() {
        return false;
    }
    let (mut inputs, mut outputs) = (0_usize, 0_usize);
    let is_holding_what_it_may = group.graph.nodes().all(|node| match node.kind() {
        KindRef::GroupInput(interface) => {
            inputs += 1;
            **interface == *group.interface
        }
        KindRef::GroupOutput(interface) => {
            outputs += 1;
            **interface == *group.interface
        }
        KindRef::Group {
            group: used,
            interface,
        } => {
            graph
                .group(*used)
                .is_some_and(|found| *found.interface == **interface)
                && !graph.group_reaches(*used, id)
        }
        kind => kind.can_lie_in_group(),
    });
    is_holding_what_it_may && inputs == 1 && outputs == 1
}

/// The node `edit` adds or puts back, if it does.
fn added(edit: &Edit) -> Option<&Node> {
    match edit {
        Edit::AddNode(node) | Edit::RestoreNode { node, .. } => Some(node),
        _ => None,
    }
}

/// Refuses a node that `edit`, applied inside group `id` of `graph` (an `InGroup` edit's), would
/// add where it may not lie.
pub(super) fn check_inside(graph: &Graph, id: GroupId, edit: &Edit) -> Result<(), EditError> {
    let mut path = vec![id];
    let mut innermost = edit;
    while let Edit::InGroup { id, edit } = innermost {
        path.push(*id);
        innermost = edit;
    }
    if added(innermost).is_none() {
        return Ok(());
    }
    // The graphs the edit goes through, from the top one down.
    let mut chain = vec![graph];
    for &inside in &path {
        let outer = chain.last().copied().unwrap_or(graph);
        let group = outer.group(inside).ok_or(EditError::Group(inside))?;
        chain.push(&group.graph);
    }
    check_placement(&chain, &path, innermost)
}

/// Refuses a node `edit` would add where it may not lie: in the innermost of `chain`, the graphs
/// from the top one down through the groups of `path`.
///
/// - A group's input or output never comes by an edit: a group has its own from the start.
/// - A node new to the document must be one a group may hold, inside one. A use must name a
///   group one of `chain` defines, the innermost first, with that group's interface; one that
///   would evaluate a group of `path` would be a cycle. The cycle check finds groups in the top
///   graph, where edits define them all: for a file that defines groups inside groups, the
///   evaluator still gives nothing for a use met again inside itself.
/// - A node put back is not checked further, since it lay there.
pub(super) fn check_placement(
    chain: &[&Graph],
    path: &[GroupId],
    edit: &Edit,
) -> Result<(), EditError> {
    let (node, is_new) = match edit {
        Edit::AddNode(node) => (node.as_ref(), true),
        Edit::RestoreNode { node, .. } => (node.as_ref(), false),
        _ => return Ok(()),
    };
    if matches!(
        node.kind(),
        KindRef::GroupInput(_) | KindRef::GroupOutput(_)
    ) {
        return Err(EditError::Misplaced(node.id()));
    }
    if !is_new {
        return Ok(());
    }
    if !path.is_empty() && !node.kind().can_lie_in_group() {
        return Err(EditError::Misplaced(node.id()));
    }
    if let KindRef::Group {
        group: used,
        interface,
    } = node.kind()
    {
        let found = chain.iter().rev().find_map(|graph| graph.group(*used));
        if !found.is_some_and(|group| *group.interface == **interface) {
            return Err(EditError::Group(*used));
        }
        if let Some(top) = chain.first()
            && path.iter().any(|&inside| top.group_reaches(*used, inside))
        {
            return Err(EditError::Misplaced(node.id()));
        }
    }
    Ok(())
}

/// Applies `edit` inside group `id` of `graph`, and returns its inverse. The clock of `graph`
/// advances once the edit applied when it changed what evaluation reads of the group's graph,
/// its clock or its structure: what evaluates the group's uses sees the change. A place, a name
/// or the unused sockets hidden leave it, as they leave the top graph's.
pub(super) fn in_group(graph: &mut Graph, id: GroupId, edit: Edit) -> Result<Edit, EditError> {
    let inner = graph.group_graph_mut(id).ok_or(EditError::Group(id))?;
    let read = |graph: &Graph| (graph.clock(), graph.structure());
    let before = read(inner);
    let inverse = match edit {
        Edit::InGroup { id: nested, edit } => in_group(inner, nested, *edit)?,
        edit => apply_to_graph(inner, edit)?,
    };
    if read(inner) != before {
        graph.group_changed();
    }
    Ok(Edit::InGroup {
        id,
        edit: Box::new(inverse),
    })
}
