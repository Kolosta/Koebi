//! What a layer takes: the bounds of what it shows ([`layer_bounds`]), those of what it draws
//! before its masks ([`uncut_bounds`]), and what its copies weigh ([`weight`]).
//!
//! Layers are shared: what an object clips is cut by the layer below it, the same one for each
//! ([`super::clipped_over`]), and that layer may be such a merge itself. Read once for each, it
//! would count as often, and groups nested in what groups clip would take longer with each level
//! than the last ones together. So a merge's layers read it once ([`over`]).

use std::sync::Arc;

use koebi_geom::{Contours, Rect};

use super::{CoverageValue, LayerValue, sole_fill};

/// The bounds of what `layer` shows, in the world ([`super::Evaluator::bounds`]); `None` when it
/// shows nothing.
pub(super) fn layer_bounds(layer: &LayerValue) -> Option<Rect> {
    Extent::of(layer).bounds
}

/// The bounds of what `layer` draws, whatever its masks and its clips leave of it: `None` when
/// it draws nothing at all, which is not to be cut away.
pub(super) fn uncut_bounds(layer: &LayerValue) -> Option<Rect> {
    match layer {
        LayerValue::Merge(layers) => (layers.iter())
            .filter_map(|(layer, _)| uncut_bounds(layer))
            .reduce(Rect::union),
        LayerValue::Blend {
            backdrop, source, ..
        } => [backdrop, source]
            .into_iter()
            .filter_map(|layer| uncut_bounds(layer))
            .reduce(Rect::union),
        LayerValue::Mask { content, .. } => uncut_bounds(content),
        LayerValue::Empty
        | LayerValue::Draw(_)
        | LayerValue::ViewStroke(_)
        | LayerValue::Pattern(_)
        | LayerValue::Instanced(_) => layer_bounds(layer),
    }
}

/// Where a layer shows.
#[derive(Clone, Copy, Debug, Default)]
struct Extent {
    /// Its bounds, by the geometry of its strokes in pixels; `None` when it shows nothing.
    bounds: Option<Rect>,
    /// Whether a stroke whose width counts pixels is part of it, which shows past them.
    has_pixels: bool,
}

impl Extent {
    fn of(layer: &LayerValue) -> Self {
        match layer {
            LayerValue::Empty => Self::default(),
            LayerValue::Draw(draw) => Self::at(draw.outline.bounds()),
            LayerValue::ViewStroke(stroke) => Self {
                has_pixels: true,
                ..Self::at(stroke.geometry.bounds())
            },
            LayerValue::Pattern(pattern) => Self::at(pattern.bounds),
            LayerValue::Instanced(instanced) => {
                Self::at(instanced.bounds.transformed(instanced.frame))
            }
            LayerValue::Merge(layers) => {
                let mut below: Option<(&Arc<LayerValue>, Self)> = None;
                (layers.iter())
                    .map(|(layer, _)| {
                        if let Some((base, extent)) = below
                            && let Some(content) = over(base, layer)
                        {
                            return Self::of(content).within(extent);
                        }
                        let extent = Self::of(layer);
                        below = Some((layer, extent));
                        extent
                    })
                    .fold(Self::default(), Self::and)
            }
            LayerValue::Blend {
                backdrop, source, ..
            } => Self::of(backdrop).and(Self::of(source)),
            LayerValue::Mask {
                content,
                invert: true,
                ..
            } => Self::of(content),
            LayerValue::Mask {
                content, coverage, ..
            } => Self::of(content).within(match coverage.as_ref() {
                CoverageValue::Outline { outline, .. } => Self::at(outline.bounds()),
                CoverageValue::Layer(layer) => Self::of(layer),
            }),
        }
    }

    /// What lies in `bounds`.
    fn at(bounds: Rect) -> Self {
        Self {
            bounds: (!bounds.is_empty()).then_some(bounds),
            has_pixels: false,
        }
    }

    /// Both together.
    fn and(self, other: Self) -> Self {
        Self {
            bounds: match (self.bounds, other.bounds) {
                (Some(a), Some(b)) => Some(a.union(b)),
                (a, b) => a.or(b),
            },
            has_pixels: self.has_pixels || other.has_pixels,
        }
    }

    /// What shows of it inside `coverage`: where both are. Where only the width of a stroke in
    /// pixels could make them meet, it keeps its bounds.
    fn within(self, coverage: Self) -> Self {
        let (Some(bounds), Some(cut)) = (self.bounds, coverage.bounds) else {
            return Self::default();
        };
        let met = Self::at(bounds.intersection(cut)).bounds;
        let may_meet = self.has_pixels || coverage.has_pixels;
        Self {
            bounds: met.or_else(|| may_meet.then_some(bounds)),
            has_pixels: self.has_pixels,
        }
    }
}

/// What `layer` weighs: the segments of the outlines it draws, and one for each of its parts,
/// counting each part as often as its copies hold it ([`super::Moving`]).
pub(crate) fn weight(layer: &LayerValue) -> usize {
    let segments = |contours: &Contours| -> usize {
        (contours.contours().iter())
            .map(|contour| contour.segments().len())
            .sum()
    };
    1 + match layer {
        LayerValue::Empty => 0,
        LayerValue::Draw(draw) => {
            segments(&draw.outline) + draw.line.as_deref().map_or(0, segments)
        }
        LayerValue::ViewStroke(stroke) => segments(&stroke.geometry),
        LayerValue::Pattern(pattern) => weight(&pattern.motif),
        LayerValue::Instanced(instanced) => instanced.region.as_deref().map_or(0, segments),
        LayerValue::Merge(layers) => {
            let mut below: Option<&Arc<LayerValue>> = None;
            (layers.iter())
                .map(|(layer, _)| {
                    if let Some(content) = below.and_then(|base| over(base, layer)) {
                        return 1 + weight(content);
                    }
                    below = Some(layer);
                    weight(layer)
                })
                .fold(0, usize::saturating_add)
        }
        LayerValue::Blend {
            backdrop, source, ..
        } => weight(backdrop).saturating_add(weight(source)),
        LayerValue::Mask {
            content, coverage, ..
        } => weight(content).saturating_add(match coverage.as_ref() {
            CoverageValue::Outline { outline, .. } => segments(outline),
            CoverageValue::Layer(layer) => weight(layer),
        }),
    }
}

/// What `layer` shows only where the very layer `base` covers, as what an object clips does over
/// what it draws ([`super::coverage_of`]); `None` for any other layer.
fn over<'a>(base: &Arc<LayerValue>, layer: &'a LayerValue) -> Option<&'a LayerValue> {
    let LayerValue::Mask {
        content,
        coverage,
        invert: false,
    } = layer
    else {
        return None;
    };
    let is_base = match coverage.as_ref() {
        CoverageValue::Layer(cut) => Arc::ptr_eq(cut, base),
        CoverageValue::Outline { outline, .. } => {
            sole_fill(base).is_some_and(|draw| Arc::ptr_eq(&draw.outline, outline))
        }
    };
    is_base.then_some(content)
}

#[cfg(test)]
mod tests {
    use koebi_core::LinearRgba;
    use koebi_geom::{FillRule, Path, Point, StrokeStyle, Vector};

    use super::super::{Draw, ViewStroke};
    use super::*;
    use crate::graph::MergeEntry;

    /// A square 10 wide centered at `x` on the horizontal axis.
    fn square(x: f64) -> Arc<LayerValue> {
        let path = Path::rectangle(Rect::from_origin_size(
            Point::new(x - 5.0, -5.0),
            Vector::new(10.0, 10.0),
        ));
        Arc::new(LayerValue::Draw(Draw {
            object: None,
            outline: Arc::new(path.contours()),
            line: None,
            rule: FillRule::NonZero,
            color: LinearRgba::new(0.0, 0.0, 0.0, 1.0),
            opacity: 1.0,
        }))
    }

    /// `content` where `cut` covers, or outside.
    fn masked(content: &Arc<LayerValue>, cut: &Arc<LayerValue>, invert: bool) -> Arc<LayerValue> {
        Arc::new(LayerValue::Mask {
            content: Arc::clone(content),
            coverage: Arc::new(CoverageValue::Layer(Arc::clone(cut))),
            invert,
        })
    }

    fn merged(layers: &[Arc<LayerValue>]) -> LayerValue {
        let entry = |layer: &Arc<LayerValue>| (Arc::clone(layer), MergeEntry::default());
        LayerValue::Merge(layers.iter().map(entry).collect())
    }

    fn across(layer: &LayerValue) -> Option<(f64, f64)> {
        layer_bounds(layer).map(|bounds| (bounds.min.x, bounds.max.x))
    }

    #[test]
    fn a_mask_bounds_what_shows_inside_it_and_nothing_outside() {
        let (content, cut) = (square(0.0), square(8.0));
        assert_eq!(across(&masked(&content, &cut, false)), Some((3.0, 5.0)));
        assert_eq!(across(&masked(&content, &cut, true)), Some((-5.0, 5.0)));
        assert_eq!(across(&masked(&content, &square(20.0), false)), None);
    }

    /// Review of #517: cut by the geometry of a stroke whose width counts pixels, what shows
    /// under its width had no bounds.
    #[test]
    fn a_stroke_in_pixels_cuts_no_bounds_away() {
        let line = |y: f64| {
            let path = Path::rectangle(Rect::new(Point::new(-9.0, y), Point::new(3.0, y)));
            Arc::new(LayerValue::ViewStroke(ViewStroke {
                object: None,
                geometry: Arc::new(path.contours()),
                style: Arc::new(StrokeStyle::default()),
                color: LinearRgba::new(0.0, 0.0, 0.0, 1.0),
                opacity: 1.0,
            }))
        };
        let content = square(0.0);
        // Where both meet by their geometry; else the content's.
        assert_eq!(
            across(&masked(&content, &line(0.0), false)),
            Some((-5.0, 3.0))
        );
        assert_eq!(
            across(&masked(&content, &line(-6.0), false)),
            Some((-5.0, 5.0))
        );
        assert_eq!(
            across(&masked(&line(-6.0), &content, false)),
            Some((-9.0, 3.0))
        );
        let hidden = masked(&content, &masked(&line(0.0), &square(50.0), false), false);
        assert_eq!(across(&masked(&hidden, &square(50.0), false)), None);
    }

    #[test]
    fn a_layer_s_masks_aside_its_bounds_are_whole() {
        let (content, cut) = (square(0.0), square(50.0));
        let away = masked(&content, &cut, false);
        assert_eq!(across(&away), None);
        assert_eq!(uncut_bounds(&away), layer_bounds(&content));
        let clipping = merged(&[Arc::clone(&cut), masked(&content, &cut, false)]);
        let uncut = uncut_bounds(&clipping).map(|bounds| (bounds.min.x, bounds.max.x));
        assert_eq!(uncut, Some((-5.0, 55.0)));
        assert_eq!(uncut_bounds(&LayerValue::Empty), None);
    }

    #[test]
    fn only_the_very_layer_below_is_read_once() {
        let (below, other, top) = (square(0.0), square(8.0), square(6.0));
        let over_it = merged(&[Arc::clone(&below), masked(&top, &below, false)]);
        let over_another = merged(&[Arc::clone(&below), masked(&top, &other, false)]);
        assert_eq!(across(&over_it), Some((-5.0, 5.0)));
        assert_eq!(across(&over_another), Some((-5.0, 11.0)));
        // The merge, the square, the mask and its content; another coverage besides.
        let one = weight(&below);
        assert_eq!(weight(&over_it), 1 + one + 1 + one);
        assert_eq!(weight(&over_another), 1 + one + 1 + one + one);
        // Cut by the outline of its single fill, which stands for it.
        let LayerValue::Draw(draw) = below.as_ref() else {
            panic!("a fill");
        };
        let by_outline = |outline: &Arc<Contours>| {
            let cut = LayerValue::Mask {
                content: Arc::clone(&top),
                coverage: Arc::new(CoverageValue::Outline {
                    outline: Arc::clone(outline),
                    rule: FillRule::NonZero,
                }),
                invert: false,
            };
            weight(&merged(&[Arc::clone(&below), Arc::new(cut)]))
        };
        assert_eq!(by_outline(&draw.outline), weight(&over_it));
        let same = Arc::new(Contours::clone(&draw.outline));
        assert_eq!(by_outline(&same), weight(&over_it) + 4);
        // Outside it, a mask is no clip: counted whole.
        let outside = merged(&[Arc::clone(&below), masked(&top, &below, true)]);
        assert_eq!(across(&outside), Some((-5.0, 11.0)));
    }

    #[test]
    fn clips_nested_in_what_clips_take_no_longer_with_each_level() {
        let mut layer = square(0.0);
        for _ in 0..64 {
            layer = Arc::new(merged(&[
                Arc::clone(&layer),
                masked(&square(1.0), &layer, false),
                masked(&square(2.0), &layer, false),
            ]));
        }
        assert_eq!(across(&layer), Some((-5.0, 5.0)));
        let level = 1 + 2 * (1 + weight(&square(0.0)));
        assert_eq!(weight(&layer), weight(&square(0.0)) + 64 * level);
    }
}
