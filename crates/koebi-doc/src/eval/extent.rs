//! What a layer takes: the bounds of what it shows ([`layer_bounds`]), and what its copies weigh
//! ([`weight`]).
//!
//! Layers are shared: what an object clips is cut by the layer below it, the same one for each
//! ([`super::clipped_over`]), and that layer may be such a merge itself. Read once for each, it
//! would count as often, and groups nested in what groups clip would take longer with each level
//! than the last ones together. So a merge's layers read it once ([`over`]).

use std::sync::Arc;

use koebi_geom::{Contours, Rect};

use super::{CoverageValue, LayerValue};

/// The bounds of what `layer` shows, in the world ([`super::Evaluator::bounds`]); `None` when it
/// shows nothing.
pub(super) fn layer_bounds(layer: &LayerValue) -> Option<Rect> {
    match layer {
        LayerValue::Empty => None,
        LayerValue::Draw(draw) => shown(draw.outline.bounds()),
        LayerValue::ViewStroke(stroke) => shown(stroke.geometry.bounds()),
        LayerValue::Pattern(pattern) => shown(pattern.bounds),
        LayerValue::Instanced(instanced) => shown(instanced.bounds.transformed(instanced.frame)),
        LayerValue::Merge(layers) => {
            let mut below: Option<(&Arc<LayerValue>, Option<Rect>)> = None;
            (layers.iter())
                .filter_map(|(layer, _)| {
                    if let Some((base, bounds)) = below
                        && let Some(content) = over(base, layer)
                    {
                        return within(layer_bounds(content), bounds);
                    }
                    let bounds = layer_bounds(layer);
                    below = Some((layer, bounds));
                    bounds
                })
                .reduce(Rect::union)
        }
        LayerValue::Blend {
            backdrop, source, ..
        } => [backdrop, source]
            .into_iter()
            .filter_map(|layer| layer_bounds(layer))
            .reduce(Rect::union),
        LayerValue::Mask {
            content,
            coverage,
            invert,
        } => {
            let content = layer_bounds(content)?;
            // Shown only inside its coverage: where both are.
            match coverage.as_ref() {
                _ if *invert => Some(content),
                CoverageValue::Outline { outline, .. } => {
                    within(Some(content), Some(outline.bounds()))
                }
                CoverageValue::Layer(layer) => within(Some(content), layer_bounds(layer)),
            }
        }
    }
}

/// `bounds`, unless they hold nothing.
fn shown(bounds: Rect) -> Option<Rect> {
    (!bounds.is_empty()).then_some(bounds)
}

/// The bounds of what lies in both.
fn within(content: Option<Rect>, coverage: Option<Rect>) -> Option<Rect> {
    shown(content?.intersection(coverage?))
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
/// what it draws; `None` for any other layer.
fn over<'a>(base: &Arc<LayerValue>, layer: &'a LayerValue) -> Option<&'a LayerValue> {
    match layer {
        LayerValue::Mask {
            content,
            coverage,
            invert: false,
        } if matches!(coverage.as_ref(), CoverageValue::Layer(cut) if Arc::ptr_eq(cut, base)) => {
            Some(content)
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use koebi_core::LinearRgba;
    use koebi_geom::{FillRule, Path, Point, Vector};

    use super::super::Draw;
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
