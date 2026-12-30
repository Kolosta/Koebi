//! [`Frame`]: what one view of a document's pages draws, built on the CPU for the GPU and for
//! the reference alike.
//!
//! - **The script**, kept while the pages' programs keep their revisions: each page's
//!   background at its place, then its steps, walked into layers to draw and the groups that
//!   composite them ([`Op`]). A merge that blends one
//!   of its layers in another mode than Normal draws in a group of its own, so that a blend
//!   reaches only what lies below it in its merge; a layer drawn at an opacity, or in another
//!   mode, gets a group too, unless it is a single draw at an opacity, which its color takes. A
//!   mask draws its content and its coverage in two groups, the content then shown where the
//!   coverage is.
//! - **The instances**: one per cell the view shows, layer after layer, their records in the
//!   [`CellStore`]. Strokes in pixels are outlined at the view's zoom level by
//!   [`ViewStrokes`].

use std::borrow::Borrow;
use std::ops::Range;
use std::sync::Arc;

use koebi_core::Extent;
use koebi_doc::eval::{Draw, Lattice, Program, Step, StepCoverage, StepId, ViewStroke};
use koebi_doc::{BlendMode, NodeId};
use koebi_geom::{Contours, FillRule, Path, Point, Rect, StrokeStyle, Vector};
use koebi_gpu::{Pod, TextureRegion};

use crate::pick::{Drawn, Masks, PickCoverage, PickIndex, PickMask, Shape};
use crate::store::{CellStore, Full, PreparedCell};
use crate::strokes::{Level, ViewStrokes};
use crate::view::View;

/// GPU layout of one cell's instance. Must match the inputs of `shaders/canvas.vert`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[repr(C)]
pub(crate) struct CellInstance {
    /// The part of the cell's square the outline may cover, on the target: `x0, y0, x1, y1`,
    /// physical pixels.
    pub(crate) rect: [f32; 4],
    /// The cell's origin on the target, the pixels per side of the cell, and its record.
    pub(crate) map: [f32; 4],
    /// Its paint, linear light, premultiplied.
    pub(crate) color: [f32; 4],
    /// 1 for the even-odd rule, the margin over the cell's size, the cell's sides per pixel
    /// (the inverse of `map[2]`, from f64), unused.
    pub(crate) params: [f32; 4],
}

// SAFETY: `repr(C)` struct of four `[f32; 4]` arrays: 64 bytes with no padding, and every bit
// pattern is a valid value.
unsafe impl Pod for CellInstance {}
const _: () = assert!(size_of::<CellInstance>() == 64);

/// The layers and instances of one view of a document's pages. Kept from render to render: its
/// storage stays, and its layers while the pages' revisions do.
#[derive(Debug, Default)]
pub(crate) struct Frame {
    /// The revisions of the programs the layers come from, in order.
    revisions: Vec<u64>,
    /// Where each page's layers start, and the bounds its content shows in when it clips.
    clips: Vec<(usize, Option<Rect>)>,
    /// The layers, in the order the script draws them.
    layers: Vec<Layer>,
    /// The layers of the patterns' motifs, mapped by their lattices' motif transforms.
    motifs: Vec<MotifLayer>,
    /// The cells of one pattern's motif layers while its instances are made: kept.
    motif_cells: Vec<PreparedCell>,
    /// Each motif layer's cells in `motif_cells`, bounds, paint and rule: kept.
    motif_spans: Vec<(Range<usize>, Rect, [f32; 4], FillRule)>,
    /// What the view draws: layers and groups, in order.
    pub(crate) script: Vec<Op>,
    /// The instances of each layer: those of layer `i` are `instances[ranges[i]]`.
    pub(crate) ranges: Vec<Range<u32>>,
    /// The pixels each group may draw, group `k` being the `k`-th [`Op::Push`]: what its target
    /// clears and composites, nothing outside it.
    pub(crate) areas: Vec<TextureRegion>,
    /// The groups open while the areas are found, with what they drew so far.
    open: Vec<(usize, TextureRegion)>,
    /// The zoom level its strokes in pixels were last outlined at.
    level: Option<Level>,
    /// The outlines of the pages' backgrounds, and the bounds each was made for.
    pages: Vec<(Rect, Arc<Contours>)>,
    /// One instance per cell shown, in drawing order.
    pub(crate) instances: Vec<CellInstance>,
    /// The view of the last build.
    view: Option<View>,
    /// The masks layers lie in, for picking.
    masks: Vec<PickMask>,
    /// The innermost mask each layer lies in, by layer.
    inside: Vec<Option<u32>>,
    /// The outline each layer drew, by layer: where the masks made of layers cover.
    shapes: Vec<Option<Shape>>,
    /// The layers in sight that paint an object, as drawn: what picking tests.
    drawn: Vec<Drawn>,
    /// Their bounds over the view, filed at the first pick after a build.
    index: PickIndex,
}

impl Frame {
    /// Whether its layers come from `pages`, revision for revision.
    pub(crate) fn gathered<P: Borrow<Program>>(&self, pages: &[P]) -> bool {
        self.revisions.len() == pages.len()
            && self
                .revisions
                .iter()
                .zip(pages)
                .all(|(revision, page)| *revision == page.borrow().revision())
    }

    /// The instances of `pages` seen by `view`, page after page, their cells taken from `store`
    /// or prepared into it, the outlines of strokes in pixels from `strokes`. Each instance
    /// covers the part of its cell's square that lies within the view and within a pixel of its
    /// outline's bounds: past those, the outline covers nothing.
    ///
    /// Fails when the store has no room for the cells; the instances are then incomplete.
    pub(crate) fn build<P: Borrow<Program>>(
        &mut self,
        pages: &[P],
        view: &View,
        store: &mut CellStore,
        strokes: &mut ViewStrokes,
    ) -> Result<(), Full> {
        if !self.gathered(pages) {
            self.gather(pages);
        }
        self.instances.clear();
        self.ranges.clear();
        self.shapes.clear();
        self.drawn.clear();
        self.index.invalidate();
        self.view = Some(*view);
        if !view.is_valid() {
            self.ranges.resize(self.layers.len(), 0..0);
            return Ok(());
        }
        let octave = view.octave();
        let area = view.area();
        let level = Level::follow(self.level, view.zoom);
        self.level = Some(level);
        let count =
            |instances: &Vec<CellInstance>| u32::try_from(instances.len()).unwrap_or(u32::MAX);
        let mut clip = None;
        let mut clips = self.clips.iter().peekable();
        for (index, layer) in self.layers.iter().enumerate() {
            while let Some(&&(first, page)) = clips.peek()
                && first <= index
            {
                clip = page;
                clips.next();
            }
            let start = count(&self.instances);
            if let Layer::Pattern {
                motifs,
                lattice,
                bounds,
                object,
                pick,
            } = layer
            {
                let drew = pattern(
                    Pattern {
                        motifs: &self.motifs[motifs.clone()],
                        lattice: *lattice,
                        bounds: *bounds,
                    },
                    view,
                    level,
                    store,
                    strokes,
                    Kept {
                        cells: &mut self.motif_cells,
                        spans: &mut self.motif_spans,
                        instances: &mut self.instances,
                    },
                )?;
                let within = self.inside.get(index).copied().flatten();
                if let Some(object) = object
                    && drew
                {
                    self.drawn.push(Drawn {
                        outline: Arc::clone(pick),
                        rule: FillRule::NonZero,
                        bounds: *bounds,
                        object: *object,
                        clip,
                        within,
                    });
                }
                self.shapes.push(drew.then(|| Shape {
                    outline: Arc::clone(pick),
                    rule: FillRule::NonZero,
                    bounds: *bounds,
                }));
                self.ranges.push(start..count(&self.instances));
                continue;
            }
            let stroked;
            let (outline, rule, color, object) = match layer {
                Layer::Fill {
                    outline,
                    rule,
                    color,
                    object,
                } => (outline, *rule, color, *object),
                Layer::Stroke {
                    geometry,
                    style,
                    color,
                    object,
                } => {
                    let Some(outline) = strokes.outline(geometry, style, level, area) else {
                        self.shapes.push(None);
                        self.ranges.push(start..start);
                        continue;
                    };
                    stroked = outline;
                    (&stroked, FillRule::NonZero, color, *object)
                }
                Layer::Pattern { .. } => continue,
            };
            let (bounds, cells) = store.cells(outline, octave, area)?;
            let drew = !cells.is_empty();
            if let Some(object) = object
                && drew
            {
                self.drawn.push(Drawn {
                    outline: Arc::clone(outline),
                    rule,
                    bounds,
                    object,
                    clip,
                    within: self.inside.get(index).copied().flatten(),
                });
            }
            self.shapes.push(drew.then(|| Shape {
                outline: Arc::clone(outline),
                rule,
                bounds,
            }));
            emit(
                &mut self.instances,
                view,
                cells,
                Placed {
                    bounds,
                    offset: Vector::ZERO,
                    color: *color,
                    rule,
                },
            );
            self.ranges.push(start..count(&self.instances));
        }
        self.find_areas(view.extent);
        Ok(())
    }

    /// The pixels layer `layer` draws: the bounds of its instances.
    fn layer_area(&self, layer: usize, extent: Extent) -> TextureRegion {
        let range = self.ranges.get(layer).cloned().unwrap_or(0..0);
        let instances = &self.instances[range.start as usize..range.end as usize];
        let bounds = instances
            .iter()
            .fold(None, |bounds: Option<[f32; 4]>, instance| {
                let [x0, y0, x1, y1] = instance.rect;
                Some(match bounds {
                    Some([a, b, c, d]) => [a.min(x0), b.min(y0), c.max(x1), d.max(y1)],
                    None => instance.rect,
                })
            });
        bounds.map_or(EMPTY, |bounds| pixels_of(bounds, extent))
    }

    /// The area of every group: what its layers and its groups draw.
    fn find_areas(&mut self, extent: Extent) {
        self.areas.clear();
        self.open.clear();
        for at in 0..self.script.len() {
            let drawn = match self.script[at] {
                Op::Draw(layer) => self.layer_area(layer, extent),
                Op::Push => {
                    self.areas.push(EMPTY);
                    self.open.push((self.areas.len() - 1, EMPTY));
                    continue;
                }
                Op::Pop { .. } => match self.open.pop() {
                    Some((group, area)) => {
                        self.areas[group] = area;
                        area
                    }
                    None => EMPTY,
                },
                Op::PopMask { invert } => {
                    let (Some((mask, covered)), Some((content, drawn))) =
                        (self.open.pop(), self.open.pop())
                    else {
                        continue;
                    };
                    self.areas[content] = drawn;
                    // Inverted, the coverage is read wherever the content is: cleared there.
                    if invert {
                        self.areas[mask] = union(covered, drawn);
                        drawn
                    } else {
                        self.areas[mask] = covered;
                        intersection(covered, drawn)
                    }
                }
            };
            if let Some((_, area)) = self.open.last_mut() {
                *area = union(*area, drawn);
            }
        }
        // Groups a corrupt script left open keep what they drew.
        while let Some((group, area)) = self.open.pop() {
            self.areas[group] = area;
        }
    }

    /// The topmost object drawn at `pixel` of the last build's target, within `tolerance`
    /// pixels of its edges ([`crate::pick`]).
    pub(crate) fn pick(&mut self, pixel: [f64; 2], tolerance: f64) -> Option<NodeId> {
        let view = self.view.filter(|view| view.is_valid())?;
        let masks = Masks {
            list: &self.masks,
            shapes: &self.shapes,
            inside: &self.inside,
        };
        self.index
            .pick((&self.drawn, masks), &view, pixel, tolerance)
    }

    /// Walks `pages` into layers and the script that draws them: for each page, its background
    /// at its place, then its root.
    fn gather<P: Borrow<Program>>(&mut self, pages: &[P]) {
        self.layers.clear();
        self.motifs.clear();
        self.script.clear();
        self.masks.clear();
        self.inside.clear();
        self.clips.clear();
        self.revisions.clear();
        // The outlines of pages no longer shown go; those still shown are kept.
        self.pages
            .retain(|(bounds, _)| pages.iter().any(|page| page.borrow().bounds() == *bounds));
        for page in pages {
            let program = page.borrow();
            self.revisions.push(program.revision());
            self.clips.push((self.layers.len(), program.clip()));
            let background = program.background();
            if background.a > 0.0 {
                let bounds = program.bounds();
                let kept = self.pages.iter().find(|(made_for, _)| *made_for == bounds);
                let outline = if let Some((_, outline)) = kept {
                    Arc::clone(outline)
                } else {
                    let outline = Arc::new(Path::rectangle(bounds).contours());
                    self.pages.push((bounds, Arc::clone(&outline)));
                    outline
                };
                self.script.push(Op::Draw(self.layers.len()));
                self.layers.push(Layer::Fill {
                    outline,
                    rule: FillRule::NonZero,
                    color: premultiplied(background, 1.0),
                    object: None,
                });
                self.inside.push(None);
            }
            if let Some(root) = program.root() {
                Walk {
                    program,
                    layers: &mut self.layers,
                    motifs: &mut self.motifs,
                    script: &mut self.script,
                    masks: &mut self.masks,
                    inside: &mut self.inside,
                    within: None,
                    covering: 0,
                }
                .step(root, 0, false);
            }
        }
    }
}

/// One operation of a view's script, run in order over a stack of targets: the view's own at
/// the bottom, groups above it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Op {
    /// Draws layer `n` over the current target.
    Draw(usize),
    /// Starts a group: a new target, transparent, becomes the current one.
    Push,
    /// Ends a group: its target is composited onto the one below in `mode` at `opacity`, which
    /// becomes the current one again.
    Pop { mode: BlendMode, opacity: f32 },
    /// Ends a mask: the current target holds the coverage, the one below the content. The
    /// content is composited over the target below both where the coverage's alpha is (or is
    /// not, when inverted).
    PopMask { invert: bool },
}

/// The most motifs one pattern draws in a view: past them, the rest of the lattice is left out.
const MAX_MOTIFS: usize = 1 << 18;

/// Where an outline's cells go: their outline's bounds, moved by `offset` (a motif's point),
/// its paint and its rule.
#[derive(Clone, Copy, Debug)]
struct Placed {
    bounds: Rect,
    offset: Vector,
    color: [f32; 4],
    rule: FillRule,
}

/// Appends to `instances` one instance per cell of `cells` placed by `placed` that `view`
/// shows, covering its square within a pixel of the outline's bounds and within the view.
fn emit(instances: &mut Vec<CellInstance>, view: &View, cells: &[PreparedCell], placed: Placed) {
    let size = view.octave().cell_size();
    let area = view.area();
    let pixel = 1.0 / view.zoom;
    let reach = Rect::new(
        placed.bounds.min + placed.offset,
        placed.bounds.max + placed.offset,
    )
    .inflated(pixel)
    .intersection(area);
    if reach.is_empty() {
        return;
    }
    for cell in cells {
        let corner = cell.origin + placed.offset;
        let square = Rect::new(corner, corner + Vector::new(size, size));
        let shown = square.intersection(reach);
        if shown.width() <= 0.0 || shown.height() <= 0.0 {
            continue;
        }
        let (low, high) = (view.to_target(shown.min), view.to_target(shown.max));
        let origin = view.to_target(corner);
        #[allow(
            clippy::cast_possible_truncation,
            clippy::cast_precision_loss,
            reason = "positions near the target in pixels, and a record below 2^24"
        )]
        instances.push(CellInstance {
            rect: [low[0] as f32, low[1] as f32, high[0] as f32, high[1] as f32],
            map: [
                origin[0] as f32,
                origin[1] as f32,
                (view.zoom * size) as f32,
                cell.record as f32,
            ],
            color: placed.color,
            params: [
                f32::from(u8::from(placed.rule == FillRule::EvenOdd)),
                crate::cells::MARGIN,
                (1.0 / (view.zoom * size)) as f32,
                0.0,
            ],
        });
    }
}

/// A pattern to draw: its motif's layers, its lattice and the region its points lie in.
#[derive(Clone, Copy, Debug)]
struct Pattern<'a> {
    motifs: &'a [MotifLayer],
    lattice: Lattice,
    bounds: Rect,
}

/// The storage a pattern's instances are made with, kept from build to build.
struct Kept<'a> {
    cells: &'a mut Vec<PreparedCell>,
    spans: &'a mut Vec<(Range<usize>, Rect, [f32; 4], FillRule)>,
    instances: &'a mut Vec<CellInstance>,
}

/// Appends the instances of `pattern` seen by `view`: its motif drawn whole at every point of
/// its lattice that lies in its region and whose motif reaches the view, point after point.
/// Each motif layer is prepared once, in its own space; its cells are moved to each point.
/// Returns whether it drew anything.
fn pattern(
    pattern: Pattern<'_>,
    view: &View,
    level: Level,
    store: &mut CellStore,
    strokes: &mut ViewStrokes,
    kept: Kept<'_>,
) -> Result<bool, Full> {
    let Kept {
        cells,
        spans,
        instances,
    } = kept;
    cells.clear();
    spans.clear();
    let octave = view.octave();
    let everywhere = Rect::new(
        Point::new(f64::NEG_INFINITY, f64::NEG_INFINITY),
        Point::new(f64::INFINITY, f64::INFINITY),
    );
    let mut reach = Rect::EMPTY;
    for motif in pattern.motifs {
        let stroked;
        let (outline, rule, color) = match motif {
            MotifLayer::Fill {
                outline,
                rule,
                color,
            } => (outline, *rule, *color),
            MotifLayer::Stroke {
                geometry,
                style,
                color,
            } => {
                let Some(outline) = strokes.outline(geometry, style, level, everywhere) else {
                    continue;
                };
                stroked = outline;
                (&stroked, FillRule::NonZero, *color)
            }
        };
        // Prepared whole, in the motif's own space: the view only says which points show.
        let whole = outline.bounds();
        let (bounds, prepared) = store.cells(outline, octave, whole)?;
        let start = cells.len();
        cells.extend_from_slice(prepared);
        spans.push((start..cells.len(), bounds, color, rule));
        reach = reach.union(bounds);
    }
    if spans.is_empty() || reach.is_empty() {
        return Ok(false);
    }
    // The points in the region whose motif, spanning `reach` about them, meets the view.
    let area = view.area();
    let wanted = pattern.bounds.intersection(Rect::new(
        area.min - (reach.max - Point::ORIGIN),
        area.max - (reach.min - Point::ORIGIN),
    ));
    let Lattice { origin, a, b, .. } = pattern.lattice;
    let determinant = a.x * b.y - a.y * b.x;
    if wanted.is_empty() || determinant.abs() < f64::MIN_POSITIVE || !determinant.is_finite() {
        return Ok(false);
    }
    // The lattice coordinates of the region's corners give the steps to walk.
    let steps = |point: Point| {
        let d = point - origin;
        (
            (d.x * b.y - d.y * b.x) / determinant,
            (a.x * d.y - a.y * d.x) / determinant,
        )
    };
    let corners = [
        wanted.min,
        Point::new(wanted.max.x, wanted.min.y),
        wanted.max,
        Point::new(wanted.min.x, wanted.max.y),
    ]
    .map(steps);
    let (mut i0, mut i1, mut j0, mut j1) = (
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::INFINITY,
        f64::NEG_INFINITY,
    );
    for (i, j) in corners {
        i0 = i0.min(i);
        i1 = i1.max(i);
        j0 = j0.min(j);
        j1 = j1.max(j);
    }
    let (i0, i1, j0, j1) = (i0.floor(), i1.ceil(), j0.floor(), j1.ceil());
    if !(i0.is_finite() && i1.is_finite() && j0.is_finite() && j1.is_finite())
        || (i1 - i0 + 1.0) * (j1 - j0 + 1.0) > 4.0 * MAX_MOTIFS as f64
    {
        return Ok(false);
    }
    let mut drawn = 0;
    let mut j = j0;
    while j <= j1 {
        let mut i = i0;
        while i <= i1 {
            let point = origin + a * i + b * j;
            if wanted.contains(point) && drawn < MAX_MOTIFS {
                drawn += 1;
                let offset = point - Point::ORIGIN;
                for (range, bounds, color, rule) in spans.iter() {
                    emit(
                        instances,
                        view,
                        &cells[range.clone()],
                        Placed {
                            bounds: *bounds,
                            offset,
                            color: *color,
                            rule: *rule,
                        },
                    );
                }
            }
            i += 1.0;
        }
        j += 1.0;
    }
    Ok(drawn > 0)
}

/// No pixel.
pub(crate) const EMPTY: TextureRegion = TextureRegion::new(0, 0, 0, 0);

/// The pixels whose centers may lie in `bounds` (`x0, y0, x1, y1`, physical pixels), within a
/// target of `extent`.
fn pixels_of(bounds: [f32; 4], extent: Extent) -> TextureRegion {
    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "pixel coordinates clamped to the target"
    )]
    let clamp = |value: f32, side: u32| value.clamp(0.0, side as f32) as u32;
    #[allow(clippy::cast_precision_loss, reason = "a target's size")]
    let (x0, y0, x1, y1) = (
        clamp(bounds[0].floor(), extent.width),
        clamp(bounds[1].floor(), extent.height),
        clamp(bounds[2].ceil(), extent.width),
        clamp(bounds[3].ceil(), extent.height),
    );
    if x1 > x0 && y1 > y0 {
        TextureRegion::new(x0, y0, x1 - x0, y1 - y0)
    } else {
        EMPTY
    }
}

/// The pixels of either.
pub(crate) fn union(a: TextureRegion, b: TextureRegion) -> TextureRegion {
    if a.is_empty() {
        return b;
    }
    if b.is_empty() {
        return a;
    }
    let (x0, y0) = (a.x.min(b.x), a.y.min(b.y));
    let (x1, y1) = (
        (a.x + a.width).max(b.x + b.width),
        (a.y + a.height).max(b.y + b.height),
    );
    TextureRegion::new(x0, y0, x1 - x0, y1 - y0)
}

/// The pixels of both.
pub(crate) fn intersection(a: TextureRegion, b: TextureRegion) -> TextureRegion {
    let (x0, y0) = (a.x.max(b.x), a.y.max(b.y));
    let (x1, y1) = (
        (a.x + a.width).min(b.x + b.width),
        (a.y + a.height).min(b.y + b.height),
    );
    if x1 > x0 && y1 > y0 {
        TextureRegion::new(x0, y0, x1 - x0, y1 - y0)
    } else {
        EMPTY
    }
}

/// The most light a paint's channel gives, half of what the targets' half floats hold: nodes
/// and colors mixed past 1 have no bound, and an infinity in a target would spread as NaN. Half,
/// as what compositing rounds up must stay finite too. A pixel holds as much in proportion to its
/// alpha, so that what lies over it never adds up past that: `composite.frag` bounds what blend
/// modes make of it alike.
pub(crate) const MOST_LIGHT: f32 = 32_768.0;

/// The premultiplied linear color of `color` at `opacity`, each channel bounded
/// ([`MOST_LIGHT`]) before the opacity; what is no finite number is 0.
#[allow(
    clippy::cast_possible_truncation,
    reason = "an opacity between 0 and 1"
)]
fn premultiplied(color: koebi_core::LinearRgba, opacity: f64) -> [f32; 4] {
    let alpha = f64::from(color.a) * opacity;
    let alpha = if alpha.is_nan() {
        0.0
    } else {
        alpha.clamp(0.0, 1.0) as f32
    };
    let bounded = |channel: f32| {
        if channel.is_finite() {
            channel.clamp(-MOST_LIGHT, MOST_LIGHT) * alpha
        } else {
            0.0
        }
    };
    [bounded(color.r), bounded(color.g), bounded(color.b), alpha]
}

/// One layer of a frame, its paint linear and premultiplied.
#[derive(Clone, Debug)]
enum Layer {
    /// An outline filled under a rule.
    Fill {
        outline: Arc<Contours>,
        rule: FillRule,
        color: [f32; 4],
        object: Option<NodeId>,
    },
    /// A geometry stroked in a style whose lengths count the view's pixels.
    Stroke {
        geometry: Arc<Contours>,
        style: Arc<StrokeStyle>,
        color: [f32; 4],
        object: Option<NodeId>,
    },
    /// Motif layers `motifs` of the frame drawn at every point of a lattice over `bounds`.
    Pattern {
        motifs: Range<usize>,
        lattice: Lattice,
        bounds: Rect,
        object: Option<NodeId>,
        /// The outline picking tests for the object: the region's bounds.
        pick: Arc<Contours>,
    },
}

/// One layer of a pattern's motif, mapped by its lattice's motif transform, its paint linear
/// and premultiplied. A motif's own groups and blend modes draw as plain layers over each
/// other.
#[derive(Clone, Debug)]
enum MotifLayer {
    Fill {
        outline: Arc<Contours>,
        rule: FillRule,
        color: [f32; 4],
    },
    Stroke {
        geometry: Arc<Contours>,
        style: Arc<StrokeStyle>,
        color: [f32; 4],
    },
}

impl Layer {
    /// Its paint.
    #[cfg(test)]
    fn color(&self) -> [f32; 4] {
        match self {
            Self::Fill { color, .. } | Self::Stroke { color, .. } => *color,
            Self::Pattern { .. } => [0.0; 4],
        }
    }
}

/// The most nested steps the program's walk follows, against cycles in a corrupt program.
const MAX_DEPTH: usize = 256;

/// The walk of a program's steps into layers and a script.
struct Walk<'a> {
    program: &'a Program,
    layers: &'a mut Vec<Layer>,
    motifs: &'a mut Vec<MotifLayer>,
    script: &'a mut Vec<Op>,
    /// The masks layers lie in, for picking.
    masks: &'a mut Vec<PickMask>,
    /// The innermost mask each layer lies in, by layer.
    inside: &'a mut Vec<Option<u32>>,
    /// The innermost mask the walk is in the content of.
    within: Option<u32>,
    /// How many coverages the walk is in: what they draw paints no object picking finds, as a
    /// mask is never picked (ADR 0028, *Masks and clips*).
    covering: usize,
}

impl Walk<'_> {
    /// Adds `layer`, in the mask the walk is in, and draws it over the current target.
    fn push(&mut self, layer: Layer) {
        self.layers.push(layer);
        self.inside.push(self.within);
        self.script.push(Op::Draw(self.layers.len() - 1));
    }

    /// `object`, or none inside a coverage.
    const fn picked(&self, object: Option<NodeId>) -> Option<NodeId> {
        if self.covering > 0 { None } else { object }
    }

    /// Draws step `id` over the current target; `fresh` when that target is a group of the
    /// step's own, started for it and transparent, which a merge or a blend needs no other.
    fn step(&mut self, id: StepId, depth: usize, fresh: bool) {
        let Some(step) = self.program.steps().get(id.0) else {
            return;
        };
        if depth > MAX_DEPTH {
            return;
        }
        match step {
            Step::Draw(_) | Step::ViewStroke(_) => self.draw(step, 1.0),
            Step::Pattern {
                object,
                motif,
                lattice,
                bounds,
            } => {
                let start = self.motifs.len();
                self.motif(*motif, 1.0, lattice.motif, depth + 1);
                if self.motifs.len() > start {
                    let pick = Arc::new(Path::rectangle(*bounds).contours());
                    self.push(Layer::Pattern {
                        motifs: start..self.motifs.len(),
                        lattice: *lattice,
                        bounds: *bounds,
                        object: self.picked(*object),
                        pick,
                    });
                }
            }
            Step::Merge(inputs) => {
                // A blend reaches only what lies below it in its own merge.
                let isolated =
                    !fresh && inputs.iter().any(|input| input.blend != BlendMode::Normal);
                if isolated {
                    self.script.push(Op::Push);
                }
                for input in inputs {
                    self.input(input.step, input.blend, input.opacity, false, depth + 1);
                }
                if isolated {
                    self.pop(BlendMode::Normal, 1.0);
                }
            }
            Step::Blend {
                backdrop,
                source,
                mode,
                opacity,
                isolate,
            } => {
                let isolated = !fresh && *mode != BlendMode::Normal;
                if isolated {
                    self.script.push(Op::Push);
                }
                self.step(*backdrop, depth + 1, false);
                self.input(*source, *mode, *opacity, *isolate, depth + 1);
                if isolated {
                    self.pop(BlendMode::Normal, 1.0);
                }
            }
            Step::Mask {
                content,
                coverage,
                invert,
            } => {
                // Its content shows, and is picked, where its coverage lets it.
                let mask = u32::try_from(self.masks.len()).unwrap_or(u32::MAX);
                self.masks.push(PickMask {
                    coverage: match coverage {
                        StepCoverage::Outline { outline, rule } => PickCoverage::Outline {
                            outline: Arc::clone(outline),
                            rule: *rule,
                        },
                        StepCoverage::Layer(_) => PickCoverage::Layers(0..0),
                    },
                    invert: *invert,
                    parent: self.within,
                });
                let outer = self.within.replace(mask);
                self.script.push(Op::Push);
                self.step(*content, depth + 1, true);
                self.within = outer;
                self.script.push(Op::Push);
                match coverage {
                    StepCoverage::Outline { outline, rule } => {
                        self.push(Layer::Fill {
                            outline: Arc::clone(outline),
                            rule: *rule,
                            color: [1.0; 4],
                            object: None,
                        });
                    }
                    StepCoverage::Layer(layer) => {
                        let first = self.layers.len();
                        self.covering += 1;
                        self.step(*layer, depth + 1, true);
                        self.covering -= 1;
                        let index = |at: usize| u32::try_from(at).unwrap_or(u32::MAX);
                        if let Some(made) = self.masks.get_mut(mask as usize) {
                            made.coverage =
                                PickCoverage::Layers(index(first)..index(self.layers.len()));
                        }
                    }
                }
                self.script.push(Op::PopMask { invert: *invert });
            }
        }
    }

    /// Draws step `id` over the current target in `mode` at `opacity`: in place when Normal
    /// and opaque, by its color when a single draw at an opacity, else in a group of its own
    /// (always when `isolated`).
    fn input(&mut self, id: StepId, mode: BlendMode, opacity: f64, isolated: bool, depth: usize) {
        // One that is no number would turn the whole target into NaN: it shows nothing.
        if opacity.is_nan() || opacity <= 0.0 || depth > MAX_DEPTH {
            return;
        }
        let normal = mode == BlendMode::Normal;
        let opaque = (opacity - 1.0).abs() < f64::EPSILON;
        if normal && opaque && !isolated {
            return self.step(id, depth, false);
        }
        if let Some(step @ (Step::Draw(_) | Step::ViewStroke(_))) = self.program.steps().get(id.0)
            && normal
        {
            return self.draw(step, opacity);
        }
        self.script.push(Op::Push);
        self.step(id, depth, true);
        #[allow(
            clippy::cast_possible_truncation,
            reason = "an opacity between 0 and 1"
        )]
        self.pop(mode, opacity.clamp(0.0, 1.0) as f32);
    }

    /// Ends a group, or drops it when it drew nothing.
    fn pop(&mut self, mode: BlendMode, opacity: f32) {
        if self.script.last() == Some(&Op::Push) {
            self.script.pop();
        } else {
            self.script.push(Op::Pop { mode, opacity });
        }
    }

    /// Gathers the draws of motif step `id`, at `opacity`, mapped by `transform`: its groups
    /// flattened, its blend modes drawn as Normal, its masks showing their content.
    fn motif(&mut self, id: StepId, opacity: f64, transform: koebi_geom::Affine, depth: usize) {
        let Some(step) = self.program.steps().get(id.0) else {
            return;
        };
        if depth > MAX_DEPTH || opacity.is_nan() || opacity <= 0.0 {
            return;
        }
        match step {
            Step::Draw(Draw {
                outline,
                rule,
                color,
                opacity: own,
                ..
            }) => self.motifs.push(MotifLayer::Fill {
                outline: Arc::new(outline.transformed(transform)),
                rule: *rule,
                color: premultiplied(*color, opacity * own),
            }),
            Step::ViewStroke(ViewStroke {
                geometry,
                style,
                color,
                opacity: own,
                ..
            }) => self.motifs.push(MotifLayer::Stroke {
                geometry: Arc::new(geometry.transformed(transform)),
                style: Arc::clone(style),
                color: premultiplied(*color, opacity * own),
            }),
            Step::Merge(inputs) => {
                for input in inputs {
                    self.motif(input.step, opacity * input.opacity, transform, depth + 1);
                }
            }
            Step::Blend {
                backdrop,
                source,
                opacity: own,
                ..
            } => {
                self.motif(*backdrop, opacity, transform, depth + 1);
                self.motif(*source, opacity * own, transform, depth + 1);
            }
            Step::Mask { content, .. } => self.motif(*content, opacity, transform, depth + 1),
            // A pattern within a motif is left out.
            Step::Pattern { .. } => {}
        }
    }

    /// The layer of a draw step at `opacity`, drawn over the current target.
    fn draw(&mut self, step: &Step, opacity: f64) {
        let layer = match step {
            Step::Draw(Draw {
                object,
                outline,
                rule,
                color,
                opacity: own,
                ..
            }) => Layer::Fill {
                outline: Arc::clone(outline),
                rule: *rule,
                color: premultiplied(*color, opacity * own),
                object: self.picked(*object),
            },
            Step::ViewStroke(ViewStroke {
                object,
                geometry,
                style,
                color,
                opacity: own,
            }) => Layer::Stroke {
                geometry: Arc::clone(geometry),
                style: Arc::clone(style),
                color: premultiplied(*color, opacity * own),
                object: self.picked(*object),
            },
            _ => return,
        };
        self.push(layer);
    }
}

#[cfg(test)]
mod tests {
    use koebi_core::LinearRgba;
    use koebi_doc::BlendMode;
    use koebi_doc::eval::MergeInput;

    use super::*;

    fn draw(alpha: f32) -> Step {
        Step::Draw(Draw {
            object: None,
            outline: Arc::new(Contours::default()),
            line: None,
            rule: FillRule::NonZero,
            color: LinearRgba::new(1.0, 0.5, 0.25, alpha),
            opacity: 0.5,
        })
    }

    /// #596: past what a half float holds, a channel turned the target's pixels into infinities,
    /// then into NaN where something lay over them.
    #[test]
    fn a_paint_s_channels_are_bounded_whatever_gives_them() {
        let wild = [
            1e6,
            -1e6,
            f32::INFINITY,
            f32::NEG_INFINITY,
            f32::NAN,
            2.0,
            0.25,
        ];
        let bounded = [MOST_LIGHT, -MOST_LIGHT, 0.0, 0.0, 0.0, 2.0, 0.25];
        for (given, kept) in wild.into_iter().zip(bounded) {
            let color = LinearRgba::new(given, 0.5, given, 1.0);
            assert_eq!(premultiplied(color, 1.0), [kept, 0.5, kept, 1.0], "{given}");
            // Bounded before its opacity: what compositing adds up stays as bounded.
            let half = [kept * 0.5, 0.25, kept * 0.5, 0.5];
            assert_eq!(premultiplied(color, 0.5), half, "{given} at half opacity");
        }
        let color = |alpha: f32| LinearRgba::new(1.0, 0.5, 0.25, alpha);
        assert_eq!(premultiplied(color(1.0), f64::NAN), [0.0; 4]);
        assert_eq!(premultiplied(color(f32::NAN), 1.0), [0.0; 4]);
        assert_eq!(premultiplied(color(7.0), 1.0), [1.0, 0.5, 0.25, 1.0]);
    }

    fn script_of(program: &Program) -> (Vec<Op>, Vec<f32>) {
        let mut frame = Frame::default();
        frame.gather(core::slice::from_ref(program));
        let alphas = frame.layers.iter().map(|layer| layer.color()[3]).collect();
        (frame.script, alphas)
    }

    fn merge(inputs: &[(usize, BlendMode, f64)]) -> Step {
        Step::Merge(
            inputs
                .iter()
                .map(|&(step, blend, opacity)| MergeInput {
                    step: StepId(step),
                    blend,
                    opacity,
                })
                .collect(),
        )
    }

    fn program(steps: Vec<Step>, root: usize) -> Program {
        Program::new(
            NodeId(0),
            Vector::new(10.0, 10.0),
            LinearRgba::new(0.0, 0.0, 0.0, 0.0),
            steps,
            Some(StepId(root)),
        )
    }

    #[test]
    fn a_layer_whose_opacity_is_no_number_shows_nothing() {
        // A damaged file can hold one: composited, it would turn the whole target into NaN.
        for blend in [BlendMode::Normal, BlendMode::Multiply] {
            let steps = vec![
                draw(1.0),
                merge(&[(0, blend, 1.0)]),
                merge(&[(1, blend, f64::NAN)]),
            ];
            assert_eq!(script_of(&program(steps, 2)), (Vec::new(), Vec::new()));
        }
    }

    #[test]
    fn a_merge_that_blends_draws_in_a_group_of_its_own() {
        // A draw, then one multiplied at half opacity: the merge is a group, the multiplied
        // draw a group within it, composited at its opacity.
        let blended = program(
            vec![
                draw(1.0),
                draw(0.8),
                merge(&[(0, BlendMode::Normal, 1.0), (1, BlendMode::Multiply, 0.5)]),
            ],
            2,
        );
        let (script, alphas) = script_of(&blended);
        assert_eq!(
            script,
            [
                Op::Push,
                Op::Draw(0),
                Op::Push,
                Op::Draw(1),
                Op::Pop {
                    mode: BlendMode::Multiply,
                    opacity: 0.5
                },
                Op::Pop {
                    mode: BlendMode::Normal,
                    opacity: 1.0
                },
            ]
        );
        // Each draw at its own opacity, premultiplied.
        assert_eq!(alphas, [0.5, 0.4]);
        // Normal at an opacity: in place, the opacity in the draw's color, no group at all.
        let faded = program(
            vec![
                draw(1.0),
                draw(0.8),
                merge(&[(0, BlendMode::Normal, 1.0), (1, BlendMode::Normal, 0.5)]),
            ],
            2,
        );
        let (script, alphas) = script_of(&faded);
        assert_eq!(script, [Op::Draw(0), Op::Draw(1)]);
        assert_eq!(alphas, [0.5, 0.2]);
        // A merge at an opacity is a group; a cycle, as a corrupt program might hold, stops.
        let nested = program(
            vec![
                draw(1.0),
                draw(1.0),
                merge(&[(0, BlendMode::Normal, 1.0), (1, BlendMode::Normal, 1.0)]),
                merge(&[(2, BlendMode::Normal, 0.25)]),
            ],
            3,
        );
        let (script, _) = script_of(&nested);
        assert_eq!(
            script,
            [
                Op::Push,
                Op::Draw(0),
                Op::Draw(1),
                Op::Pop {
                    mode: BlendMode::Normal,
                    opacity: 0.25
                },
            ]
        );
        // A blended merge at an opacity: its group is the merge's own, not a second one.
        let faded_blend = program(
            vec![
                draw(1.0),
                draw(1.0),
                merge(&[(0, BlendMode::Normal, 1.0), (1, BlendMode::Screen, 1.0)]),
                merge(&[(2, BlendMode::Normal, 0.5)]),
            ],
            3,
        );
        let (script, _) = script_of(&faded_blend);
        assert_eq!(
            script,
            [
                Op::Push,
                Op::Draw(0),
                Op::Push,
                Op::Draw(1),
                Op::Pop {
                    mode: BlendMode::Screen,
                    opacity: 1.0
                },
                Op::Pop {
                    mode: BlendMode::Normal,
                    opacity: 0.5
                },
            ]
        );
        let cycle = program(vec![merge(&[(0, BlendMode::Multiply, 1.0)])], 0);
        assert_eq!(script_of(&cycle).0, []);
    }

    #[test]
    fn a_mask_draws_its_content_and_its_coverage_in_two_groups() {
        let masked = program(
            vec![
                draw(1.0),
                Step::Mask {
                    content: StepId(0),
                    coverage: StepCoverage::Outline {
                        outline: Arc::new(Contours::default()),
                        rule: FillRule::EvenOdd,
                    },
                    invert: true,
                },
            ],
            1,
        );
        let (script, alphas) = script_of(&masked);
        assert_eq!(
            script,
            [
                Op::Push,
                Op::Draw(0),
                Op::Push,
                Op::Draw(1),
                Op::PopMask { invert: true },
            ]
        );
        // The coverage drawn opaque, white.
        assert_eq!(alphas, [0.5, 1.0]);
    }

    #[test]
    fn what_a_coverage_draws_paints_no_object_picking_finds() {
        let of = |object: u64, step: Step| match step {
            Step::Draw(draw) => Step::Draw(Draw {
                object: Some(NodeId(object)),
                ..draw
            }),
            other => other,
        };
        let masked = program(
            vec![
                of(1, draw(1.0)),
                of(2, draw(1.0)),
                Step::Mask {
                    content: StepId(0),
                    coverage: StepCoverage::Layer(StepId(1)),
                    invert: false,
                },
            ],
            2,
        );
        let mut frame = Frame::default();
        frame.gather(core::slice::from_ref(&masked));
        let objects: Vec<Option<NodeId>> = frame
            .layers
            .iter()
            .map(|layer| match layer {
                Layer::Fill { object, .. }
                | Layer::Stroke { object, .. }
                | Layer::Pattern { object, .. } => *object,
            })
            .collect();
        // What it masks is picked where it lies; the mask, never.
        assert_eq!(objects, [Some(NodeId(1)), None]);
    }
}
