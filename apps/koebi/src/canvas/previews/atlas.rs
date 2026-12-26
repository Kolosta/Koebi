//! The GPU side of the previews ([`super::Previews`]): the atlas their cells are drawn into,
//! and the targets each is drawn in first.

use koebi_canvas::{Canvas, TARGET_FORMAT, View, ViewTarget};
use koebi_core::Extent;
use koebi_gpu::{
    CommandEncoder, Device, Texture, TextureDesc, TextureRegion, TextureState, TextureUsage,
};
use koebi_render::{ImageContent, ImageId, Renderer2D};

use super::{Cell, Layout, Previews};

/// The atlas a window's previews are drawn into, shown as one image of its renderer, and the
/// targets each is drawn in first.
pub(crate) struct PreviewAtlas {
    pub(super) atlas: Option<Texture>,
    /// A target of each size asked for: each preview is drawn in the one of its size, then
    /// copied into its cell.
    pub(super) targets: Vec<ViewTarget>,
    /// The images of atlases replaced last frame, which that frame still showed.
    pub(super) retired: Vec<ImageId>,
    /// The atlas that could not be made, by its cell, columns and rows: not tried again.
    pub(super) refused: Option<(Extent, u32, u32)>,
    /// Whether the atlas holds fewer places than the pictures asked for, as last logged.
    is_short: bool,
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
            is_short: false,
        }
    }

    /// Forgets the atlas, as when the renderer showing it is made anew: its image is gone, and
    /// every preview is drawn again into a new one.
    pub(crate) fn reset(&mut self, previews: &mut Previews) {
        self.atlas = None;
        self.retired.clear();
        self.refused = None;
        self.is_short = false;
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
            let placed = previews.cells.iter_mut().filter(|cell| cell.slot.is_some());
            for (slot, shown) in (0..).zip(placed) {
                shown.slot = Some(slot);
                shown.forget();
            }
        }
        let needed = (previews.cells.iter())
            .filter_map(|cell| cell.slot)
            .map(|slot| slot + 1)
            .max();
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
        // Pictures past the largest atlas show nothing: said once, until they fit again.
        let capacity = layout.capacity();
        let is_short = needed > capacity;
        if is_short && !self.is_short {
            koebi_core::warn!(
                "the atlas of previews holds {capacity} of the {needed} pictures asked for"
            );
        }
        self.is_short = is_short;
        // Those with nothing to fit are done with, without the GPU.
        let stale = |cell: &Cell| {
            cell.slot.is_some_and(|slot| slot < capacity)
                && cell.program().map(|p| p.revision()) != cell.drawn
        };
        let mut changed = false;
        for shown in &mut previews.cells {
            let program = shown.program().map(|p| (p.revision(), p.bounds()));
            if stale(shown)
                && program
                    .and_then(|(_, bounds)| fit(bounds, shown.extent))
                    .is_none()
            {
                shown.drawn = program.map(|(revision, _)| revision);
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
        let mut cells = previews.cells.iter().filter(|cell| cell.slot.is_some());
        self.targets
            .retain(|target| cells.clone().any(|cell| cell.extent == target.extent()));
        for shown in cells.by_ref() {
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
    for shown in cells.iter_mut() {
        let Some(slot) = shown.slot.filter(|&slot| slot < capacity) else {
            continue;
        };
        let Some(program) = shown.program().cloned() else {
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
        canvas.render(encoder, target, &program, &view)?;
        // The target is read by the copy, then by nothing until its next pass, which waits
        // for the copy through its return to `ShaderRead`.
        let texture = target.texture();
        encoder.texture_barrier(texture, TextureState::ShaderRead, TextureState::TransferSrc);
        encoder.copy_texture_region_to_texture(
            texture,
            atlas,
            TextureRegion::whole(shown.extent),
            layout.origin(slot),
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
