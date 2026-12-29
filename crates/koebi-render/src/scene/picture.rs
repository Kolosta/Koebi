//! Pictures: what a scene was given once, kept to be given again in later frames, moved and
//! scaled with the space it lies in, without being drawn anew (ADR 0041).
//!
//! - **Recording**: what is pushed between [`Scene::begin_picture`] and [`Scene::end_picture`]
//!   goes to a picture instead of the scene, in the logical pixels of the space in force, and
//!   whole: nothing is left out for lying outside the clips in force, which it does not keep,
//!   nor for text too small to see. The clips pushed while it records are its own.
//! - **Giving again**: [`Scene::push_picture`] gives a picture in the space in force, moved by
//!   an offset in its units: each primitive lands where it would have, pushed there. Text too
//!   small once there is left out ([`LEAST_TEXT_SIZE`]), and the clip in force clips the rest.
//! - **One layer**: a picture holds the layer it records on. The layers pushed while it records
//!   stay on it, and those still pushed when it ends are popped then.
//! - **Batching**: the picture's batches, in their order, join the earliest batches of their
//!   types drawn after what lies under the whole picture, taken to cover what it covered once
//!   recorded. Pictures drawn alike side by side share their batches, at the cost of a lookup
//!   for each of their batches rather than for each of their primitives. Given smaller than
//!   recorded, what the pixel grid adds to its thin shapes, text and hairlines (a pixel at
//!   most) may draw in either order with a picture less than a pixel away, as the fringes of
//!   two edges do: far out, where the nodes of a graph lie a fraction of a pixel apart, taking
//!   it in would draw every node after the last, in as many batches.
//!
//! Recording again and giving again reuse the storage of the pictures and of the scene: steady
//! frames do not allocate. A picture keeps its primitives and batches, not the grid of what
//! they overlap, which the scene lends each recording.

use koebi_core::{Rect, Space, Vec2};

use super::{
    Clip, GlyphPrimitive, LEAST_TEXT_SIZE, LineInstance, PrimitiveKind, RectInstance, Scene,
    scaled_corners,
};
use crate::batch::{Batches, Grid};
use crate::fill::FillInstance;
use crate::icon::IconInstance;
use crate::image::ImageInstance;

/// What a scene was given between [`Scene::begin_picture`] and [`Scene::end_picture`], to be
/// given again by [`Scene::push_picture`], moved and scaled. Keep one for each thing drawn so
/// and record it again when what it shows changes: its storage is reused.
#[derive(Clone, Debug, Default)]
pub struct Picture {
    pub(super) rects: Vec<RectInstance>,
    pub(super) lines: Vec<LineInstance>,
    pub(super) fills: Vec<FillInstance>,
    pub(super) icons: Vec<IconInstance>,
    pub(super) images: Vec<ImageInstance>,
    pub(super) glyphs: Vec<GlyphPrimitive>,
    /// The batch of each primitive, among the picture's own, by type.
    pub(super) owners: [Vec<u32>; PrimitiveKind::COUNT],
    /// The clip of each primitive, among the picture's own, by type: 0 for none.
    pub(super) clip_ids: [Vec<u32>; PrimitiveKind::COUNT],
    pub(super) clip_table: Vec<Clip>,
    pub(super) batches: Batches,
    /// The space it was recorded in.
    space: Space,
    /// What it covers, in the logical pixels it was recorded in; `None` when it holds nothing.
    bounds: Option<Rect>,
    /// The em of its smallest glyph, in the logical pixels it was recorded in; infinite when it
    /// holds none.
    smallest_text: f32,
}

impl Picture {
    /// An empty picture, which gives nothing.
    pub fn new() -> Self {
        Self::default()
    }

    /// `true` when it holds nothing to give.
    pub fn is_empty(&self) -> bool {
        self.bounds.is_none()
    }

    /// What it covers, in the logical pixels of the window it was recorded in, the fringe of
    /// anti-aliased edges left out; `None` when it holds nothing.
    pub fn bounds(&self) -> Option<Rect> {
        self.bounds
    }

    /// Forgets what it holds, keeping its storage.
    fn clear(&mut self) {
        self.rects.clear();
        self.lines.clear();
        self.fills.clear();
        self.icons.clear();
        self.images.clear();
        self.glyphs.clear();
        self.owners.iter_mut().for_each(Vec::clear);
        self.clip_ids.iter_mut().for_each(Vec::clear);
        self.clip_table.clear();
        self.batches.clear();
        self.space = Space::IDENTITY;
        self.bounds = None;
        self.smallest_text = f32::INFINITY;
    }
}

/// What a scene keeps for pictures from frame to frame.
#[derive(Clone, Debug, Default)]
pub(super) struct Recorder {
    /// Whether a picture is being recorded.
    is_recording: bool,
    /// How many pictures begun while it records have not ended yet: they go to it.
    nested: u32,
    /// The picture being recorded, then the storage the next one records into. While a picture
    /// records, the scene's own primitives wait in it.
    picture: Picture,
    /// The clips in force around the picture being recorded, and where those of their layer
    /// context start.
    clips: Vec<(Clip, u32)>,
    clip_base: usize,
    /// The layer the picture records on and how many layers were pushed then.
    layers: (u8, usize),
    /// The grid of what overlaps, lent to each recording.
    grid: Grid,
    /// While a picture is given: how many primitives of each of its batches show, the scene's
    /// batch each went to, and the scene's clip each of its clips became.
    counts: Vec<u32>,
    targets: Vec<u32>,
    clips_given: Vec<u32>,
}

impl Recorder {
    pub(super) fn clear(&mut self) {
        self.is_recording = false;
        self.nested = 0;
        self.picture.clear();
        self.clips.clear();
        self.clip_base = 0;
        self.layers = (0, 0);
        self.grid.clear();
    }
}

impl Scene {
    /// Records what is pushed from now on in a picture instead of the scene, until
    /// [`Scene::end_picture`] hands it over: whole, in the logical pixels of the space in
    /// force, without the clips in force and with text however small. A picture begun while
    /// another records goes to that one: its end hands nothing over, the other's everything.
    pub fn begin_picture(&mut self) {
        if self.recorder.is_recording {
            self.recorder.nested = self.recorder.nested.saturating_add(1);
            return;
        }
        self.recorder.is_recording = true;
        self.recorder.picture.clear();
        self.recorder.picture.space = self.space;
        self.recorder.layers = (self.layer, self.layer_stack.len());
        self.swap_with_picture();
        self.batches.swap_grid(&mut self.recorder.grid);
        core::mem::swap(&mut self.clips, &mut self.recorder.clips);
        self.recorder.clip_base = core::mem::replace(&mut self.clip_base, 0);
    }

    /// Ends the picture [`Scene::begin_picture`] started and hands it over in `picture`, whose
    /// storage the next one records into: what is pushed goes to the scene again, on the layer
    /// of before, the layers still pushed since popped. Does nothing when no picture is being
    /// recorded, or for one begun while another records.
    pub fn end_picture(&mut self, picture: &mut Picture) {
        if !self.recorder.is_recording {
            return;
        }
        if self.recorder.nested > 0 {
            self.recorder.nested -= 1;
            return;
        }
        let (layer, depth) = self.recorder.layers;
        while self.layer_stack.len() > depth {
            self.pop_layer();
        }
        self.layer = layer;
        self.recorder.is_recording = false;
        core::mem::swap(&mut self.clips, &mut self.recorder.clips);
        self.recorder.clips.clear();
        self.clip_base = self.recorder.clip_base;
        self.batches.swap_grid(&mut self.recorder.grid);
        self.recorder.grid.clear();
        self.swap_with_picture();
        let recorded = &mut self.recorder.picture;
        recorded.bounds = recorded.batches.covered();
        recorded.smallest_text = recorded
            .glyphs
            .iter()
            .map(|glyph| glyph.size)
            .fold(f32::INFINITY, f32::min);
        core::mem::swap(recorded, picture);
    }

    /// `true` while a picture is being recorded ([`Scene::begin_picture`]).
    pub fn is_recording(&self) -> bool {
        self.recorder.is_recording
    }

    /// Exchanges the scene's primitives, clips and batches with those of the picture being
    /// recorded.
    fn swap_with_picture(&mut self) {
        let picture = &mut self.recorder.picture;
        core::mem::swap(&mut self.rects, &mut picture.rects);
        core::mem::swap(&mut self.lines, &mut picture.lines);
        core::mem::swap(&mut self.fills, &mut picture.fills);
        core::mem::swap(&mut self.icons, &mut picture.icons);
        core::mem::swap(&mut self.images, &mut picture.images);
        core::mem::swap(&mut self.glyphs, &mut picture.glyphs);
        core::mem::swap(&mut self.owners, &mut picture.owners);
        core::mem::swap(&mut self.clip_ids, &mut picture.clip_ids);
        core::mem::swap(&mut self.clip_table, &mut picture.clip_table);
        core::mem::swap(&mut self.batches, &mut picture.batches);
    }

    /// Gives `picture` again in the space in force, moved by `offset` in its units: a point it
    /// holds lands where the point of the space it was recorded in, moved by `offset`, lies in
    /// the space in force. Text too small there is left out ([`LEAST_TEXT_SIZE`]), unless a
    /// picture records it, the rest is clipped by the clip in force, and nothing is given when
    /// the picture lies outside it.
    pub fn push_picture(&mut self, picture: &Picture, offset: Vec2) {
        let Some(bounds) = picture.bounds else {
            return;
        };
        let Some(moved) = moving(picture.space, self.space, offset) else {
            return;
        };
        let scale_factor = self.scale_factor.0;
        let bounds = moved.map_rect(bounds);
        if !self.visible(bounds) {
            return;
        }
        let current = self.current_clip();
        let current_id = self.current_clip_id();
        let bounds = current
            .and_then(|clip| clip.rect.intersection(&bounds))
            .unwrap_or(bounds);
        // How many primitives of each of its batches show: text too small there does not, unless
        // a picture records it.
        let least = if self.is_recording() {
            0.0
        } else {
            LEAST_TEXT_SIZE / (moved.scale * scale_factor)
        };
        let culls = picture.smallest_text < least;
        let counts = &mut self.recorder.counts;
        counts.clear();
        if culls {
            counts.resize(picture.batches.len(), 0);
            for (kind, owners) in PrimitiveKind::ALL.into_iter().zip(&picture.owners) {
                for (at, &owner) in owners.iter().enumerate() {
                    if kind != PrimitiveKind::Glyph || picture.glyphs[at].size >= least {
                        counts[owner as usize] += 1;
                    }
                }
            }
        }
        // Its batches, in their order, after what lies under it.
        let targets = &mut self.recorder.targets;
        targets.clear();
        targets.resize(picture.batches.len(), u32::MAX);
        let mut after = self.batches.under(bounds, self.layer);
        let mut last = None;
        for (id, batch) in picture.batches.in_order() {
            let count = if culls {
                self.recorder.counts[id as usize]
            } else {
                batch.count
            };
            if count > 0 {
                let target = self
                    .batches
                    .place(batch.kind, batch.key, self.layer, after, count);
                targets[id as usize] = target;
                (after, last) = (Some(target), Some(target));
            }
        }
        let Some(last) = last else {
            return;
        };
        // What lies over it later draws after all of it.
        self.batches.mark(bounds, last, self.layer);
        // Its clips, within the one in force.
        let given = &mut self.recorder.clips_given;
        given.clear();
        for clip in &picture.clip_table {
            let rect = moved.map_rect(clip.rect);
            let rect = match current {
                Some(outer) => outer.rect.intersection(&rect).unwrap_or(Rect::ZERO),
                None => rect,
            };
            let rounded = match clip.rounded {
                Some((rect, radii)) => {
                    Some((moved.map_rect(rect), scaled_corners(radii, moved.scale)))
                }
                None => current.and_then(|outer| outer.rounded),
            };
            self.clip_table.push(Clip { rect, rounded });
            // More than 4 billion clips in a frame: the last ones share a number.
            given.push(u32::try_from(self.clip_table.len()).unwrap_or(u32::MAX));
        }
        let into = Given {
            targets: &self.recorder.targets,
            clips: &self.recorder.clips_given,
            current: current_id,
        };
        let kinds = |kind: PrimitiveKind| kind as usize;
        into.give(
            (&picture.rects, kinds(PrimitiveKind::Rect), picture),
            (&mut self.rects, &mut self.owners, &mut self.clip_ids),
            |rect| Some(rect.moved(moved)),
        );
        into.give(
            (&picture.lines, kinds(PrimitiveKind::Line), picture),
            (&mut self.lines, &mut self.owners, &mut self.clip_ids),
            |line| Some(line.moved(moved)),
        );
        into.give(
            (&picture.glyphs, kinds(PrimitiveKind::Glyph), picture),
            (&mut self.glyphs, &mut self.owners, &mut self.clip_ids),
            |glyph| (glyph.size >= least).then(|| moved_glyph(glyph, moved)),
        );
        into.give(
            (&picture.fills, kinds(PrimitiveKind::Fill), picture),
            (&mut self.fills, &mut self.owners, &mut self.clip_ids),
            |fill| Some(fill.moved(moved)),
        );
        into.give(
            (&picture.icons, kinds(PrimitiveKind::Icon), picture),
            (&mut self.icons, &mut self.owners, &mut self.clip_ids),
            |icon| Some(icon.moved(moved)),
        );
        into.give(
            (&picture.images, kinds(PrimitiveKind::Image), picture),
            (&mut self.images, &mut self.owners, &mut self.clip_ids),
            |image| Some(image.moved(moved)),
        );
    }
}

/// Where the primitives of a picture given go: the scene's batch of each of its batches, the
/// scene's clip of each of its clips, and the clip in force for those it kept outside its own.
struct Given<'a> {
    targets: &'a [u32],
    clips: &'a [u32],
    current: u32,
}

impl Given<'_> {
    /// Appends the primitives of type number `kind` of `picture`, `items`, to the scene's,
    /// each as `moved` gives it; those it gives `None` for are left out.
    fn give<T: Copy>(
        &self,
        (items, kind, picture): (&[T], usize, &Picture),
        (into, owners, clip_ids): (
            &mut Vec<T>,
            &mut [Vec<u32>; PrimitiveKind::COUNT],
            &mut [Vec<u32>; PrimitiveKind::COUNT],
        ),
        moved: impl Fn(&T) -> Option<T>,
    ) {
        let (from_owners, from_clips) = (&picture.owners[kind], &picture.clip_ids[kind]);
        for ((item, &owner), &clip) in items.iter().zip(from_owners).zip(from_clips) {
            let Some(item) = moved(item) else {
                continue;
            };
            into.push(item);
            owners[kind].push(self.targets[owner as usize]);
            let clip = match clip {
                0 => self.current,
                given => self.clips[given as usize - 1],
            };
            clip_ids[kind].push(clip);
        }
    }
}

/// The space that takes what was recorded in space `recorded` to where it lies moved by
/// `offset` in space `current`; `None` when either cannot be drawn.
fn moving(recorded: Space, current: Space, offset: Vec2) -> Option<Space> {
    if !recorded.is_valid() || !current.is_valid() {
        return None;
    }
    let scale = current.scale / recorded.scale;
    let space = Space::new(
        scale,
        current.offset + offset * current.scale - recorded.offset * scale,
    );
    space.is_valid().then_some(space)
}

/// `x, y, width, height` mapped through `space`.
fn moved_box(rect: [f32; 4], space: Space) -> [f32; 4] {
    let [x, y, width, height] = rect;
    let origin = space.map_point(Vec2::new(x, y));
    [
        origin.x,
        origin.y,
        space.map_length(width),
        space.map_length(height),
    ]
}

/// Four lengths mapped through `space`.
fn moved_lengths(lengths: [f32; 4], space: Space) -> [f32; 4] {
    lengths.map(|length| space.map_length(length))
}

/// `true` when `value` holds the whole number `code`, as the instances' codes are.
fn is_code(value: f32, code: u8) -> bool {
    (value - f32::from(code)).abs() < 0.5
}

fn moved_glyph(glyph: &GlyphPrimitive, space: Space) -> GlyphPrimitive {
    GlyphPrimitive {
        origin: space.map_point(glyph.origin),
        size: space.map_length(glyph.size),
        ..*glyph
    }
}

impl RectInstance {
    fn moved(&self, space: Space) -> Self {
        Self {
            rect: moved_box(self.rect, space),
            radii: moved_lengths(self.radii, space),
            borders: moved_lengths(self.borders, space),
            ..*self
        }
    }
}

impl LineInstance {
    fn moved(&self, space: Space) -> Self {
        let [from_x, from_y, to_x, to_y] = self.points;
        let (from, to) = (
            space.map_point(Vec2::new(from_x, from_y)),
            space.map_point(Vec2::new(to_x, to_y)),
        );
        let [half_width, next_x, next_y, joined] = self.params;
        let next = if is_code(joined, 1) {
            space.map_point(Vec2::new(next_x, next_y))
        } else {
            Vec2::new(next_x, next_y)
        };
        Self {
            points: [from.x, from.y, to.x, to.y],
            params: [space.map_length(half_width), next.x, next.y, joined],
            ..*self
        }
    }
}

impl IconInstance {
    fn moved(&self, space: Space) -> Self {
        Self {
            rect: moved_box(self.rect, space),
            ..*self
        }
    }
}

impl ImageInstance {
    fn moved(&self, space: Space) -> Self {
        Self {
            rect: moved_box(self.rect, space),
            radii: moved_lengths(self.radii, space),
            ..*self
        }
    }
}

#[cfg(test)]
mod tests;
