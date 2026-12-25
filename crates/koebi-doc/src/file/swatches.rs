//! The `SWAT` section: the document's swatches, in their order, each with its id, its name and
//! its color. Read, every Swatch node naming one of them takes its color, should the file say
//! otherwise.

use super::record::{Record, RecordWriter};
use super::values::{color_of, color_values, skipped};
use super::{FileError, Issue};
use crate::graph::{Graph, NodeId, Settings};
use crate::swatch::{Swatch, SwatchId, Swatches};

/// The record of `swatches`.
pub(super) fn write_swatches(swatches: &Swatches) -> RecordWriter {
    let mut writer = RecordWriter::new();
    writer.list(
        "swatches",
        swatches.iter().map(|swatch| {
            let mut record = RecordWriter::new();
            record.uint("id", swatch.id.0);
            record.text("name", &swatch.name);
            record.floats("color", &color_values(swatch.color));
            record
        }),
    );
    writer
}

/// The swatches a `SWAT` record holds, their ids reserved in `graph`.
pub(super) fn read_swatches(
    record: &Record<'_>,
    graph: &mut Graph,
    issues: &mut Vec<Issue>,
) -> Result<Swatches, FileError> {
    let mut swatches = Swatches::default();
    for item in record.list("swatches")? {
        let id = SwatchId(item.uint("id")?.unwrap_or(0));
        let color = item
            .floats_n::<4>("color")?
            .map(color_of)
            .unwrap_or_default();
        let swatch = Swatch::new(id, item.text("name")?.unwrap_or_default(), color);
        skipped(&item, "swatch", issues);
        graph.reserve(id.0);
        if !swatches.insert(swatches.len(), swatch) {
            return Err(FileError::Damaged(format!("the swatch id {} twice", id.0)));
        }
    }
    skipped(record, "SWAT", issues);
    Ok(swatches)
}

/// Gives every Swatch node of `graph` naming one of `swatches` its color.
pub(super) fn follow(graph: &mut Graph, swatches: &Swatches) {
    let named: Vec<(NodeId, SwatchId)> = graph
        .nodes()
        .filter_map(|node| match node.settings {
            Settings::Swatch {
                swatch: Some(id), ..
            } => Some((node.id(), id)),
            _ => None,
        })
        .collect();
    for (node, id) in named {
        if let Some(swatch) = swatches.get(id)
            && let Some(node) = graph.node_mut(node)
            && let Settings::Swatch { color, .. } = &mut node.settings
        {
            *color = swatch.color;
        }
    }
}
