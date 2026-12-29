//! Batching: the primitives of a scene gathered into instanced draws, one pipeline each.
//!
//! A primitive joins the earliest batch of its type on its layer that draws after every batch
//! that painted where it paints: what overlaps keeps its painter's order, what does not draws
//! together, in whatever order it was pushed. A label and the background of the next control
//! overlap nothing of each other's, so a whole interface draws in a few batches per layer:
//! backgrounds, then labels, then icons, then what lies over them. Boxes drawn alike, each a
//! background with labels, fields and text over it, take the batches of the first box, however
//! many boxes there are.
//!
//! Overlaps are those of what the primitives draw, the fringe of their anti-aliased edges left
//! out: the geometry of each, with what a pixel grid adds to it (a side thinner than two pixels
//! drawn a pixel thick, a baseline on a whole pixel, a hairline a pixel wide). Two shapes that
//! only share the pixel their edges cross may draw in either order, which blends that pixel
//! from the same two coverages a little differently, and an edge snapped to the nearest pixel
//! may move half a pixel over its neighbour's. Far out, where the boxes of a graph lie within a
//! pixel of each other, their fringes would chain the boxes one after the other, in batches as
//! many as their primitives.
//!
//! Overlaps are found in a grid of [`CELL`]-pixel cells kept for the frame: each cell holds the
//! boxes around what each batch painted in it, a box growing to take what touches it. Finding
//! the batch to join costs the cells a primitive covers and the boxes they hold; past [`MARKS`]
//! boxes in a cell, those of a batch merge, and a box shared by primitives apart may see an
//! overlap where there is none, which costs a batch, never the order. Clips never split a
//! batch: each instance carries its own.

use koebi_core::{Rect, Vec2};

use crate::scene::PrimitiveKind;

/// Primitives of one type, on one layer: one instanced draw. Its instances lie together once
/// gathered ([`DrawOrder`]), in the order they were pushed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Batch {
    pub(crate) kind: PrimitiveKind,
    /// What its primitives share besides their type, which a draw binds: the image of images,
    /// 0 for the others.
    pub(crate) key: u32,
    /// The layer it draws on.
    layer: u8,
    /// How many primitives it holds.
    pub(crate) count: u32,
}

/// The side of a cell of the grid, in logical pixels: about a line of text, so that the boxes a
/// cell keeps stay close to what was painted.
const CELL: f32 = 32.0;
/// Columns of the grid: 8192 logical pixels; what lies past them falls in the last column.
const COLUMNS: usize = 256;
/// Rows the grid may grow to, as primitives reach them; what lies past falls in the last row.
const MAX_ROWS: usize = 256;
/// The boxes a cell keeps apart before those of a batch merge: enough for the boxes of a graph
/// seen from far out that lie in one cell.
const MARKS: usize = 24;

/// `true` when `a` and `b` overlap or share an edge.
fn touches(a: Rect, b: Rect) -> bool {
    a.min.x <= b.max.x && b.min.x <= a.max.x && a.min.y <= b.max.y && b.min.y <= a.max.y
}

/// What a batch painted in a cell.
#[derive(Clone, Copy, Debug)]
struct Mark {
    batch: u32,
    layer: u8,
    /// The box around what it painted there, inside the cell.
    area: Rect,
}

/// The grid of what each batch painted where, for the frame.
#[derive(Clone, Debug, Default)]
pub(crate) struct Grid {
    /// The marks of each cell, row after row: their storage stays from frame to frame.
    cells: Vec<Vec<Mark>>,
    /// The cells marked this frame: only they need clearing.
    marked: Vec<u32>,
}

impl Grid {
    pub(crate) fn clear(&mut self) {
        for &cell in &self.marked {
            self.cells[cell as usize].clear();
        }
        self.marked.clear();
    }

    /// The columns and rows of the cells `bounds` covers.
    fn span(bounds: Rect) -> ((usize, usize), (usize, usize)) {
        // Saturating casts: below zero (and NaN) is the first cell, beyond the grid its last.
        #[allow(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "saturating float to integer casts, clamped to the grid"
        )]
        let cell = |value: f32, count: usize| ((value / CELL) as usize).min(count - 1);
        (
            (cell(bounds.min.x, COLUMNS), cell(bounds.max.x, COLUMNS)),
            (cell(bounds.min.y, MAX_ROWS), cell(bounds.max.y, MAX_ROWS)),
        )
    }

    /// The latest batch of `layer` that painted something `bounds` overlaps.
    fn latest_under(&self, bounds: Rect, layer: u8) -> Option<u32> {
        let ((x0, x1), (y0, y1)) = Self::span(bounds);
        let mut latest = None;
        for row in y0..=y1 {
            let Some(cells) = self.cells.get(row * COLUMNS + x0..=row * COLUMNS + x1) else {
                // Rows past those marked so far: nothing painted there.
                break;
            };
            for mark in cells.iter().flatten() {
                if mark.layer == layer
                    && latest.is_none_or(|latest| mark.batch > latest)
                    && mark.area.intersection(&bounds).is_some()
                {
                    latest = Some(mark.batch);
                }
            }
        }
        latest
    }

    /// Records that `batch`, of `layer`, painted inside `bounds`.
    fn mark(&mut self, bounds: Rect, batch: u32, layer: u8) {
        let ((x0, x1), (y0, y1)) = Self::span(bounds);
        let needed = (y1 + 1) * COLUMNS;
        if self.cells.len() < needed {
            // Rows reached for the first time: grows during the first frames, then stays.
            self.cells.resize_with(needed, Vec::new);
        }
        for row in y0..=y1 {
            for column in x0..=x1 {
                let index = row * COLUMNS + column;
                // The cell's own box; the first and last columns and rows reach as far as what
                // falls in them.
                let edge = |at: usize, count: usize| {
                    let low = if at == 0 { f32::MIN } else { at as f32 * CELL };
                    let high = if at + 1 < count {
                        (at + 1) as f32 * CELL
                    } else {
                        f32::MAX
                    };
                    (low, high)
                };
                let ((left, right), (top, bottom)) = (edge(column, COLUMNS), edge(row, MAX_ROWS));
                let (low, high) = (Vec2::new(left, top), Vec2::new(right, bottom));
                let area = Rect::from_min_max(low.max(bounds.min), high.min(bounds.max));
                let cell = &mut self.cells[index];
                if cell.is_empty() {
                    // At most COLUMNS × MAX_ROWS cells: fits.
                    #[allow(clippy::cast_possible_truncation, reason = "below 65536")]
                    self.marked.push(index as u32);
                }
                // A box of the batch it touches grows; past the cell's room, its latest one.
                let touched = cell
                    .iter_mut()
                    .rev()
                    .find(|mark| mark.batch == batch && touches(mark.area, area));
                if let Some(mark) = touched {
                    mark.area = mark.area.union(&area);
                } else if cell.len() < MARKS {
                    cell.push(Mark { batch, layer, area });
                } else if let Some(mark) = cell.iter_mut().rev().find(|mark| mark.batch == batch) {
                    mark.area = mark.area.union(&area);
                } else {
                    cell.push(Mark { batch, layer, area });
                }
            }
        }
    }
}

/// The batches of a frame, layer by layer, and what each painted where. Kept by the scene from
/// frame to frame: steady frames do not allocate.
#[derive(Clone, Debug, Default)]
pub(crate) struct Batches {
    /// Every batch, numbered in the order they were made: in each layer, its painter's order.
    all: Vec<Batch>,
    /// The batches of each layer, by layer number.
    layers: Vec<Vec<u32>>,
    /// The batches of each type, by layer number, in the order they were made.
    of_kind: Vec<[Vec<u32>; PrimitiveKind::COUNT]>,
    grid: Grid,
    /// What every primitive filed covers together, if any.
    covered: Option<Rect>,
}

impl Batches {
    pub(crate) fn clear(&mut self) {
        self.all.clear();
        for layer in &mut self.layers {
            layer.clear();
        }
        for kinds in &mut self.of_kind {
            kinds.iter_mut().for_each(Vec::clear);
        }
        self.grid.clear();
        self.covered = None;
    }

    /// Files a primitive of `kind` on `layer`, painting inside `bounds` (logical pixels, its
    /// clip applied): in the earliest batch of its type on the layer drawn after every batch
    /// that painted where it paints, or the one that did if of its type, else in a new batch.
    /// Returns its batch.
    ///
    /// Primitives join only a batch of their `key`: what they share besides their type, which
    /// a draw binds (an image's texture, 0 for the types without one). A primitive of another
    /// key starts a batch.
    pub(crate) fn join(&mut self, kind: PrimitiveKind, key: u32, layer: u8, bounds: Rect) -> u32 {
        let under = self.under(bounds, layer);
        let id = self.place(kind, key, layer, under, 1);
        self.mark(bounds, id, layer);
        id
    }

    /// The latest batch of `layer` that painted something `bounds` overlaps.
    pub(crate) fn under(&self, bounds: Rect, layer: u8) -> Option<u32> {
        self.grid.latest_under(bounds, layer)
    }

    /// Files `count` primitives of `kind` and `key` on `layer`, drawn after batch `after`: in
    /// the earliest batch of their type and key from `after` on, `after` itself if it is one,
    /// else in a new batch. Returns their batch; what they painted is marked apart
    /// ([`Batches::mark`]).
    pub(crate) fn place(
        &mut self,
        kind: PrimitiveKind,
        key: u32,
        layer: u8,
        after: Option<u32>,
        count: u32,
    ) -> u32 {
        let index = usize::from(layer);
        if self.layers.len() <= index {
            // A new layer number: grows once, then reused frame after frame.
            self.layers.resize_with(index + 1, Vec::new);
            self.of_kind.resize_with(index + 1, Default::default);
        }
        // In a layer, batches are numbered in the order they draw.
        let of_kind = &self.of_kind[index][kind as usize];
        let from = after.map_or(0, |after| of_kind.partition_point(|&id| id < after));
        let joined = of_kind[from..]
            .iter()
            .copied()
            .find(|&id| self.all[id as usize].key == key);
        if let Some(id) = joined {
            self.all[id as usize].count += count;
            return id;
        }
        // More than 4 billion batches cannot be drawn anyway: saturate.
        let id = u32::try_from(self.all.len()).unwrap_or(u32::MAX);
        self.all.push(Batch {
            kind,
            key,
            layer,
            count,
        });
        self.layers[index].push(id);
        self.of_kind[index][kind as usize].push(id);
        id
    }

    /// Records that `batch`, of `layer`, painted inside `bounds`.
    pub(crate) fn mark(&mut self, bounds: Rect, batch: u32, layer: u8) {
        self.grid.mark(bounds, batch, layer);
        self.covered = Some(
            self.covered
                .map_or(bounds, |covered| covered.union(&bounds)),
        );
    }

    /// What every primitive filed covers together, if any were.
    pub(crate) fn covered(&self) -> Option<Rect> {
        self.covered
    }

    /// Exchanges the grid of what each batch painted where with `grid`: a picture keeps its
    /// batches, not the grid it was recorded with, which its recorder lends each recording.
    pub(crate) fn swap_grid(&mut self, grid: &mut Grid) {
        core::mem::swap(&mut self.grid, grid);
    }

    /// How many cells the grid holds room for, for the tests of what pictures keep.
    #[cfg(test)]
    pub(crate) fn grid_cells(&self) -> usize {
        self.grid.cells.capacity()
    }

    pub(crate) fn len(&self) -> usize {
        self.all.len()
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.all.is_empty()
    }

    /// The batches in drawing order, with their numbers: layer by layer, each in painter's
    /// order.
    pub(crate) fn in_order(&self) -> impl Iterator<Item = (u32, &Batch)> + '_ {
        self.layers
            .iter()
            .flatten()
            .map(|&id| (id, &self.all[id as usize]))
    }

    /// The capacity of the base layer's list, for the tests of allocation-free frames.
    #[cfg(test)]
    pub(crate) fn base_capacity(&self) -> usize {
        self.layers.first().map_or(0, Vec::capacity)
    }
}

/// Where each batch's instances lie once gathered, and the gathering, kept by the renderer from
/// frame to frame: steady frames do not allocate.
#[derive(Clone, Debug, Default)]
pub(crate) struct DrawOrder {
    /// The first instance of each batch, by batch number, among the instances of its type.
    starts: Vec<u32>,
    /// Where the next instance of each batch goes while gathering.
    cursors: Vec<u32>,
}

impl DrawOrder {
    /// The batches laid out: each type's instances batch after batch, in drawing order.
    pub(crate) fn compute(&mut self, batches: &Batches) {
        self.starts.clear();
        self.starts.resize(batches.len(), 0);
        let mut next = [0_u32; PrimitiveKind::COUNT];
        for (id, batch) in batches.in_order() {
            let kind = batch.kind as usize;
            self.starts[id as usize] = next[kind];
            next[kind] += batch.count;
        }
    }

    /// The instances of `items`, pushed in the order of `owners` (the batch of each), gathered
    /// batch after batch into `out`. Call [`DrawOrder::compute`] for the same batches first.
    pub(crate) fn gather<T: Copy>(&mut self, items: &[T], owners: &[u32], out: &mut Vec<T>) {
        out.clear();
        out.extend_from_slice(items);
        self.cursors.clear();
        self.cursors.extend_from_slice(&self.starts);
        for (item, &owner) in items.iter().zip(owners) {
            let cursor = &mut self.cursors[owner as usize];
            out[*cursor as usize] = *item;
            *cursor += 1;
        }
    }

    /// How to draw `batch` from a buffer of elements of `stride` bytes: the byte offset of its
    /// first instance, where to bind the buffer, and its number of instances.
    ///
    /// Draws always start at instance zero: MoltenVK rejects non-zero base instances on
    /// GPUs without them, such as the iOS simulator's.
    pub(crate) fn window(&self, id: u32, batch: Batch, stride: u32) -> (u64, u32) {
        let start = self.starts.get(id as usize).copied().unwrap_or(0);
        (u64::from(start) * u64::from(stride), batch.count)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(x: f32, y: f32, width: f32, height: f32) -> Rect {
        Rect::from_origin_size(Vec2::new(x, y), Vec2::new(width, height))
    }

    fn kinds(batches: &Batches) -> Vec<(PrimitiveKind, u32)> {
        batches
            .in_order()
            .map(|(_, batch)| (batch.kind, batch.count))
            .collect()
    }

    #[test]
    fn controls_in_columns_draw_backgrounds_then_labels() {
        let mut batches = Batches::default();
        // Two columns of fields, the second drawn after the whole first one.
        for column in 0..2_u8 {
            for row in 0..10_u8 {
                let (x, y) = (f32::from(column) * 300.0, f32::from(row) * 30.0);
                batches.join(PrimitiveKind::Rect, 0, 0, rect(x, y, 200.0, 24.0));
                batches.join(
                    PrimitiveKind::Glyph,
                    0,
                    0,
                    rect(x + 8.0, y + 6.0, 60.0, 12.0),
                );
                batches.join(
                    PrimitiveKind::Icon,
                    0,
                    0,
                    rect(x + 180.0, y + 4.0, 16.0, 16.0),
                );
            }
        }
        assert_eq!(
            kinds(&batches),
            [
                (PrimitiveKind::Rect, 20),
                (PrimitiveKind::Glyph, 20),
                (PrimitiveKind::Icon, 20),
            ]
        );
    }

    #[test]
    fn what_overlaps_keeps_its_order() {
        let mut batches = Batches::default();
        let label = rect(10.0, 10.0, 50.0, 12.0);
        batches.join(PrimitiveKind::Rect, 0, 0, rect(0.0, 0.0, 100.0, 30.0));
        batches.join(PrimitiveKind::Glyph, 0, 0, label);
        // A highlight over the label: after it.
        batches.join(PrimitiveKind::Rect, 0, 0, rect(20.0, 8.0, 10.0, 16.0));
        // Text over the highlight, after it; text beside everything, with the first label.
        batches.join(PrimitiveKind::Glyph, 0, 0, rect(20.0, 10.0, 8.0, 12.0));
        batches.join(PrimitiveKind::Glyph, 0, 0, rect(500.0, 10.0, 8.0, 12.0));
        assert_eq!(
            kinds(&batches),
            [
                (PrimitiveKind::Rect, 1),
                (PrimitiveKind::Glyph, 2),
                (PrimitiveKind::Rect, 1),
                (PrimitiveKind::Glyph, 1),
            ]
        );
    }

    #[test]
    fn boxes_drawn_alike_take_the_batches_of_the_first() {
        let mut batches = Batches::default();
        // Boxes a pixel apart, each a background, a label, a highlight over it and text over
        // the highlight: four batches whatever their number.
        for at in 0..100_u8 {
            let y = f32::from(at) * 11.0;
            batches.join(PrimitiveKind::Rect, 0, 0, rect(0.0, y, 40.0, 10.0));
            batches.join(PrimitiveKind::Glyph, 0, 0, rect(2.0, y + 2.0, 20.0, 6.0));
            batches.join(PrimitiveKind::Rect, 0, 0, rect(4.0, y + 1.0, 4.0, 8.0));
            batches.join(PrimitiveKind::Glyph, 0, 0, rect(5.0, y + 2.0, 2.0, 6.0));
        }
        assert_eq!(
            kinds(&batches),
            [
                (PrimitiveKind::Rect, 100),
                (PrimitiveKind::Glyph, 100),
                (PrimitiveKind::Rect, 100),
                (PrimitiveKind::Glyph, 100),
            ]
        );
        // A cell keeps the boxes of each batch apart: four boxes reach into one, a batch's
        // primitives in each touching.
        let most = batches.grid.cells.iter().map(Vec::len).max();
        assert_eq!(most, Some(16));
    }

    #[test]
    fn shapes_sharing_an_edge_only_draw_together() {
        let mut batches = Batches::default();
        batches.join(PrimitiveKind::Rect, 0, 0, rect(0.0, 0.0, 10.0, 10.0));
        batches.join(PrimitiveKind::Glyph, 0, 0, rect(2.0, 2.0, 6.0, 6.0));
        // Their edges meet: the fringes of both blend into one column of pixels, either way.
        batches.join(PrimitiveKind::Rect, 0, 0, rect(10.0, 0.0, 10.0, 10.0));
        assert_eq!(
            kinds(&batches),
            [(PrimitiveKind::Rect, 2), (PrimitiveKind::Glyph, 1)]
        );
    }

    #[test]
    fn a_primitive_joins_its_type_past_batches_it_does_not_overlap() {
        let mut batches = Batches::default();
        batches.join(PrimitiveKind::Rect, 0, 0, rect(0.0, 0.0, 10.0, 10.0));
        batches.join(PrimitiveKind::Line, 0, 0, rect(100.0, 0.0, 10.0, 10.0));
        batches.join(PrimitiveKind::Glyph, 0, 0, rect(200.0, 0.0, 10.0, 10.0));
        batches.join(PrimitiveKind::Icon, 0, 0, rect(300.0, 0.0, 10.0, 10.0));
        // Under none of the three batches after the first.
        batches.join(PrimitiveKind::Rect, 0, 0, rect(0.0, 100.0, 10.0, 10.0));
        assert_eq!(batches.len(), 4);
        // Under the segment: a batch of its own, after it.
        batches.join(PrimitiveKind::Rect, 0, 0, rect(105.0, 5.0, 10.0, 10.0));
        assert_eq!(batches.len(), 5);
    }

    #[test]
    fn layers_batch_apart() {
        let mut batches = Batches::default();
        let area = rect(0.0, 0.0, 50.0, 50.0);
        batches.join(PrimitiveKind::Rect, 0, 0, area);
        batches.join(PrimitiveKind::Rect, 0, 1, area);
        // Over the menu of layer 1, but on the base layer: with the base's rectangles.
        batches.join(PrimitiveKind::Glyph, 0, 1, area);
        batches.join(PrimitiveKind::Rect, 0, 0, area);
        let layers: Vec<_> = batches
            .in_order()
            .map(|(_, batch)| (batch.layer, batch.kind, batch.count))
            .collect();
        assert_eq!(
            layers,
            [
                (0, PrimitiveKind::Rect, 2),
                (1, PrimitiveKind::Rect, 1),
                (1, PrimitiveKind::Glyph, 1),
            ]
        );
    }

    #[test]
    fn far_and_negative_coordinates_stay_in_the_grid() {
        let mut batches = Batches::default();
        batches.join(PrimitiveKind::Rect, 0, 0, rect(-500.0, -500.0, 10.0, 10.0));
        batches.join(PrimitiveKind::Glyph, 0, 0, rect(1.0e7, 1.0e7, 10.0, 10.0));
        batches.join(PrimitiveKind::Rect, 0, 0, rect(1.0e7, 1.0e7, 10.0, 10.0));
        // The last one lies over the glyph, far as it is.
        assert_eq!(batches.len(), 3);
        batches.clear();
        assert!(batches.is_empty());
        assert_eq!(batches.grid.marked, []);
    }

    #[test]
    fn instances_are_gathered_batch_after_batch() {
        let mut batches = Batches::default();
        let owners = [
            batches.join(PrimitiveKind::Rect, 0, 0, rect(0.0, 0.0, 10.0, 10.0)),
            batches.join(PrimitiveKind::Glyph, 0, 0, rect(0.0, 0.0, 10.0, 10.0)),
            batches.join(PrimitiveKind::Rect, 0, 0, rect(5.0, 5.0, 10.0, 10.0)),
            batches.join(PrimitiveKind::Rect, 0, 0, rect(100.0, 0.0, 10.0, 10.0)),
        ];
        let mut order = DrawOrder::default();
        order.compute(&batches);
        // The rectangles' own owners: 0, 2 (over the glyph), 0 (beside both, the earliest).
        let rect_owners = [owners[0], owners[2], owners[3]];
        assert_eq!(rect_owners, [0, 2, 0]);
        let mut gathered = Vec::new();
        order.gather(&['a', 'b', 'c'], &rect_owners, &mut gathered);
        assert_eq!(gathered, ['a', 'c', 'b']);
        let windows: Vec<_> = batches
            .in_order()
            .map(|(id, batch)| order.window(id, *batch, 16))
            .collect();
        assert_eq!(windows, [(0, 2), (0, 1), (32, 1)]);
    }
}
