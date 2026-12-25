//! The swatches copies carry ([`super`]): those their Swatch nodes name, kept with them, and
//! placed where they are pasted.
//!
//! - **At home**, in the document they were copied from, the copies follow the same swatches
//!   while it holds them. A swatch removed since comes back as it was copied, under a new id:
//!   what is pasted looks as it did, and follows a swatch still.
//! - **Elsewhere**, a swatch of the same name and color, or else a copy of each, added.
//! - **Followers** pasted, whether their Swatch node came along or not, take their swatch's
//!   color as their own value, as following it does ([`crate::ops::follow_swatch`]).

use std::collections::{BTreeMap, BTreeSet};

use super::{Copied, Document, Edit, NodeId, OpError, SocketRef, incoming};
use crate::graph::{Node, Settings};
use crate::ops::swatches::settle_input;
use crate::swatch::{Swatch, SwatchId};

impl Copied {
    /// The swatches the `copied` Swatch nodes are to name in `doc`, by those they named:
    /// `at_home`, the same while it holds them; else one of the same name and color, or else a
    /// copy, added.
    pub(super) fn place_swatches(
        &self,
        doc: &mut Document,
        at_home: bool,
        copied: &BTreeSet<NodeId>,
    ) -> Result<BTreeMap<SwatchId, SwatchId>, OpError> {
        let mut placed = BTreeMap::new();
        for node in self.nodes.iter().map(|node| &node.node) {
            let Settings::Swatch {
                swatch: Some(id), ..
            } = node.settings
            else {
                continue;
            };
            let Some(swatch) = self.swatches.iter().find(|swatch| swatch.id == id) else {
                continue;
            };
            if !copied.contains(&node.id()) || placed.contains_key(&id) {
                continue;
            }
            let held = doc.swatches();
            let same = (at_home && held.get(id).is_some()).then_some(id);
            let alike = || {
                held.iter()
                    .find(|other| other.name == swatch.name && other.color == swatch.color)
                    .map(|other| other.id)
            };
            if let Some(to) = same.or_else(alike) {
                placed.insert(id, to);
                continue;
            }
            let to = doc.new_swatch_id();
            doc.apply(Edit::AddSwatch {
                swatch: Box::new(Swatch {
                    id: to,
                    ..swatch.clone()
                }),
                position: usize::MAX,
            })?;
            placed.insert(id, to);
        }
        Ok(placed)
    }
}

/// Makes `copy`, a copied node, name the swatch `placed` for its own when it is a Swatch node,
/// in that swatch's color in `doc`. One whose swatch was already gone when it was copied keeps
/// its color, naming it `at_home`, where ids are not given again, and none elsewhere.
pub(super) fn rename(
    copy: &mut Node,
    placed: &BTreeMap<SwatchId, SwatchId>,
    doc: &Document,
    at_home: bool,
) {
    if let Settings::Swatch { swatch, color } = &mut copy.settings {
        let to = swatch.and_then(|id| placed.get(&id).copied());
        if let Some(held) = to.and_then(|id| doc.swatches().get(id)) {
            *color = held.color;
        }
        *swatch = to.or(swatch.filter(|_| at_home));
    }
}

/// Gives the color inputs of the copies among `copies` (originals to copies) that a Swatch
/// node, copied or not, links its swatch into the swatch's color as their own value.
pub(super) fn settle(doc: &mut Document, copies: &BTreeMap<NodeId, NodeId>) -> Result<(), OpError> {
    let inputs: Vec<SocketRef> = copies
        .values()
        .flat_map(|&copy| incoming(doc.graph(), copy).map(|link| link.to))
        .collect();
    for to in inputs {
        settle_input(doc, to)?;
    }
    Ok(())
}

/// The swatches `doc` holds that Swatch nodes among `nodes` name, each once.
pub(super) fn named(doc: &Document, nodes: &BTreeSet<NodeId>) -> Vec<Swatch> {
    let mut named: Vec<Swatch> = Vec::new();
    for node in nodes.iter().filter_map(|&id| doc.graph().node(id)) {
        if let Settings::Swatch {
            swatch: Some(id), ..
        } = node.settings
            && let Some(swatch) = doc.swatches().get(id)
            && !named.iter().any(|other| other.id == id)
        {
            named.push(swatch.clone());
        }
    }
    named
}
