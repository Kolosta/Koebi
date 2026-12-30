//! Round trips, damage and files from newer versions, against the file's parts.

use std::sync::Arc;

use koebi_core::LinearRgba;
use koebi_geom::{Point, Rect, Vector};

use super::*;
use crate::graph::{Graph, GroupSocket, Interface, KindRef};
use crate::instanced::{InstancedElement, InstancedSettings, InstancedShape, StampMode};
use crate::kinds::{fill, merge, object_info, path_object, stroke};
use crate::marks::{MarkObject, MarkShape, StrokeMark, StrokeRepeat, StrokeSettings};
use crate::ops::{self, Shape};
use crate::value::{BlendMode, Quantity, SocketType, Value};
use crate::{Collections, Swatches};
use crate::{ColorTag, Edit, Settings, SocketRef};

fn set(doc: &mut Document, node: NodeId, index: usize, value: Value) {
    doc.apply(Edit::SetInput { node, index, value })
        .expect("a value of its type");
}

/// A document using every part of the format: shapes, strokes with marks, instanced and
/// pattern fills, a group of objects, blended entries, collections, swatches a fill follows,
/// and a node group with its own graph.
pub(super) fn rich() -> Document {
    let (mut doc, page) = ops::new_document().expect("a document");
    let stack = page.stack;
    let square = ops::add_shape(&mut doc, stack, Shape::Rectangle(Vector::new(40.0, 20.0)))
        .expect("a shape");
    let circle =
        ops::add_shape(&mut doc, stack, Shape::Ellipse(Vector::new(8.0, 5.0))).expect("a shape");
    let triangle = ops::add_shape(&mut doc, stack, Shape::Triangle(6.0)).expect("a shape");
    set(
        &mut doc,
        square,
        path_object::LOCATION.index(),
        Value::Vector(Vector::new(32.0, 24.5)),
    );
    set(
        &mut doc,
        circle,
        path_object::ROTATION.index(),
        Value::Float(0.1 + 0.2),
    );
    let paint = {
        let link = doc
            .graph()
            .links_into(SocketRef::new(square, path_object::PAINTS.index()))[0];
        doc.graph().link_of(link).expect("a link").from.node
    };
    set(
        &mut doc,
        paint,
        fill::COLOR.index(),
        Value::Color(LinearRgba::new(0.25, 0.5, 0.75, 0.875)),
    );
    let stroked = ops::add_stroke(&mut doc, square).expect("a stroke");
    set(&mut doc, stroked, stroke::WIDTH.index(), Value::Float(2.5));
    // An Object Info referring to the circle (ADR 0042).
    let info = doc.add_node(object_info::KIND).expect("an Object Info");
    set(
        &mut doc,
        info,
        object_info::OBJECT.index(),
        Value::Object(Some(circle)),
    );
    // The stroke's color is the fill's, passed through (#384).
    let passed = fill::KIND
        .pass_through_of(fill::COLOR.index())
        .expect("a pass-through color");
    doc.link(
        SocketRef::new(paint, passed),
        SocketRef::new(stroked, stroke::COLOR.index()),
    )
    .expect("linked");
    doc.apply(Edit::SetSettings {
        node: stroked,
        settings: Box::new(Settings::Stroke(Arc::new(StrokeSettings {
            repeats: vec![StrokeRepeat::default()],
            marks: vec![StrokeMark {
                at: 0.25,
                objects: vec![MarkObject {
                    shape: MarkShape::Diamond,
                    ..MarkObject::default()
                }],
                ..StrokeMark::default()
            }],
            ..StrokeSettings::default()
        }))),
    })
    .expect("settings");
    let instanced = ops::add_instanced_fill(&mut doc, circle).expect("a fill");
    doc.apply(Edit::SetSettings {
        node: instanced,
        settings: Box::new(Settings::Instanced(Arc::new(InstancedSettings {
            elements: vec![InstancedElement {
                shape: InstancedShape::Diamond,
                mode: StampMode::Blend,
                ..InstancedElement::default()
            }],
            lines: Vec::new(),
        }))),
    })
    .expect("settings");
    ops::add_pattern_fill(&mut doc, triangle, circle).expect("a pattern");
    ops::set_blend(&mut doc, circle, BlendMode::Multiply).expect("a blend");
    ops::set_entry_opacity(&mut doc, circle, 0.5).expect("an opacity");
    let group = ops::group(&mut doc, &[circle, triangle]).expect("a group");
    let parts = ops::add_collection(&mut doc, "Parts", None).expect("a collection");
    let inner = ops::add_collection(&mut doc, "Inner", Some(parts)).expect("a collection");
    ops::set_collection_color(&mut doc, inner, ColorTag::Violet).expect("a color");
    ops::link_to_collection(&mut doc, parts, square).expect("linked");
    ops::link_to_collection(&mut doc, inner, group).expect("linked");
    // Two swatches, the square's fill following the second.
    let teal = LinearRgba::new(0.0, 0.4, 0.5, 1.0);
    ops::add_swatch(&mut doc, "Ink", LinearRgba::new(0.1, 0.1, 0.1, 1.0)).expect("a swatch");
    let swatch = ops::add_swatch(&mut doc, "Teal", teal).expect("a swatch");
    let square_fill = doc
        .graph()
        .links_into(SocketRef::new(square, path_object::PAINTS.index()))[0];
    let square_fill = doc.graph().link_of(square_fill).expect("a link").from.node;
    ops::follow_swatch(&mut doc, square_fill, fill::COLOR.index(), swatch).expect("followed");
    // A node group, used once, with a node of its own linked inside.
    let (graph, collections, swatches, _) = doc.content();
    let (mut graph, collections, swatches) = (graph.clone(), collections.clone(), swatches.clone());
    let interface = Interface {
        inputs: vec![GroupSocket {
            name: "Size".into(),
            ty: SocketType::Float,
            quantity: Quantity::Length,
        }],
        outputs: vec![GroupSocket {
            name: "Layer".into(),
            ty: SocketType::Layer,
            quantity: Quantity::Scalar,
        }],
    };
    let id = graph.add_group("Badge", interface);
    let inside = graph.group_mut(id).expect("the group");
    let merged = inside.graph.add_kind(merge::KIND);
    let output = inside
        .graph
        .nodes()
        .find(|node| matches!(node.kind(), KindRef::GroupOutput(_)))
        .map(crate::Node::id)
        .expect("the group's output");
    inside
        .graph
        .link(SocketRef::new(merged, 0), SocketRef::new(output, 0))
        .expect("a link");
    let user = graph.use_group(id).expect("a use");
    graph.set_input(user, 0, Value::Float(12.0));
    // Set up apart from a new document's, so that reading it back shows.
    let setup = Setup {
        units: UnitSystem::Typographic,
        color_mode: ColorMode::Cmyk,
        print_technique: PrintTechnique::Spot,
    };
    Document::restored(graph, collections, swatches, setup)
}

pub(super) fn file_of(document: Document) -> DocumentFile {
    DocumentFile {
        document,
        meta: Meta {
            application: "0.1.0".into(),
            created: 1_764_000_000,
            modified: 1_765_000_000,
            name: "Rich".into(),
            module: "koebi.design".into(),
        },
        zone: PreviewZone::Rect(Rect::new(Point::new(-1.0, 2.0), Point::new(30.0, 40.0))),
        preview: Some(vec![0x89, b'P', b'N', b'G', 1, 2, 3]),
        kept: Vec::new(),
    }
}

/// Links find their outputs by name: a kind's are unique, its pass-through ones included.
#[test]
fn every_kind_names_its_outputs_apart() {
    for kind in crate::kinds::ALL {
        let names = content::output_names(&KindRef::Static(kind));
        assert_eq!(names.len(), kind.output_count(), "{}", kind.id);
        let mut unique = names.clone();
        unique.sort();
        unique.dedup();
        assert_eq!(unique.len(), names.len(), "{}: {names:?}", kind.id);
    }
}

#[test]
fn a_document_round_trips_byte_for_byte() {
    let file = file_of(rich());
    let bytes = write(&file);
    let (back, issues) = read(&bytes).expect("a document");
    assert_eq!(issues, [], "{issues:?}");
    assert_eq!(back.document.content(), file.document.content());
    assert_eq!(back.meta, file.meta);
    assert_eq!(back.zone, file.zone);
    assert_eq!(back.preview, file.preview);
    assert_eq!(write(&back), bytes);
    // Nothing to undo in a document just opened, nothing changed, and ids never reused.
    let mut opened = back.document;
    assert!(!opened.is_changed());
    assert!(!opened.undo());
    let last = file.document.content().0.last_id();
    assert!(opened.new_collection_id().0 > last);
    // The same document evaluates to the same programs.
    let programs = |document: &Document| {
        crate::eval::Evaluator::new()
            .programs(document)
            .iter()
            .map(|program| (program.size(), program.steps().len()))
            .collect::<Vec<_>>()
    };
    assert_eq!(programs(&opened), programs(&file.document));
    assert_eq!(read_preview(&bytes).unwrap(), file.preview.as_deref());
}

/// The end of the last section's data in `bytes`: what follows is padding.
fn data_end(bytes: &[u8]) -> usize {
    let mut issues = Vec::new();
    let sections = container::read(bytes, &mut issues).unwrap();
    sections
        .iter()
        .map(|section| section.data.as_ptr() as usize + section.data.len())
        .max()
        .unwrap()
        - bytes.as_ptr() as usize
}

#[test]
fn truncated_files_are_refused_and_never_crash() {
    let bytes = write(&file_of(rich()));
    let end = data_end(&bytes);
    for cut in 0..bytes.len() {
        let result = read(&bytes[..cut]);
        if cut < end {
            assert!(
                result.is_err(),
                "a file cut at {cut} of {} opened",
                bytes.len()
            );
        }
    }
}

#[test]
fn damaged_files_are_refused_or_partly_read_and_never_crash() {
    let bytes = write(&file_of(rich()));
    let mut refused = 0;
    for at in 0..bytes.len() {
        for flip in [0x01, 0x80] {
            let mut damaged = bytes.clone();
            damaged[at] ^= flip;
            match read(&damaged) {
                Err(_) => refused += 1,
                // Bytes no checksum covers (flags, reserved words, padding), or an optional
                // section left out with a report, and what it held missing (the swatches of
                // Swatch nodes).
                Ok((_, issues)) => assert!(
                    issues.iter().all(|issue| matches!(
                        issue,
                        Issue::DamagedSection(_) | Issue::MissingSwatch(_)
                    )),
                    "{issues:?}"
                ),
            }
        }
    }
    assert!(refused > bytes.len());
}

/// The file `bytes`, its `GRPH` record changed by `change`.
fn with_graph(bytes: &[u8], change: impl Fn(&Record<'_>) -> RecordWriter) -> Vec<u8> {
    with_section(bytes, GRPH, change)
}

/// The file `bytes`, the record of its section `tag` changed by `change`.
fn with_section(
    bytes: &[u8],
    tag: [u8; 4],
    change: impl Fn(&Record<'_>) -> RecordWriter,
) -> Vec<u8> {
    let mut issues = Vec::new();
    let sections = container::read(bytes, &mut issues).unwrap();
    let changed = sections
        .iter()
        .find(|section| section.tag == tag)
        .map(|section| change(&Record::parse(section.data).unwrap()).finish())
        .unwrap();
    let rebuilt: Vec<RawSection<'_>> = sections
        .iter()
        .map(|section| {
            if section.tag == tag {
                RawSection {
                    data: &changed,
                    ..*section
                }
            } else {
                *section
            }
        })
        .collect();
    container::write(&rebuilt)
}

/// A copy of `record`, each field through `field`, which writes it, changes it or drops it.
fn copy(record: &Record<'_>, field: &dyn Fn(&mut RecordWriter, record::Field<'_>)) -> RecordWriter {
    let mut writer = RecordWriter::new();
    for each in record.fields() {
        field(&mut writer, each);
    }
    writer
}

fn keep(writer: &mut RecordWriter, field: record::Field<'_>) {
    writer.raw(field.name, field.tag, field.payload);
}

/// The records of the list field `field`.
fn items<'a>(field: record::Field<'a>, bytes: &'a mut Vec<u8>) -> Vec<Record<'a>> {
    let mut writer = RecordWriter::new();
    writer.raw("items", field.tag, field.payload);
    *bytes = writer.finish();
    Record::parse(bytes).unwrap().list("items").unwrap()
}

/// The GRPH record with each record of its graph's list `list` changed by `change`.
fn each_of(
    record: &Record<'_>,
    list: &'static str,
    change: &dyn Fn(usize, &Record<'_>) -> RecordWriter,
) -> RecordWriter {
    copy(record, &|writer, field| {
        if field.name != "graph" {
            return keep(writer, field);
        }
        let graph = Record::parse(field.payload).unwrap();
        let changed = copy(&graph, &|writer, field| {
            if field.name != list {
                return keep(writer, field);
            }
            let mut bytes = Vec::new();
            let records = items(field, &mut bytes);
            writer.list(
                list,
                records
                    .iter()
                    .enumerate()
                    .map(|(index, item)| change(index, item)),
            );
        });
        writer.record("graph", changed);
    })
}

#[test]
fn fields_of_newer_versions_are_skipped_and_reported() {
    let bytes = write(&file_of(rich()));
    let newer = with_graph(&bytes, |record| {
        each_of(record, "nodes", &|_, node| {
            let mut writer = copy(node, &keep);
            writer.text("sparkle", "from a newer version");
            writer
        })
    });
    let (file, issues) = read(&newer).expect("a document");
    assert_eq!(file.document.content(), rich().content());
    assert_ne!(issues, []);
    assert!(issues.iter().all(|issue| matches!(
        issue,
        Issue::SkippedField { field, .. } if field == "sparkle"
    )));
}

/// `bytes` with the Object Info's `Object` input given to `node` kinds' records as `value`.
fn with_reference(bytes: &[u8], kind: &'static str, value: u64) -> Vec<u8> {
    with_graph(bytes, |record| {
        each_of(record, "nodes", &|_, node| {
            if node.text("kind").unwrap() != Some(kind) {
                return copy(node, &keep);
            }
            let mut writer = copy(node, &|writer, field| {
                if field.name != "inputs" {
                    keep(writer, field);
                }
            });
            let mut changed = match node.record("inputs").unwrap() {
                Some(inputs) => copy(&inputs, &|writer, field| {
                    if field.name != "Object" {
                        keep(writer, field);
                    }
                }),
                None => RecordWriter::new(),
            };
            changed.uint("Object", value);
            writer.record("inputs", changed);
            writer
        })
    })
}

#[test]
fn references_read_back_and_one_to_what_is_no_object_refers_to_nothing() {
    let rich = rich();
    let info = (rich.graph().nodes())
        .find(|node| node.kind().id() == object_info::KIND.id)
        .map(crate::Node::id)
        .expect("an Object Info");
    let input = SocketRef::new(info, object_info::OBJECT.index());
    let referred = rich.graph().reference(input).expect("a reference");
    let bytes = write(&file_of(rich));
    let (file, issues) = read(&bytes).expect("a document");
    assert_eq!(issues, []);
    assert_eq!(file.document.graph().reference(input), Some(referred));
    // To a node that is gone, or that is no object: emptied, and reported.
    for missing in [999_999, info.0] {
        let damaged = with_reference(&bytes, object_info::KIND.id, missing);
        let (file, issues) = read(&damaged).expect("a document");
        assert_eq!(
            issues,
            [Issue::DroppedReference {
                node: info.0,
                object: missing,
            }]
        );
        let node = file.document.graph().node(info).expect("the node");
        assert_eq!(node.input(input.index), Some(&Value::Object(None)));
    }
}

#[test]
fn a_use_holding_a_reference_reads_back_and_one_inside_a_group_refers_to_nothing() {
    let (mut doc, page) = ops::new_document().expect("a document");
    let square = Shape::Rectangle(Vector::new(4.0, 4.0));
    let object = ops::add_shape(&mut doc, page.stack, square).expect("a square");
    let socket = |name: &str, ty| GroupSocket {
        name: name.into(),
        ty,
        quantity: Quantity::Scalar,
    };
    let interface = Interface {
        inputs: vec![socket("Object", SocketType::Object)],
        outputs: vec![socket("Transform", SocketType::Transform)],
    };
    let group = doc.add_group("Where", interface).expect("a group");
    let user = doc.use_group(group).expect("a use");
    ops::refer(&mut doc, &[], user, 0, Some(object)).expect("referred");
    // Inside, an object and a node referring to it, as a file may hold them: put back, the
    // object is not checked.
    let object_inside = (doc.graph_mut()).new_node(KindRef::Static(path_object::KIND), "Inside");
    let inner = object_inside.id();
    let restored = Edit::RestoreNode {
        node: Box::new(object_inside),
        links: Vec::new(),
        references: Vec::new(),
    };
    doc.apply(Edit::within(&[group], restored))
        .expect("an object inside");
    let info = doc
        .add_node_in(&[group], KindRef::Static(object_info::KIND))
        .expect("an Object Info inside");
    let held = Edit::SetInput {
        node: info,
        index: object_info::OBJECT.index(),
        value: Value::Object(Some(inner)),
    };
    doc.apply(Edit::within(&[group], held)).expect("held");
    let (file, issues) = read(&write(&file_of(doc))).expect("a document");
    assert_eq!(
        issues,
        [Issue::DroppedReference {
            node: info.0,
            object: inner.0,
        }]
    );
    let graph = file.document.graph();
    assert_eq!(graph.reference(SocketRef::new(user, 0)), Some(object));
    let inside = &graph.group(group).expect("the group").graph;
    let node = inside.node(info).expect("the node");
    assert_eq!(
        node.input(object_info::OBJECT.index()),
        Some(&Value::Object(None))
    );
}

#[test]
fn a_reference_on_a_kind_without_the_input_is_skipped_and_reported() {
    // As a version before object inputs reads a Path Data's: a field of no input it knows.
    let bytes = write(&file_of(rich()));
    let older = with_reference(&bytes, fill::KIND.id, 1);
    let (file, issues) = read(&older).expect("a document");
    assert_eq!(file.document.content(), rich().content());
    assert_ne!(issues, []);
    assert!(issues.iter().all(|issue| matches!(
        issue,
        Issue::SkippedField { field, .. } if field == "Object"
    )));
}

#[test]
fn muted_kinds_that_cannot_be_muted_play_as_they_are_and_are_reported() {
    let bytes = write(&file_of(rich()));
    // Every node muted: fills and strokes are, objects, pages and stacks are not.
    let muted = with_graph(&bytes, |record| {
        each_of(record, "nodes", &|_, node| {
            let mut writer = copy(node, &|writer, field| {
                if field.name != "muted" {
                    keep(writer, field);
                }
            });
            writer.bool("muted", true);
            writer
        })
    });
    let (file, issues) = read(&muted).expect("a document");
    let (graph, ..) = file.document.content();
    let mut paints = 0;
    for node in graph.nodes() {
        let kind = node.kind();
        assert_eq!(node.is_muted(), kind.can_mute(), "{}", kind.id());
        let reported = issues.contains(&Issue::SkippedField {
            at: format!("node {}", node.id().0),
            field: "muted".into(),
        });
        assert_eq!(reported, !kind.can_mute(), "{}", kind.id());
        paints += usize::from(kind.id() == fill::KIND.id || kind.id() == stroke::KIND.id);
    }
    assert_ne!(paints, 0);
    assert!(graph.nodes().any(|node| !node.kind().can_mute()));
}

#[test]
fn fields_missing_from_older_versions_take_their_defaults() {
    let bytes = write(&file_of(rich()));
    // Without any input value or setting: every node at its kind's initial values.
    let older = with_graph(&bytes, |record| {
        each_of(record, "nodes", &|_, node| {
            copy(node, &|writer, field| {
                if field.name != "inputs" && field.name != "settings" {
                    keep(writer, field);
                }
            })
        })
    });
    let (file, issues) = read(&older).expect("a document");
    assert_eq!(issues, [], "{issues:?}");
    let rich = rich();
    let ids: Vec<NodeId> = rich.content().0.nodes().map(crate::Node::id).collect();
    let (graph, ..) = file.document.content();
    assert_eq!(graph.nodes().count(), ids.len());
    for node in graph.nodes() {
        assert!(ids.contains(&node.id()));
        if let KindRef::Static(kind) = node.kind() {
            for (index, input) in kind.inputs.iter().enumerate() {
                assert_eq!(node.input(index), Some(&input.initial.value()));
            }
        }
    }
}

#[test]
fn nodes_of_unknown_kinds_are_kept_with_their_links_and_written_back() {
    let bytes = write(&file_of(rich()));
    // Every fill becomes a kind from the future, with a field of its own.
    let future = with_graph(&bytes, |record| {
        each_of(record, "nodes", &|_, node| {
            let fill = node.text("kind").unwrap() == Some(fill::KIND.id);
            let mut writer = copy(node, &|writer, field| {
                if fill && field.name == "kind" {
                    writer.text("kind", "koebi.future.glow");
                } else {
                    keep(writer, field);
                }
            });
            if fill {
                writer.floats("glow", &[1.0, 2.0]);
            }
            writer
        })
    });
    let (file, issues) = read(&future).expect("a document");
    assert!(issues.contains(&Issue::UnknownKind("koebi.future.glow".into())));
    let (graph, ..) = file.document.content();
    let opaque: Vec<_> = graph
        .nodes()
        .filter(|node| node.kind().id() == "koebi.future.glow")
        .collect();
    assert_ne!(opaque.len(), 0);
    for node in &opaque {
        assert!(graph.links_of(node.id()).next().is_some());
    }
    // Written back, byte for byte.
    assert_eq!(write(&file), future);
}

#[test]
fn sections_of_newer_versions_are_kept_or_refuse_the_file() {
    let mut file = file_of(rich());
    file.kept.push(Section {
        tag: *b"FUTR",
        required: false,
        data: b"something new".to_vec(),
    });
    let bytes = write(&file);
    let (back, issues) = read(&bytes).expect("a document");
    assert_eq!(issues, []);
    assert_eq!(back.kept, file.kept);
    assert_eq!(write(&back), bytes);
    file.kept[0].required = true;
    assert_eq!(
        read(&write(&file)).map(|_| ()),
        Err(FileError::NewerSection("FUTR".into()))
    );
}

#[test]
fn links_whose_ends_are_gone_are_dropped_and_reported() {
    let bytes = write(&file_of(rich()));
    let broken = with_graph(&bytes, |record| {
        each_of(record, "links", &|index, link| {
            copy(link, &|writer, field| {
                if index == 0 && field.name == "input" {
                    writer.text("input", "No such input");
                } else {
                    keep(writer, field);
                }
            })
        })
    });
    let (file, issues) = read(&broken).expect("a document");
    let dropped = issues
        .iter()
        .filter(|issue| matches!(issue, Issue::DroppedLink(_)))
        .count();
    assert_eq!(dropped, 1, "{issues:?}");
    let links = file.document.content().0.links().count();
    assert_eq!(links + 1, rich().content().0.links().count());
}

#[test]
fn ids_given_twice_refuse_the_file() {
    let bytes = write(&file_of(rich()));
    let twice = with_graph(&bytes, |record| {
        each_of(record, "nodes", &|_, node| {
            copy(node, &|writer, field| {
                if field.name == "id" {
                    writer.uint("id", 1);
                } else {
                    keep(writer, field);
                }
            })
        })
    });
    assert!(matches!(read(&twice), Err(FileError::Damaged(_))));
}

/// `record` with its inputs' field `from` named `to`.
fn input_renamed(record: &Record<'_>, from: &str, to: &str) -> RecordWriter {
    copy(record, &|writer, field| {
        if field.name != "inputs" {
            return keep(writer, field);
        }
        let inputs = Record::parse(field.payload).unwrap();
        writer.record(
            "inputs",
            copy(&inputs, &|writer, field| {
                let name = if field.name == from { to } else { field.name };
                writer.raw(name, field.tag, field.payload);
            }),
        );
    })
}

#[test]
fn records_of_older_formats_are_migrated_by_kind() {
    // A format 0 where a fill's color was called "Colour".
    fn colour_to_color(record: &Record<'_>) -> RecordWriter {
        input_renamed(record, "Colour", "Color")
    }
    const MIGRATIONS: &[content::Migration] = &[content::Migration {
        from: 0,
        kind: "koebi.paint.fill",
        apply: colour_to_color,
    }];
    assert_eq!(fill::KIND.id, "koebi.paint.fill");
    let bytes = write(&file_of(rich()));
    let old = with_graph(&bytes, |record| {
        let renamed = each_of(record, "nodes", &|_, node| {
            if node.text("kind").unwrap() == Some(fill::KIND.id) {
                input_renamed(node, "Color", "Colour")
            } else {
                copy(node, &keep)
            }
        })
        .finish();
        copy(&Record::parse(&renamed).unwrap(), &|writer, field| {
            if field.name == "format" {
                writer.uint("format", 0);
            } else {
                keep(writer, field);
            }
        })
    });
    // Without the migration, the old field is skipped; with it, the color comes back.
    let (_, issues) = read(&old).expect("a document");
    assert!(issues.iter().any(|issue| matches!(
        issue,
        Issue::SkippedField { field, .. } if field == "Colour"
    )));
    let (migrated, issues) = read_with(&old, MIGRATIONS).expect("a document");
    assert_eq!(issues, [], "{issues:?}");
    // Its nodes hid their unused sockets then, none showing them (ADR 0040).
    let hidden = shown::hiding_unused(&rich());
    assert_eq!(migrated.document.content(), hidden.content());
}

#[test]
fn a_new_document_writes_a_small_file() {
    let (document, _) = ops::new_document().unwrap();
    let bytes = write(&DocumentFile {
        document,
        ..DocumentFile::default()
    });
    assert!(bytes.len() < 4096, "{} bytes", bytes.len());
    let (file, issues) = read(&bytes).unwrap();
    assert_eq!(issues, []);
    assert_eq!(file.zone, PreviewZone::FirstPage);
    assert_eq!(file.preview, None);
    assert_eq!(file.document.setup(), Setup::default());
}

mod meta;
mod moving;
mod placement;
mod shown;

/// Groups each using the next one twice ask for two to the power of their depth scopes of
/// work: a file holding too many of them is refused, as a hostile one (ADR 0036).
#[test]
fn groups_using_one_another_too_many_times_over_are_refused() {
    let file = |depth: usize| {
        let mut graph = Graph::new();
        let layer = |name: &str| GroupSocket {
            name: name.into(),
            ty: SocketType::Layer,
            quantity: Quantity::Scalar,
        };
        let interface = || Interface {
            inputs: Vec::new(),
            outputs: vec![layer("Layer")],
        };
        let mut inner = graph.add_group("Leaf", interface());
        for _ in 0..depth {
            let outer = graph.add_group("Twice", interface());
            let used = Arc::clone(&graph.group(inner).expect("the group").interface);
            let inside = &mut graph.group_mut(outer).expect("the group").graph;
            for _ in 0..2 {
                let kind = KindRef::Group {
                    group: inner,
                    interface: Arc::clone(&used),
                };
                inside.add(kind, "Used");
            }
            inner = outer;
        }
        graph.use_group(inner).expect("a use");
        let document = Document::restored(
            graph,
            Collections::default(),
            Swatches::default(),
            Setup::default(),
        );
        write(&file_of(document))
    };
    assert!(read(&file(8)).is_ok());
    let hostile = read(&file(24));
    assert!(
        matches!(hostile, Err(FileError::Damaged(_))),
        "{:?}",
        hostile.map(|_| ())
    );
}
