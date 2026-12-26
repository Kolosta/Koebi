//! What an edit sets, for merging the edits of a continuous gesture (a drag, a field dragged):
//! two edits setting the same thing keep only the first one's inverse in the open transaction,
//! which reverts both.

use super::Edit;

/// What an edit sets in its graph ([`Edit::target`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Target {
    /// What kind of thing it sets.
    what: u8,
    /// The node, collection, swatch or group it sets, or nothing.
    id: u64,
    /// The input it sets, or nothing.
    index: usize,
}

impl Edit {
    /// What the edit sets in the graph it applies to, when it sets one thing that a gesture may
    /// set again. An edit inside a group has none of its own: [`Self::sets_same`] compares the
    /// edits inside.
    fn target(&self) -> Option<Target> {
        let at = |what: u8, id: u64, index: usize| Some(Target { what, id, index });
        match self {
            Self::SetInput { node, index, .. } => at(0, node.0, *index),
            Self::SetSettings { node, .. } => at(1, node.0, 0),
            Self::Rename { node, .. } => at(2, node.0, 0),
            Self::Move { node, .. } => at(3, node.0, 0),
            Self::SetCollection(collection) => at(4, collection.id.0, 0),
            Self::Select(_) => at(5, 0, 0),
            Self::SetMode(_) => at(6, 0, 0),
            Self::Mute { node, .. } => at(7, node.0, 0),
            Self::SetSetup(_) => at(8, 0, 0),
            Self::SetSwatch(swatch) => at(9, swatch.id.0, 0),
            Self::ShowUnused { node, .. } => at(10, node.0, 0),
            Self::RenameGroup { id, .. } => at(11, id.0, 0),
            Self::ShowPreview { node, .. } => at(12, node.0, 0),
            Self::InGroup { .. }
            | Self::AddNode(_)
            | Self::RemoveNode(_)
            | Self::RestoreNode { .. }
            | Self::Link(_)
            | Self::Unlink(_)
            | Self::AddCollection(_)
            | Self::RemoveCollection(_)
            | Self::AddSwatch { .. }
            | Self::RemoveSwatch(_)
            | Self::AddGroup { .. }
            | Self::RestoreGroup { .. }
            | Self::RemoveGroup(_)
            | Self::SetInterface(_) => None,
        }
    }

    /// Whether the edit sets one thing that a gesture may set again, in the top graph or inside
    /// groups, however deep.
    pub(crate) fn has_target(&self) -> bool {
        match self {
            Self::InGroup { edit, .. } => edit.has_target(),
            edit => edit.target().is_some(),
        }
    }

    /// Whether the edit sets what `other` sets, in the same graph: then only the first one's
    /// inverse matters. An edit's inverse sets what it sets.
    pub(crate) fn sets_same(&self, other: &Self) -> bool {
        match (self, other) {
            (
                Self::InGroup { id, edit },
                Self::InGroup {
                    id: other_id,
                    edit: other,
                },
            ) => id == other_id && edit.sets_same(other),
            (Self::InGroup { .. }, _) | (_, Self::InGroup { .. }) => false,
            (edit, other) => edit
                .target()
                .is_some_and(|target| other.target() == Some(target)),
        }
    }
}

#[cfg(test)]
mod tests {
    use koebi_geom::Point;

    use crate::Edit;
    use crate::graph::{GroupId, NodeId};

    fn moved(node: u64, x: f64) -> Edit {
        Edit::Move {
            node: NodeId(node),
            position: Some(Point::new(x, 0.0)),
        }
    }

    #[test]
    fn edits_set_the_same_thing_in_the_same_graph_however_deep() {
        let deep = |path: &[u64], edit| {
            let path: Vec<GroupId> = path.iter().copied().map(GroupId).collect();
            Edit::within(&path, edit)
        };
        assert!(moved(1, 0.0).sets_same(&moved(1, 5.0)));
        assert!(!moved(1, 0.0).sets_same(&moved(2, 0.0)));
        assert!(deep(&[3], moved(1, 0.0)).sets_same(&deep(&[3], moved(1, 5.0))));
        assert!(deep(&[3, 4], moved(1, 0.0)).sets_same(&deep(&[3, 4], moved(1, 5.0))));
        // Another graph, however alike its ids.
        assert!(!deep(&[3], moved(1, 0.0)).sets_same(&moved(1, 0.0)));
        assert!(!moved(1, 0.0).sets_same(&deep(&[3], moved(1, 0.0))));
        assert!(!deep(&[3, 4], moved(1, 0.0)).sets_same(&deep(&[3, 5], moved(1, 0.0))));
        assert!(!deep(&[3, 4], moved(1, 0.0)).sets_same(&deep(&[3], moved(1, 0.0))));
        assert!(deep(&[3, 4], moved(1, 0.0)).has_target());
        assert!(!deep(&[3, 4], Edit::RemoveNode(NodeId(1))).has_target());
        assert!(
            !deep(&[3], Edit::RemoveNode(NodeId(1)))
                .sets_same(&deep(&[3], Edit::RemoveNode(NodeId(1))))
        );
    }
}
