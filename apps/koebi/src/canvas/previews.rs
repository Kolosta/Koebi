//! Previews of objects and vignettes of paints for the rows that show them (an Outliner's
//! Layers mode, a Properties editor's rails): each row in sight asks for its node's while the
//! interface is built ([`Previews::show`]), the window's document gives the programs of those
//! asked for ([`Previews::programs`]), and the window's GPU draws those that changed into cells
//! of one atlas, one image of its renderer ([`PreviewAtlas`]).
//!
//! - **Only what changed is drawn:** a cell keeps the revision of the program it shows, and a
//!   steady frame draws nothing. A row seen for the first time shows its icon until the frame
//!   after its cell is drawn.
//! - **Only the rows in sight:** a preview no row asked for in a frame gives back its cell.
//! - **One atlas, one draw:** its cells are as wide and as tall as the largest preview rows ask
//!   for, and each preview lies in its cell's top left corner at the size its rows ask for:
//!   rows of several heights in a window share the atlas, a node shown at two sizes having a
//!   cell for each. An atlas too small for the cells asked for, or whose cells are no longer
//!   the largest size asked for, is made anew, and they are drawn into it while the frame
//!   still shows the old one, given back the frame after.
//! - **Drawn apart, then copied:** the canvas draws a preview into a target of its size, one
//!   for each size asked for, fitting the bounds of what its node draws a pixel inside each
//!   side, and the target is copied into the preview's cell. A new atlas is cleared first.
//! - **Never fatal:** a preview that cannot be drawn, or an atlas that cannot be made, is
//!   logged and leaves its rows their icons; neither is tried again until what it shows, or
//!   the atlas asked for, changes.

use std::sync::Arc;

use koebi_canvas::{Canvas, TARGET_FORMAT, View, ViewTarget};
use koebi_core::{Extent, Rect, Vec2};
use koebi_doc::NodeId;
use koebi_doc::eval::Program;
use koebi_gpu::{
    CommandEncoder, Device, Texture, TextureDesc, TextureRegion, TextureState, TextureUsage,
};
use koebi_render::{ImageContent, ImageId, Renderer2D};
use koebi_ui::ItemPreview;

/// The widest and tallest an atlas grows, in physical pixels: 32 MiB of texels at most.
const MAX_SIDE: u32 = 2048;
/// The largest cell, in physical pixels: rows are never that tall.
const MAX_CELL: u32 = 512;
/// The fewest cells an atlas holds.
const MIN_CELLS: u32 = 16;

/// The previews the rows of one window ask for, frame after frame, and where the atlas shows
/// each. Its storage stays.
#[derive(Clone, Debug, Default)]
pub(crate) struct Previews {
    /// The size of every cell of the atlas, in physical pixels: the widest and tallest
    /// preview rows asked for.
    extent: Extent,
    cells: Vec<Cell>,
    /// How the atlas lays out its cells, once the GPU made it.
    atlas: Option<Layout>,
}

/// One node's preview at one size: an object's, or a paint's vignette.
#[derive(Clone, Debug)]
struct Cell {
    node: NodeId,
    /// The size its rows ask for, in physical pixels.
    extent: Extent,
    /// Its place in the atlas.
    slot: u32,
    /// Whether a row asked for it this frame.
    wanted: bool,
    /// What it shows this frame, as the document evaluates it.
    program: Option<Arc<Program>>,
    /// The revision of the program its cell was drawn for, or found to draw nothing for.
    drawn: Option<u64>,
    /// Whether its cell holds a picture: not before it is drawn, nor when there is nothing
    /// to fit or its drawing failed.
    pictured: bool,
}

impl Cell {
    /// Forgets what its cell holds: it is drawn again.
    const fn forget(&mut self) {
        self.drawn = None;
        self.pictured = false;
    }
}

/// How an atlas lays out its cells: row by row, `columns` to a row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Layout {
    image: ImageId,
    columns: u32,
    rows: u32,
    cell: Extent,
}

impl Layout {
    /// The columns and rows of cells of `cell` an atlas made for `needed` of them has: room
    /// for the next power of two of them, 16 at least, in a square, within [`MAX_SIDE`].
    fn holding(needed: u32, cell: Extent) -> (u32, u32) {
        let capacity = needed.next_power_of_two().max(MIN_CELLS);
        let side = capacity.isqrt() + u32::from(capacity.isqrt().pow(2) < capacity);
        let columns = side.min((MAX_SIDE / cell.width.max(1)).max(1));
        let rows = capacity
            .div_ceil(columns)
            .min((MAX_SIDE / cell.height.max(1)).max(1));
        (columns, rows)
    }

    fn capacity(self) -> u32 {
        self.columns * self.rows
    }

    /// The size of the atlas.
    fn extent(self) -> Extent {
        Extent::new(self.columns * self.cell.width, self.rows * self.cell.height)
    }

    /// Where `slot`'s top-left texel lies.
    fn origin(self, slot: u32) -> [u32; 2] {
        [
            slot % self.columns * self.cell.width,
            slot / self.columns * self.cell.height,
        ]
    }

    /// Whether its cells have room for a preview of `extent`.
    const fn holds(self, extent: Extent) -> bool {
        extent.width <= self.cell.width && extent.height <= self.cell.height
    }

    /// The part of the atlas a preview of `extent` in `slot` shows, in its normalized
    /// coordinates: its cell's top left corner.
    #[allow(
        clippy::cast_precision_loss,
        reason = "texels of an atlas, at most 4096"
    )]
    fn uv(self, slot: u32, shown: Extent) -> Rect {
        let extent = self.extent();
        let [x, y] = self.origin(slot);
        let size = [extent.width as f32, extent.height as f32];
        let min = Vec2::new(x as f32 / size[0], y as f32 / size[1]);
        let max = Vec2::new(
            (x + shown.width) as f32 / size[0],
            (y + shown.height) as f32 / size[1],
        );
        Rect::from_min_max(min, max)
    }
}

impl Previews {
    /// Starts a frame: no preview is asked for yet.
    pub(crate) fn begin_frame(&mut self) {
        for cell in &mut self.cells {
            cell.wanted = false;
        }
    }

    /// Asks for `node`'s preview, `extent` physical pixels; returns the image showing it,
    /// once drawn. A node asked for at another size has a cell of its own at that size, drawn
    /// before it shows.
    pub(crate) fn show(&mut self, node: NodeId, extent: Extent) -> Option<ItemPreview> {
        if extent.is_empty() || extent.width > MAX_CELL || extent.height > MAX_CELL {
            return None;
        }
        let at = if let Some(at) = self
            .cells
            .iter()
            .position(|cell| cell.node == node && cell.extent == extent)
        {
            at
        } else {
            let slot = self.free_slot();
            self.cells.push(Cell {
                node,
                extent,
                slot,
                wanted: false,
                program: None,
                drawn: None,
                pictured: false,
            });
            self.cells.len() - 1
        };
        let cell = &mut self.cells[at];
        cell.wanted = true;
        if !cell.pictured {
            return None;
        }
        let layout = self
            .atlas
            .filter(|layout| layout.holds(extent) && cell.slot < layout.capacity())?;
        Some(ItemPreview {
            image: layout.image,
            uv: layout.uv(cell.slot, extent),
        })
    }

    /// The widest and tallest of the previews kept.
    fn largest(&self) -> Extent {
        self.cells.iter().fold(Extent::new(0, 0), |largest, cell| {
            Extent::new(
                largest.width.max(cell.extent.width),
                largest.height.max(cell.extent.height),
            )
        })
    }

    /// Whether a row asked for a preview this frame.
    pub(crate) fn any_wanted(&self) -> bool {
        self.cells.iter().any(|cell| cell.wanted)
    }

    /// Shows every preview asked for this frame from `image`, as if the GPU had drawn them
    /// there: what the tests of the rows showing them see without a GPU.
    #[cfg(test)]
    pub(crate) fn pretend_drawn(&mut self, image: ImageId) {
        self.extent = self.largest();
        let needed = u32::try_from(self.cells.len()).unwrap_or(u32::MAX);
        let (columns, rows) = Layout::holding(needed, self.extent);
        self.atlas = Some(Layout {
            image,
            columns,
            rows,
            cell: self.extent,
        });
        for cell in self.cells.iter_mut().filter(|cell| cell.wanted) {
            cell.drawn = cell.program.as_ref().map(|program| program.revision());
            cell.pictured = true;
        }
    }

    /// The program the cells of `node` show this frame, as [`Self::programs`] gave it.
    #[cfg(test)]
    pub(crate) fn program_of(&self, node: NodeId) -> Option<&Program> {
        let cell = self.cells.iter().find(|cell| cell.node == node)?;
        cell.program.as_deref()
    }

    /// The nodes whose previews rows asked for this frame, first asked first.
    #[cfg(test)]
    pub(crate) fn asked(&self) -> impl Iterator<Item = NodeId> + '_ {
        self.cells
            .iter()
            .filter(|cell| cell.wanted)
            .map(|cell| cell.node)
    }

    /// Forgets the previews no row asked for this frame, and sets what the others show:
    /// `program` gives a node's (`koebi_doc::eval::Previewer`: an object's preview, a
    /// paint's vignette), once for each of its sizes.
    pub(crate) fn programs(&mut self, mut program: impl FnMut(NodeId) -> Option<Arc<Program>>) {
        self.cells.retain(|cell| cell.wanted);
        self.extent = self.largest();
        for cell in &mut self.cells {
            cell.program = program(cell.node);
        }
    }

    /// The first place of the atlas no preview holds.
    fn free_slot(&self) -> u32 {
        let mut slot = 0;
        while self.cells.iter().any(|cell| cell.slot == slot) {
            slot += 1;
        }
        slot
    }
}

/// The atlas a window's previews are drawn into, shown as one image of its renderer, and the
/// targets each is drawn in first.
pub(crate) struct PreviewAtlas {
    atlas: Option<Texture>,
    /// A target of each size asked for: each preview is drawn in the one of its size, then
    /// copied into its cell.
    targets: Vec<ViewTarget>,
    /// The images of atlases replaced last frame, which that frame still showed.
    retired: Vec<ImageId>,
    /// The atlas that could not be made, by its cell, columns and rows: not tried again.
    refused: Option<(Extent, u32, u32)>,
}

impl std::fmt::Debug for PreviewAtlas {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PreviewAtlas")
            .field("atlas", &self.atlas.as_ref().map(Texture::extent))
            .field("retired", &self.retired.len())
            .finish_non_exhaustive()
    }
}

impl PreviewAtlas {
    /// No atlas yet.
    pub(crate) const fn new() -> Self {
        Self {
            atlas: None,
            targets: Vec::new(),
            retired: Vec::new(),
            refused: None,
        }
    }

    /// Forgets the atlas, as when the renderer showing it is made anew: its image is gone, and
    /// every preview is drawn again into a new one.
    pub(crate) fn reset(&mut self, previews: &mut Previews) {
        self.atlas = None;
        self.retired.clear();
        self.refused = None;
        previews.atlas = None;
        previews.cells.iter_mut().for_each(Cell::forget);
    }

    /// Draws the previews asked for this frame whose cells do not show their programs yet,
    /// the atlas made or made larger first, and gives back the atlas when no row asks for a
    /// preview. Returns `true` when a row's picture appeared or went: the rows show it from
    /// the next frame. What fails is logged, and its rows keep their icons.
    pub(crate) fn render(
        &mut self,
        device: &Device,
        encoder: &mut CommandEncoder<'_>,
        canvas: &mut Canvas,
        renderer: &mut Renderer2D,
        previews: &mut Previews,
    ) -> bool {
        // The last frame drew them; this one does not.
        for image in self.retired.drain(..) {
            renderer.remove_image(image);
        }
        let cell = previews.extent;
        // Cells of another size than the atlas's are all drawn again, into a new one: from the
        // first place on, without the holes the cells they replace left.
        if !cell.is_empty() && previews.atlas.is_none_or(|layout| layout.cell != cell) {
            for (slot, shown) in (0..).zip(&mut previews.cells) {
                shown.slot = slot;
                shown.forget();
            }
        }
        let needed = previews.cells.iter().map(|cell| cell.slot + 1).max();
        let Some(needed) = needed.filter(|_| !cell.is_empty()) else {
            if let Some(layout) = previews.atlas.take() {
                renderer.remove_image(layout.image);
            }
            self.atlas = None;
            self.targets.clear();
            return false;
        };
        let (columns, rows) = Layout::holding(needed, cell);
        let asked = (cell, columns, rows);
        if self.refused.is_some() && self.refused != Some(asked) {
            self.refused = None;
        }
        if self.refused.is_some() {
            return false;
        }
        let fresh = !previews.atlas.is_some_and(|layout| {
            layout.cell == cell && layout.capacity() >= needed.min(columns * rows)
        });
        if let Err(error) = self.make(device, renderer, previews, asked, fresh) {
            koebi_core::warn!("cannot make the atlas of previews: {error}");
            self.refused = Some(asked);
            return false;
        }
        let (Some(atlas), Some(layout)) = (self.atlas.as_ref(), previews.atlas) else {
            return false;
        };
        // Those with nothing to fit are done with, without the GPU.
        let capacity = layout.capacity();
        let stale = |cell: &Cell| {
            cell.slot < capacity && cell.program.as_ref().map(|p| p.revision()) != cell.drawn
        };
        let mut changed = false;
        for shown in &mut previews.cells {
            let program = shown.program.as_ref();
            if stale(shown)
                && program
                    .and_then(|p| fit(p.bounds(), shown.extent))
                    .is_none()
            {
                shown.drawn = program.map(|p| p.revision());
                changed |= shown.pictured;
                shown.pictured = false;
            }
        }
        if !fresh && !previews.cells.iter().any(stale) {
            return changed;
        }
        let from = if fresh {
            TextureState::Undefined
        } else {
            TextureState::ShaderRead
        };
        encoder.texture_barrier(atlas, from, TextureState::TransferDst);
        let drawn = draw(
            encoder,
            canvas,
            &mut self.targets,
            atlas,
            layout,
            &mut previews.cells,
            fresh,
            &mut changed,
        );
        // Sampled by the frames that show it, whatever happened.
        encoder.texture_barrier(atlas, TextureState::TransferDst, TextureState::ShaderRead);
        if let Err(error) = drawn {
            koebi_core::warn!("cannot draw a preview: {error}");
            // In whatever state the failure left them: made anew. Its row shows its icon.
            self.targets.clear();
            changed = true;
        }
        changed
    }

    /// Makes a target of each size `previews` asks for that has none, giving back those of
    /// sizes no longer asked for, and, when `fresh`, the atlas of `asked`: shown once it
    /// exists, the one it replaces given back the next frame.
    fn make(
        &mut self,
        device: &Device,
        renderer: &mut Renderer2D,
        previews: &mut Previews,
        (cell, columns, rows): (Extent, u32, u32),
        fresh: bool,
    ) -> koebi_gpu::Result<()> {
        let cells = &previews.cells;
        self.targets
            .retain(|target| cells.iter().any(|cell| cell.extent == target.extent()));
        for shown in cells {
            if !self
                .targets
                .iter()
                .any(|target| target.extent() == shown.extent)
            {
                self.targets.push(ViewTarget::new(device, shown.extent)?);
            }
        }
        if !fresh {
            return Ok(());
        }
        let usage = TextureUsage::SAMPLED | TextureUsage::TRANSFER_DST;
        // Read back by the tests.
        #[cfg(test)]
        let usage = usage | TextureUsage::TRANSFER_SRC;
        let texture = device.create_texture(&TextureDesc {
            label: "previews",
            extent: Extent::new(columns * cell.width, rows * cell.height),
            format: TARGET_FORMAT,
            usage,
        })?;
        let image = renderer.add_image(&texture, ImageContent::Linear)?;
        let layout = Layout {
            image,
            columns,
            rows,
            cell,
        };
        if let Some(old) = previews.atlas.replace(layout) {
            self.retired.push(old.image);
        }
        self.atlas = Some(texture);
        previews.cells.iter_mut().for_each(Cell::forget);
        Ok(())
    }
}

/// Draws the stale cells of `cells` into `atlas`, in [`TextureState::TransferDst`], cleared
/// first when `fresh`, each through the target of its size in `targets`; `changed` is set when
/// a cell without a picture gets one. A cell is done with for its revision before it is
/// drawn: one that fails is not drawn again.
#[allow(
    clippy::too_many_arguments,
    reason = "the parts of a frame's recording that one pass of previews reads"
)]
fn draw(
    encoder: &mut CommandEncoder<'_>,
    canvas: &mut Canvas,
    targets: &mut [ViewTarget],
    atlas: &Texture,
    layout: Layout,
    cells: &mut [Cell],
    fresh: bool,
    changed: &mut bool,
) -> koebi_gpu::Result<()> {
    if fresh {
        encoder.clear_texture(atlas, [0.0; 4])?;
        // The copies write over the clear.
        encoder.texture_barrier(atlas, TextureState::TransferDst, TextureState::TransferDst);
    }
    let capacity = layout.capacity();
    for shown in cells.iter_mut().filter(|cell| cell.slot < capacity) {
        let Some(program) = shown.program.as_deref() else {
            continue;
        };
        let Some(view) = fit(program.bounds(), shown.extent) else {
            continue;
        };
        if shown.drawn == Some(program.revision()) {
            continue;
        }
        // Made for every size asked for; without one, done with: its row shows its icon.
        let Some(target) = targets
            .iter_mut()
            .find(|target| target.extent() == shown.extent)
        else {
            shown.drawn = Some(program.revision());
            shown.pictured = false;
            continue;
        };
        let pictured = shown.pictured;
        shown.drawn = Some(program.revision());
        shown.pictured = false;
        canvas.render(encoder, target, program, &view)?;
        // The target is read by the copy, then by nothing until its next pass, which waits
        // for the copy through its return to `ShaderRead`.
        let texture = target.texture();
        encoder.texture_barrier(texture, TextureState::ShaderRead, TextureState::TransferSrc);
        encoder.copy_texture_region_to_texture(
            texture,
            atlas,
            TextureRegion::whole(shown.extent),
            layout.origin(shown.slot),
        )?;
        encoder.texture_barrier(texture, TextureState::TransferSrc, TextureState::ShaderRead);
        shown.pictured = true;
        *changed |= !pictured;
    }
    Ok(())
}

/// The view that shows `bounds` whole in a target of `extent`, a pixel inside each side;
/// `None` when they have no size to fit.
fn fit(bounds: koebi_geom::Rect, extent: Extent) -> Option<View> {
    let room = |pixels: u32| (f64::from(pixels) - 2.0).max(1.0);
    let zoom = [
        (bounds.width(), room(extent.width)),
        (bounds.height(), room(extent.height)),
    ]
    .into_iter()
    .filter(|(size, _)| *size > 0.0)
    .map(|(size, room)| room / size)
    .reduce(f64::min)?;
    let view = View {
        center: bounds.center(),
        zoom,
        extent,
    };
    view.is_valid().then_some(view)
}

#[cfg(test)]
mod tests;
