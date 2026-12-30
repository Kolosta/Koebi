//! What paints cover, as geometry, and the measures of a geometry: the nodes Paint to Geometry,
//! Object to Geometry and Geometry Info.
//!
//! - **The region of a paint** ([`Evaluator::region`]): what a fill's rule fills; the outline of a
//!   stroke with what its repeats and marks add to it and cut out of it, as
//!   [`super::paints`] draws it. What it only fades still counts: a region has no opacity.
//! - **Regions side by side** are united ([`united`]): loops that neither overlap nor cross, so
//!   that what reads them needs no rule.

use std::sync::Arc;

use koebi_geom::{Affine, BooleanOp, Contour, Contours, FillRule, Vector};

use super::objects::Painted;
use super::{Context, Evaluator, Out, PaintValue};
use crate::graph::NodeId;
use crate::kinds::{geometry_info, object_to_geometry, paint_to_geometry};
use crate::value::{ObjectPaints, ObjectSpace, StrokeUnits, Value};

impl ObjectPaints {
    /// Whether `paint` is one of them.
    const fn takes(self, paint: &PaintValue) -> bool {
        match paint {
            PaintValue::Stroke { .. } => matches!(self, Self::Strokes | Self::All),
            _ => matches!(self, Self::Fills | Self::All),
        }
    }
}

impl Evaluator {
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
            let region = match (geometry, paint) {
                (Out::Geometry(geometry), Out::Paint(paint)) => self.region(&geometry, &paint),
                _ => None,
            };
            return Some(region.map_or(Out::None, |region| Out::Geometry(Arc::new(region))));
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
        let mut regions = Vec::new();
        for painted in referred.painted() {
            let Painted {
                geometry,
                paints: of,
                ..
            } = painted;
            let into = painted.placed(space);
            regions.extend(
                (of.iter())
                    .filter(|paint| paints.takes(paint))
                    .filter_map(|paint| self.region(geometry, paint))
                    .map(|region| placed(&region, into)),
            );
        }
        Out::Geometry(Arc::new(united(regions)))
    }

    /// The region `paint` covers of `geometry`, as loops that neither overlap nor cross. `None`
    /// for what covers none of its own: a stroke measured in the view's pixels, whose region is
    /// another at each zoom, a pattern and an instanced fill, which draw pictures over a region.
    fn region(&mut self, geometry: &Arc<Contours>, paint: &PaintValue) -> Option<Contours> {
        const RULE: FillRule = FillRule::NonZero;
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
