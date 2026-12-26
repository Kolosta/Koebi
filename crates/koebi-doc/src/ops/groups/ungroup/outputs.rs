//! The output side of ungrouping: what gives each output of the interface once the use is gone,
//! and the links that left the use, made again from it.

use std::collections::BTreeMap;
use std::sync::Arc;

use super::{Expected, Making, Stand, Ungrouping, give, is_same, is_valid, make, through};
use crate::document::Document;
use crate::graph::{Graph, LinkId, LinkStatus, MergeEntry, NodeId, SocketRef};
use crate::ops::OpError;
use crate::value::Value;

/// What gives an output of the interface: what its Group Output input reads.
pub(super) enum Gives {
    /// A link from `from`, of `status`; `own` is Group Output's value, read when it is invalid.
    Link {
        from: SocketRef,
        status: Option<LinkStatus>,
        own: Value,
    },
    /// A value.
    Value(Value),
}

/// A link leaving a use: its id, the use's output, its input, its rank among the input's
/// links, its Merge entry and its status.
pub(super) struct Leaving {
    id: LinkId,
    output: usize,
    to: SocketRef,
    rank: usize,
    entry: Option<MergeEntry>,
    status: Option<LinkStatus>,
}

impl Leaving {
    /// The links leaving `user` in `graph`.
    pub(super) fn of(graph: &Graph, user: NodeId) -> Vec<Self> {
        (graph.links_of(user))
            .filter(|link| link.from.node == user)
            .map(|link| Self {
                id: link.id,
                output: link.from.index,
                to: link.to,
                rank: graph.position_of(link.id).unwrap_or(0),
                entry: graph.merge_entry(link.id),
                status: graph.status(link.id),
            })
            .collect()
    }
}

impl Ungrouping {
    /// What gives each of the interface's `count` outputs, from what `stands` for its inputs.
    pub(super) fn gives(&self, stands: &[Stand], count: usize) -> Result<Vec<Gives>, OpError> {
        let inner = &self.group.graph;
        (0..count)
            .map(|index| {
                let own = (self
                    .output
                    .and_then(|output| inner.node(output)?.input(index)))
                .cloned()
                .unwrap_or(Value::None);
                let feeding = self.output.and_then(|output| {
                    let link = *inner.links_into(SocketRef::new(output, index)).first()?;
                    Some((*inner.link_of(link)?, inner.status(link)))
                });
                let Some((link, status)) = feeding else {
                    return Ok(Gives::Value(own));
                };
                if !self.is_input(link.from.node) {
                    return Ok(match self.outside(link.from) {
                        Some(from) => Gives::Link { from, status, own },
                        None => Gives::Value(own),
                    });
                }
                match stands.get(link.from.index) {
                    Some(Stand::Out(from)) => Ok(Gives::Link {
                        from: *from,
                        status,
                        own,
                    }),
                    Some(Stand::Value(value)) => {
                        Ok(Gives::Value(through(status, value).unwrap_or(own)))
                    }
                    // An input feeding Group Output is never linked directly.
                    Some(Stand::Direct { .. }) | None => Err(OpError::Inexact),
                }
            })
            .collect()
    }

    /// Links what `gives` each output of the interface to the inputs the `leaving` links fed,
    /// each at its place.
    pub(super) fn link_leaving(
        &mut self,
        doc: &mut Document,
        mut leaving: Vec<Leaving>,
        gives: &[Gives],
        expected: &mut Expected,
    ) -> Result<(), OpError> {
        leaving.sort_by_key(|link| (link.to, link.rank));
        // Whether every link leaving each output converts nothing.
        let mut is_all_same = vec![true; gives.len()];
        for link in &leaving {
            if !is_same(link.status)
                && let Some(slot) = is_all_same.get_mut(link.output)
            {
                *slot = false;
            }
        }
        let mut kept: BTreeMap<usize, SocketRef> = BTreeMap::new();
        let mut gone: BTreeMap<SocketRef, usize> = BTreeMap::new();
        let mut making = Vec::new();
        for link in &leaving {
            let made = match gives.get(link.output) {
                None => None,
                Some(Gives::Value(value)) => {
                    if let Some(value) = through(link.status, value) {
                        give(doc, self.place, link.to, &value)?;
                    }
                    None
                }
                Some(Gives::Link { from, status, .. }) if is_same(*status) => {
                    Some((*from, link.status))
                }
                Some(Gives::Link { from, status, own })
                    if is_all_same.get(link.output) == Some(&true) =>
                {
                    if !is_valid(*status) {
                        give(doc, self.place, link.to, own)?;
                    }
                    Some((*from, *status))
                }
                Some(Gives::Link { from, status, own }) => {
                    let out = if let Some(&out) = kept.get(&link.output) {
                        out
                    } else {
                        let interface = Arc::clone(&self.interface);
                        let socket = interface.outputs.get(link.output);
                        let socket = socket.ok_or(OpError::Inexact)?;
                        let value = (socket, own, self.place(false, link.output));
                        let out = self.value_node(doc, value, (*from, *status), expected)?;
                        kept.insert(link.output, out);
                        out
                    };
                    Some((out, link.status))
                }
            };
            let before = gone.get(&link.to).copied().unwrap_or(0);
            match made {
                Some((from, status)) => making.push(Making {
                    from,
                    to: link.to,
                    rank: link.rank,
                    at: link.rank.saturating_sub(before),
                    entry: link.entry,
                    order: link.id,
                    status,
                }),
                None => *gone.entry(link.to).or_default() += 1,
            }
        }
        make(doc, self.place, making, expected)
    }
}
