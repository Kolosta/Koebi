//! The paints of path objects ([`super`]): what a paint node gives from its inputs (a fill's,
//! a pattern's, an instanced fill's, a stroke's), and the layer a paint makes of an object's
//! geometry, cut where it is cut and merged as it composites.

use std::sync::Arc;

use koebi_core::LinearRgba;
use koebi_geom::{Affine, Cap, Contours, FillRule, Join, Point, StrokeOffset, StrokeStyle, Vector};

use super::{
    Context, CoverageValue, Draw, Evaluator, InstancedValue, Lattice, LayerValue, Out, PaintValue,
    PatternValue, ViewStroke,
};
use crate::graph::{Graph, MergeEntry, NodeId, Settings};
use crate::instanced::{InstancedRecipe, InstancedSettings, Layout};
use crate::kinds::{fill, instanced_fill, pattern_fill, stroke};
use crate::value::{
    BlendMode, InstancedLayout, PatternClip, ScatterMode, StrokeAlign, StrokeCap, StrokeJoin,
    StrokeUnits,
};

/// Whether node `node` of `graph` is a paint: a fill, a pattern fill, an instanced fill or a
/// stroke.
pub(super) fn is_paint(graph: &Graph, node: NodeId) -> bool {
    graph.node(node).is_some_and(|node| {
        let id = node.kind().id();
        [
            fill::KIND.id,
            pattern_fill::KIND.id,
            instanced_fill::KIND.id,
            stroke::KIND.id,
        ]
        .contains(&id)
    })
}

impl Evaluator {
    /// The paint node `node`, of kind `id`, gives from its own inputs, whether it is muted
    /// or not: what it paints, or would paint unmuted ([`super::Previewer::vignette`]). `None` for a node
    /// that is no paint.
    pub(super) fn paint_value(
        &mut self,
        context: &Context<'_>,
        node: NodeId,
        id: &str,
    ) -> Option<PaintValue> {
        let float = |this: &mut Self, index: usize, default: f64| {
            this.value::<f64>(context, node, index).unwrap_or(default)
        };
        let vector = |this: &mut Self, index: usize, default: Vector| {
            this.value::<Vector>(context, node, index)
                .unwrap_or(default)
        };
        if id == fill::KIND.id {
            return Some(PaintValue::Fill {
                color: self
                    .value(context, node, fill::COLOR.index())
                    .unwrap_or(LinearRgba::new(0.0, 0.0, 0.0, 1.0)),
                opacity: float(self, fill::OPACITY.index(), 1.0),
                rule: self
                    .value(context, node, fill::RULE.index())
                    .unwrap_or_default(),
                blend: self
                    .value(context, node, fill::BLEND.index())
                    .unwrap_or_default(),
            });
        }
        if id == instanced_fill::KIND.id {
            return Some(self.instanced(context, node));
        }
        if id == pattern_fill::KIND.id {
            let motif = match self.input(context, node, pattern_fill::MOTIF.index()) {
                Out::Layer(layer) => Some(layer),
                _ => None,
            };
            return Some(PaintValue::Pattern {
                motif,
                spacing: vector(self, pattern_fill::SPACING.index(), Vector::new(40.0, 40.0)),
                phase: vector(self, pattern_fill::PHASE.index(), Vector::ZERO),
                rotation: float(self, pattern_fill::ROTATION.index(), 0.0),
                motif_rotation: float(self, pattern_fill::MOTIF_ROTATION.index(), 0.0),
                scale: float(self, pattern_fill::SCALE.index(), 1.0),
                clip: self
                    .value(context, node, pattern_fill::CLIP.index())
                    .unwrap_or_default(),
                anchor: self
                    .value(context, node, pattern_fill::ANCHOR.index())
                    .unwrap_or_default(),
                opacity: float(self, pattern_fill::OPACITY.index(), 1.0),
                blend: self
                    .value(context, node, pattern_fill::BLEND.index())
                    .unwrap_or_default(),
            });
        }
        if id == stroke::KIND.id {
            return Some(self.stroke(context, node));
        }
        None
    }

    /// An instanced fill node's paint: its recipe from its inputs and settings.
    fn instanced(&mut self, context: &Context<'_>, node: NodeId) -> PaintValue {
        use instanced_fill as fill;
        let float = |this: &mut Self, index: usize, default: f64| {
            this.value::<f64>(context, node, index).unwrap_or(default)
        };
        let vector = |this: &mut Self, index: usize, default: Vector| {
            this.value::<Vector>(context, node, index)
                .unwrap_or(default)
        };
        let layout = match self
            .value::<InstancedLayout>(context, node, fill::LAYOUT.index())
            .unwrap_or_default()
        {
            InstancedLayout::Grid => Layout::Grid {
                spacing: vector(self, fill::SPACING.index(), Vector::new(24.0, 24.0)),
                angles: vector(
                    self,
                    fill::ANGLES.index(),
                    Vector::new(0.0, core::f64::consts::FRAC_PI_2),
                ),
                triangular: self
                    .value(context, node, fill::TRIANGULAR.index())
                    .unwrap_or(false),
                jitter: float(self, fill::POSITION_JITTER.index(), 0.0),
            },
            InstancedLayout::Scatter => Layout::Scatter {
                spacing: match self
                    .value::<ScatterMode>(context, node, fill::SCATTER.index())
                    .unwrap_or_default()
                {
                    ScatterMode::Distance => koebi_geom::Spacing::Distance {
                        min: float(self, fill::MIN_DISTANCE.index(), 8.0),
                        max: float(self, fill::MAX_DISTANCE.index(), 24.0),
                    },
                    ScatterMode::Count => koebi_geom::Spacing::Count(
                        usize::try_from(
                            self.value::<i64>(context, node, fill::COUNT.index())
                                .unwrap_or(200)
                                .max(0),
                        )
                        .unwrap_or(0),
                    ),
                },
                avoid_collisions: self
                    .value(context, node, fill::AVOID_COLLISIONS.index())
                    .unwrap_or(true),
            },
        };
        let settings = match context.doc.graph().node(node).map(|n| &n.settings) {
            Some(Settings::Instanced(settings)) => Arc::clone(settings),
            _ => Arc::new(InstancedSettings::default()),
        };
        #[allow(clippy::cast_sign_loss, reason = "a seed's bits")]
        let seed = self
            .value::<i64>(context, node, fill::SEED.index())
            .unwrap_or(1) as u64;
        PaintValue::Instanced {
            recipe: Arc::new(InstancedRecipe {
                layout,
                rotation_jitter: float(self, fill::ROTATION_JITTER.index(), 0.0),
                seed,
                rotation: float(self, fill::ROTATION.index(), 0.0),
                settings,
                color: self
                    .value(context, node, fill::COLOR.index())
                    .unwrap_or(LinearRgba::new(0.0, 0.0, 0.0, 1.0)),
            }),
            clip: self
                .value(context, node, fill::CLIP.index())
                .unwrap_or(PatternClip::Contour),
            anchor: self
                .value(context, node, fill::ANCHOR.index())
                .unwrap_or_default(),
            opacity: float(self, fill::OPACITY.index(), 1.0),
            blend: self
                .value(context, node, fill::BLEND.index())
                .unwrap_or_default(),
        }
    }

    fn stroke(&mut self, context: &Context<'_>, node: NodeId) -> PaintValue {
        let float = |this: &mut Self, index: usize, default: f64| {
            this.value::<f64>(context, node, index).unwrap_or(default)
        };
        let width = float(self, stroke::WIDTH.index(), 1.0);
        let cap = match self
            .value::<StrokeCap>(context, node, stroke::CAP.index())
            .unwrap_or_default()
        {
            StrokeCap::Butt => Cap::Butt {
                tilt: float(self, stroke::CAP_TILT.index(), 0.0),
            },
            StrokeCap::Round => Cap::Round,
            StrokeCap::Square => Cap::Square,
            StrokeCap::Taper => Cap::Taper {
                length: float(self, stroke::TAPER.index(), 0.0),
            },
        };
        let join = match self
            .value::<StrokeJoin>(context, node, stroke::JOIN.index())
            .unwrap_or_default()
        {
            StrokeJoin::Miter => Join::Miter {
                limit: float(self, stroke::MITER_LIMIT.index(), 4.0),
            },
            StrokeJoin::Round => Join::Round,
            StrokeJoin::Bevel => Join::Bevel,
        };
        let align = match self
            .value::<StrokeAlign>(context, node, stroke::ALIGN.index())
            .unwrap_or_default()
        {
            StrokeAlign::Center => koebi_geom::Align::Center,
            StrokeAlign::Inside => koebi_geom::Align::Inside,
            StrokeAlign::Outside => koebi_geom::Align::Outside,
            StrokeAlign::Left => koebi_geom::Align::Left,
            StrokeAlign::Right => koebi_geom::Align::Right,
        };
        let settings = match context.doc.graph().node(node).map(|n| &n.settings) {
            Some(Settings::Stroke(settings)) => Arc::clone(settings),
            _ => Arc::default(),
        };
        // The marks that ask re-phase the dashes.
        let dashes = settings.dashes();
        PaintValue::Stroke {
            color: self
                .value(context, node, stroke::COLOR.index())
                .unwrap_or(LinearRgba::new(0.0, 0.0, 0.0, 1.0)),
            opacity: float(self, stroke::OPACITY.index(), 1.0),
            style: StrokeStyle {
                width,
                align,
                offset: StrokeOffset::Percent(float(self, stroke::OFFSET.index(), 0.5) * 100.0),
                cap,
                join,
                dashes,
            },
            units: self
                .value(context, node, stroke::UNITS.index())
                .unwrap_or_default(),
            marks: settings,
            blend: self
                .value(context, node, stroke::BLEND.index())
                .unwrap_or_default(),
        }
    }

    /// The layer paint `paint` makes of `geometry`, and how it merges over the paints below it:
    /// `node` is what it paints (an object, or the paint a vignette shows), `widest` the widest
    /// of the object's strokes in document units, where a pattern cut at a stroke's edge meets
    /// it. `None` for a pattern without a motif.
    pub(super) fn paint_layer(
        &mut self,
        node: NodeId,
        geometry: &Arc<Contours>,
        paint: &PaintValue,
        widest: Option<&StrokeStyle>,
    ) -> Option<(Arc<LayerValue>, MergeEntry)> {
        let mut opacity_of_layer = 1.0;
        let (layer, blend) = match paint {
            PaintValue::Fill {
                color,
                opacity,
                rule,
                blend,
            } => (
                LayerValue::Draw(Draw {
                    object: Some(node),
                    outline: geometry.clone(),
                    line: None,
                    rule: *rule,
                    color: *color,
                    opacity: *opacity,
                }),
                *blend,
            ),
            PaintValue::Stroke {
                color,
                opacity,
                style,
                units: StrokeUnits::Document,
                marks,
                blend,
            } => {
                let outline = self.outline(geometry, style);
                (
                    self.decorated(node, geometry, style, marks, outline, *color, *opacity),
                    *blend,
                )
            }
            // Outlined by the canvas, at each view's zoom.
            PaintValue::Stroke {
                color,
                opacity,
                style,
                units: StrokeUnits::Viewport,
                blend,
                ..
            } => (
                LayerValue::ViewStroke(ViewStroke {
                    object: Some(node),
                    geometry: geometry.clone(),
                    style: Arc::new(style.clone()),
                    color: *color,
                    opacity: *opacity,
                }),
                *blend,
            ),
            PaintValue::Pattern { motif: None, .. } => return None,
            PaintValue::Instanced {
                recipe,
                clip,
                anchor,
                opacity,
                blend,
            } => {
                opacity_of_layer = *opacity;
                let region = self.pattern_region(geometry, *clip, widest);
                let instanced = InstancedValue {
                    object: Some(node),
                    recipe: Arc::clone(recipe),
                    frame: Affine::IDENTITY,
                    anchor: *anchor,
                    bounds: region
                        .as_ref()
                        .map_or_else(|| geometry.bounds(), |region| region.bounds()),
                    region: region.clone(),
                };
                // Cut at an outline, as a pattern is.
                let layer = match region {
                    Some(region) => LayerValue::Mask {
                        content: Arc::new(LayerValue::Instanced(instanced)),
                        coverage: Arc::new(CoverageValue::Outline {
                            outline: region,
                            rule: FillRule::NonZero,
                        }),
                        invert: false,
                    },
                    None => LayerValue::Instanced(instanced),
                };
                (layer, *blend)
            }
            PaintValue::Pattern {
                motif: Some(motif),
                spacing,
                phase,
                rotation,
                motif_rotation,
                scale,
                clip,
                anchor,
                opacity,
                blend,
            } => {
                opacity_of_layer = *opacity;
                let region = self.pattern_region(geometry, *clip, widest);
                let (sin, cos) = rotation.sin_cos();
                let pattern = PatternValue {
                    object: Some(node),
                    motif: Arc::clone(motif),
                    lattice: Lattice {
                        origin: Point::new(phase.x, phase.y),
                        a: Vector::new(cos, sin) * spacing.x,
                        b: Vector::new(-sin, cos) * spacing.y,
                        motif: Affine::rotate(rotation + motif_rotation)
                            * Affine::scale(*scale, *scale),
                    },
                    anchor: *anchor,
                    bounds: region
                        .as_ref()
                        .map_or_else(|| geometry.bounds(), |region| region.bounds()),
                };
                // Cut at an outline: the content of a mask that outline covers.
                let layer = match region {
                    Some(region) => LayerValue::Mask {
                        content: Arc::new(LayerValue::Pattern(pattern)),
                        coverage: Arc::new(CoverageValue::Outline {
                            outline: region,
                            rule: FillRule::NonZero,
                        }),
                        invert: false,
                    },
                    None => LayerValue::Pattern(pattern),
                };
                (layer, *blend)
            }
        };
        let entry = MergeEntry {
            blend,
            opacity: opacity_of_layer,
            ..MergeEntry::default()
        };
        Some((Arc::new(layer), entry))
    }

    /// The layer of a stroke of `outline` on `geometry`, with its repeats and marks: the stroke,
    /// opened by its gaps then united with its fused objects, between its objects blended
    /// behind and in front, then its cuts, which erase the stroke and its objects alone. A
    /// plain draw without any.
    #[allow(clippy::too_many_arguments, reason = "the parts of one stroke")]
    fn decorated(
        &self,
        node: NodeId,
        geometry: &Arc<Contours>,
        style: &StrokeStyle,
        marks: &crate::marks::StrokeSettings,
        outline: Arc<Contours>,
        color: LinearRgba,
        opacity: f64,
    ) -> LayerValue {
        let draw = |outline: Arc<Contours>, line, color: LinearRgba, opacity: f64| {
            Arc::new(LayerValue::Draw(Draw {
                object: Some(node),
                outline,
                line,
                rule: FillRule::NonZero,
                color,
                opacity,
            }))
        };
        if marks.repeats.is_empty() && marks.marks.is_empty() {
            return LayerValue::Draw(Draw {
                object: Some(node),
                outline,
                line: Some(Arc::clone(geometry)),
                rule: FillRule::NonZero,
                color,
                opacity,
            });
        }
        let made = crate::marks::decorate(geometry, style, marks, color, self.tolerance);
        let combine = |outline: Arc<Contours>, with: &Contours, op| {
            if with.is_empty() {
                return outline;
            }
            let rule = FillRule::NonZero;
            Arc::new(koebi_geom::boolean(&outline, rule, with, rule, op))
        };
        let outline = combine(outline, &made.opened, koebi_geom::BooleanOp::Subtract);
        let outline = combine(outline, &made.fused, koebi_geom::BooleanOp::Union);
        let entry = |blend: BlendMode| MergeEntry {
            blend,
            ..MergeEntry::default()
        };
        let erase = |shape: &Contours, strength: f64| {
            let eraser = LinearRgba::new(0.0, 0.0, 0.0, 1.0);
            (
                draw(Arc::new(shape.clone()), None, eraser, strength),
                entry(BlendMode::Erase),
            )
        };
        let mut layers = Vec::new();
        let objects = |front: bool, layers: &mut Vec<(Arc<LayerValue>, MergeEntry)>| {
            for (shape, paint, alpha, blend, ahead) in &made.drawn {
                if *ahead == front {
                    let shape = Arc::new(shape.clone());
                    layers.push((draw(shape, None, *paint, *alpha), entry(*blend)));
                }
            }
        };
        objects(false, &mut layers);
        let line = Some(Arc::clone(geometry));
        let mut body = vec![(
            draw(outline, line, color, opacity),
            entry(BlendMode::Normal),
        )];
        body.extend(made.faded.iter().map(|(shape, alpha)| erase(shape, *alpha)));
        // Over objects drawn behind it, the line fades in a merge of its own.
        if layers.is_empty() || made.faded.is_empty() {
            layers.append(&mut body);
        } else {
            layers.push((Arc::new(LayerValue::Merge(body)), entry(BlendMode::Normal)));
        }
        objects(true, &mut layers);
        layers.extend(made.cut.iter().map(|(shape, alpha)| erase(shape, *alpha)));
        LayerValue::Merge(layers)
    }

    /// Where a pattern on `geometry` is cut by `clip`: nowhere at its bounds, else its outline,
    /// or that outline grown to the inner or outer edge of `widest`, the shape's widest stroke
    /// (its outline without one).
    fn pattern_region(
        &self,
        geometry: &Arc<Contours>,
        clip: PatternClip,
        widest: Option<&StrokeStyle>,
    ) -> Option<Arc<Contours>> {
        let inner = match clip {
            PatternClip::Bounds => return None,
            PatternClip::Contour => return Some(Arc::clone(geometry)),
            PatternClip::StrokeInner => true,
            PatternClip::StrokeOuter => false,
        };
        let Some(style) = widest else {
            return Some(Arc::clone(geometry));
        };
        let width = style.width.abs();
        // The band's middle, from the outline toward its outside.
        let middle = match style.align {
            koebi_geom::Align::Inside => -style.offset.resolve(width),
            koebi_geom::Align::Outside => style.offset.resolve(width),
            _ => 0.0,
        };
        let edge = if inner {
            middle - width * 0.5
        } else {
            middle + width * 0.5
        };
        Some(Arc::new(koebi_geom::offset_region(
            geometry,
            FillRule::NonZero,
            edge,
            Join::Round,
            self.tolerance,
        )))
    }
}
