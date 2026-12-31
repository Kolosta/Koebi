//! What paints cover, as geometry, and the measures of a geometry: the nodes Paint to Geometry,
//! Object to Geometry and Geometry Info.
//!
//! - **The region of a paint** ([`Evaluator::region`]): what a fill's rule fills; the outline of a
//!   stroke with what its repeats and marks add to it and cut out of it, as
//!   [`super::paints`] draws it. What it only fades still counts: a region has no opacity.
//! - **Regions side by side** are united ([`united`]): loops that neither overlap nor cross, so
//!   that what reads them needs no rule.
//! - **Kept by what they are made of** ([`Covered`]): recoloring a paint, or moving the object,
//!   computes no region again.

use std::sync::Arc;

use koebi_core::LinearRgba;
use koebi_geom::{Affine, BooleanOp, Contour, Contours, FillRule, Vector};

use super::{Context, Evaluator, Out, PaintValue};
use crate::document::Document;
use crate::graph::NodeId;
use crate::kinds::{geometry_info, object_to_geometry, paint_to_geometry};
use crate::transforms;
use crate::value::{BlendMode, ObjectPaints, ObjectSpace, StrokeUnits, Value};

impl ObjectPaints {
    /// Whether `paint` is one of them.
    const fn takes(self, paint: &PaintValue) -> bool {
        match paint {
            PaintValue::Stroke { .. } => matches!(self, Self::Strokes | Self::All),
            _ => matches!(self, Self::Fills | Self::All),
        }
    }
}

/// What a node giving a region last gave, and what it was made of.
#[derive(Clone, Debug, Default)]
pub(super) struct Covered {
    parts: Vec<Part>,
    /// Their regions as one.
    united: Arc<Contours>,
    /// It placed in the world, and by what.
    placed: Option<(Affine, Arc<Contours>)>,
}

/// What a paint covers of a geometry, placed among others.
#[derive(Clone, Debug)]
struct Part {
    geometry: Arc<Contours>,
    paint: Arc<PaintValue>,
    place: Affine,
    /// `None` for what covers no region of its own ([`Evaluator::region`]).
    region: Option<Arc<Contours>>,
}

impl Part {
    /// Whether it lies where `other` does, and covers the very same region.
    fn is_same(&self, other: &Self) -> bool {
        let is_same = match (&self.region, &other.region) {
            (Some(a), Some(b)) => Arc::ptr_eq(a, b),
            (a, b) => a.is_none() && b.is_none(),
        };
        is_same && self.place == other.place
    }
}

/// Whether `a` and `b` cover the same region of a geometry: their colors, their opacity and how
/// they blend do not count.
fn covers_alike(a: &PaintValue, b: &PaintValue) -> bool {
    match (a, b) {
        (PaintValue::Fill { rule: a, .. }, PaintValue::Fill { rule: b, .. }) => a == b,
        (
            PaintValue::Stroke {
                style: style_a,
                units: units_a,
                marks: marks_a,
                ..
            },
            PaintValue::Stroke {
                style: style_b,
                units: units_b,
                marks: marks_b,
                ..
            },
        ) => {
            let is_marked_alike = Arc::ptr_eq(marks_a, marks_b) || marks_a == marks_b;
            units_a == units_b && style_a == style_b && is_marked_alike
        }
        _ => false,
    }
}

/// How a paint shows the region it covers ([`Evaluator::ink`]).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ink {
    /// Its color.
    pub color: LinearRgba,
    /// Its opacity.
    pub opacity: f64,
    /// How it blends onto the paints below.
    pub blend: BlendMode,
}

impl Evaluator {
    /// How the topmost of `paints` that covers a region of `object` shows it: a group's are its
    /// members', an instance's its source's, as Object to Geometry reads them. `None` when none
    /// covers any, or `object` is no object: that node would give an empty geometry. What it
    /// evaluates stays in the caches.
    pub fn ink(&mut self, doc: &Document, object: NodeId, paints: ObjectPaints) -> Option<Ink> {
        transforms::placement(doc.graph(), object)?;
        let context = self.sync(doc);
        let resolved = self.resolved(&context, object);
        for painted in resolved.painted().iter().rev() {
            for paint in painted
                .paints
                .iter()
                .rev()
                .filter(|paint| paints.takes(paint))
            {
                let (PaintValue::Fill {
                    color,
                    opacity,
                    blend,
                    ..
                }
                | PaintValue::Stroke {
                    color,
                    opacity,
                    blend,
                    ..
                }) = **paint
                else {
                    continue;
                };
                let region = self.region(&painted.geometry, paint);
                if region.is_some_and(|region| !region.is_empty()) {
                    return Some(Ink {
                        color,
                        opacity,
                        blend,
                    });
                }
            }
        }
        None
    }

    /// What Paint to Geometry, Object to Geometry or Geometry Info `node`, of kind `id`, gives by
    /// `output`. `None` for another kind.
    pub(super) fn region_value(
        &mut self,
        context: &Context<'_>,
        node: NodeId,
        id: &str,
        output: usize,
    ) -> Option<Out> {
        if id == paint_to_geometry::KIND.id {
            let geometry = self.input(context, node, paint_to_geometry::GEOMETRY.index());
            let paint = self.input(context, node, paint_to_geometry::PAINT.index());
            let (Out::Geometry(geometry), Out::Paint(paint)) = (geometry, paint) else {
                return Some(Out::None);
            };
            let covered = self.covering(node, vec![(geometry, paint, Affine::IDENTITY)]);
            let covers = (covered.parts.iter()).any(|part| part.region.is_some());
            return Some(if covers {
                Out::Geometry(Arc::clone(&covered.united))
            } else {
                Out::None
            });
        }
        if id == object_to_geometry::KIND.id {
            return Some(self.object_region(context, node));
        }
        if id == geometry_info::KIND.id {
            let Out::Geometry(geometry) =
                self.input(context, node, geometry_info::GEOMETRY.index())
            else {
                return Some(measure(&Contours::default(), FillRule::NonZero, output));
            };
            let rule = if output == geometry_info::AREA.index() {
                (self.value(context, node, geometry_info::RULE.index())).unwrap_or_default()
            } else {
                FillRule::NonZero
            };
            return Some(measure(&geometry, rule, output));
        }
        None
    }

    /// The region the paints Object to Geometry `node` asks for cover of the object it refers to.
    fn object_region(&mut self, context: &Context<'_>, node: NodeId) -> Out {
        let Out::Object(referred) = self.input(context, node, object_to_geometry::OBJECT.index())
        else {
            return Out::None;
        };
        let paints =
            (self.value::<ObjectPaints>(context, node, object_to_geometry::PAINTS.index()))
                .unwrap_or_default();
        let space = (self.value::<ObjectSpace>(context, node, object_to_geometry::SPACE.index()))
            .unwrap_or_default();
        // United in its own space, then placed: moving it unites nothing again. An object that
        // its place flattens has no way back there: its parts are placed each.
        let world = Some(referred.world())
            .filter(|world| space == ObjectSpace::World && world.inverse().is_some());
        let space = world.map_or(space, |_| ObjectSpace::Local);
        let parts = (referred.painted().iter())
            .flat_map(|painted| {
                let place = painted.placed(space);
                (painted.paints.iter())
                    .filter(|paint| paints.takes(paint))
                    .map(move |paint| (Arc::clone(&painted.geometry), Arc::clone(paint), place))
            })
            .collect();
        let covered = self.covering(node, parts);
        Out::Geometry(match world {
            Some(world) => covered.placed_by(world),
            None => Arc::clone(&covered.united),
        })
    }

    /// What `parts` cover, each paint of the geometry beside it, placed: what `node` gave last
    /// as far as it is made of the same.
    fn covering(
        &mut self,
        node: NodeId,
        parts: Vec<(Arc<Contours>, Arc<PaintValue>, Affine)>,
    ) -> &mut Covered {
        let last = self.covered.remove(&node).unwrap_or_default();
        // Looked for from after the last one found, all around: parts come and go, those left
        // keep their order.
        let mut next = 0;
        let parts: Vec<Part> = (parts.into_iter())
            .map(|(geometry, paint, place)| {
                let is_it = |at: &usize| {
                    let part = &last.parts[*at];
                    Arc::ptr_eq(&part.geometry, &geometry) && covers_alike(&part.paint, &paint)
                };
                let region = match (next..last.parts.len()).chain(0..next).find(is_it) {
                    Some(at) => {
                        next = at + 1;
                        last.parts[at].region.clone()
                    }
                    None => self.region(&geometry, &paint).map(Arc::new),
                };
                Part {
                    geometry,
                    paint,
                    place,
                    region,
                }
            })
            .collect();
        let is_same = parts.len() == last.parts.len()
            && (parts.iter().zip(&last.parts)).all(|(part, last)| part.is_same(last));
        let covered = if is_same {
            Covered { parts, ..last }
        } else {
            self.stats.regions += 1;
            let regions = (parts.iter())
                .filter_map(|part| Some(placed(part.region.as_deref()?, part.place)))
                .collect();
            Covered {
                parts,
                united: Arc::new(united(regions)),
                placed: None,
            }
        };
        self.covered.entry(node).insert_entry(covered).into_mut()
    }

    /// The region `paint` covers of `geometry`, as loops that neither overlap nor cross. `None`
    /// for what covers none of its own: a stroke measured in the view's pixels, whose region is
    /// another at each zoom, a pattern and an instanced fill, which draw objects over a region.
    fn region(&mut self, geometry: &Arc<Contours>, paint: &PaintValue) -> Option<Contours> {
        const RULE: FillRule = FillRule::NonZero;
        self.stats.regions += 1;
        match paint {
            PaintValue::Fill { rule, .. } => Some(koebi_geom::simplify(geometry, *rule)),
            PaintValue::Stroke {
                color,
                style,
                units: StrokeUnits::Document,
                marks,
                ..
            } => {
                let outline = self.outline(geometry, style);
                if marks.repeats.is_empty() && marks.marks.is_empty() {
                    return Some(koebi_geom::simplify(&outline, RULE));
                }
                let made = crate::marks::decorate(geometry, style, marks, *color, self.tolerance);
                let cut = |from: &Contours, by: &Contours| {
                    koebi_geom::boolean(from, RULE, by, RULE, BooleanOp::Subtract)
                };
                // The line opened, then everything drawn, then what cuts it all, as it is drawn.
                let mut parts = vec![cut(&outline, &made.opened), made.fused];
                let shown = made
                    .drawn
                    .into_iter()
                    .filter(|(_, _, opacity, ..)| *opacity > 0.0);
                parts.extend(shown.map(|(shape, ..)| shape));
                let mut openings = Contours::default();
                for (shape, strength) in made.cut {
                    if strength >= 1.0 {
                        openings.append(koebi_geom::simplify(&shape, RULE));
                    }
                }
                let parts = parts.iter().map(|part| koebi_geom::simplify(part, RULE));
                Some(cut(&united(parts.collect()), &openings))
            }
            PaintValue::Stroke { .. }
            | PaintValue::Pattern { .. }
            | PaintValue::Instanced { .. } => None,
        }
    }
}

impl Covered {
    /// It placed by `world`: the very same while neither changes.
    fn placed_by(&mut self, world: Affine) -> Arc<Contours> {
        if world == Affine::IDENTITY {
            return Arc::clone(&self.united);
        }
        if let Some((last, placed)) = &self.placed
            && *last == world
        {
            return Arc::clone(placed);
        }
        let region = Arc::new(placed(&self.united, world));
        self.placed = Some((world, Arc::clone(&region)));
        region
    }
}

/// `region` placed by `into`, its loops still turning their inside toward their normal under a
/// mirror.
fn placed(region: &Contours, into: Affine) -> Contours {
    if into == Affine::IDENTITY {
        return region.clone();
    }
    let moved = region.transformed(into);
    if into.determinant() >= 0.0 {
        return moved;
    }
    let mut turned = Contours::default();
    for contour in moved.contours() {
        turned.push(contour.reversed());
    }
    turned
}

/// `regions` as one, each made of loops that wind once around their inside.
fn united(mut regions: Vec<Contours>) -> Contours {
    regions.retain(|region| !region.is_empty());
    match regions.len() {
        0 => Contours::default(),
        1 => regions.remove(0),
        _ => {
            let mut all = Contours::default();
            for region in regions {
                all.append(region);
            }
            koebi_geom::simplify(&all, FillRule::NonZero)
        }
    }
}

/// Measure `output` of Geometry Info of `geometry`, filled by `rule`: zero of an empty one.
fn measure(geometry: &Contours, rule: FillRule, output: usize) -> Out {
    let vector = |of: fn(koebi_geom::Rect) -> Vector| {
        let bounds = geometry.bounds();
        Value::Vector(if bounds.is_empty() {
            Vector::ZERO
        } else {
            of(bounds)
        })
    };
    let count = |count: usize| Value::Int(i64::try_from(count).unwrap_or(i64::MAX));
    let shown = || {
        geometry
            .contours()
            .iter()
            .filter(|c| !c.segments().is_empty())
    };
    let points = |contour: &Contour| contour.segments().len() + usize::from(!contour.is_closed());
    Out::Value(match output {
        _ if output == geometry_info::MIN.index() => vector(|bounds| bounds.min.to_vector()),
        _ if output == geometry_info::MAX.index() => vector(|bounds| bounds.max.to_vector()),
        _ if output == geometry_info::SIZE.index() => {
            vector(|bounds| Vector::new(bounds.width(), bounds.height()))
        }
        _ if output == geometry_info::CENTER.index() => {
            vector(|bounds| bounds.center().to_vector())
        }
        _ if output == geometry_info::LENGTH.index() => {
            Value::Float(shown().map(Contour::length).sum())
        }
        _ if output == geometry_info::AREA.index() => Value::Float(geometry.area(rule)),
        _ if output == geometry_info::POINTS.index() => count(shown().map(points).sum()),
        _ if output == geometry_info::SUBPATHS.index() => count(shown().count()),
        _ => return Out::None,
    })
}
