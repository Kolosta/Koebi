//! Scene description: what to draw this frame, layer by layer, each layer in painter's order.

use koebi_core::{Color, Rect, Space, Vec2};
use koebi_gpu::Pod;
use koebi_text::{FontId, GlyphId, TextBlock, TextLine};

use crate::batch::{Batch, Batches};
use crate::fill::{Fill, FillInstance, FillPrimitive};
use crate::icon::{IconInstance, IconPrimitive};
use crate::image::{ImageInstance, ImagePrimitive};

mod picture;

pub use picture::Picture;

/// Per-corner values of a rectangle: top-left, top-right, bottom-right, bottom-left.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Corners {
    /// Top-left corner.
    pub top_left: f32,
    /// Top-right corner.
    pub top_right: f32,
    /// Bottom-right corner.
    pub bottom_right: f32,
    /// Bottom-left corner.
    pub bottom_left: f32,
}

impl Corners {
    /// Every corner square.
    pub const ZERO: Self = Self::all(0.0);

    /// The same value at every corner.
    pub const fn all(value: f32) -> Self {
        Self {
            top_left: value,
            top_right: value,
            bottom_right: value,
            bottom_left: value,
        }
    }

    /// The values in shader order: top-left, top-right, bottom-right, bottom-left.
    pub const fn to_array(self) -> [f32; 4] {
        [
            self.top_left,
            self.top_right,
            self.bottom_right,
            self.bottom_left,
        ]
    }

    /// The largest value.
    pub fn max(self) -> f32 {
        self.top_left
            .max(self.top_right)
            .max(self.bottom_right)
            .max(self.bottom_left)
    }
}

/// Per-side values of a rectangle: top, right, bottom, left.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Sides {
    /// Top side.
    pub top: f32,
    /// Right side.
    pub right: f32,
    /// Bottom side.
    pub bottom: f32,
    /// Left side.
    pub left: f32,
}

impl Sides {
    /// Nothing on any side.
    pub const ZERO: Self = Self::all(0.0);

    /// The same value on every side.
    pub const fn all(value: f32) -> Self {
        Self {
            top: value,
            right: value,
            bottom: value,
            left: value,
        }
    }

    /// The values in shader order: top, right, bottom, left.
    pub const fn to_array(self) -> [f32; 4] {
        [self.top, self.right, self.bottom, self.left]
    }

    /// The largest value.
    pub fn max(self) -> f32 {
        self.top.max(self.right).max(self.bottom).max(self.left)
    }
}

/// How far below a half pixel a position still rounds up to the next pixel edge, in physical
/// pixels. Interfaces add lengths such as `3 / 1.75` that floating point cannot hold exactly,
/// so an edge meant to lie exactly half way between two pixels lands a hair below or above it:
/// without this margin, two edges meant to be 3 pixels apart could come out 2 or 4. The
/// rectangle shader uses the same value.
pub const TIE_TOLERANCE: f32 = 1.0 / 256.0;

/// The least size of text a scene draws, in physical pixels ([`Scene::set_scale_factor`]): the
/// em of its glyphs once mapped out of the spaces in force. A smaller glyph draws as nothing,
/// its ink covering a few hundredths of a pixel at most, so the scene skips it, a line of text
/// whole before looking at its glyphs: a graph seen from far out holds thousands of them
/// (ADR 0041).
pub const LEAST_TEXT_SIZE: f32 = 0.25;

/// A side of a rectangle thinner than this, in physical pixels, keeps one pixel from its
/// snapped near edge (`shaders/rect.vert`): it may draw up to a pixel past its far edge.
const THIN: f32 = 2.0;

/// Physical pixels per logical pixel of the target: 1 until told ([`Scene::set_scale_factor`]).
#[derive(Clone, Copy, Debug, PartialEq)]
struct ScaleFactor(f32);

impl Default for ScaleFactor {
    fn default() -> Self {
        Self(1.0)
    }
}

/// The physical pixel edge nearest `physical` (a position in physical pixels), ties and
/// positions within [`TIE_TOLERANCE`] below them going up: where the renderer puts a snapped
/// rectangle's edge or a clip's.
pub fn pixel_edge(physical: f32) -> f32 {
    (physical + 0.5 + TIE_TOLERANCE).floor()
}

/// How the straight edges of a rectangle meet the pixel grid.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Edges {
    /// Each edge goes to the nearest pixel edge (the default, for interfaces): straight edges
    /// are sharp at every scale, rectangles sharing an edge stay joined, and a rectangle or a
    /// border thinner than two pixels keeps its thickness wherever it lies. Corners stay smooth.
    #[default]
    Snapped,
    /// Edges stay where they are, between pixels if they fall there, the pixels they cross
    /// partly covered: for content that moves or scales continuously, like a canvas.
    Exact,
}

/// A rectangle with a fill, a radius per corner and an inner border with a width per side.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RectPrimitive {
    /// Bounds, in logical pixels or in the space in force ([`Scene::push_space`]), like every
    /// length of a primitive.
    pub rect: Rect,
    /// Fill color.
    pub fill: Color,
    /// Corner radii, each clamped to half the smallest side.
    pub corner_radii: Corners,
    /// Border widths, drawn inside the bounds; zero on every side disables
    /// the border.
    pub border_widths: Sides,
    /// Border color.
    pub border_color: Color,
    /// How its straight edges meet the pixel grid.
    pub edges: Edges,
    /// Filled outside its shape, up to its bounds: the outsides of its rounded corners. It has
    /// no border then.
    pub inverted: bool,
}

impl RectPrimitive {
    /// A filled rectangle with square corners and no border.
    pub const fn new(rect: Rect, fill: Color) -> Self {
        Self {
            rect,
            fill,
            corner_radii: Corners::ZERO,
            border_widths: Sides::ZERO,
            border_color: Color::TRANSPARENT,
            edges: Edges::Snapped,
            inverted: false,
        }
    }

    /// The same rectangle with its straight edges meeting the pixel grid as `edges` says.
    #[must_use]
    pub const fn with_edges(mut self, edges: Edges) -> Self {
        self.edges = edges;
        self
    }

    /// The same rectangle filled outside its shape: only the outsides of its rounded corners.
    #[must_use]
    pub const fn inverted(mut self) -> Self {
        self.inverted = true;
        self
    }

    /// The same radius at every corner.
    #[must_use]
    pub const fn with_corner_radius(mut self, radius: f32) -> Self {
        self.corner_radii = Corners::all(radius);
        self
    }

    /// A radius per corner.
    #[must_use]
    pub const fn with_corner_radii(mut self, radii: Corners) -> Self {
        self.corner_radii = radii;
        self
    }

    /// An inner border of the same width on every side.
    #[must_use]
    pub const fn with_border(mut self, width: f32, color: Color) -> Self {
        self.border_widths = Sides::all(width);
        self.border_color = color;
        self
    }

    /// An inner border with a width per side: a header's bottom border, the shared edge of
    /// grouped buttons drawn by one of them.
    #[must_use]
    pub const fn with_border_widths(mut self, widths: Sides, color: Color) -> Self {
        self.border_widths = widths;
        self.border_color = color;
        self
    }
}

/// A straight segment with round caps, or two joined at a corner: strokes of check marks,
/// chevrons and icons.
///
/// Caps extend half the width beyond both ends, so segments sharing an end point join with a
/// round corner, and a zero-length segment is a dot. Where separate segments overlap, their
/// anti-aliased edges blend twice and the overlap looks heavier; the two segments of one
/// primitive ([`LinePrimitive::then`]) cover each pixel once, so that their corner keeps the
/// weight of the rest of the stroke.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LinePrimitive {
    /// Start point, in logical pixels or in the space in force ([`Scene::push_space`]).
    pub from: Vec2,
    /// End point.
    pub to: Vec2,
    /// The end of a second segment, from `to`.
    pub next: Option<Vec2>,
    /// Stroke width.
    pub width: f32,
    /// Color.
    pub color: Color,
}

impl LinePrimitive {
    /// A segment from `from` to `to`.
    pub const fn new(from: Vec2, to: Vec2, width: f32, color: Color) -> Self {
        Self {
            from,
            to,
            next: None,
            width,
            color,
        }
    }

    /// The stroke going on from `to` to `next`: one stroke with a round corner at `to`. A
    /// primitive joins two segments at most: calling it again moves the end of the second.
    #[must_use]
    pub const fn then(self, next: Vec2) -> Self {
        Self {
            next: Some(next),
            ..self
        }
    }

    /// The points of the stroke: `from`, `to`, and `next` when it goes on.
    fn points(&self) -> impl Iterator<Item = Vec2> {
        [Some(self.from), Some(self.to), self.next]
            .into_iter()
            .flatten()
    }
}

/// One glyph, drawn from its curves at any size and angle.
///
/// The renderer reads its outline from its fonts ([`crate::Renderer2D::set_fonts`]) once, and
/// covers its pixels from the curves in the fragment shader. An upright glyph's baseline goes to
/// a whole physical pixel, so that horizontal stems stay crisp; its pen keeps its exact place
/// across.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GlyphPrimitive {
    /// The glyph's font, in the renderer's fonts.
    pub font: FontId,
    /// The glyph.
    pub glyph: GlyphId,
    /// Size per em, in logical pixels or in the space in force ([`Scene::push_space`]).
    pub size: f32,
    /// Pen position on the baseline.
    pub origin: Vec2,
    /// Turn about the pen position, clockwise, in radians.
    pub rotation: f32,
    /// Color.
    pub color: Color,
}

/// GPU layout of one rectangle (vertex buffer, per-instance step).
///
/// Must match the inputs of `shaders/rect.vert`.
#[derive(Clone, Copy, Debug, PartialEq)]
#[repr(C)]
pub(crate) struct RectInstance {
    /// `x, y, width, height` in logical pixels.
    pub(crate) rect: [f32; 4],
    /// Premultiplied fill.
    pub(crate) fill: [f32; 4],
    /// Premultiplied border color.
    pub(crate) border_color: [f32; 4],
    /// Corner radii in logical pixels: top-left, top-right, bottom-right, bottom-left.
    pub(crate) radii: [f32; 4],
    /// Border widths in logical pixels: top, right, bottom, left.
    pub(crate) borders: [f32; 4],
    /// 1 for exact edges, 1 for a fill outside its shape; the rest is unused.
    pub(crate) options: [f32; 4],
}

// SAFETY: `repr(C)` struct of six `[f32; 4]` arrays: 96 bytes with no padding, and every bit
// pattern is a valid value.
unsafe impl Pod for RectInstance {}
const _: () = assert!(size_of::<RectInstance>() == 96);

impl RectInstance {
    pub(crate) const STRIDE: u32 = 96;

    fn from_primitive(primitive: &RectPrimitive) -> Self {
        let r = primitive.rect;
        let positive = |values: [f32; 4]| values.map(|value| value.max(0.0));
        Self {
            rect: [r.min.x, r.min.y, r.width(), r.height()],
            fill: primitive.fill.premultiplied(),
            border_color: primitive.border_color.premultiplied(),
            radii: positive(primitive.corner_radii.to_array()),
            borders: positive(primitive.border_widths.to_array()),
            options: [
                f32::from(u8::from(primitive.edges == Edges::Exact)),
                f32::from(u8::from(primitive.inverted)),
                0.0,
                0.0,
            ],
        }
    }
}

/// GPU layout of one segment (vertex buffer, per-instance step).
///
/// Must match the inputs of `shaders/line.vert`.
#[derive(Clone, Copy, Debug, PartialEq)]
#[repr(C)]
pub(crate) struct LineInstance {
    /// `from.x, from.y, to.x, to.y` in logical pixels.
    pub(crate) points: [f32; 4],
    /// Premultiplied color.
    pub(crate) color: [f32; 4],
    /// `half_width, next.x, next.y, 1` in logical pixels for two joined segments,
    /// `half_width, 0, 0, 0` for one.
    pub(crate) params: [f32; 4],
}

// SAFETY: `repr(C)` struct of three `[f32; 4]` arrays: 48 bytes with no padding, and every bit
// pattern is a valid value.
unsafe impl Pod for LineInstance {}
const _: () = assert!(size_of::<LineInstance>() == 48);

impl LineInstance {
    pub(crate) const STRIDE: u32 = 48;

    fn from_primitive(primitive: &LinePrimitive) -> Self {
        let (from, to) = (primitive.from, primitive.to);
        let half_width = primitive.width * 0.5;
        Self {
            points: [from.x, from.y, to.x, to.y],
            color: primitive.color.premultiplied(),
            params: primitive.next.map_or([half_width, 0.0, 0.0, 0.0], |next| {
                [half_width, next.x, next.y, 1.0]
            }),
        }
    }
}

/// The primitive types, one pipeline each.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PrimitiveKind {
    Rect,
    Line,
    Glyph,
    Fill,
    Icon,
    Image,
}

impl PrimitiveKind {
    /// How many types there are.
    pub(crate) const COUNT: usize = 6;

    /// Every type.
    pub(crate) const ALL: [Self; Self::COUNT] = [
        Self::Rect,
        Self::Line,
        Self::Glyph,
        Self::Fill,
        Self::Icon,
        Self::Image,
    ];
}

/// What primitives are clipped to. Each instance carries its own ([`Scene::clip_ids`]): clips
/// never split a batch.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Clip {
    /// The rectangle they stay in, in logical pixels, its edges on whole pixels once drawn.
    pub(crate) rect: Rect,
    /// The rounded shape cutting them, its rectangle in logical pixels, if any.
    pub(crate) rounded: Option<(Rect, Corners)>,
}

/// The 2D primitives of one frame.
///
/// - **Layers**: primitives go to the current layer ([`Scene::push_layer`]); layers draw in
///   increasing order, each in insertion order (later on top). A menu pushed on a higher layer
///   covers what the base layer draws after it.
/// - **Clips**: primitives pushed between [`Scene::push_clip`] and [`Scene::pop_clip`] are
///   clipped to the rectangle (intersected with the clips around it): an editor's content stays
///   in its area, a scrolled list in its viewport. A layer pushed inside clips starts unclipped:
///   a menu is not limited to the area that opened it. [`Scene::push_rounded_clip`] also cuts
///   them at rounded corners, whatever they are: an area cuts all it holds.
/// - **Spaces**: primitives pushed between [`Scene::push_space`] and [`Scene::pop_space`] are
///   given in the local units of a zoomable space, which the scene maps to logical pixels as
///   they are pushed (ADR 0030): positions, sizes, radii, borders, widths and clips alike. Edges
///   then snap to physical pixels as anywhere else, after the space.
/// - **Batches**: primitives of a type draw together in one instanced draw unless something
///   drawn between them overlaps them (ADR 0025): pushing in painter's order is all a
///   caller does.
/// - **Pictures**: what is pushed between [`Scene::begin_picture`] and [`Scene::end_picture`]
///   is kept in a [`Picture`], which [`Scene::push_picture`] gives again in later frames,
///   moved and scaled, without drawing it anew (ADR 0041).
///
/// Reuse one scene across frames with [`Scene::clear`]: storage is kept, so steady-state
/// frames do not allocate.
#[derive(Clone, Debug, Default)]
pub struct Scene {
    clear_color: Color,
    rects: Vec<RectInstance>,
    lines: Vec<LineInstance>,
    fills: Vec<FillInstance>,
    icons: Vec<IconInstance>,
    images: Vec<ImageInstance>,
    /// Glyphs stay descriptions: their instances depend on the glyph store and the scale factor.
    glyphs: Vec<GlyphPrimitive>,
    /// The batch of each instance of each type, by type: the instances in push order.
    owners: [Vec<u32>; PrimitiveKind::COUNT],
    /// The clip of each instance of each type, by type ([`Scene::clip_ids`]).
    clip_ids: [Vec<u32>; PrimitiveKind::COUNT],
    /// Every clip pushed this frame: clip number `n` is `clip_table[n - 1]`, 0 none.
    clip_table: Vec<Clip>,
    batches: Batches,
    /// The layer primitives go to.
    layer: u8,
    /// The clips in force, each intersected with the one before it in its layer context, and
    /// their numbers.
    clips: Vec<(Clip, u32)>,
    /// Where the clips of the current layer context start in `clips`.
    clip_base: usize,
    /// The layer and clip base of each enclosing layer context.
    layer_stack: Vec<(u8, usize)>,
    /// The space primitives are given in, mapping them to logical pixels, and those it was
    /// pushed in.
    space: Space,
    spaces: Vec<Space>,
    /// What pictures need from frame to frame ([`Scene::begin_picture`]).
    recorder: picture::Recorder,
    /// Physical pixels per logical pixel of the target, kept from frame to frame.
    scale_factor: ScaleFactor,
}

impl Scene {
    /// An empty scene cleared to transparent black.
    pub fn new() -> Self {
        Self::default()
    }

    /// Tells the scene the physical pixels per logical pixel of the target it is drawn to (1 until
    /// told): the least size of text it draws ([`LEAST_TEXT_SIZE`]) and how far a thin shape
    /// reaches once snapped to pixels follow. Kept across [`Scene::clear`]; a scale that is not
    /// positive and finite is ignored.
    pub fn set_scale_factor(&mut self, scale_factor: f32) {
        if scale_factor > 0.0 && scale_factor.is_finite() {
            self.scale_factor = ScaleFactor(scale_factor);
        }
    }

    /// The physical pixels per logical pixel of the target ([`Scene::set_scale_factor`]).
    pub fn scale_factor(&self) -> f32 {
        self.scale_factor.0
    }

    /// Removes every primitive, keeping allocated storage.
    pub fn clear(&mut self) {
        self.rects.clear();
        self.lines.clear();
        self.fills.clear();
        self.icons.clear();
        self.images.clear();
        self.glyphs.clear();
        for owners in &mut self.owners {
            owners.clear();
        }
        for clips in &mut self.clip_ids {
            clips.clear();
        }
        self.clip_table.clear();
        self.batches.clear();
        self.layer = 0;
        self.clips.clear();
        self.clip_base = 0;
        self.layer_stack.clear();
        self.space = Space::IDENTITY;
        self.spaces.clear();
        self.recorder.clear();
    }

    /// Takes the primitives pushed from now on in the local units of `space`, opened in the
    /// space in force, until the matching [`Scene::pop_space`]: what they give in its units
    /// lands at `point * scale + offset` in the units around it. A space that cannot be drawn
    /// draws nothing ([`Space::COLLAPSED`]).
    pub fn push_space(&mut self, space: Space) {
        self.spaces.push(self.space);
        self.space = self.space.then(space);
    }

    /// Takes the primitives pushed from now on in logical pixels again, outside every space in
    /// force, until the matching [`Scene::pop_space`]: a menu opened from a zoomed node draws
    /// at the window's scale.
    pub fn push_root_space(&mut self) {
        self.spaces.push(self.space);
        self.space = Space::IDENTITY;
    }

    /// Returns to the space of before the matching [`Scene::push_space`] or
    /// [`Scene::push_root_space`].
    pub fn pop_space(&mut self) {
        if let Some(space) = self.spaces.pop() {
            self.space = space;
        }
    }

    /// The space primitives are given in: [`Space::IDENTITY`] outside every space, where they
    /// are in logical pixels.
    pub fn space(&self) -> Space {
        self.space
    }

    /// Pushes the primitives that follow to `layer`, without the clips in force, until the
    /// matching [`Scene::pop_layer`]. Layers draw in increasing order: 0 is the base. While a
    /// picture records ([`Scene::begin_picture`]), they stay on its layer: a picture holds one.
    pub fn push_layer(&mut self, layer: u8) {
        self.layer_stack.push((self.layer, self.clip_base));
        if !self.is_recording() {
            self.layer = layer;
        }
        self.clip_base = self.clips.len();
    }

    /// Returns to the layer and clips of before the matching [`Scene::push_layer`].
    pub fn pop_layer(&mut self) {
        self.clips.truncate(self.clip_base);
        if let Some((layer, clip_base)) = self.layer_stack.pop() {
            self.layer = layer;
            self.clip_base = clip_base;
        }
    }

    /// The layer primitives are pushed to.
    pub fn layer(&self) -> u8 {
        self.layer
    }

    /// Clips the primitives pushed from now on to `rect` (in the space in force), within the
    /// current clip, until the matching [`Scene::pop_clip`].
    pub fn push_clip(&mut self, rect: Rect) {
        let rounded = self.current_clip().and_then(|clip| clip.rounded);
        let rect = self.clipped_rect(self.space.map_rect(rect));
        self.enter_clip(Clip { rect, rounded });
    }

    /// Like [`Scene::push_clip`], the primitives also cut at the corners of `rect`, each rounded
    /// by its radius: what they draw there disappears as the corner of a rectangle of that shape
    /// would. Only the innermost rounded clip cuts: nest them only inside each other's straight
    /// edges.
    pub fn push_rounded_clip(&mut self, rect: Rect, radii: Corners) {
        let rect = self.space.map_rect(rect);
        let radii = scaled_corners(radii, self.space.scale);
        let clipped = self.clipped_rect(rect);
        self.enter_clip(Clip {
            rect: clipped,
            rounded: Some((rect, radii)),
        });
    }

    /// Numbers `clip` and puts it in force.
    fn enter_clip(&mut self, clip: Clip) {
        self.clip_table.push(clip);
        // More than 4 billion clips in a frame: the last ones share a number.
        let id = u32::try_from(self.clip_table.len()).unwrap_or(u32::MAX);
        self.clips.push((clip, id));
    }

    /// `rect` within the current clip.
    fn clipped_rect(&self, rect: Rect) -> Rect {
        match self.clip() {
            Some(outer) => outer.intersection(&rect).unwrap_or(Rect::ZERO),
            None => rect,
        }
    }

    fn current_clip(&self) -> Option<Clip> {
        self.clips[self.clip_base..].last().map(|&(clip, _)| clip)
    }

    /// The number of the clip in force, 0 without one.
    fn current_clip_id(&self) -> u32 {
        self.clips[self.clip_base..].last().map_or(0, |&(_, id)| id)
    }

    /// Ends the innermost clip of the current layer context.
    pub fn pop_clip(&mut self) {
        if self.clips.len() > self.clip_base {
            self.clips.pop();
        }
    }

    /// The clip primitives are pushed with, if any, in logical pixels whatever the space.
    pub fn clip(&self) -> Option<Rect> {
        self.current_clip().map(|clip| clip.rect)
    }

    /// The rounded shape cutting the primitives pushed now, if any: its rectangle and radii, in
    /// logical pixels whatever the space.
    pub fn rounded_clip(&self) -> Option<(Rect, Corners)> {
        self.current_clip().and_then(|clip| clip.rounded)
    }

    /// `false` when `bounds` lie entirely outside the current clip.
    fn visible(&self, bounds: Rect) -> bool {
        self.clip()
            .is_none_or(|clip| bounds.intersection(&clip).is_some())
    }

    /// Sets the color the target is cleared to before drawing.
    pub fn set_clear_color(&mut self, color: Color) {
        self.clear_color = color;
    }

    /// The clear color.
    pub fn clear_color(&self) -> Color {
        self.clear_color
    }

    /// Appends a rectangle. Empty or fully transparent rectangles are culled.
    pub fn push_rect(&mut self, primitive: &RectPrimitive) {
        let scale = self.space.scale;
        let primitive = &RectPrimitive {
            rect: self.space.map_rect(primitive.rect),
            corner_radii: scaled_corners(primitive.corner_radii, scale),
            border_widths: Sides {
                top: primitive.border_widths.top * scale,
                right: primitive.border_widths.right * scale,
                bottom: primitive.border_widths.bottom * scale,
                left: primitive.border_widths.left * scale,
            },
            ..*primitive
        };
        let invisible = primitive.fill.a <= 0.0
            && (primitive.border_widths.max() <= 0.0 || primitive.border_color.a <= 0.0);
        if primitive.rect.is_empty() || invisible || !self.visible(primitive.rect) {
            return;
        }
        self.rects.push(RectInstance::from_primitive(primitive));
        let drawn = self.drawn_rect(primitive.rect);
        self.join_batch(PrimitiveKind::Rect, drawn);
    }

    /// Appends a fill ([`FillPrimitive`]). Empty fills are culled.
    pub fn push_fill(&mut self, primitive: &FillPrimitive) {
        let scale = self.space.scale;
        let fill = match primitive.fill {
            Fill::Checker { size, light, dark } => Fill::Checker {
                size: size * scale,
                light,
                dark,
            },
            Fill::Arrow {
                pointing,
                color,
                outline,
                outline_width,
            } => Fill::Arrow {
                pointing,
                color,
                outline,
                outline_width: outline_width * scale,
            },
            Fill::Dots {
                origin,
                spacing,
                subdivisions,
                size,
                color,
                fine,
            } => Fill::Dots {
                origin: self.space.map_point(origin),
                spacing: spacing * scale,
                subdivisions,
                size: size * scale,
                color,
                fine,
            },
            fill => fill,
        };
        let primitive = &FillPrimitive {
            rect: self.space.map_rect(primitive.rect),
            fill,
            corner_radii: scaled_corners(primitive.corner_radii, scale),
            ..*primitive
        };
        if primitive.rect.is_empty() || !self.visible(primitive.rect) {
            return;
        }
        self.fills.push(FillInstance::from_primitive(primitive));
        self.join_batch(PrimitiveKind::Fill, primitive.rect);
    }

    /// Appends an icon ([`IconPrimitive`]). Icons without size or opacity, or with a
    /// non-finite rectangle, are culled.
    pub fn push_icon(&mut self, primitive: &IconPrimitive) {
        let primitive = &IconPrimitive {
            rect: self.space.map_rect(primitive.rect),
            ..*primitive
        };
        let rect = primitive.rect;
        let finite = [rect.min.x, rect.min.y, rect.max.x, rect.max.y]
            .iter()
            .all(|v| v.is_finite());
        // A NaN opacity is culled too: it would blank the icon's whole square.
        let visible = primitive.opacity.partial_cmp(&0.0) == Some(core::cmp::Ordering::Greater);
        if !finite || rect.is_empty() || !visible || !self.visible(rect) {
            return;
        }
        self.icons.push(IconInstance::from_primitive(primitive));
        // A turned icon reaches past its square: the circle through its corners.
        let reach = rect.size().length() * 0.5;
        self.join_batch(
            PrimitiveKind::Icon,
            Rect::from_center_size(rect.center(), Vec2::splat(2.0 * reach)),
        );
    }

    /// Appends an image ([`ImagePrimitive`]). Images without size or opacity, or with a
    /// non-finite rectangle, are culled. Images of one texture draw together; each texture
    /// takes a draw of its own.
    pub fn push_image(&mut self, primitive: &ImagePrimitive) {
        let primitive = &ImagePrimitive {
            rect: self.space.map_rect(primitive.rect),
            corner_radii: scaled_corners(primitive.corner_radii, self.space.scale),
            ..*primitive
        };
        let rect = primitive.rect;
        let finite = [rect.min.x, rect.min.y, rect.max.x, rect.max.y]
            .iter()
            .all(|v| v.is_finite());
        // A NaN opacity is culled too.
        let visible = primitive.opacity.partial_cmp(&0.0) == Some(core::cmp::Ordering::Greater);
        if !finite || rect.is_empty() || !visible || !self.visible(rect) {
            return;
        }
        self.images.push(ImageInstance::from_primitive(primitive));
        self.join_keyed_batch(PrimitiveKind::Image, primitive.image.key(), rect);
    }

    /// Appends a segment, or two joined. Strokes without width or color are culled, and so are
    /// strokes with a non-finite coordinate or width, which cannot be drawn.
    pub fn push_line(&mut self, primitive: &LinePrimitive) {
        let space = self.space;
        let primitive = &LinePrimitive {
            from: space.map_point(primitive.from),
            to: space.map_point(primitive.to),
            next: primitive.next.map(|next| space.map_point(next)),
            width: space.map_length(primitive.width),
            color: primitive.color,
        };
        let width = primitive.width;
        let finite = width.is_finite()
            && primitive
                .points()
                .all(|point| point.x.is_finite() && point.y.is_finite());
        if !finite || width <= 0.0 || primitive.color.a <= 0.0 {
            return;
        }
        // A line thinner than a pixel is drawn one pixel wide, faded (`shaders/line.vert`).
        let reach = Vec2::splat((width * 0.5).max(0.5 / self.scale_factor.0));
        let (low, high) = primitive
            .points()
            .fold((primitive.from, primitive.from), |(low, high), point| {
                (low.min(point), high.max(point))
            });
        let bounds = Rect::from_min_max(low - reach, high + reach);
        if !self.visible(bounds) {
            return;
        }
        self.lines.push(LineInstance::from_primitive(primitive));
        self.join_batch(PrimitiveKind::Line, bounds);
    }

    /// Appends a glyph. Glyphs without color, smaller than [`LEAST_TEXT_SIZE`] once drawn, or
    /// with a non-finite position, are culled. Its outline unknown here, it is taken to cover two
    /// ems around its pen, whatever its turn: text pushed with [`Scene::push_text`] and the like
    /// gives each glyph its own box.
    pub fn push_glyph(&mut self, glyph: &GlyphPrimitive) {
        let bounds = Rect::from_center_size(glyph.origin, Vec2::splat(4.0 * glyph.size));
        self.push_glyph_covering(glyph, bounds);
    }

    /// Appends `glyph`, whose outline lies inside `bounds`, both in the space in force.
    fn push_glyph_covering(&mut self, glyph: &GlyphPrimitive, bounds: Rect) {
        let glyph = &GlyphPrimitive {
            origin: self.space.map_point(glyph.origin),
            size: self.space.map_length(glyph.size),
            ..*glyph
        };
        let bounds = self.space.map_rect(bounds);
        let finite = [glyph.origin.x, glyph.origin.y, glyph.size, glyph.rotation]
            .iter()
            .all(|v| v.is_finite());
        // A picture keeps text however small: it may be given again larger.
        let least = if self.is_recording() {
            f32::MIN_POSITIVE
        } else {
            LEAST_TEXT_SIZE / self.scale_factor.0
        };
        if !finite || glyph.size < least || glyph.color.a <= 0.0 {
            return;
        }
        // A pixel around for the coverage of the edges.
        if !self.visible(bounds.inset(-1.0)) {
            return;
        }
        self.glyphs.push(*glyph);
        // An upright glyph's baseline goes to a whole physical pixel: its ink up to half a
        // pixel up or down.
        let half = Vec2::new(0.0, 0.5 / self.scale_factor.0);
        let drawn = Rect::from_min_max(bounds.min - half, bounds.max + half);
        self.join_batch(PrimitiveKind::Glyph, drawn);
    }

    /// Appends the glyphs of `line`, its baseline starting at `origin` (in the space in force), at
    /// the size it was laid out at: none when they would be smaller than [`LEAST_TEXT_SIZE`].
    pub fn push_text(&mut self, line: &TextLine, origin: Vec2, color: Color) {
        if self.is_too_small(line.size()) {
            return;
        }
        for placed in line.glyphs() {
            // Without an outline, a glyph draws nothing.
            let Some(ink) = placed.ink else { continue };
            let pen = Vec2::new(origin.x + placed.x, origin.y);
            let glyph = GlyphPrimitive {
                font: placed.font,
                glyph: placed.glyph,
                size: line.size(),
                origin: pen,
                rotation: 0.0,
                color,
            };
            self.push_glyph_covering(&glyph, ink.translate(pen));
        }
    }

    /// Appends the glyphs of `line` turned clockwise by `rotation` radians about `origin`, the
    /// start of its baseline (in the space in force): none when they would be smaller than
    /// [`LEAST_TEXT_SIZE`].
    pub fn push_text_rotated(
        &mut self,
        line: &TextLine,
        origin: Vec2,
        color: Color,
        rotation: f32,
    ) {
        if self.is_too_small(line.size()) {
            return;
        }
        let (sin, cos) = rotation.sin_cos();
        for placed in line.glyphs() {
            let Some(ink) = placed.ink else { continue };
            let pen = origin + Vec2::new(placed.x * cos, placed.x * sin);
            let glyph = GlyphPrimitive {
                font: placed.font,
                glyph: placed.glyph,
                size: line.size(),
                origin: pen,
                rotation,
                color,
            };
            self.push_glyph_covering(&glyph, turned(ink, sin, cos).translate(pen));
        }
    }

    /// Appends the glyphs of a laid-out block whose top-left corner is `origin` (in the space
    /// in force), turned clockwise by `rotation` radians about it: none when they would be
    /// smaller than [`LEAST_TEXT_SIZE`].
    pub fn push_block(&mut self, block: &TextBlock, origin: Vec2, color: Color, rotation: f32) {
        if self.is_too_small(block.size()) {
            return;
        }
        let (sin, cos) = rotation.sin_cos();
        for line in block.lines() {
            for placed in &block.glyphs()[line.glyphs.clone()] {
                let Some(ink) = placed.ink else { continue };
                let (x, y) = (placed.x, line.baseline);
                let pen = origin + Vec2::new(x * cos - y * sin, x * sin + y * cos);
                let glyph = GlyphPrimitive {
                    font: placed.font,
                    glyph: placed.glyph,
                    size: block.size(),
                    origin: pen,
                    rotation,
                    color,
                };
                self.push_glyph_covering(&glyph, turned(ink, sin, cos).translate(pen));
            }
        }
    }

    /// Whether glyphs `size` large in the space in force would be smaller than
    /// [`LEAST_TEXT_SIZE`] once drawn.
    fn is_too_small(&self, size: f32) -> bool {
        !self.is_recording() && self.space.map_length(size) * self.scale_factor.0 < LEAST_TEXT_SIZE
    }

    /// What `rect`, in logical pixels, covers once drawn: a side thinner than [`THIN`] pixels
    /// may reach a pixel past its far edge.
    fn drawn_rect(&self, rect: Rect) -> Rect {
        let pixel = 1.0 / self.scale_factor.0;
        let reach = |size: f32| {
            if size * self.scale_factor.0 < THIN {
                pixel
            } else {
                0.0
            }
        };
        let far = Vec2::new(reach(rect.width()), reach(rect.height()));
        Rect::from_min_max(rect.min, rect.max + far)
    }

    /// Files the primitive just pushed, of `kind`, its geometry inside `bounds` (the fringe of
    /// its anti-aliased edges left out), in a batch ([`Batches::join`]), with the clip in force.
    fn join_batch(&mut self, kind: PrimitiveKind, bounds: Rect) {
        self.join_keyed_batch(kind, 0, bounds);
    }

    /// Like [`Scene::join_batch`], in a batch of primitives sharing `key` (an image's).
    fn join_keyed_batch(&mut self, kind: PrimitiveKind, key: u32, bounds: Rect) {
        // Nothing is drawn outside the clip: what lies there overlaps nothing.
        let bounds = self
            .current_clip()
            .and_then(|clip| clip.rect.intersection(&bounds))
            .unwrap_or(bounds);
        let batch = self.batches.join(kind, key, self.layer, bounds);
        self.owners[kind as usize].push(batch);
        self.clip_ids[kind as usize].push(self.current_clip_id());
    }

    /// Number of rectangles.
    pub fn rect_count(&self) -> usize {
        self.rects.len()
    }

    /// The fill of each rectangle, premultiplied, in the order pushed: what the tests of a
    /// component check it drew.
    pub fn rect_fills(&self) -> impl ExactSizeIterator<Item = [f32; 4]> + '_ {
        self.rects.iter().map(|rect| rect.fill)
    }

    /// Number of segments.
    pub fn line_count(&self) -> usize {
        self.lines.len()
    }

    /// Number of fills.
    pub fn fill_count(&self) -> usize {
        self.fills.len()
    }

    /// Number of icons.
    pub fn icon_count(&self) -> usize {
        self.icons.len()
    }

    /// Where each icon lies (x, y, width, height, in logical pixels) and its first zone's
    /// color, gamma-encoded with straight alpha (zero when it keeps its own colors), in the
    /// order pushed: what the tests of a component check it drew.
    pub fn icon_draws(&self) -> impl ExactSizeIterator<Item = ([f32; 4], [f32; 4])> + '_ {
        self.icons.iter().map(IconInstance::drawn)
    }

    /// Number of images.
    pub fn image_count(&self) -> usize {
        self.images.len()
    }

    /// Number of glyphs.
    pub fn glyph_count(&self) -> usize {
        self.glyphs.len()
    }

    /// The glyphs, in logical pixels, in the order pushed: what the tests of a component check
    /// it drew.
    pub fn glyphs(&self) -> &[GlyphPrimitive] {
        &self.glyphs
    }

    /// Number of draw calls the scene needs: one per batch, primitives of one type (and image)
    /// on one layer drawn together, what overlaps keeping its painter's order.
    pub fn draw_count(&self) -> usize {
        self.batches.len()
    }

    /// `true` when nothing will be drawn (the target is still cleared).
    pub fn is_empty(&self) -> bool {
        self.batches.is_empty()
    }

    pub(crate) fn rect_instances(&self) -> &[RectInstance] {
        &self.rects
    }

    pub(crate) fn line_instances(&self) -> &[LineInstance] {
        &self.lines
    }

    pub(crate) fn fill_instances(&self) -> &[FillInstance] {
        &self.fills
    }

    pub(crate) fn icon_instances(&self) -> &[IconInstance] {
        &self.icons
    }

    pub(crate) fn image_instances(&self) -> &[ImageInstance] {
        &self.images
    }

    /// The batch of each instance of `kind`, in push order.
    pub(crate) fn owners(&self, kind: PrimitiveKind) -> &[u32] {
        &self.owners[kind as usize]
    }

    /// The clip of each instance of `kind`, in push order: 0 for none, `n` for
    /// `clip_table()[n - 1]`.
    pub(crate) fn clip_ids(&self, kind: PrimitiveKind) -> &[u32] {
        &self.clip_ids[kind as usize]
    }

    /// Every clip pushed this frame, by number from 1.
    pub(crate) fn clip_table(&self) -> &[Clip] {
        &self.clip_table
    }

    /// The batches of the frame.
    pub(crate) fn batching(&self) -> &Batches {
        &self.batches
    }

    /// The batches in drawing order, with their numbers: layer by layer, each in painter's
    /// order.
    pub(crate) fn batches(&self) -> impl Iterator<Item = (u32, &Batch)> + '_ {
        self.batches.in_order()
    }
}

/// `radii` scaled by `scale`.
fn scaled_corners(radii: Corners, scale: f32) -> Corners {
    Corners {
        top_left: radii.top_left * scale,
        top_right: radii.top_right * scale,
        bottom_right: radii.bottom_right * scale,
        bottom_left: radii.bottom_left * scale,
    }
}

/// The box around `rect` (about the origin) turned clockwise by the angle of `sin` and `cos`.
fn turned(rect: Rect, sin: f32, cos: f32) -> Rect {
    let turn = |p: Vec2| Vec2::new(p.x * cos - p.y * sin, p.x * sin + p.y * cos);
    let corners = [
        turn(rect.min),
        turn(Vec2::new(rect.max.x, rect.min.y)),
        turn(rect.max),
        turn(Vec2::new(rect.min.x, rect.max.y)),
    ];
    let (low, high) = corners[1..]
        .iter()
        .fold((corners[0], corners[0]), |(low, high), p| {
            (low.min(*p), high.max(*p))
        });
    Rect::from_min_max(low, high)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::batch::DrawOrder;

    fn rect() -> Rect {
        Rect::from_origin_size(Vec2::new(10.0, 20.0), Vec2::new(30.0, 40.0))
    }

    fn line() -> LinePrimitive {
        LinePrimitive::new(Vec2::new(1.0, 2.0), Vec2::new(3.0, 4.0), 2.0, Color::WHITE)
    }

    /// A segment across [`rect`]: what follows it there draws after it.
    fn line_across() -> LinePrimitive {
        LinePrimitive::new(
            Vec2::new(5.0, 30.0),
            Vec2::new(50.0, 30.0),
            2.0,
            Color::WHITE,
        )
    }

    #[test]
    fn instances_are_premultiplied_and_use_origin_size() {
        let primitive = RectPrimitive::new(rect(), Color::new(1.0, 0.5, 0.0, 0.5))
            .with_corner_radius(4.0)
            .with_border(2.0, Color::WHITE);
        let instance = RectInstance::from_primitive(&primitive);
        assert_eq!(instance.rect, [10.0, 20.0, 30.0, 40.0]);
        assert_eq!(instance.fill, [0.5, 0.25, 0.0, 0.5]);
        assert_eq!(instance.border_color, [1.0, 1.0, 1.0, 1.0]);
        assert_eq!(instance.radii, [4.0; 4]);
        assert_eq!(instance.borders, [2.0; 4]);
        // Per corner and per side, in shader order; negative values become zero.
        let primitive = primitive
            .with_corner_radii(Corners {
                top_left: 1.0,
                top_right: 2.0,
                bottom_right: 3.0,
                bottom_left: -4.0,
            })
            .with_border_widths(
                Sides {
                    top: 0.0,
                    right: 1.0,
                    bottom: 2.0,
                    left: 3.0,
                },
                Color::BLACK,
            );
        let instance = RectInstance::from_primitive(&primitive);
        assert_eq!(instance.radii, [1.0, 2.0, 3.0, 0.0]);
        assert_eq!(instance.borders, [0.0, 1.0, 2.0, 3.0]);
    }

    #[test]
    fn line_instances_carry_end_points_and_half_width() {
        let primitive = LinePrimitive {
            color: Color::new(0.0, 1.0, 0.5, 0.5),
            ..line()
        };
        let instance = LineInstance::from_primitive(&primitive);
        assert_eq!(instance.points, [1.0, 2.0, 3.0, 4.0]);
        assert_eq!(instance.color, [0.0, 0.5, 0.25, 0.5]);
        assert_eq!(instance.params, [1.0, 0.0, 0.0, 0.0]);
        // A second segment joined at `to`.
        let joined = LineInstance::from_primitive(&line().then(Vec2::new(5.0, 2.0)));
        assert_eq!(joined.points, [1.0, 2.0, 3.0, 4.0]);
        assert_eq!(joined.params, [1.0, 5.0, 2.0, 1.0]);
    }

    #[test]
    fn icons_without_size_or_opacity_are_culled() {
        let mut scene = Scene::new();
        let icon = |rect: Rect, opacity: f32| IconPrimitive {
            opacity,
            ..IconPrimitive::tinted(rect, 0, Color::WHITE)
        };
        scene.push_icon(&icon(Rect::ZERO, 1.0));
        scene.push_icon(&icon(rect(), 0.0));
        // A NaN opacity would blank the whole square.
        scene.push_icon(&icon(rect(), f32::NAN));
        let far = Rect::from_origin_size(Vec2::new(f32::INFINITY, 0.0), Vec2::new(1.0, 1.0));
        scene.push_icon(&icon(far, 1.0));
        assert!(scene.is_empty());
        scene.push_icon(&icon(rect(), 0.5));
        assert_eq!(scene.icon_count(), 1);
    }

    #[test]
    fn invisible_and_empty_rects_are_culled() {
        let mut scene = Scene::new();
        scene.push_rect(&RectPrimitive::new(Rect::ZERO, Color::WHITE));
        scene.push_rect(&RectPrimitive::new(rect(), Color::TRANSPARENT));
        assert!(scene.is_empty());
        scene.push_rect(
            &RectPrimitive::new(rect(), Color::TRANSPARENT).with_border(1.0, Color::BLACK),
        );
        assert_eq!(scene.rect_count(), 1);
    }

    #[test]
    fn invisible_lines_are_culled_but_dots_are_kept() {
        let mut scene = Scene::new();
        for invisible in [
            LinePrimitive {
                width: 0.0,
                ..line()
            },
            LinePrimitive {
                width: f32::NAN,
                ..line()
            },
            LinePrimitive {
                color: Color::TRANSPARENT,
                ..line()
            },
            LinePrimitive {
                to: Vec2::new(f32::INFINITY, 0.0),
                ..line()
            },
            line().then(Vec2::new(0.0, f32::NAN)),
        ] {
            scene.push_line(&invisible);
        }
        assert!(scene.is_empty());
        let dot = Vec2::new(5.0, 5.0);
        scene.push_line(&LinePrimitive::new(dot, dot, 4.0, Color::WHITE));
        assert_eq!(scene.line_count(), 1);
    }

    #[test]
    fn consecutive_primitives_of_one_type_share_a_draw() {
        let mut scene = Scene::new();
        let rect = RectPrimitive::new(rect(), Color::WHITE);
        scene.push_rect(&rect);
        scene.push_rect(&rect);
        scene.push_line(&line_across());
        scene.push_line(&line_across());
        scene.push_line(&line_across());
        // Over the segments: after them, in a batch of its own.
        scene.push_rect(&rect);
        // With a stride of 1, a window is (first instance, instance count).
        let batches: Vec<_> = scene
            .batches()
            .map(|(id, batch)| (batch.kind, order(&scene).window(id, *batch, 1)))
            .collect();
        assert_eq!(
            batches,
            [
                (PrimitiveKind::Rect, (0, 2)),
                (PrimitiveKind::Line, (0, 3)),
                (PrimitiveKind::Rect, (2, 1)),
            ]
        );
        assert_eq!(scene.draw_count(), 3);
    }

    #[test]
    fn batches_draw_from_instance_zero_at_a_buffer_offset() {
        // Regression test for #61: MoltenVK on the iOS simulator rejects draws whose first
        // instance is not zero, so a run's start must move into the vertex buffer offset.
        let mut scene = Scene::new();
        let rect = RectPrimitive::new(rect(), Color::WHITE);
        scene.push_rect(&rect);
        scene.push_rect(&rect);
        scene.push_line(&line_across());
        scene.push_rect(&rect);
        let windows: Vec<_> = scene
            .batches()
            .map(|(id, batch)| order(&scene).window(id, *batch, RectInstance::STRIDE))
            .collect();
        assert_eq!(windows, [(0, 2), (0, 1), (192, 1)]);
    }

    /// Where the batches of `scene` lie once gathered.
    fn order(scene: &Scene) -> DrawOrder {
        let mut order = DrawOrder::default();
        order.compute(scene.batching());
        order
    }

    #[test]
    fn primitives_that_overlap_nothing_between_join_the_batch_of_their_type() {
        // Controls in a row: a background, then its label, then the next control's.
        let mut scene = Scene::new();
        for column in 0..4_u8 {
            let x = f32::from(column) * 100.0;
            let background = Rect::from_origin_size(Vec2::new(x, 0.0), Vec2::new(80.0, 24.0));
            scene.push_rect(&RectPrimitive::new(background, Color::WHITE));
            scene.push_glyph(&GlyphPrimitive {
                origin: Vec2::new(x + 10.0, 16.0),
                ..glyph()
            });
        }
        // One draw per type, the rectangles first: each label stays above its background.
        assert_eq!(scene.draw_count(), 2);
        let order = order(&scene);
        let kinds: Vec<_> = scene
            .batches()
            .map(|(id, batch)| (batch.kind, order.window(id, *batch, 1)))
            .collect();
        assert_eq!(
            kinds,
            [
                (PrimitiveKind::Rect, (0, 4)),
                (PrimitiveKind::Glyph, (0, 4)),
            ]
        );
        // A rectangle over a label: drawn after it, in a batch of its own.
        let over = Rect::from_origin_size(Vec2::new(0.0, 0.0), Vec2::new(40.0, 24.0));
        scene.push_rect(&RectPrimitive::new(over, Color::WHITE));
        assert_eq!(scene.draw_count(), 3);
    }

    #[test]
    fn instances_are_gathered_batch_after_batch_in_drawing_order() {
        let mut scene = Scene::new();
        let far = Rect::from_origin_size(Vec2::new(500.0, 0.0), Vec2::new(10.0, 10.0));
        scene.push_rect(&RectPrimitive::new(rect(), Color::WHITE));
        scene.push_line(&line());
        // Overlaps nothing drawn after the first rectangle: joins it, ahead of the line.
        scene.push_rect(&RectPrimitive::new(far, Color::BLACK));
        let mut order = order(&scene);
        let mut gathered = Vec::new();
        order.gather(
            scene.rect_instances(),
            scene.owners(PrimitiveKind::Rect),
            &mut gathered,
        );
        assert_eq!(gathered.len(), 2);
        assert_eq!(gathered[1], scene.rect_instances()[1]);
        assert_eq!(scene.draw_count(), 2);
    }

    fn glyph() -> GlyphPrimitive {
        GlyphPrimitive {
            font: FontId::default(),
            glyph: GlyphId(36),
            size: 14.0,
            origin: Vec2::new(4.0, 12.0),
            rotation: 0.0,
            color: Color::WHITE,
        }
    }

    #[test]
    fn invisible_glyphs_are_culled_and_runs_batch() {
        let mut scene = Scene::new();
        for invisible in [
            GlyphPrimitive {
                size: 0.0,
                ..glyph()
            },
            GlyphPrimitive {
                color: Color::TRANSPARENT,
                ..glyph()
            },
            GlyphPrimitive {
                origin: Vec2::new(f32::NAN, 0.0),
                ..glyph()
            },
        ] {
            scene.push_glyph(&invisible);
        }
        assert!(scene.is_empty());
        scene.push_glyph(&glyph());
        scene.push_glyph(&glyph());
        scene.push_rect(&RectPrimitive::new(rect(), Color::WHITE));
        scene.push_glyph(&glyph());
        let batches: Vec<_> = scene
            .batches()
            .map(|(id, batch)| (batch.kind, order(&scene).window(id, *batch, 1)))
            .collect();
        assert_eq!(
            batches,
            [
                (PrimitiveKind::Glyph, (0, 2)),
                (PrimitiveKind::Rect, (0, 1)),
                (PrimitiveKind::Glyph, (2, 1)),
            ]
        );
        assert_eq!(scene.glyph_count(), 3);
        scene.clear();
        assert_eq!(scene.glyph_count(), 0);
    }

    #[test]
    fn clips_nest_and_go_with_each_instance() {
        let mut scene = Scene::new();
        let rect = RectPrimitive::new(rect(), Color::WHITE);
        scene.push_rect(&rect);
        let area = Rect::from_origin_size(Vec2::new(0.0, 0.0), Vec2::new(100.0, 100.0));
        scene.push_clip(area);
        scene.push_rect(&rect);
        scene.push_rect(&rect);
        // A nested clip intersects with the one around it.
        scene.push_clip(Rect::from_origin_size(
            Vec2::new(20.0, 30.0),
            Vec2::new(200.0, 10.0),
        ));
        let inner = Rect::from_min_max(Vec2::new(20.0, 30.0), Vec2::new(100.0, 40.0));
        assert_eq!(scene.clip(), Some(inner));
        scene.push_rect(&rect);
        scene.pop_clip();
        scene.push_rect(&rect);
        scene.pop_clip();
        scene.push_rect(&rect);
        let clip = |id: u32| {
            id.checked_sub(1)
                .map(|at| scene.clip_table()[at as usize].rect)
        };
        let clips: Vec<_> = scene
            .clip_ids(PrimitiveKind::Rect)
            .iter()
            .map(|&id| clip(id))
            .collect();
        assert_eq!(
            clips,
            [None, Some(area), Some(area), Some(inner), Some(area), None]
        );
        // One draw: the clips go with the instances.
        assert_eq!(scene.draw_count(), 1);
        scene.push_clip(area);
        scene.clear();
        assert_eq!(scene.clip(), None);
        assert_eq!(scene.clip_table(), []);
    }

    #[test]
    fn rounded_clips_reach_the_clips_inside_them_and_stop_at_layers() {
        let mut scene = Scene::new();
        let panel = Rect::from_origin_size(Vec2::ZERO, Vec2::new(100.0, 100.0));
        let radii = Corners::all(6.0);
        assert_eq!(scene.rounded_clip(), None);
        scene.push_rounded_clip(panel, radii);
        assert_eq!(scene.clip(), Some(panel));
        // A plain clip inside goes on cutting at the corners of the panel.
        let list = Rect::from_min_max(Vec2::new(0.0, 50.0), Vec2::new(100.0, 200.0));
        scene.push_clip(list);
        assert_eq!(scene.rounded_clip(), Some((panel, radii)));
        assert_eq!(
            scene.clip(),
            Some(Rect::from_min_max(
                Vec2::new(0.0, 50.0),
                Vec2::new(100.0, 100.0)
            ))
        );
        // A primitive remembers it.
        scene.push_rect(&RectPrimitive::new(rect(), Color::WHITE));
        let id = scene.clip_ids(PrimitiveKind::Rect)[0];
        assert_eq!(
            scene.clip_table()[id as usize - 1].rounded,
            Some((panel, radii))
        );
        // A menu opened from inside is not cut.
        scene.push_layer(1);
        assert_eq!(scene.rounded_clip(), None);
        scene.pop_layer();
        scene.pop_clip();
        scene.pop_clip();
        assert_eq!(scene.rounded_clip(), None);
    }

    #[test]
    fn primitives_outside_the_clip_are_culled() {
        let mut scene = Scene::new();
        scene.push_clip(Rect::from_origin_size(Vec2::ZERO, Vec2::new(5.0, 5.0)));
        // The rectangle starts at (10, 20); the segment ends one pixel away.
        scene.push_rect(&RectPrimitive::new(rect(), Color::WHITE));
        scene.push_line(&LinePrimitive::new(
            Vec2::new(8.0, 8.0),
            Vec2::new(9.0, 9.0),
            2.0,
            Color::WHITE,
        ));
        assert!(scene.is_empty());
        // A segment whose cap reaches into the clip is kept.
        scene.push_line(&LinePrimitive::new(
            Vec2::new(6.0, 2.0),
            Vec2::new(9.0, 2.0),
            4.0,
            Color::WHITE,
        ));
        assert_eq!(scene.line_count(), 1);
        // An empty clip hides everything.
        scene.push_clip(Rect::from_origin_size(
            Vec2::new(50.0, 50.0),
            Vec2::new(5.0, 5.0),
        ));
        assert_eq!(scene.clip(), Some(Rect::ZERO));
    }

    #[test]
    fn culled_primitives_do_not_split_batches() {
        let mut scene = Scene::new();
        scene.push_line(&line());
        scene.push_rect(&RectPrimitive::new(Rect::ZERO, Color::WHITE));
        scene.push_line(&line());
        assert_eq!(scene.draw_count(), 1);
    }

    #[test]
    fn clear_keeps_capacity_for_allocation_free_frames() {
        let mut scene = Scene::new();
        for _ in 0..100 {
            scene.push_rect(&RectPrimitive::new(rect(), Color::WHITE));
            scene.push_line(&line());
            scene.push_image(&ImagePrimitive::new(image(0), rect()));
        }
        let capacities = (
            scene.rects.capacity(),
            scene.lines.capacity(),
            scene.images.capacity(),
            scene.batches.base_capacity(),
        );
        scene.clear();
        assert!(scene.is_empty());
        assert_eq!((scene.line_count(), scene.image_count()), (0, 0));
        assert_eq!(
            (
                scene.rects.capacity(),
                scene.lines.capacity(),
                scene.images.capacity(),
                scene.batches.base_capacity()
            ),
            capacities
        );
    }

    #[test]
    fn higher_layers_draw_after_the_base_whatever_the_order() {
        let mut scene = Scene::new();
        let rect = RectPrimitive::new(rect(), Color::WHITE);
        scene.push_rect(&rect);
        scene.push_layer(2);
        scene.push_line(&line());
        scene.pop_layer();
        // Pushed after the line, but on the base layer: drawn before it.
        scene.push_rect(&rect);
        let batches: Vec<_> = scene
            .batches()
            .map(|(id, batch)| (batch.kind, order(&scene).window(id, *batch, 1)))
            .collect();
        assert_eq!(
            batches,
            [(PrimitiveKind::Rect, (0, 2)), (PrimitiveKind::Line, (0, 1)),]
        );
        assert_eq!(scene.layer(), 0);
    }

    fn corners(top_left: f32, top_right: f32, bottom_right: f32, bottom_left: f32) -> Corners {
        Corners {
            top_left,
            top_right,
            bottom_right,
            bottom_left,
        }
    }

    fn sides(top: f32, right: f32, bottom: f32, left: f32) -> Sides {
        Sides {
            top,
            right,
            bottom,
            left,
        }
    }

    /// A space twice as large as logical pixels, its origin at (100, 50).
    fn zoomed() -> Space {
        Space::new(2.0, Vec2::new(100.0, 50.0))
    }

    #[test]
    fn spaces_map_rects_with_their_radii_and_borders() {
        let mut scene = Scene::new();
        scene.push_space(zoomed());
        scene.push_rect(
            &RectPrimitive::new(rect(), Color::WHITE)
                .with_corner_radii(corners(1.0, 2.0, 3.0, 4.0))
                .with_border_widths(sides(0.5, 1.0, 1.5, 2.0), Color::BLACK),
        );
        let expected = RectInstance::from_primitive(
            &RectPrimitive::new(
                Rect::from_origin_size(Vec2::new(120.0, 90.0), Vec2::new(60.0, 80.0)),
                Color::WHITE,
            )
            .with_corner_radii(corners(2.0, 4.0, 6.0, 8.0))
            .with_border_widths(sides(1.0, 2.0, 3.0, 4.0), Color::BLACK),
        );
        assert_eq!(scene.rect_instances(), [expected]);
    }

    #[test]
    fn spaces_map_lines_fills_icons_and_glyphs() {
        let mut scene = Scene::new();
        scene.push_space(zoomed());
        scene.push_line(&line().then(Vec2::new(5.0, 2.0)));
        let checker = Fill::Checker {
            size: 4.0,
            light: Color::WHITE,
            dark: Color::BLACK,
        };
        scene.push_fill(&FillPrimitive::new(rect(), checker).with_corner_radius(3.0));
        scene.push_icon(&IconPrimitive::tinted(rect(), 7, Color::WHITE));
        scene.push_glyph(&glyph());

        let line = LinePrimitive::new(
            Vec2::new(102.0, 54.0),
            Vec2::new(106.0, 58.0),
            4.0,
            Color::WHITE,
        )
        .then(Vec2::new(110.0, 54.0));
        assert_eq!(
            scene.line_instances(),
            [LineInstance::from_primitive(&line)]
        );
        let mapped = Rect::from_origin_size(Vec2::new(120.0, 90.0), Vec2::new(60.0, 80.0));
        let checker = Fill::Checker {
            size: 8.0,
            light: Color::WHITE,
            dark: Color::BLACK,
        };
        assert_eq!(
            scene.fill_instances(),
            [FillInstance::from_primitive(
                &FillPrimitive::new(mapped, checker).with_corner_radius(6.0)
            )]
        );
        assert_eq!(
            scene.icon_instances(),
            [IconInstance::from_primitive(&IconPrimitive::tinted(
                mapped,
                7,
                Color::WHITE
            ))]
        );
        let glyph = glyph();
        assert_eq!(
            scene.glyphs(),
            [GlyphPrimitive {
                origin: zoomed().map_point(glyph.origin),
                size: glyph.size * 2.0,
                ..glyph
            }]
        );
    }

    #[test]
    fn spaces_map_dot_grids_onto_the_lattice_they_show() {
        let mut scene = Scene::new();
        scene.push_space(zoomed());
        let dots = |origin: Vec2, spacing: f32, size: f32| Fill::Dots {
            origin,
            spacing,
            subdivisions: 4,
            size,
            color: Color::WHITE,
            fine: 0.5,
        };
        scene.push_fill(&FillPrimitive::new(
            rect(),
            dots(Vec2::new(3.0, -2.0), 8.0, 1.5),
        ));
        let mapped = Rect::from_origin_size(Vec2::new(120.0, 90.0), Vec2::new(60.0, 80.0));
        assert_eq!(
            scene.fill_instances(),
            [FillInstance::from_primitive(&FillPrimitive::new(
                mapped,
                dots(Vec2::new(106.0, 46.0), 16.0, 3.0)
            ))]
        );
    }

    #[test]
    fn spaces_map_clips_and_nest() {
        let mut scene = Scene::new();
        scene.push_space(zoomed());
        scene.push_rounded_clip(rect(), Corners::all(5.0));
        let mapped = Rect::from_origin_size(Vec2::new(120.0, 90.0), Vec2::new(60.0, 80.0));
        assert_eq!(scene.clip(), Some(mapped));
        assert_eq!(scene.rounded_clip(), Some((mapped, Corners::all(10.0))));
        // A space inside: a quarter of the outer one, its origin at (10, 20) of it.
        scene.push_space(Space::new(0.25, Vec2::new(10.0, 20.0)));
        assert_eq!(scene.space(), Space::new(0.5, Vec2::new(120.0, 90.0)));
        scene.push_clip(Rect::from_origin_size(Vec2::ZERO, Vec2::new(40.0, 40.0)));
        assert_eq!(
            scene.clip(),
            Some(Rect::from_origin_size(
                Vec2::new(120.0, 90.0),
                Vec2::new(20.0, 20.0)
            ))
        );
        scene.pop_clip();
        scene.pop_space();
        assert_eq!(scene.space(), zoomed());
        scene.pop_clip();
        scene.pop_space();
        assert_eq!(scene.space(), Space::IDENTITY);
        // More pops than pushes leave the identity.
        scene.pop_space();
        assert_eq!(scene.space(), Space::IDENTITY);
    }

    #[test]
    fn the_root_space_draws_in_logical_pixels_until_popped() {
        let mut scene = Scene::new();
        scene.push_space(zoomed());
        scene.push_root_space();
        scene.push_rect(&RectPrimitive::new(rect(), Color::WHITE));
        scene.pop_space();
        assert_eq!(scene.space(), zoomed());
        assert_eq!(
            scene.rect_instances(),
            [RectInstance::from_primitive(&RectPrimitive::new(
                rect(),
                Color::WHITE
            ))]
        );
        // A frame starts outside every space.
        scene.clear();
        assert_eq!(scene.space(), Space::IDENTITY);
    }

    #[test]
    fn a_space_that_cannot_be_drawn_draws_nothing() {
        for scale in [0.0, -2.0, f32::NAN, f32::INFINITY] {
            let mut scene = Scene::new();
            scene.push_space(Space::new(scale, Vec2::new(4.0, 4.0)));
            scene.push_rect(
                &RectPrimitive::new(rect(), Color::WHITE).with_border(1.0, Color::BLACK),
            );
            scene.push_line(&line());
            scene.push_fill(&FillPrimitive::new(rect(), Fill::Triangle { hue: 0.5 }));
            scene.push_icon(&IconPrimitive::tinted(rect(), 1, Color::WHITE));
            scene.push_glyph(&glyph());
            assert!(scene.is_empty(), "scale {scale}");
        }
    }

    /// The image numbered `number`: scenes never look images up, they key batches by them.
    fn image(number: u32) -> crate::ImageId {
        crate::image::tests::id(number)
    }

    #[test]
    fn images_of_one_texture_draw_together_and_others_apart() {
        let mut scene = Scene::new();
        let at = |x: f32| Rect::from_origin_size(Vec2::new(x, 0.0), Vec2::splat(10.0));
        scene.push_image(&ImagePrimitive::new(image(1), at(0.0)));
        scene.push_image(&ImagePrimitive::new(image(1), at(20.0)));
        scene.push_image(&ImagePrimitive::new(image(2), at(40.0)));
        scene.push_image(&ImagePrimitive::new(image(1), at(60.0)));
        // Over the second texture's image: after it.
        scene.push_image(&ImagePrimitive::new(image(1), at(45.0)));
        assert_eq!(scene.image_count(), 5);
        let batches: Vec<_> = scene
            .batches()
            .map(|(_, batch)| (batch.kind, batch.key))
            .collect();
        // The fourth one joins the first batch, the second texture's lying elsewhere; the fifth
        // cannot.
        assert_eq!(
            batches,
            [
                (PrimitiveKind::Image, 1),
                (PrimitiveKind::Image, 2),
                (PrimitiveKind::Image, 1),
            ]
        );
    }

    #[test]
    fn images_map_through_spaces_and_cull_what_cannot_show() {
        let mut scene = Scene::new();
        scene.push_space(zoomed());
        scene.push_image(&ImagePrimitive::new(image(0), rect()).with_corner_radius(2.0));
        scene.pop_space();
        let expected = ImageInstance::from_primitive(
            &ImagePrimitive::new(
                image(0),
                Rect::from_origin_size(Vec2::new(120.0, 90.0), Vec2::new(60.0, 80.0)),
            )
            .with_corner_radius(4.0),
        );
        assert_eq!(scene.image_instances(), [expected]);
        for culled in [
            ImagePrimitive::new(image(0), Rect::ZERO),
            ImagePrimitive::new(image(0), rect()).with_opacity(0.0),
            ImagePrimitive::new(image(0), rect()).with_opacity(f32::NAN),
            ImagePrimitive::new(
                image(0),
                Rect::from_min_max(Vec2::ZERO, Vec2::new(f32::INFINITY, 4.0)),
            ),
        ] {
            scene.push_image(&culled);
        }
        assert_eq!(scene.image_count(), 1);
    }

    #[test]
    fn layers_start_outside_the_clips_and_restore_them() {
        let mut scene = Scene::new();
        let area = Rect::from_origin_size(Vec2::ZERO, Vec2::new(100.0, 100.0));
        scene.push_clip(area);
        scene.push_layer(1);
        // A menu opened inside a clipped area is not clipped by it.
        assert_eq!(scene.clip(), None);
        let menu = Rect::from_origin_size(Vec2::new(50.0, 50.0), Vec2::new(200.0, 10.0));
        scene.push_clip(menu);
        assert_eq!(scene.clip(), Some(menu));
        // Left unbalanced on purpose: popping the layer drops its clips.
        scene.pop_layer();
        assert_eq!(scene.clip(), Some(area));
        scene.pop_clip();
        assert_eq!(scene.clip(), None);
        // Popping more clips than pushed in a layer context leaves the outer ones.
        scene.push_clip(area);
        scene.push_layer(1);
        scene.pop_clip();
        scene.pop_layer();
        assert_eq!(scene.clip(), Some(area));
    }

    #[test]
    fn a_side_thinner_than_two_pixels_is_filed_as_far_as_it_draws() {
        // At 1.5 physical pixels per logical one, a rectangle 1 tall draws a whole pixel down
        // from its snapped top: past its bottom edge, over the fill just under it.
        let bar = |y: f32, height: f32| {
            RectPrimitive::new(
                Rect::from_origin_size(Vec2::new(0.0, y), Vec2::new(10.0, height)),
                Color::WHITE,
            )
        };
        let under = FillPrimitive::new(
            Rect::from_origin_size(Vec2::new(0.0, 12.0), Vec2::new(10.0, 10.0)),
            Fill::Triangle { hue: 0.0 },
        );
        let kinds = |height: f32| {
            let mut scene = Scene::new();
            scene.set_scale_factor(1.5);
            scene.push_rect(&bar(100.0, 4.0));
            scene.push_fill(&under);
            scene.push_rect(&bar(12.0 - height, height));
            scene
                .batches()
                .map(|(_, batch)| batch.kind)
                .collect::<Vec<_>>()
        };
        let (rects, fills) = (PrimitiveKind::Rect, PrimitiveKind::Fill);
        assert_eq!(kinds(1.0), [rects, fills, rects]);
        // Six pixels tall, it stops at its edge: it draws with the first rectangle.
        assert_eq!(kinds(4.0), [rects, fills]);
    }
}
