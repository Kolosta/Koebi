//! Values, paths and node settings as keyed records. Reading starts from each structure's
//! default and takes the fields the file holds: a field missing from an older file keeps its
//! default, a field from a newer one is reported as skipped.

use core::num::NonZeroU32;

use koebi_core::LinearRgba;
use koebi_geom::{
    Affine, Anchor, Cap, DashAnchor, DashCenter, DashFit, Dashes, HandleKind, Junction, NurbsKnots,
    Path, Point, Spline, Subpath, Vector,
};

use super::names::{id_in, of_id, variant_id, variant_index};
use super::record::{Record, RecordWriter};
use super::{FileError, Issue};
use crate::graph::NodeId;
use crate::instanced::{
    InstancedElement, InstancedSettings, InstancedShape, LineSet, LineSpacing, StampMode,
};
use crate::marks::{
    Distribute, GapCap, MarkBend, MarkObject, MarkPhase, MarkShape, MarkSide, RepeatPhase,
    StrokeMark, StrokeRepeat, StrokeSettings, TrimMeasure,
};
use crate::value::{BlendMode, Geometry, SocketEnum, SocketType, Text, Value};

/// Reports the fields of `record` left unread, found at `at`.
pub(super) fn skipped(record: &Record<'_>, at: &str, issues: &mut Vec<Issue>) {
    for field in record.unread() {
        issues.push(Issue::SkippedField {
            at: at.to_owned(),
            field: field.name.to_owned(),
        });
    }
}

/// Writes `value` as the field `name`; nothing for [`Value::None`].
pub(super) fn write_value(writer: &mut RecordWriter, name: &str, value: &Value) {
    match value {
        Value::Bool(value) => writer.bool(name, *value),
        Value::Int(value) => writer.int(name, *value),
        Value::Float(value) => writer.float(name, *value),
        Value::Vector(value) => writer.floats(name, &[value.x, value.y]),
        Value::Color(color) => writer.floats(name, &color_values(*color)),
        Value::Transform(affine) => writer.floats(name, &affine.coefficients),
        Value::Geometry(Geometry(path)) => writer.record(name, write_path(path)),
        Value::Text(Text(text)) => writer.text(name, text),
        Value::Enum(kind, index) => {
            if let Some(id) = variant_id(*kind, *index) {
                writer.text(name, id);
            }
        }
        Value::Object(Some(object)) => writer.uint(name, object.0),
        Value::Object(None) | Value::None => {}
    }
}

/// The value of type `ty` the field `name` holds, if it holds one.
pub(super) fn read_value(
    record: &Record<'_>,
    name: &str,
    ty: SocketType,
    issues: &mut Vec<Issue>,
) -> Result<Option<Value>, FileError> {
    Ok(match ty {
        SocketType::Bool => record.bool(name)?.map(Value::Bool),
        SocketType::Int => record.int(name)?.map(Value::Int),
        SocketType::Float => record.float(name)?.map(Value::Float),
        SocketType::Vector => record
            .floats_n::<2>(name)?
            .map(|[x, y]| Value::Vector(Vector::new(x, y))),
        SocketType::Color => record
            .floats_n::<4>(name)?
            .map(|values| Value::Color(color_of(values))),
        SocketType::Transform => record
            .floats_n::<6>(name)?
            .map(|coefficients| Value::Transform(Affine::new(coefficients))),
        SocketType::Geometry => match record.record(name)? {
            Some(path) => Some(Value::Geometry(Geometry(std::sync::Arc::new(read_path(
                &path, name, issues,
            )?)))),
            None => None,
        },
        SocketType::Text => record
            .text(name)?
            .map(|text| Value::Text(Text(std::sync::Arc::from(text)))),
        SocketType::Enum(kind) => match record.text(name)? {
            Some(id) => {
                let index = variant_index(kind, id);
                if index.is_none() {
                    issues.push(Issue::UnknownVariant {
                        at: name.to_owned(),
                        id: id.to_owned(),
                    });
                }
                index.map(|index| Value::Enum(kind, index))
            }
            None => None,
        },
        // Checked once every node is read ([`super::content`]).
        SocketType::Object => record
            .uint(name)?
            .map(|object| Value::Object(Some(NodeId(object)))),
        SocketType::Paint | SocketType::Layer | SocketType::Coverage | SocketType::Any => None,
    })
}

/// A color's channels, as numbers of the file: f32 to f64 and back is exact.
pub(super) fn color_values(color: LinearRgba) -> [f64; 4] {
    [
        f64::from(color.r),
        f64::from(color.g),
        f64::from(color.b),
        f64::from(color.a),
    ]
}

#[allow(
    clippy::cast_possible_truncation,
    reason = "the file holds the f32 channels as f64, exactly"
)]
pub(super) fn color_of([r, g, b, a]: [f64; 4]) -> LinearRgba {
    LinearRgba::new(r as f32, g as f32, b as f32, a as f32)
}

/// An id among those of `table`, read from `name`; the default when missing or unknown.
fn choice<T: Copy>(
    record: &Record<'_>,
    name: &str,
    table: &[(T, &'static str)],
    default: T,
    at: &str,
    issues: &mut Vec<Issue>,
) -> Result<T, FileError> {
    Ok(match record.text(name)? {
        Some(id) => of_id(table, id).unwrap_or_else(|| {
            issues.push(Issue::UnknownVariant {
                at: format!("{at}.{name}"),
                id: id.to_owned(),
            });
            default
        }),
        None => default,
    })
}

const HANDLE_KINDS: [(HandleKind, &str); 5] = [
    (HandleKind::Corner, "corner"),
    (HandleKind::Smooth, "smooth"),
    (HandleKind::Symmetric, "symmetric"),
    (HandleKind::Auto, "auto"),
    (HandleKind::Vector, "vector"),
];

/// A path: its subpaths, each with its anchors and spline.
pub(super) fn write_path(path: &Path) -> RecordWriter {
    let mut writer = RecordWriter::new();
    writer.list(
        "subpaths",
        path.subpaths.iter().map(|subpath| {
            let mut record = RecordWriter::new();
            record.bool("closed", subpath.closed);
            let (spline, order, knots) = match subpath.spline {
                Spline::Bezier => ("bezier", 0, NurbsKnots::default()),
                Spline::Poly => ("poly", 0, NurbsKnots::default()),
                Spline::Nurbs { order, knots } => ("nurbs", order, knots),
            };
            record.text("spline", spline);
            if spline == "nurbs" {
                record.uint("order", u64::from(order));
                record.bool("endpoint", knots.endpoint);
                record.bool("bezier", knots.bezier);
            }
            record.list(
                "anchors",
                subpath.anchors.iter().map(|anchor| {
                    let mut record = RecordWriter::new();
                    record.floats("position", &[anchor.position.x, anchor.position.y]);
                    if let Some(handle) = anchor.handle_in {
                        record.floats("in", &[handle.x, handle.y]);
                    }
                    if let Some(handle) = anchor.handle_out {
                        record.floats("out", &[handle.x, handle.y]);
                    }
                    record.text("kind", id_in(&HANDLE_KINDS, anchor.kind));
                    record.float("weight", anchor.weight);
                    if let Some(junction) = anchor.junction {
                        record.uint("junction", u64::from(junction.0.get()));
                    }
                    if anchor.hidden {
                        record.bool("hidden", true);
                    }
                    record
                }),
            );
            record
        }),
    );
    writer
}

pub(super) fn read_path(
    record: &Record<'_>,
    at: &str,
    issues: &mut Vec<Issue>,
) -> Result<Path, FileError> {
    let mut path = Path::default();
    for subpath in record.list("subpaths")? {
        let spline = match subpath.text("spline")? {
            Some("poly") => Spline::Poly,
            Some("nurbs") => Spline::Nurbs {
                order: subpath
                    .uint("order")?
                    .and_then(|order| u8::try_from(order).ok())
                    .filter(|order| (2..=6).contains(order))
                    .unwrap_or(4),
                knots: NurbsKnots {
                    endpoint: subpath.bool("endpoint")?.unwrap_or(false),
                    bezier: subpath.bool("bezier")?.unwrap_or(false),
                },
            },
            _ => Spline::Bezier,
        };
        let mut anchors = Vec::new();
        for anchor in subpath.list("anchors")? {
            let vector = |name: &str| -> Result<Option<Vector>, FileError> {
                Ok(anchor.floats_n::<2>(name)?.map(|[x, y]| Vector::new(x, y)))
            };
            let position = anchor
                .floats_n::<2>("position")?
                .map_or(Point::ORIGIN, |[x, y]| Point::new(x, y));
            let mut made = Anchor::corner(position);
            made.handle_in = vector("in")?;
            made.handle_out = vector("out")?;
            made.kind = choice(
                &anchor,
                "kind",
                &HANDLE_KINDS,
                HandleKind::Corner,
                at,
                issues,
            )?;
            made.weight = anchor.float("weight")?.unwrap_or(1.0);
            let junction = anchor.uint("junction")?;
            made.junction = junction
                .and_then(|id| u32::try_from(id).ok())
                .and_then(NonZeroU32::new)
                .map(Junction);
            if junction.is_some() && made.junction.is_none() {
                issues.push(Issue::SkippedField {
                    at: format!("{at}.anchor"),
                    field: "junction".to_owned(),
                });
            }
            made.hidden = anchor.bool("hidden")?.unwrap_or(false);
            skipped(&anchor, &format!("{at}.anchor"), issues);
            anchors.push(made);
        }
        path.subpaths.push(Subpath {
            anchors,
            closed: subpath.bool("closed")?.unwrap_or(false),
            spline,
        });
        skipped(&subpath, &format!("{at}.subpath"), issues);
    }
    skipped(record, at, issues);
    // A junction's members together, whatever the file says.
    path.settle();
    Ok(path)
}

const DASH_FITS: [(DashFit, &str); 3] = [
    (DashFit::ScaleBoth, "scale-both"),
    (DashFit::AdaptDashes, "adapt-dashes"),
    (DashFit::AdaptGaps, "adapt-gaps"),
];

const DASH_CENTERS: [(DashCenter, &str); 2] =
    [(DashCenter::Dash, "dash"), (DashCenter::Gap, "gap")];

fn write_dashes(dashes: &Dashes) -> RecordWriter {
    let mut writer = RecordWriter::new();
    writer.floats("pattern", &dashes.pattern);
    writer.float("offset", dashes.offset);
    writer.text("fit", id_in(&DASH_FITS, dashes.fit));
    writer.list(
        "anchors",
        dashes.anchors.iter().map(|anchor| {
            let mut record = RecordWriter::new();
            record.uint("contour", anchor.contour as u64);
            record.float("at", anchor.at);
            record.text("center", id_in(&DASH_CENTERS, anchor.center));
            if let Some(size) = anchor.size {
                record.float("size", size);
            }
            record
        }),
    );
    writer
}

fn read_dashes(
    record: &Record<'_>,
    at: &str,
    issues: &mut Vec<Issue>,
) -> Result<Dashes, FileError> {
    let mut dashes = Dashes {
        pattern: record.floats("pattern")?.unwrap_or_default(),
        offset: record.float("offset")?.unwrap_or(0.0),
        fit: choice(record, "fit", &DASH_FITS, DashFit::default(), at, issues)?,
        ..Dashes::default()
    };
    for anchor in record.list("anchors")? {
        dashes.anchors.push(DashAnchor {
            contour: count(anchor.uint("contour")?),
            at: anchor.float("at")?.unwrap_or(0.0),
            center: choice(
                &anchor,
                "center",
                &DASH_CENTERS,
                DashCenter::Dash,
                at,
                issues,
            )?,
            size: anchor.float("size")?,
        });
        skipped(&anchor, &format!("{at}.anchor"), issues);
    }
    skipped(record, at, issues);
    Ok(dashes)
}

/// A count from the file, held to what memory can index.
fn count(value: Option<u64>) -> usize {
    value
        .and_then(|value| usize::try_from(value).ok())
        .unwrap_or(0)
}

fn write_cap(writer: &mut RecordWriter, cap: Cap) {
    match cap {
        Cap::Butt { tilt } => {
            writer.text("cap", "butt");
            writer.float("tilt", tilt);
        }
        Cap::Round => writer.text("cap", "round"),
        Cap::Square => writer.text("cap", "square"),
        Cap::Taper { length } => {
            writer.text("cap", "taper");
            writer.float("taper", length);
        }
    }
}

fn read_cap(record: &Record<'_>) -> Result<Cap, FileError> {
    Ok(match record.text("cap")? {
        Some("round") => Cap::Round,
        Some("square") => Cap::Square,
        Some("taper") => Cap::Taper {
            length: record.float("taper")?.unwrap_or(0.0),
        },
        _ => Cap::Butt {
            tilt: record.float("tilt")?.unwrap_or(0.0),
        },
    })
}

const BLEND_MODES: &[BlendMode] = BlendMode::ALL;

fn write_blend(writer: &mut RecordWriter, name: &str, blend: BlendMode) {
    if let Some(id) = variant_id(BlendMode::KIND, blend.index()) {
        writer.text(name, id);
    }
}

fn read_blend(record: &Record<'_>, name: &str) -> Result<BlendMode, FileError> {
    Ok(record
        .text(name)?
        .and_then(|id| variant_index(BlendMode::KIND, id))
        .and_then(|index| BLEND_MODES.get(usize::try_from(index).ok()?).copied())
        .unwrap_or_default())
}

const STAMP_MODES: [(StampMode, &str); 3] = [
    (StampMode::Fusion, "fusion"),
    (StampMode::Blend, "blend"),
    (StampMode::Subtract, "subtract"),
];

const MARK_SHAPES: [(MarkShape, &str); 7] = [
    (MarkShape::Circle, "circle"),
    (MarkShape::Rectangle, "rectangle"),
    (MarkShape::Diamond, "diamond"),
    (MarkShape::Triangle, "triangle"),
    (MarkShape::HalfCircle, "half-circle"),
    (MarkShape::Line, "line"),
    (MarkShape::Gap, "gap"),
];

const MARK_SIDES: [(MarkSide, &str); 5] = [
    (MarkSide::Center, "center"),
    (MarkSide::Left, "left"),
    (MarkSide::Right, "right"),
    (MarkSide::Inside, "inside"),
    (MarkSide::Outside, "outside"),
];

const MARK_BENDS: [(MarkBend, &str); 3] = [
    (MarkBend::Hard, "hard"),
    (MarkBend::Chord, "chord"),
    (MarkBend::Follow, "follow"),
];

const GAP_CAPS: [(GapCap, &str); 3] = [
    (GapCap::Butt, "butt"),
    (GapCap::Round, "round"),
    (GapCap::Square, "square"),
];

const MARK_PHASES: [(MarkPhase, &str); 3] = [
    (MarkPhase::Neutral, "neutral"),
    (MarkPhase::Dash, "dash"),
    (MarkPhase::Gap, "gap"),
];

const REPEAT_PHASES: [(RepeatPhase, &str); 3] = [
    (RepeatPhase::Neutral, "neutral"),
    (RepeatPhase::Group, "group"),
    (RepeatPhase::Between, "between"),
];

const TRIM_MEASURES: [(TrimMeasure, &str); 2] = [
    (TrimMeasure::Center, "center"),
    (TrimMeasure::Outside, "outside"),
];

fn write_object(object: &MarkObject) -> RecordWriter {
    let mut writer = RecordWriter::new();
    writer.text("shape", id_in(&MARK_SHAPES, object.shape));
    writer.text("mode", id_in(&STAMP_MODES, object.mode));
    writer.text("bend", id_in(&MARK_BENDS, object.bend));
    write_blend(&mut writer, "blend", object.blend);
    writer.bool("front", object.front);
    writer.float("size", object.size);
    writer.float("width", object.width);
    writer.bool("percent", object.percent);
    writer.float("rotation", object.rotation);
    writer.float("along", object.along);
    if let Some((side, offset)) = object.side {
        writer.text("side", id_in(&MARK_SIDES, side));
        writer.float("offset", offset);
    }
    writer.text("gap-start-cap", id_in(&GAP_CAPS, object.gap_caps[0]));
    writer.text("gap-end-cap", id_in(&GAP_CAPS, object.gap_caps[1]));
    writer.list(
        "gap-start-objects",
        object.gap_objects[0].iter().map(write_object),
    );
    writer.list(
        "gap-end-objects",
        object.gap_objects[1].iter().map(write_object),
    );
    writer.bool("gap-cuts-objects", object.gap_cuts_objects);
    writer.bool("stroke-color", object.stroke_color);
    writer.floats("color", &color_values(object.color));
    writer.float("opacity", object.opacity);
    writer
}

/// Objects nest inside gaps; deeper than this, a file is damaged or hostile.
const MAX_DEPTH: usize = 16;

fn read_object(
    record: &Record<'_>,
    at: &str,
    depth: usize,
    issues: &mut Vec<Issue>,
) -> Result<MarkObject, FileError> {
    if depth > MAX_DEPTH {
        return Err(FileError::Damaged(format!(
            "objects nested too deep at {at}"
        )));
    }
    let default = MarkObject::default();
    let mut objects = |name: &str| -> Result<Vec<MarkObject>, FileError> {
        record
            .list(name)?
            .iter()
            .map(|object| read_object(object, at, depth + 1, issues))
            .collect()
    };
    let gap_objects = [objects("gap-start-objects")?, objects("gap-end-objects")?];
    let side = match record.text("side")? {
        Some(_) => Some((
            choice(record, "side", &MARK_SIDES, MarkSide::Center, at, issues)?,
            record.float("offset")?.unwrap_or(0.0),
        )),
        None => None,
    };
    let object = MarkObject {
        shape: choice(record, "shape", &MARK_SHAPES, default.shape, at, issues)?,
        mode: choice(record, "mode", &STAMP_MODES, default.mode, at, issues)?,
        bend: choice(record, "bend", &MARK_BENDS, default.bend, at, issues)?,
        blend: read_blend(record, "blend")?,
        front: record.bool("front")?.unwrap_or(default.front),
        size: record.float("size")?.unwrap_or(default.size),
        width: record.float("width")?.unwrap_or(default.width),
        percent: record.bool("percent")?.unwrap_or(default.percent),
        rotation: record.float("rotation")?.unwrap_or(default.rotation),
        along: record.float("along")?.unwrap_or(default.along),
        side,
        gap_caps: [
            choice(
                record,
                "gap-start-cap",
                &GAP_CAPS,
                default.gap_caps[0],
                at,
                issues,
            )?,
            choice(
                record,
                "gap-end-cap",
                &GAP_CAPS,
                default.gap_caps[1],
                at,
                issues,
            )?,
        ],
        gap_objects,
        gap_cuts_objects: record
            .bool("gap-cuts-objects")?
            .unwrap_or(default.gap_cuts_objects),
        stroke_color: record.bool("stroke-color")?.unwrap_or(default.stroke_color),
        color: record
            .floats_n::<4>("color")?
            .map_or(default.color, color_of),
        opacity: record.float("opacity")?.unwrap_or(default.opacity),
    };
    skipped(record, at, issues);
    Ok(object)
}

fn write_repeat(repeat: &StrokeRepeat) -> RecordWriter {
    let mut writer = RecordWriter::new();
    writer.bool("enabled", repeat.enabled);
    writer.record("object", write_object(&repeat.object));
    writer.text("side", id_in(&MARK_SIDES, repeat.side));
    writer.float("offset", repeat.offset);
    let (by, amount) = match repeat.distribute {
        Distribute::Pitch(pitch) => ("pitch", pitch),
        Distribute::Gap(gap) => ("gap", gap),
        #[allow(clippy::cast_precision_loss, reason = "a count of objects")]
        Distribute::Count(count) => ("count", count as f64),
        Distribute::Density(density) => ("density", density),
    };
    writer.text("distribute", by);
    writer.float("amount", amount);
    writer.float("phase", repeat.phase);
    writer.uint("group-count", repeat.group_count as u64);
    writer.float("group-pitch", repeat.group_pitch);
    writer.floats("trims", &repeat.trims);
    writer.text("trim-measure", id_in(&TRIM_MEASURES, repeat.trim_measure));
    writer
}

fn read_repeat(
    record: &Record<'_>,
    at: &str,
    issues: &mut Vec<Issue>,
) -> Result<StrokeRepeat, FileError> {
    let default = StrokeRepeat::default();
    let amount = record.float("amount")?;
    let distribute = match (record.text("distribute")?, amount) {
        (Some("pitch"), Some(amount)) => Distribute::Pitch(amount),
        (Some("gap"), Some(amount)) => Distribute::Gap(amount),
        #[allow(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "a count of objects, written from a usize"
        )]
        (Some("count"), Some(amount)) => Distribute::Count(amount.max(0.0) as usize),
        (Some("density"), Some(amount)) => Distribute::Density(amount),
        _ => default.distribute,
    };
    let object = match record.record("object")? {
        Some(object) => read_object(&object, &format!("{at}.object"), 0, issues)?,
        None => default.object.clone(),
    };
    let repeat = StrokeRepeat {
        enabled: record.bool("enabled")?.unwrap_or(default.enabled),
        object,
        side: choice(record, "side", &MARK_SIDES, default.side, at, issues)?,
        offset: record.float("offset")?.unwrap_or(default.offset),
        distribute,
        phase: record.float("phase")?.unwrap_or(default.phase),
        group_count: record
            .uint("group-count")?
            .map_or(default.group_count, |count| count.try_into().unwrap_or(0)),
        group_pitch: record.float("group-pitch")?.unwrap_or(default.group_pitch),
        trims: record.floats_n::<2>("trims")?.unwrap_or(default.trims),
        trim_measure: choice(
            record,
            "trim-measure",
            &TRIM_MEASURES,
            default.trim_measure,
            at,
            issues,
        )?,
    };
    skipped(record, at, issues);
    Ok(repeat)
}

fn write_mark(mark: &StrokeMark) -> RecordWriter {
    let mut writer = RecordWriter::new();
    writer.uint("contour", mark.contour as u64);
    writer.float("at", mark.at);
    writer.text("phase", id_in(&MARK_PHASES, mark.phase));
    if let Some(size) = mark.anchor_size {
        writer.float("anchor-size", size);
    }
    writer.text("repeat", id_in(&REPEAT_PHASES, mark.repeat));
    if let Some(pitch) = mark.repeat_pitch {
        writer.float("repeat-pitch", pitch);
    }
    writer.text("side", id_in(&MARK_SIDES, mark.side));
    writer.float("offset", mark.offset);
    writer.list("objects", mark.objects.iter().map(write_object));
    writer
}

fn read_mark(
    record: &Record<'_>,
    at: &str,
    issues: &mut Vec<Issue>,
) -> Result<StrokeMark, FileError> {
    let default = StrokeMark::default();
    let objects = record
        .list("objects")?
        .iter()
        .map(|object| read_object(object, &format!("{at}.object"), 0, issues))
        .collect::<Result<Vec<_>, _>>()?;
    let mark = StrokeMark {
        contour: record
            .uint("contour")?
            .map_or(default.contour, |value| count(Some(value))),
        at: record.float("at")?.unwrap_or(default.at),
        phase: choice(record, "phase", &MARK_PHASES, default.phase, at, issues)?,
        anchor_size: record.float("anchor-size")?,
        repeat: choice(record, "repeat", &REPEAT_PHASES, default.repeat, at, issues)?,
        repeat_pitch: record.float("repeat-pitch")?,
        side: choice(record, "side", &MARK_SIDES, default.side, at, issues)?,
        offset: record.float("offset")?.unwrap_or(default.offset),
        objects,
    };
    skipped(record, at, issues);
    Ok(mark)
}

/// A stroke's settings: its dashes, repeats and marks.
pub(super) fn write_stroke(settings: &StrokeSettings) -> RecordWriter {
    let mut writer = RecordWriter::new();
    writer.record("dashes", write_dashes(&settings.dashes));
    writer.list("repeats", settings.repeats.iter().map(write_repeat));
    writer.list("marks", settings.marks.iter().map(write_mark));
    writer
}

pub(super) fn read_stroke(
    record: &Record<'_>,
    at: &str,
    issues: &mut Vec<Issue>,
) -> Result<StrokeSettings, FileError> {
    let dashes = match record.record("dashes")? {
        Some(dashes) => read_dashes(&dashes, &format!("{at}.dashes"), issues)?,
        None => Dashes::default(),
    };
    let repeats = record
        .list("repeats")?
        .iter()
        .map(|repeat| read_repeat(repeat, &format!("{at}.repeat"), issues))
        .collect::<Result<Vec<_>, _>>()?;
    let marks = record
        .list("marks")?
        .iter()
        .map(|mark| read_mark(mark, &format!("{at}.mark"), issues))
        .collect::<Result<Vec<_>, _>>()?;
    Ok(StrokeSettings {
        dashes,
        repeats,
        marks,
    })
}

const INSTANCED_SHAPES: [(InstancedShape, &str); 5] = [
    (InstancedShape::Circle, "circle"),
    (InstancedShape::Rectangle, "rectangle"),
    (InstancedShape::Triangle, "triangle"),
    (InstancedShape::Diamond, "diamond"),
    (InstancedShape::HalfCircle, "half-circle"),
];

const LINE_SPACINGS: [(LineSpacing, &str); 2] = [
    (LineSpacing::Center, "center"),
    (LineSpacing::Border, "border"),
];

/// An instanced fill's settings: its elements and its families of lines.
pub(super) fn write_instanced(settings: &InstancedSettings) -> RecordWriter {
    let mut writer = RecordWriter::new();
    writer.list(
        "elements",
        settings.elements.iter().map(|element| {
            let mut record = RecordWriter::new();
            record.bool("enabled", element.enabled);
            record.text("shape", id_in(&INSTANCED_SHAPES, element.shape));
            record.floats("size", &element.size);
            record.float("rotation", element.rotation);
            record.text("mode", id_in(&STAMP_MODES, element.mode));
            record.bool("fill-color", element.fill_color);
            record.floats("color", &color_values(element.color));
            record.float("opacity", element.opacity);
            record
        }),
    );
    writer.list(
        "lines",
        settings.lines.iter().map(|lines| {
            let mut record = RecordWriter::new();
            record.bool("enabled", lines.enabled);
            record.float("angle", lines.angle);
            record.float("spacing", lines.spacing);
            record.text("spacing-mode", id_in(&LINE_SPACINGS, lines.spacing_mode));
            record.float("phase", lines.phase);
            record.float("stagger", lines.stagger);
            record.float("width", lines.width);
            write_cap(&mut record, lines.cap);
            record.record("dashes", write_dashes(&lines.dashes));
            record.text("mode", id_in(&STAMP_MODES, lines.mode));
            record.bool("fill-color", lines.fill_color);
            record.floats("color", &color_values(lines.color));
            record
        }),
    );
    writer
}

pub(super) fn read_instanced(
    record: &Record<'_>,
    at: &str,
    issues: &mut Vec<Issue>,
) -> Result<InstancedSettings, FileError> {
    let mut settings = InstancedSettings {
        elements: Vec::new(),
        lines: Vec::new(),
    };
    for element in record.list("elements")? {
        let default = InstancedElement::default();
        let at = format!("{at}.element");
        settings.elements.push(InstancedElement {
            enabled: element.bool("enabled")?.unwrap_or(default.enabled),
            shape: choice(
                &element,
                "shape",
                &INSTANCED_SHAPES,
                default.shape,
                &at,
                issues,
            )?,
            size: element.floats_n::<3>("size")?.unwrap_or(default.size),
            rotation: element.float("rotation")?.unwrap_or(default.rotation),
            mode: choice(&element, "mode", &STAMP_MODES, default.mode, &at, issues)?,
            fill_color: element.bool("fill-color")?.unwrap_or(default.fill_color),
            color: element
                .floats_n::<4>("color")?
                .map_or(default.color, color_of),
            opacity: element.float("opacity")?.unwrap_or(default.opacity),
        });
        skipped(&element, &at, issues);
    }
    for lines in record.list("lines")? {
        let default = LineSet::default();
        let at = format!("{at}.lines");
        let dashes = match lines.record("dashes")? {
            Some(dashes) => read_dashes(&dashes, &format!("{at}.dashes"), issues)?,
            None => default.dashes.clone(),
        };
        let cap = if lines.text("cap")?.is_some() || lines.float("tilt")?.is_some() {
            read_cap(&lines)?
        } else {
            default.cap
        };
        settings.lines.push(LineSet {
            enabled: lines.bool("enabled")?.unwrap_or(default.enabled),
            angle: lines.float("angle")?.unwrap_or(default.angle),
            spacing: lines.float("spacing")?.unwrap_or(default.spacing),
            spacing_mode: choice(
                &lines,
                "spacing-mode",
                &LINE_SPACINGS,
                default.spacing_mode,
                &at,
                issues,
            )?,
            phase: lines.float("phase")?.unwrap_or(default.phase),
            stagger: lines.float("stagger")?.unwrap_or(default.stagger),
            width: lines.float("width")?.unwrap_or(default.width),
            cap,
            dashes,
            mode: choice(&lines, "mode", &STAMP_MODES, default.mode, &at, issues)?,
            fill_color: lines.bool("fill-color")?.unwrap_or(default.fill_color),
            color: lines
                .floats_n::<4>("color")?
                .map_or(default.color, color_of),
        });
        skipped(&lines, &at, issues);
    }
    skipped(record, at, issues);
    Ok(settings)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_of_every_spline_and_handle_kind_come_back() {
        let mut path = Path::rectangle(koebi_geom::Rect::new(Point::ORIGIN, Point::new(4.0, 3.0)));
        for (anchor, kind) in path.subpaths[0].anchors.iter_mut().zip(HandleKind::ALL) {
            anchor.kind = kind;
        }
        path.subpaths[0].anchors[0].kind = HandleKind::Vector;
        // A branch from the first corner.
        let junction = Some(Junction(NonZeroU32::new(3).unwrap()));
        path.subpaths[0].anchors[0].junction = junction;
        path.subpaths.push(Subpath {
            anchors: vec![
                Anchor {
                    junction,
                    ..Anchor::corner(Point::ORIGIN)
                },
                Anchor::corner(Point::new(-2.0, -2.0)),
            ],
            closed: false,
            spline: Spline::Bezier,
        });
        path.settle();
        path.subpaths.push(Subpath {
            anchors: vec![
                Anchor::symmetric(Point::new(1.0, 2.0), Vector::new(0.5, -0.25)),
                Anchor {
                    weight: 0.75,
                    hidden: true,
                    ..Anchor::corner(Point::new(-1.0, 1e-9))
                },
                Anchor::corner(Point::new(3.0, 3.0)),
            ],
            closed: false,
            spline: Spline::Nurbs {
                order: 3,
                knots: NurbsKnots {
                    endpoint: true,
                    bezier: false,
                },
            },
        });
        path.subpaths.push(Subpath {
            anchors: vec![Anchor::corner(Point::new(0.1, 0.2))],
            closed: true,
            spline: Spline::Poly,
        });
        let bytes = write_path(&path).finish();
        let mut issues = Vec::new();
        let back = read_path(&Record::parse(&bytes).unwrap(), "path", &mut issues).unwrap();
        assert_eq!(back, path);
        assert_eq!(issues, []);
    }

    #[test]
    fn a_junction_no_junction_could_be_is_skipped_and_reported() {
        for id in [0, u64::from(u32::MAX) + 1] {
            let mut writer = RecordWriter::new();
            writer.list(
                "subpaths",
                [(); 1].map(|()| {
                    let mut subpath = RecordWriter::new();
                    subpath.list(
                        "anchors",
                        [(); 1].map(|()| {
                            let mut anchor = RecordWriter::new();
                            anchor.uint("junction", id);
                            anchor
                        }),
                    );
                    subpath
                }),
            );
            let bytes = writer.finish();
            let mut issues = Vec::new();
            let back = read_path(&Record::parse(&bytes).unwrap(), "path", &mut issues).unwrap();
            assert_eq!(back.subpaths[0].anchors[0].junction, None);
            let skipped = Issue::SkippedField {
                at: "path.anchor".to_owned(),
                field: "junction".to_owned(),
            };
            assert_eq!(issues, [skipped]);
        }
    }

    #[test]
    fn stroke_and_instanced_settings_come_back() {
        let mut gap = MarkObject {
            shape: MarkShape::Gap,
            side: Some((MarkSide::Outside, 0.5)),
            gap_caps: [GapCap::Round, GapCap::Square],
            gap_cuts_objects: true,
            ..MarkObject::default()
        };
        gap.gap_objects[1].push(MarkObject {
            shape: MarkShape::Triangle,
            blend: BlendMode::Multiply,
            color: LinearRgba::new(0.1, 0.2, 0.3, 0.4),
            ..MarkObject::default()
        });
        let stroke = StrokeSettings {
            dashes: Dashes {
                pattern: vec![2.0, 1.0],
                offset: 0.5,
                fit: DashFit::AdaptGaps,
                anchors: vec![DashAnchor {
                    contour: 1,
                    at: 0.25,
                    center: DashCenter::Gap,
                    size: Some(3.0),
                }],
            },
            repeats: vec![StrokeRepeat {
                distribute: Distribute::Count(7),
                trims: [0.5, 1.5],
                trim_measure: TrimMeasure::Outside,
                ..StrokeRepeat::default()
            }],
            marks: vec![StrokeMark {
                at: 0.3,
                phase: MarkPhase::Dash,
                anchor_size: Some(2.0),
                repeat: RepeatPhase::Between,
                repeat_pitch: Some(6.0),
                objects: vec![gap],
                ..StrokeMark::default()
            }],
        };
        let bytes = write_stroke(&stroke).finish();
        let mut issues = Vec::new();
        let back = read_stroke(&Record::parse(&bytes).unwrap(), "stroke", &mut issues).unwrap();
        assert_eq!(back, stroke);
        let instanced = InstancedSettings {
            elements: vec![InstancedElement {
                shape: InstancedShape::HalfCircle,
                size: [1.0, 2.0, 3.0],
                mode: StampMode::Subtract,
                ..InstancedElement::default()
            }],
            lines: vec![LineSet {
                cap: Cap::Taper { length: 2.0 },
                spacing_mode: LineSpacing::Border,
                ..LineSet::default()
            }],
        };
        let bytes = write_instanced(&instanced).finish();
        let back = read_instanced(&Record::parse(&bytes).unwrap(), "fill", &mut issues).unwrap();
        assert_eq!(back, instanced);
        assert_eq!(issues, [], "{issues:?}");
    }

    #[test]
    fn unknown_variants_take_their_default_and_are_reported() {
        let mut writer = RecordWriter::new();
        writer.text("shape", "star");
        writer.text("sparkle", "yes");
        let bytes = writer.finish();
        let mut issues = Vec::new();
        let object = read_object(&Record::parse(&bytes).unwrap(), "mark", 0, &mut issues).unwrap();
        assert_eq!(object.shape, MarkObject::default().shape);
        assert_eq!(issues.len(), 2, "{issues:?}");
    }
}
