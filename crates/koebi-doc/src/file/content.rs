//! The graph and the collections as keyed records (ADR 0031).
//!
//! - **Nodes** are their id, their kind's id, their name, their place in the Node Graph when
//!   placed and whether it hides their unused sockets when it does, their sockets (names and
//!   types, so that a reader that does not know the kind keeps it opaque), their input values
//!   by socket name, their settings, and whether they are muted when they are.
//! - **Links** are their id, the node and output name they leave, the node and input name they
//!   enter, and their order among the links into that input.
//! - **Node groups** are their id, name, interface and graph, which holds the same records.
//!
//! Nodes, links and groups are written sorted by id and fields by name, floats by their bits:
//! the same document always gives the same bytes.

use std::collections::BTreeMap;
use std::sync::Arc;

use koebi_geom::{Affine, Point};

use super::names::{quantity_id, quantity_of, type_id, type_of};
use super::record::{Record, RecordWriter};
use super::values::{
    color_of, color_values, read_instanced, read_path, read_stroke, read_value, skipped,
    write_instanced, write_path, write_stroke, write_value,
};
use super::{FileError, Issue};
use crate::collection::{Collection, CollectionId, Collections, ColorTag};
use crate::graph::{
    GroupId, GroupSocket, Interface, KindRef, Link, LinkId, MergeEntry, NodeGroup, NodeId, Opaque,
    OpaqueSocket, Settings, SocketRef,
};
use crate::transforms::Locks;
use crate::value::{BlendMode, Socket, SocketType, SocketValue, Value};
use crate::{Graph, kinds};

/// The version of the graph's records this code writes. Older records are migrated as they are
/// read.
///
/// - **1:** the first.
/// - **2:** pages have a `Position` and a `Clip` input. A page of format 1 lacks them and takes
///   their initial values, the origin and no clipping, which is what it meant: no migration.
/// - **3:** objects' settings may lock their location, rotation and scale (`lock-location`,
///   `lock-rotation`, `lock-scale`, each written only when set). An object of an older format
///   has none: nothing is locked, which is what it meant: no migration.
/// - **4:** objects have a `Masks` input, path and instance objects a `Clipped` input, groups a
///   `Clip` input (ADR 0028, *Masks and clips*). An object of an older format lacks them and
///   takes their initial values, nothing clipped or masked, which is what it meant: no
///   migration.
/// - **5:** a node may be muted (`muted`, written only when set): a muted paint paints nothing.
///   A node of an older format is not, which is what it meant: no migration.
/// - **6:** path objects have an `Arranged` input and a `Drawing` output, between which their
///   instancing chain (Arrays) lies (ADR 0028, *Modifiers*). An object of an older format lacks
///   them and shows what it draws, which is what it meant: no migration.
/// - **7:** a node's place in the Node Graph editor is optional (`position`, written only when
///   someone placed it; ADR 0028, *Placement*). Every node of an older format lay at the origin,
///   where no one placed it: a node there reads as unplaced, laid out automatically.
/// - **8:** a node may show its unused sockets in the Node Graph editor (`unused-shown`,
///   written only when set; ADR 0035). A node of an older format hides them, which is what it
///   meant: no migration.
/// - **9:** a node may show a live preview in the Node Graph editor (`preview-shown`, written
///   only when set; ADR 0037). A node of an older format shows none, which is what it meant: no
///   migration.
/// - **10:** a node shows every socket unless it hides its unused ones (`unused-hidden`,
///   written only when set; ADR 0040), in place of `unused-shown`. A node of an older format
///   hides them unless it has `unused-shown`, which is what it meant.
/// - **11:** an object input holds a reference, the id of an object of its graph (ADR 0042):
///   Object Info's, and Path Data's new `Object` input. A Path Data of an older format lacks it
///   and gives its own points, which is what it meant: no migration.
/// - **12:** Transform geometry has values of its own, `Translation`, `Rotation`, `Scale` and
///   `Pivot`, which its `Transform` applies after. One of an older format lacks them and takes
///   their initial values, which move nothing: it moves by its transform alone, which is what
///   it meant: no migration.
/// - **13:** groups have a `Clipped` input and a `Local layer` output, as path objects do. A
///   group of an older format lacks them and clips nothing but by its `Clip`, which is what it
///   meant: no migration.
pub(super) const GRAPH_FORMAT: u64 = 13;

/// The first graph format whose nodes at the origin were placed there: before it, every node
/// lay there unplaced.
const UNPLACED: u64 = 7;

/// The first graph format writing `unused-hidden`, whose nodes show every socket unless they
/// hide their unused ones: before it, a node hid them unless it showed them (ADR 0035).
const UNUSED_HIDDEN: u64 = 10;

/// A change of one kind's node records from a graph format to the next: renamed or split
/// fields, new meanings. Applied in order to records older than [`GRAPH_FORMAT`].
pub(super) struct Migration {
    /// The format the records come from: applied to records of this format or older.
    pub(super) from: u64,
    /// The kind whose records change.
    pub(super) kind: &'static str,
    /// The record in the next format.
    pub(super) apply: fn(&Record<'_>) -> RecordWriter,
}

/// Every migration, in format order. None yet: formats 2, 4, 11 and 12 only added inputs, 3
/// settings, 5, 8 and 9 a node field, 6 and 13 an input and an output; 7 made a field optional
/// and 10 flipped one, which reading a node takes care of.
pub(super) const MIGRATIONS: &[Migration] = &[];

/// The bytes of `node`, a record of graph format `format`, brought to [`GRAPH_FORMAT`] by
/// `migrations`; `None` when none applies.
fn migrated(
    node: &Record<'_>,
    format: u64,
    migrations: &[Migration],
) -> Result<Option<Vec<u8>>, FileError> {
    let kind = node.text("kind")?.unwrap_or_default();
    let mut bytes: Option<Vec<u8>> = None;
    for migration in migrations {
        if migration.from >= format && migration.kind == kind {
            let next = match &bytes {
                Some(current) => (migration.apply)(&Record::parse(current)?).finish(),
                None => (migration.apply)(node).finish(),
            };
            bytes = Some(next);
        }
    }
    Ok(bytes)
}

/// How a graph is read: its format, and the migrations bringing it to this one.
#[derive(Clone, Copy)]
struct Reading<'m> {
    format: u64,
    migrations: &'m [Migration],
}

/// Groups nest in groups; deeper than this, a file is damaged or hostile.
const MAX_DEPTH: usize = 32;

/// How many nodes evaluating a graph may reach through the uses of its groups
/// ([`crate::eval::scopes::reach`]); a file reaching more, its groups using one another many
/// times over, is hostile.
const MAX_REACH: usize = 1 << 20;

/// The fields of a node record that every kind has or may have, `unused-shown` in older
/// formats: what is left is an opaque node's data.
const NODE_FIELDS: [&str; 8] = [
    "id",
    "kind",
    "name",
    "position",
    "unused-shown",
    "unused-hidden",
    "preview-shown",
    "sockets",
];

/// The names of `kind`'s inputs, in index order.
fn input_names(kind: &KindRef) -> Vec<String> {
    match kind {
        KindRef::Static(kind) => kind.inputs.iter().map(|i| i.name.to_owned()).collect(),
        KindRef::Group { interface, .. } => {
            interface.inputs.iter().map(|s| s.name.clone()).collect()
        }
        KindRef::GroupOutput(interface) => {
            interface.outputs.iter().map(|s| s.name.clone()).collect()
        }
        KindRef::GroupInput(_) => Vec::new(),
        KindRef::Opaque(opaque) => opaque.inputs.iter().map(|s| s.name.clone()).collect(),
    }
}

/// The names of `kind`'s outputs, in index order: a static kind's pass-through ones after its
/// declared ones, named after their inputs.
pub(super) fn output_names(kind: &KindRef) -> Vec<String> {
    match kind {
        KindRef::Static(kind) => (0..kind.output_count())
            .filter_map(|index| kind.output(index))
            .map(|(name, _)| name.to_owned())
            .collect(),
        KindRef::Group { interface, .. } => {
            interface.outputs.iter().map(|s| s.name.clone()).collect()
        }
        KindRef::GroupInput(interface) => interface.inputs.iter().map(|s| s.name.clone()).collect(),
        KindRef::GroupOutput(_) => Vec::new(),
        KindRef::Opaque(opaque) => opaque.outputs.iter().map(|s| s.name.clone()).collect(),
    }
}

/// A socket's name and type.
fn socket(name: &str, type_id: &str) -> RecordWriter {
    let mut record = RecordWriter::new();
    record.text("name", name);
    record.text("type", type_id);
    record
}

/// A node's sockets: names and types, inputs and outputs.
fn write_sockets(kind: &KindRef) -> RecordWriter {
    let mut writer = RecordWriter::new();
    if let KindRef::Opaque(opaque) = kind {
        writer.list(
            "inputs",
            opaque.inputs.iter().map(|s| socket(&s.name, &s.type_id)),
        );
        writer.list(
            "outputs",
            opaque.outputs.iter().map(|s| socket(&s.name, &s.type_id)),
        );
        return writer;
    }
    let inputs = input_names(kind);
    writer.list(
        "inputs",
        inputs.iter().enumerate().map(|(index, name)| {
            let ty = kind.input(index).map_or(SocketType::Any, |(ty, _)| ty);
            socket(name, &type_id(ty))
        }),
    );
    let outputs = output_names(kind);
    writer.list(
        "outputs",
        outputs.iter().enumerate().map(|(index, name)| {
            socket(
                name,
                &type_id(kind.output(index).unwrap_or(SocketType::Any)),
            )
        }),
    );
    writer
}

fn write_interface(interface: &Interface) -> RecordWriter {
    let sockets = |list: &[GroupSocket]| -> Vec<RecordWriter> {
        list.iter()
            .map(|s| {
                let mut record = socket(&s.name, &type_id(s.ty));
                record.text("quantity", quantity_id(s.quantity));
                record
            })
            .collect()
    };
    let mut writer = RecordWriter::new();
    writer.list("inputs", sockets(&interface.inputs));
    writer.list("outputs", sockets(&interface.outputs));
    writer
}

fn write_settings(settings: &Settings) -> Option<RecordWriter> {
    Some(match settings {
        Settings::None => return None,
        Settings::Path(path) => {
            let mut writer = RecordWriter::new();
            writer.record("path", write_path(path));
            writer
        }
        Settings::Stroke(stroke) => write_stroke(stroke),
        Settings::Instanced(instanced) => write_instanced(instanced),
        Settings::Merge(entries) => {
            let mut writer = RecordWriter::new();
            writer.list(
                "entries",
                entries.iter().map(|(link, entry)| {
                    let mut record = RecordWriter::new();
                    record.uint("link", link.0);
                    let blend = SocketValue::into_value(entry.blend);
                    write_value(&mut record, "blend", &blend);
                    record.float("opacity", entry.opacity);
                    record.bool("visible", entry.visible);
                    record
                }),
            );
            writer
        }
        Settings::Swatch { swatch, color } => {
            let mut writer = RecordWriter::new();
            if let Some(swatch) = swatch {
                writer.uint("swatch", swatch.0);
            }
            writer.floats("color", &color_values(*color));
            writer
        }
        Settings::Object {
            parent_inverse,
            locks,
        } => {
            let mut writer = RecordWriter::new();
            writer.floats("parent-inverse", &parent_inverse.coefficients);
            // Each lock only when set: most objects have none.
            let set = [locks.location, locks.rotation, locks.scale];
            for (name, locked) in LOCKS.into_iter().zip(set) {
                if locked {
                    writer.bool(name, true);
                }
            }
            writer
        }
    })
}

/// The records of `graph`.
pub(super) fn write_graph(graph: &Graph) -> RecordWriter {
    let mut writer = RecordWriter::new();
    writer.list(
        "nodes",
        graph.nodes().map(|node| {
            let mut record = RecordWriter::new();
            // An unknown kind's data first: the fields this version writes take their place.
            if let KindRef::Opaque(opaque) = node.kind()
                && let Ok(data) = Record::parse(&opaque.data)
            {
                for field in data.fields() {
                    record.raw(field.name, field.tag, field.payload);
                }
            }
            record.uint("id", node.id().0);
            record.text("kind", node.kind().id());
            record.text("name", &node.name);
            if let Some(position) = node.position {
                record.floats("position", &[position.x, position.y]);
            }
            if node.is_hiding_unused {
                record.bool("unused-hidden", true);
            }
            if node.is_showing_preview {
                record.bool("preview-shown", true);
            }
            record.record("sockets", write_sockets(node.kind()));
            if let KindRef::Group { group, .. } = node.kind() {
                record.uint("group", group.0);
            }
            if !matches!(node.kind(), KindRef::Opaque(_)) {
                let mut inputs = RecordWriter::new();
                for (index, name) in input_names(node.kind()).iter().enumerate() {
                    if let Some(value) = node.input(index) {
                        write_value(&mut inputs, name, value);
                    }
                }
                record.record("inputs", inputs);
                if let Some(settings) = write_settings(&node.settings) {
                    record.record("settings", settings);
                }
                if node.is_muted() {
                    record.bool("muted", true);
                }
            }
            record
        }),
    );
    writer.list(
        "links",
        graph.links().filter_map(|link| {
            let from = graph.node(link.from.node)?;
            let to = graph.node(link.to.node)?;
            let mut record = RecordWriter::new();
            record.uint("id", link.id.0);
            record.uint("from", link.from.node.0);
            record.text("output", output_names(from.kind()).get(link.from.index)?);
            record.uint("to", link.to.node.0);
            record.text("input", input_names(to.kind()).get(link.to.index)?);
            record.uint("order", graph.position_of(link.id).unwrap_or(0) as u64);
            Some(record)
        }),
    );
    writer.list(
        "groups",
        graph.groups().map(|(id, group)| {
            let mut record = RecordWriter::new();
            record.uint("id", id.0);
            record.text("name", &group.name);
            record.record("interface", write_interface(&group.interface));
            record.record("graph", write_graph(&group.graph));
            record
        }),
    );
    writer
}

/// What the node records of a graph refer to: its own groups, and the interface of the group
/// it lies in.
struct Scope<'s> {
    groups: BTreeMap<GroupId, Arc<Interface>>,
    enclosing: Option<Arc<Interface>>,
    parent: Option<&'s Scope<'s>>,
}

impl Scope<'_> {
    fn group(&self, id: GroupId) -> Option<Arc<Interface>> {
        self.groups
            .get(&id)
            .cloned()
            .or_else(|| self.parent.and_then(|parent| parent.group(id)))
    }
}

fn read_interface(record: &Record<'_>, issues: &mut Vec<Issue>) -> Result<Interface, FileError> {
    let sockets = |name: &str, issues: &mut Vec<Issue>| -> Result<Vec<GroupSocket>, FileError> {
        record
            .list(name)?
            .iter()
            .map(|socket| {
                let made = GroupSocket {
                    name: socket.text("name")?.unwrap_or_default().to_owned(),
                    ty: socket
                        .text("type")?
                        .and_then(type_of)
                        .unwrap_or(SocketType::Any),
                    quantity: socket
                        .text("quantity")?
                        .map_or_else(Default::default, quantity_of),
                };
                skipped(socket, "group socket", issues);
                Ok(made)
            })
            .collect()
    };
    Ok(Interface {
        inputs: sockets("inputs", issues)?,
        outputs: sockets("outputs", issues)?,
    })
}

/// The sockets of an unknown kind, as its record names them.
fn opaque_sockets(record: &Record<'_>, name: &str) -> Result<Vec<OpaqueSocket>, FileError> {
    record
        .list(name)?
        .iter()
        .map(|socket| {
            let type_id = socket.text("type")?.unwrap_or_default().to_owned();
            Ok(OpaqueSocket {
                name: socket.text("name")?.unwrap_or_default().to_owned(),
                ty: type_of(&type_id).unwrap_or(SocketType::Any),
                type_id,
            })
        })
        .collect()
}

/// The kind a node record names, within `scope`.
fn kind_of(
    record: &Record<'_>,
    scope: &Scope<'_>,
    issues: &mut Vec<Issue>,
) -> Result<KindRef, FileError> {
    let id = record.text("kind")?.unwrap_or_default();
    if let Some(kind) = kinds::ALL.iter().find(|kind| kind.id == id) {
        return Ok(KindRef::Static(kind));
    }
    match id {
        "koebi.group" => {
            let group = GroupId(record.uint("group")?.unwrap_or(0));
            let interface = scope.group(group).ok_or_else(|| {
                FileError::Damaged(format!("a use of the missing group {}", group.0))
            })?;
            Ok(KindRef::Group { group, interface })
        }
        "koebi.group.input" | "koebi.group.output" => {
            let interface = scope.enclosing.clone().ok_or_else(|| {
                FileError::Damaged("a group's input or output outside a group".to_owned())
            })?;
            Ok(if id == "koebi.group.input" {
                KindRef::GroupInput(interface)
            } else {
                KindRef::GroupOutput(interface)
            })
        }
        _ => {
            issues.push(Issue::UnknownKind(id.to_owned()));
            let sockets = record.record("sockets")?;
            let (inputs, outputs) = match &sockets {
                Some(sockets) => (
                    opaque_sockets(sockets, "inputs")?,
                    opaque_sockets(sockets, "outputs")?,
                ),
                None => (Vec::new(), Vec::new()),
            };
            // Every other field, kept as it is: it is written back unchanged.
            let mut data = RecordWriter::new();
            for field in record.unread() {
                if !NODE_FIELDS.contains(&field.name) {
                    data.raw(field.name, field.tag, field.payload);
                }
            }
            Ok(KindRef::Opaque(Arc::new(Opaque {
                id: id.to_owned(),
                inputs,
                outputs,
                data: data.finish(),
            })))
        }
    }
}

/// The settings `record` holds for a node whose settings start as `initial`.
fn read_settings(
    record: &Record<'_>,
    initial: &Settings,
    issues: &mut Vec<Issue>,
) -> Result<Settings, FileError> {
    Ok(match initial {
        Settings::None => {
            skipped(record, "settings", issues);
            Settings::None
        }
        Settings::Path(_) => {
            let path = match record.record("path")? {
                Some(path) => read_path(&path, "settings.path", issues)?,
                None => koebi_geom::Path::default(),
            };
            skipped(record, "settings", issues);
            Settings::Path(Arc::new(path))
        }
        Settings::Stroke(_) => Settings::Stroke(Arc::new(read_stroke(record, "stroke", issues)?)),
        Settings::Instanced(_) => {
            Settings::Instanced(Arc::new(read_instanced(record, "instanced fill", issues)?))
        }
        Settings::Merge(_) => {
            let mut entries = BTreeMap::new();
            for entry in record.list("entries")? {
                let blend = read_value(&entry, "blend", BlendMode::TYPE, issues)?
                    .and_then(|value| BlendMode::from_value(&value))
                    .unwrap_or_default();
                let link = LinkId(entry.uint("link")?.unwrap_or(0));
                entries.insert(
                    link,
                    MergeEntry {
                        blend,
                        opacity: entry.float("opacity")?.unwrap_or(1.0),
                        visible: entry.bool("visible")?.unwrap_or(true),
                    },
                );
                skipped(&entry, "merge entry", issues);
            }
            skipped(record, "settings", issues);
            Settings::Merge(entries)
        }
        Settings::Swatch { color, .. } => {
            let swatch = record.uint("swatch")?.map(crate::swatch::SwatchId);
            let color = record.floats_n::<4>("color")?.map_or(*color, color_of);
            skipped(record, "settings", issues);
            Settings::Swatch { swatch, color }
        }
        Settings::Object { .. } => {
            let parent_inverse = record
                .floats_n::<6>("parent-inverse")?
                .map_or(Affine::IDENTITY, Affine::new);
            let [location, rotation, scale] =
                LOCKS.map(|name| record.bool(name).map(|locked| locked.unwrap_or(false)));
            let locks = Locks {
                location: location?,
                rotation: rotation?,
                scale: scale?,
            };
            skipped(record, "settings", issues);
            Settings::Object {
                parent_inverse,
                locks,
            }
        }
    })
}

/// The fields of an object's locks: its location's, its rotation's, its scale's.
const LOCKS: [&str; 3] = ["lock-location", "lock-rotation", "lock-scale"];

/// A link waiting for every node of its graph: its ends by name.
struct PendingLink {
    id: LinkId,
    from: NodeId,
    output: String,
    to: NodeId,
    input: String,
    order: u64,
}

/// Reads the graph `record` describes into `graph`.
fn read_graph_into(
    graph: &mut Graph,
    record: &Record<'_>,
    scope: &Scope<'_>,
    reading: Reading<'_>,
    depth: usize,
    issues: &mut Vec<Issue>,
) -> Result<(), FileError> {
    if depth > MAX_DEPTH {
        return Err(FileError::Damaged("groups nested too deep".to_owned()));
    }
    // Groups first: the nodes using them need their interfaces.
    let mut own = Scope {
        groups: BTreeMap::new(),
        enclosing: scope.enclosing.clone(),
        parent: Some(scope),
    };
    let groups = record.list("groups")?;
    let mut read_groups = Vec::with_capacity(groups.len());
    for group in &groups {
        let id = GroupId(
            group
                .uint("id")?
                .ok_or_else(|| FileError::Damaged("a group without an id".to_owned()))?,
        );
        let interface = match group.record("interface")? {
            Some(interface) => read_interface(&interface, issues)?,
            None => Interface::default(),
        };
        let interface = Arc::new(interface);
        own.groups.insert(id, interface.clone());
        read_groups.push((id, group, interface));
    }
    for (id, group, interface) in read_groups {
        let inner_scope = Scope {
            groups: BTreeMap::new(),
            enclosing: Some(interface.clone()),
            parent: Some(&own),
        };
        let mut inner = Graph::new();
        if let Some(inner_record) = group.record("graph")? {
            read_graph_into(
                &mut inner,
                &inner_record,
                &inner_scope,
                reading,
                depth + 1,
                issues,
            )?;
        }
        let made = NodeGroup {
            name: group.text("name")?.unwrap_or_default().to_owned(),
            interface,
            graph: inner,
        };
        skipped(group, "group", issues);
        if !graph.restore_group(id, made) {
            return Err(FileError::Damaged(format!("the group id {} twice", id.0)));
        }
    }
    for read in record.list("nodes")? {
        let bytes = migrated(&read, reading.format, reading.migrations)?;
        let parsed;
        let node = match &bytes {
            Some(bytes) => {
                parsed = Record::parse(bytes)?;
                &parsed
            }
            None => &read,
        };
        let id = NodeId(
            node.uint("id")?
                .ok_or_else(|| FileError::Damaged("a node without an id".to_owned()))?,
        );
        let kind = kind_of(node, &own, issues)?;
        let opaque = matches!(kind, KindRef::Opaque(_));
        let name = node.text("name")?.unwrap_or_default().to_owned();
        if !graph.restore(id, kind.clone(), name) {
            return Err(FileError::Damaged(format!("the node id {} twice", id.0)));
        }
        let position = node
            .floats_n::<2>("position")?
            .map(|[x, y]| Point::new(x, y))
            // A place that is no number is none: the editor lays the node out.
            .filter(|at| at.x.is_finite() && at.y.is_finite())
            // Before format 7, every node lay at the origin, no one having placed it.
            .filter(|&at| reading.format >= UNPLACED || at != Point::ORIGIN);
        // Before format 10, a node hid its unused sockets unless it showed them.
        let is_hiding_unused = if reading.format >= UNUSED_HIDDEN {
            node.bool("unused-hidden")? == Some(true)
        } else {
            node.bool("unused-shown")? != Some(true)
        };
        let is_showing_preview = node.bool("preview-shown")? == Some(true);
        let _sockets = node.record("sockets")?;
        if opaque {
            if let Some(made) = graph.node_mut(id) {
                made.position = position;
                made.is_hiding_unused = is_hiding_unused;
                made.is_showing_preview = is_showing_preview;
            }
            continue;
        }
        if let Some(inputs) = node.record("inputs")? {
            for (index, name) in input_names(&kind).iter().enumerate() {
                let Some((ty, _)) = kind.input(index) else {
                    continue;
                };
                if let Some(value) = read_value(&inputs, name, ty, issues)? {
                    graph.set_input(id, index, value);
                }
            }
            skipped(&inputs, &format!("the inputs of node {}", id.0), issues);
        }
        let settings = match node.record("settings")? {
            Some(settings) => {
                let initial = graph
                    .node(id)
                    .map(|made| made.settings.clone())
                    .unwrap_or_default();
                Some(read_settings(&settings, &initial, issues)?)
            }
            None => None,
        };
        if let Some(made) = graph.node_mut(id) {
            made.position = position;
            made.is_hiding_unused = is_hiding_unused;
            made.is_showing_preview = is_showing_preview;
            if let Some(settings) = settings {
                made.settings = settings;
            }
        }
        // A kind this version does not let be muted plays as it is.
        if node.bool("muted")? == Some(true) && graph.set_muted(id, true).is_none() {
            issues.push(Issue::SkippedField {
                at: format!("node {}", id.0),
                field: "muted".to_owned(),
            });
        }
        skipped(node, &format!("node {}", id.0), issues);
    }
    let mut pending = Vec::new();
    for link in record.list("links")? {
        let field = |value: Option<u64>| value.unwrap_or(0);
        pending.push(PendingLink {
            id: LinkId(field(link.uint("id")?)),
            from: NodeId(field(link.uint("from")?)),
            output: link.text("output")?.unwrap_or_default().to_owned(),
            to: NodeId(field(link.uint("to")?)),
            input: link.text("input")?.unwrap_or_default().to_owned(),
            order: field(link.uint("order")?),
        });
        skipped(&link, "link", issues);
    }
    // In each input's order, so that every link lands where it was.
    pending.sort_by_key(|link| (link.to, link.input.clone(), link.order, link.id));
    for link in pending {
        let from = graph.node(link.from).and_then(|node| {
            output_names(node.kind())
                .iter()
                .position(|name| *name == link.output)
        });
        let to = graph.node(link.to).and_then(|node| {
            input_names(node.kind())
                .iter()
                .position(|name| *name == link.input)
        });
        let placed = match (from, to) {
            (Some(from), Some(to)) => graph.insert_link(
                Link {
                    id: link.id,
                    from: SocketRef::new(link.from, from),
                    to: SocketRef::new(link.to, to),
                },
                usize::try_from(link.order).unwrap_or(usize::MAX),
            ),
            _ => false,
        };
        if !placed {
            issues.push(Issue::DroppedLink(link.id.0));
        }
    }
    // References to what is no object of the graph refer to nothing, and so does every one
    // inside a node group, whose graph holds none (ADR 0042).
    let held: Vec<(SocketRef, NodeId)> = graph
        .nodes()
        .flat_map(|node| {
            (0..node.kind().input_count()).filter_map(move |index| match node.input(index) {
                Some(Value::Object(Some(object))) => {
                    Some((SocketRef::new(node.id(), index), *object))
                }
                _ => None,
            })
        })
        .collect();
    for (input, object) in held {
        if depth > 0 || graph.reference(input).is_none() {
            graph.set_input(input.node, input.index, Value::Object(None));
            issues.push(Issue::DroppedReference {
                node: input.node.0,
                object: object.0,
            });
        }
    }
    // Merge entries of links that did not come back go with them.
    let merges: Vec<NodeId> = graph
        .nodes()
        .filter(|node| matches!(node.settings, Settings::Merge(_)))
        .map(crate::Node::id)
        .collect();
    for id in merges {
        let kept: Vec<LinkId> = graph.links().map(|link| link.id).collect();
        if let Some(node) = graph.node_mut(id)
            && let Settings::Merge(entries) = &mut node.settings
        {
            entries.retain(|link, _| kept.contains(link));
        }
    }
    skipped(record, "graph", issues);
    Ok(())
}

/// The graph a `GRPH` section's record describes, its records of older formats brought to this
/// one by `migrations`.
pub(super) fn read_graph(
    record: &Record<'_>,
    migrations: &[Migration],
    issues: &mut Vec<Issue>,
) -> Result<Graph, FileError> {
    let format = record.uint("format")?.unwrap_or(GRAPH_FORMAT);
    if format > GRAPH_FORMAT {
        issues.push(Issue::NewerGraph(format));
    }
    let mut graph = Graph::new();
    let scope = Scope {
        groups: BTreeMap::new(),
        enclosing: None,
        parent: None,
    };
    if let Some(content) = record.record("graph")? {
        let reading = Reading { format, migrations };
        read_graph_into(&mut graph, &content, &scope, reading, 0, issues)?;
    }
    if crate::eval::scopes::reach(&graph, MAX_REACH) >= MAX_REACH {
        return Err(FileError::Damaged(
            "node groups using one another too many times over".to_owned(),
        ));
    }
    graph.reserve(record.uint("next")?.unwrap_or(0));
    skipped(record, "GRPH", issues);
    Ok(graph)
}

/// The `GRPH` section's record: the format, the next id and the graph.
pub(super) fn write_graph_section(graph: &Graph) -> RecordWriter {
    let mut writer = RecordWriter::new();
    writer.uint("format", GRAPH_FORMAT);
    writer.uint("next", graph.last_id());
    writer.record("graph", write_graph(graph));
    writer
}

const COLOR_TAGS: [(ColorTag, &str); 9] = [
    (ColorTag::None, "none"),
    (ColorTag::Red, "red"),
    (ColorTag::Orange, "orange"),
    (ColorTag::Yellow, "yellow"),
    (ColorTag::Green, "green"),
    (ColorTag::Blue, "blue"),
    (ColorTag::Violet, "violet"),
    (ColorTag::Pink, "pink"),
    (ColorTag::Brown, "brown"),
];

/// The `COLL` section's record: every collection.
pub(super) fn write_collections(collections: &Collections) -> RecordWriter {
    let mut writer = RecordWriter::new();
    writer.list(
        "collections",
        collections.iter().map(|collection| {
            let mut record = RecordWriter::new();
            record.uint("id", collection.id.0);
            record.text("name", &collection.name);
            record.text("color", super::names::id_in(&COLOR_TAGS, collection.color));
            record.bool("visible", collection.visible);
            record.bool("selectable", collection.selectable);
            if let Some(parent) = collection.parent {
                record.uint("parent", parent.0);
            }
            let members: Vec<u64> = collection.members.iter().map(|node| node.0).collect();
            record.uints("members", &members);
            record
        }),
    );
    writer
}

/// The collections a `COLL` record holds, their members among `graph`'s nodes.
pub(super) fn read_collections(
    record: &Record<'_>,
    graph: &mut Graph,
    issues: &mut Vec<Issue>,
) -> Result<Collections, FileError> {
    let mut collections = Collections::default();
    for item in record.list("collections")? {
        let id = CollectionId(item.uint("id")?.unwrap_or(0));
        let mut collection = Collection::new(id, item.text("name")?.unwrap_or_default());
        collection.color = item
            .text("color")?
            .and_then(|id| super::names::of_id(&COLOR_TAGS, id))
            .unwrap_or_default();
        collection.visible = item.bool("visible")?.unwrap_or(true);
        collection.selectable = item.bool("selectable")?.unwrap_or(true);
        collection.parent = item.uint("parent")?.map(CollectionId);
        for member in item.uints("members")?.unwrap_or_default() {
            if graph.node(NodeId(member)).is_some() {
                collection.members.insert(NodeId(member));
            } else {
                issues.push(Issue::DroppedMember {
                    collection: id.0,
                    node: member,
                });
            }
        }
        skipped(&item, "collection", issues);
        graph.reserve(id.0);
        if collections.insert(collection).is_some() {
            return Err(FileError::Damaged(format!(
                "the collection id {} twice",
                id.0
            )));
        }
    }
    // A parent that is not there leaves its children at the top.
    let ids: Vec<CollectionId> = collections.iter().map(|collection| collection.id).collect();
    for id in &ids {
        if let Some(collection) = collections.get_mut(*id)
            && collection
                .parent
                .is_some_and(|parent| !ids.contains(&parent))
        {
            collection.parent = None;
        }
    }
    skipped(record, "COLL", issues);
    Ok(collections)
}
