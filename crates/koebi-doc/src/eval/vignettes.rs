//! Vignettes ([`Previewer::vignette`]): what one paint paints, on a swatch of its own, as a
//! list's row shows it small.
//!
//! - **Swatches** say what the paint looks like, not where: a fill covers a square; a pattern,
//!   or an instanced fill on a grid, one cell of its lattice around a motif small beside its
//!   spacing, zoomed in on, else two by two, every motif whole in the middle of its cell;
//!   scattered elements a square a few of their distances wide, or with room for
//!   [`COUNTED`] of them at most, a sample of a larger count;
//!   a stroke runs along an S curve [`WIDTHS`] of its widths long, so that every stroke shows
//!   as thick in its cell (its width is a field's to say), in document units whatever its own.
//! - **Over nothing:** the paint keeps its opacity but composites normally, as a blend mode
//!   shows nothing of its own over a transparent page.
//! - **Muted paints** show what they would paint: the paint's output as it is unmuted
//!   ([`super::UNMUTED`]), cached as every other output is.
//! - **Kept** while the paint gives the same value: asking again gives the same program,
//!   revision included, and allocates nothing.

use std::sync::Arc;

use koebi_geom::{Anchor, Path, Point, Rect, Spacing, Spline, Subpath, Vector};

use super::extent::uncut_bounds;
use super::{Evaluator, LayerValue, Out, PaintValue, Previewer, Program, UNMUTED, kept, paints};
use crate::graph::{MergeEntry, NodeId};
use crate::instanced::{InstancedRecipe, Layout, radius};
use crate::value::{BlendMode, StrokeUnits};

/// The side of a fill's swatch, and of any other's that its paint does not size, in document
/// units.
const SWATCH: f64 = 24.0;
/// How many of its widest distances between points a scattered fill's swatch spans.
const DISTANCES: f64 = 4.0;
/// How many elements counted by number a swatch shows at most: a sample of a larger count,
/// which no area to fill makes denser there.
const COUNTED: usize = 16;
/// How much of a swatch scattered elements counted by number cover, about.
const COVERED: f64 = 0.25;
/// How many of its widths long a stroke's swatch is.
const WIDTHS: f64 = 6.0;
/// Where an S curve's handles reach, as a part of its side.
const HANDLE: f64 = 0.6;

/// A paint's last vignette, and the paint it was made from.
#[derive(Clone, Debug)]
pub(super) struct Vignette {
    paint: Arc<PaintValue>,
    program: Option<Arc<Program>>,
}

impl Previewer<'_> {
    /// What paint node `paint` paints, as a program of its own ([`Program::page`] is the paint)
    /// over a transparent page that fits its swatch; a muted paint, what it would paint. `None`
    /// when it paints nothing (a pattern without a motif), or is not a paint.
    ///
    /// Asking again when the paint gives the same value gives the same program, revision
    /// included, and allocates nothing: the canvas draws it again only when it changed.
    pub fn vignette(&mut self, paint: NodeId) -> Option<Arc<Program>> {
        let Self { evaluator, context } = self;
        if !paints::is_paint(context.graph(), paint) {
            return None;
        }
        let Out::Paint(value) = evaluator.pull(context, paint, UNMUTED).0 else {
            return None;
        };
        if let Some(last) = evaluator.vignettes.get(&paint)
            && Arc::ptr_eq(&last.paint, &value)
        {
            return last.program.clone();
        }
        let program = evaluator.swatched(paint, &value);
        // The same drawing again, as after a mute turned off and on: the same revision.
        let last = evaluator.vignettes.get(&paint).map(|last| &last.program);
        let program = kept(last, program);
        evaluator.vignettes.insert(
            paint,
            Vignette {
                paint: value,
                program: program.clone(),
            },
        );
        program
    }
}

impl Evaluator {
    /// What `paint` paints on its swatch, as a program of its own ([`Program::page`] is `page`):
    /// a vignette's ([`Previewer::vignette`]). `None` when it paints nothing.
    pub(super) fn swatched(&mut self, page: NodeId, paint: &PaintValue) -> Option<Arc<Program>> {
        let (area, shown) = swatch(paint);
        let area = Arc::new(area.contours());
        let shown = shown.as_ref().unwrap_or(paint);
        let (layer, entry) = self.paint_layer(page, &area, shown, None)?;
        let entry = MergeEntry {
            blend: BlendMode::Normal,
            ..entry
        };
        let layer = Arc::new(LayerValue::Merge(vec![(layer, entry)]));
        self.fitted(page, &layer)
    }
}

/// The swatch `paint` is shown on, and the paint shown when it is not `paint` itself: a stroke
/// in pixels, shown in document units; a sample of elements counted by number.
fn swatch(paint: &PaintValue) -> (Path, Option<PaintValue>) {
    match paint {
        PaintValue::Fill { .. } => (square(Point::ORIGIN, SWATCH), None),
        PaintValue::Pattern {
            motif,
            spacing,
            phase,
            scale,
            ..
        } => {
            // As wide as its farthest corner from its origin both ways, whatever it turns. Its
            // masks do not cut it: the canvas repeats it whole.
            let reach = motif
                .as_deref()
                .and_then(uncut_bounds)
                .map_or(0.0, |bounds| {
                    let corners = [
                        bounds.min,
                        bounds.max,
                        Point::new(bounds.min.x, bounds.max.y),
                        Point::new(bounds.max.x, bounds.min.y),
                    ];
                    corners
                        .iter()
                        .map(|corner| corner.x.hypot(corner.y))
                        .fold(0.0, f64::max)
                });
            let origin = Point::new(phase.x, phase.y);
            let extent = 2.0 * reach * scale.abs();
            (tiles(origin, widest(*spacing), extent), None)
        }
        PaintValue::Instanced { recipe, .. } => {
            let (area, sample) = instanced_swatch(recipe);
            let shown = sample.map(|sample| {
                let mut shown = paint.clone();
                if let PaintValue::Instanced { recipe, .. } = &mut shown {
                    *recipe = Arc::new(sample);
                }
                shown
            });
            (area, shown)
        }
        PaintValue::Stroke { style, units, .. } => {
            let length = WIDTHS * style.width.abs();
            let length = if length.is_finite() && length > 0.0 {
                length
            } else {
                SWATCH
            };
            let shown = (*units == StrokeUnits::Viewport).then(|| {
                let mut shown = paint.clone();
                if let PaintValue::Stroke { units, .. } = &mut shown {
                    *units = StrokeUnits::Document;
                }
                shown
            });
            (s_curve(length), shown)
        }
    }
}

/// The square of `side` around `center`; of a swatch's own side for a side of no size.
fn square(center: Point, side: f64) -> Path {
    let side = if side.is_finite() && side > 0.0 {
        side
    } else {
        SWATCH
    };
    let half = side * 0.5;
    let min = Point::new(center.x - half, center.y - half);
    Path::rectangle(Rect::new(min, Point::new(min.x + side, min.y + side)))
}

/// The widest of a lattice's spacings.
fn widest(spacing: Vector) -> f64 {
    spacing.x.abs().max(spacing.y.abs())
}

/// The swatch of a lattice `spacing` apart whose point `origin` bears a motif `extent` wide:
/// the cell around it, zoomed in on a motif small beside the spacing, else two by two, each
/// motif whole in the middle of its cell.
fn tiles(origin: Point, spacing: f64, extent: f64) -> Path {
    if !(spacing.is_finite() && spacing > 0.0) {
        return square(origin, SWATCH);
    }
    if extent * 2.0 < spacing {
        return square(origin, spacing);
    }
    let half = spacing * 0.5;
    square(Point::new(origin.x + half, origin.y + half), spacing * 2.0)
}

/// The swatch of an instanced fill, and the recipe it shows when it is not `recipe`: its
/// grid's lattice ([`tiles`]), a few of its widest distances between scattered points, or room
/// for its counted elements to cover about a quarter of it, [`COUNTED`] of them at most.
fn instanced_swatch(recipe: &InstancedRecipe) -> (Path, Option<InstancedRecipe>) {
    // The widest element, both ways from its center.
    let reach = recipe
        .settings
        .elements
        .iter()
        .filter(|element| element.enabled)
        .map(radius)
        .fold(0.0, f64::max)
        * 2.0;
    match recipe.layout {
        // Its lattice's origin bears a pose; a triangular one is as wide as its first axis.
        Layout::Grid {
            spacing,
            triangular,
            ..
        } => {
            let pitch = if triangular {
                spacing.x.abs()
            } else {
                widest(spacing)
            };
            (tiles(Point::ORIGIN, pitch, reach), None)
        }
        Layout::Scatter {
            spacing: Spacing::Distance { min, max },
            ..
        } => (
            square(Point::ORIGIN, DISTANCES * min.abs().max(max.abs())),
            None,
        ),
        Layout::Scatter {
            spacing: Spacing::Count(count),
            avoid_collisions,
        } => {
            let shown = count.clamp(1, COUNTED);
            #[allow(clippy::cast_precision_loss, reason = "a few elements")]
            let area = reach * reach * shown as f64 / COVERED;
            let sample = (count > COUNTED).then(|| InstancedRecipe {
                layout: Layout::Scatter {
                    spacing: Spacing::Count(COUNTED),
                    avoid_collisions,
                },
                ..recipe.clone()
            });
            (square(Point::ORIGIN, area.sqrt()), sample)
        }
    }
}

/// A curve from the bottom left corner of a square of `side` to its top right one, leaving
/// and reaching them level: what a stroke's swatch follows, its caps at both ends.
fn s_curve(side: f64) -> Path {
    let handle = Vector::new(side * HANDLE, 0.0);
    let start = Anchor {
        handle_out: Some(handle),
        ..Anchor::corner(Point::new(0.0, side))
    };
    let end = Anchor {
        handle_in: Some(-handle),
        ..Anchor::corner(Point::new(side, 0.0))
    };
    Path {
        subpaths: vec![Subpath {
            anchors: vec![start, end],
            closed: false,
            spline: Spline::Bezier,
        }],
    }
}

#[cfg(test)]
mod tests {
    use koebi_core::LinearRgba;

    use super::*;
    use crate::instanced::{InstancedElement, InstancedSettings};
    use crate::value::{PatternAnchor, PatternClip};

    fn recipe_of(elements: Vec<InstancedElement>) -> InstancedRecipe {
        InstancedRecipe {
            layout: Layout::Scatter {
                spacing: Spacing::Count(1),
                avoid_collisions: false,
            },
            rotation_jitter: 0.0,
            seed: 0,
            rotation: 0.0,
            settings: Arc::new(InstancedSettings {
                elements,
                lines: Vec::new(),
            }),
            color: LinearRgba::new(0.0, 0.0, 0.0, 1.0),
        }
    }

    fn scattered_by(spacing: Spacing, elements: Vec<InstancedElement>) -> PaintValue {
        PaintValue::Instanced {
            recipe: Arc::new(InstancedRecipe {
                layout: Layout::Scatter {
                    spacing,
                    avoid_collisions: false,
                },
                ..recipe_of(elements)
            }),
            clip: PatternClip::Contour,
            anchor: PatternAnchor::default(),
            opacity: 1.0,
            blend: BlendMode::Normal,
        }
    }

    fn side(paint: &PaintValue) -> f64 {
        swatch(paint).0.contours().bounds().width()
    }

    #[test]
    fn a_lattice_s_swatch_zooms_in_on_a_small_motif_and_shows_four_whole_others() {
        let origin = Point::new(3.0, 1.0);
        // Small: the cell around it.
        let bounds = tiles(origin, 10.0, 4.0).contours().bounds();
        assert_eq!(
            (bounds.min, bounds.max),
            (Point::new(-2.0, -4.0), Point::new(8.0, 6.0))
        );
        // Half the spacing or more: the cells of it and three of its neighbors.
        let bounds = tiles(origin, 10.0, 5.0).contours().bounds();
        assert_eq!(
            (bounds.min, bounds.max),
            (Point::new(-2.0, -4.0), Point::new(18.0, 16.0))
        );
        // No spacing: a swatch's own square.
        assert_eq!(tiles(origin, 0.0, 5.0).contours().bounds().width(), SWATCH);
    }

    #[test]
    fn scattered_points_get_room_by_their_distances_or_their_count() {
        let circle = |radius: f64, enabled: bool| InstancedElement {
            size: [radius, 0.0, 0.0],
            enabled,
            ..InstancedElement::default()
        };
        let by_distance = Spacing::Distance { min: 2.0, max: 5.0 };
        assert_eq!(
            side(&scattered_by(by_distance, vec![circle(1.0, true)])),
            20.0
        );
        // 16 circles of diameter 4 cover a quarter of a square of 32: its disabled element
        // does not count.
        let elements = vec![circle(2.0, true), circle(9.0, false)];
        assert_eq!(
            side(&scattered_by(Spacing::Count(16), elements.clone())),
            32.0
        );
        // A thousand: a sample of 16, as large.
        let many = scattered_by(Spacing::Count(1000), elements);
        assert_eq!(side(&many), 32.0);
        let Some(PaintValue::Instanced { recipe, .. }) = swatch(&many).1 else {
            panic!("a sample");
        };
        assert!(matches!(
            recipe.layout,
            Layout::Scatter {
                spacing: Spacing::Count(COUNTED),
                ..
            }
        ));
        // Nothing to size it by: a swatch's own side.
        assert_eq!(side(&scattered_by(Spacing::Count(16), Vec::new())), SWATCH);
        let nowhere = Spacing::Distance {
            min: f64::INFINITY,
            max: 1.0,
        };
        assert_eq!(side(&scattered_by(nowhere, Vec::new())), SWATCH);
    }

    #[test]
    fn a_triangular_grid_is_sized_by_its_first_axis_alone() {
        let grid = |triangular| PaintValue::Instanced {
            recipe: Arc::new(InstancedRecipe {
                layout: Layout::Grid {
                    spacing: Vector::new(10.0, 50.0),
                    angles: Vector::ZERO,
                    triangular,
                    jitter: 0.0,
                },
                ..recipe_of(Vec::new())
            }),
            clip: PatternClip::Contour,
            anchor: PatternAnchor::default(),
            opacity: 1.0,
            blend: BlendMode::Normal,
        };
        assert_eq!(side(&grid(true)), 10.0);
        assert_eq!(side(&grid(false)), 50.0);
    }

    #[test]
    fn every_kind_s_outputs_lie_below_the_unmuted_and_shown_ones() {
        for kind in crate::kinds::ALL {
            assert!(kind.output_count() < UNMUTED, "{}", kind.id);
        }
    }

    #[test]
    fn a_removed_paint_s_vignette_is_forgotten() {
        let (mut doc, page) = crate::ops::new_document().unwrap();
        let shape = crate::ops::Shape::Rectangle(Vector::new(4.0, 4.0));
        let square = crate::ops::add_shape(&mut doc, page.stack, shape).unwrap();
        let stroke = crate::ops::add_stroke(&mut doc, square).unwrap();
        let mut evaluator = Evaluator::new();
        evaluator.programs(&doc);
        assert!(evaluator.previewer(&doc).vignette(stroke).is_some());
        assert!(evaluator.vignettes.contains_key(&stroke));
        crate::ops::remove_paint(&mut doc, square, stroke).unwrap();
        evaluator.programs(&doc);
        assert!(!evaluator.vignettes.contains_key(&stroke));
    }

    #[test]
    fn a_stroke_s_curve_crosses_its_square_corner_to_corner() {
        let path = s_curve(30.0);
        let bounds = path.contours().bounds();
        assert_eq!(bounds.min, Point::ORIGIN);
        assert_eq!(bounds.max, Point::new(30.0, 30.0));
        assert!(!path.subpaths[0].closed);
    }
}
