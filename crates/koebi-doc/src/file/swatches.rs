//! The `SWAT` section: the document's swatches, in their order, each with its id, its name and
//! its color. Read, every Swatch node naming one of them takes its color, should the file say
//! otherwise; one naming a swatch that is not there (its section damaged) follows none.

use koebi_core::LinearRgba;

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

/// The swatches a `SWAT` record holds, their ids reserved in `graph`, with those whose color
/// could not be read ([`follow`] colors them).
pub(super) fn read_swatches(
    record: &Record<'_>,
    graph: &mut Graph,
    issues: &mut Vec<Issue>,
) -> Result<(Swatches, Vec<SwatchId>), FileError> {
    let mut swatches = Swatches::default();
    let mut uncolored = Vec::new();
    for item in record.list("swatches")? {
        let id = SwatchId(item.uint("id")?.unwrap_or(0));
        let color = item.floats_n::<4>("color")?.map(color_of);
        if color.is_none() {
            uncolored.push(id);
        }
        let name = item.text("name")?.unwrap_or_default();
        let swatch = Swatch::new(id, name, color.unwrap_or(BLACK));
        skipped(&item, "swatch", issues);
        graph.reserve(id.0);
        if !swatches.insert(swatches.len(), swatch) {
            return Err(FileError::Damaged(format!("the swatch id {} twice", id.0)));
        }
    }
    skipped(record, "SWAT", issues);
    Ok((swatches, uncolored))
}

/// Opaque black: the color of a swatch whose color could not be read, and that no Swatch node
/// names.
const BLACK: LinearRgba = LinearRgba::new(0.0, 0.0, 0.0, 1.0);

/// Ties the Swatch nodes of `graph` to `swatches`: each one naming a swatch takes its color; a
/// swatch whose color could not be read (`uncolored`) takes the color the first of its nodes
/// kept; a node naming a swatch that is not there keeps its color and follows none.
pub(super) fn follow(
    graph: &mut Graph,
    swatches: &mut Swatches,
    uncolored: &[SwatchId],
    issues: &mut Vec<Issue>,
) {
    let named: Vec<(NodeId, SwatchId, LinearRgba)> = graph
        .nodes()
        .filter_map(|node| match node.settings {
            Settings::Swatch {
                swatch: Some(id),
                color,
            } => Some((node.id(), id, color)),
            _ => None,
        })
        .collect();
    for &id in uncolored {
        issues.push(Issue::SwatchColor(id.0));
        let kept = named.iter().find(|(_, named, _)| *named == id);
        if let Some(&(_, _, color)) = kept
            && let Some(swatch) = swatches.get_mut(id)
        {
            swatch.color = color;
        }
    }
    for (node, id, _) in named {
        let held = swatches.get(id).map(|swatch| swatch.color);
        if held.is_none() && !issues.contains(&Issue::MissingSwatch(id.0)) {
            issues.push(Issue::MissingSwatch(id.0));
        }
        if let Some(node) = graph.node_mut(node)
            && let Settings::Swatch { swatch, color } = &mut node.settings
        {
            match held {
                Some(held) => *color = held,
                None => *swatch = None,
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::graph::KindRef;
    use crate::kinds::swatch;

    const RED: LinearRgba = LinearRgba::new(0.9, 0.1, 0.0, 1.0);

    /// A `SWAT` record of swatches by id, each with a color when it has one.
    fn record_of(swatches: &[(u64, Option<LinearRgba>)]) -> Vec<u8> {
        let mut writer = RecordWriter::new();
        writer.list(
            "swatches",
            swatches.iter().map(|&(id, color)| {
                let mut record = RecordWriter::new();
                record.uint("id", id);
                record.text("name", "Swatch");
                if let Some(color) = color {
                    record.floats("color", &color_values(color));
                }
                record
            }),
        );
        writer.finish()
    }

    /// Adds to `graph` a Swatch node naming `named`, in `color`.
    fn swatch_node(graph: &mut Graph, named: u64, color: LinearRgba) -> NodeId {
        let mut node = graph.new_node(KindRef::Static(swatch::KIND), swatch::KIND.name);
        node.settings = Settings::Swatch {
            swatch: Some(SwatchId(named)),
            color,
        };
        let id = node.id();
        assert!(graph.insert_node(node));
        id
    }

    #[test]
    fn swatch_ids_given_twice_refuse_the_file_and_those_read_are_never_given_again() {
        let mut graph = Graph::new();
        let twice = record_of(&[(7, Some(RED)), (7, Some(RED))]);
        let read = read_swatches(&Record::parse(&twice).unwrap(), &mut graph, &mut Vec::new());
        assert!(matches!(read, Err(FileError::Damaged(_))));
        // An id past what the graph gave: the graph's next ones come after it.
        let far = record_of(&[(1000, Some(RED))]);
        read_swatches(&Record::parse(&far).unwrap(), &mut graph, &mut Vec::new()).unwrap();
        assert!(graph.new_id() > 1000);
    }

    #[test]
    fn colors_lost_come_from_the_nodes_and_nodes_of_swatches_lost_follow_none() {
        let mut graph = Graph::new();
        let (mut issues, black) = (Vec::new(), LinearRgba::default());
        let bytes = record_of(&[(1, None), (2, None), (3, Some(RED))]);
        let (mut swatches, uncolored) =
            read_swatches(&Record::parse(&bytes).unwrap(), &mut graph, &mut issues).unwrap();
        assert_eq!(uncolored, [SwatchId(1), SwatchId(2)]);
        // The first's node kept red; the third's node, black, takes red from it; two nodes name
        // a fourth the file lacks.
        swatch_node(&mut graph, 1, RED);
        let third = swatch_node(&mut graph, 3, black);
        let lost = [9, 9].map(|named| swatch_node(&mut graph, named, RED));
        follow(&mut graph, &mut swatches, &uncolored, &mut issues);
        let color = |id| swatches.get(SwatchId(id)).map(|swatch| swatch.color);
        assert_eq!(
            [color(1), color(2), color(3)],
            [Some(RED), Some(BLACK), Some(RED)]
        );
        let settings = |node| graph.node(node).map(|node| node.settings.clone());
        assert_eq!(
            settings(third),
            Some(Settings::Swatch {
                swatch: Some(SwatchId(3)),
                color: RED,
            })
        );
        for node in lost {
            let kept = Settings::Swatch {
                swatch: None,
                color: RED,
            };
            assert_eq!(settings(node), Some(kept));
        }
        assert_eq!(
            issues,
            [
                Issue::SwatchColor(1),
                Issue::SwatchColor(2),
                Issue::MissingSwatch(9),
            ]
        );
    }
}
