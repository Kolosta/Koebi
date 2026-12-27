//! The GPU side of the recent documents' previews ([`super::RecentPreviews`]): the atlas a
//! window uploads them into, shown as one image of its renderer.

use koebi_core::Extent;
use koebi_gpu::{
    BufferDesc, BufferTexels, BufferUsage, CommandEncoder, Device, MemoryLocation, Texture,
    TextureDesc, TextureFormat, TextureRegion, TextureState, TextureUsage,
};
use koebi_render::{ImageContent, ImageId, Renderer2D};

use super::{RecentPreviews, State, extent, origin};

/// The atlas a window's splash screen shows its previews from: premultiplied 8-bit RGBA, as
/// thumbnails are read.
pub(crate) struct RecentAtlas {
    texture: Option<Texture>,
    /// Its image, and the side of its cells.
    image: Option<(ImageId, u32)>,
    /// The images of atlases given back, which the frame recorded last may show.
    retired: Vec<ImageId>,
    /// The side of the atlas that could not be made, or failed: not tried again.
    refused: Option<u32>,
}

impl std::fmt::Debug for RecentAtlas {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RecentAtlas")
            .field("texture", &self.texture.as_ref().map(Texture::extent))
            .field("image", &self.image)
            .finish_non_exhaustive()
    }
}

impl RecentAtlas {
    /// No atlas yet.
    pub(crate) const fn new() -> Self {
        Self {
            texture: None,
            image: None,
            retired: Vec::new(),
            refused: None,
        }
    }

    /// Forgets the atlas, as when the renderer showing it is made anew: its image is gone, and
    /// the previews of `previews`, if a splash screen shows, are uploaded again into a new one.
    pub(crate) fn reset(&mut self, previews: Option<&mut RecentPreviews>) {
        self.texture = None;
        self.image = None;
        self.retired.clear();
        self.refused = None;
        if let Some(previews) = previews {
            previews.atlas = None;
            forget(previews);
        }
    }

    /// Uploads the previews of `previews` read since the last frame, the atlas made first,
    /// and gives back the atlas when no splash screen shows (`None`). Returns `true` when a
    /// preview was uploaded: its row shows it from the next frame. What fails is logged, and
    /// the rows keep their icons.
    pub(crate) fn render(
        &mut self,
        device: &Device,
        encoder: &mut CommandEncoder<'_>,
        renderer: &mut Renderer2D,
        previews: Option<&mut RecentPreviews>,
    ) -> bool {
        // The last frame drew them; this one does not.
        for image in self.retired.drain(..) {
            renderer.remove_image(image);
        }
        let Some(previews) = previews else {
            self.give_back();
            return false;
        };
        // A splash screen shown anew over the window: its previews go into the atlas there.
        if self.image.is_some() && previews.atlas != self.image {
            previews.atlas = self.image;
            forget(previews);
        }
        let side = previews.side;
        let count = previews.waiting_count();
        // Nothing to show yet, or what failed at this side.
        let is_fresh = self.image.is_none_or(|(_, made)| made != side);
        if (is_fresh && count == 0) || self.refused == Some(side) {
            return false;
        }
        if is_fresh {
            self.give_back();
            if let Err(error) = self.make(device, renderer, side) {
                koebi_core::warn!("cannot make the atlas of recent previews: {error}");
                self.refused = Some(side);
                previews.atlas = None;
                return false;
            }
            previews.atlas = self.image;
            forget(previews);
        } else if count == 0 {
            return false;
        }
        let Some(texture) = self.texture.as_ref() else {
            return false;
        };
        let from = if is_fresh {
            TextureState::Undefined
        } else {
            TextureState::ShaderRead
        };
        encoder.texture_barrier(texture, from, TextureState::TransferDst);
        let uploaded = upload(device, encoder, texture, previews, is_fresh);
        // Sampled by the frames that show it, whatever happened.
        encoder.texture_barrier(texture, TextureState::TransferDst, TextureState::ShaderRead);
        match uploaded {
            Ok(is_uploaded) => is_uploaded,
            Err(error) => {
                koebi_core::warn!("cannot upload the recent previews: {error}");
                self.refused = Some(side);
                false
            }
        }
    }

    /// Makes the atlas of cells of `side`, shown once it exists.
    fn make(
        &mut self,
        device: &Device,
        renderer: &mut Renderer2D,
        side: u32,
    ) -> koebi_gpu::Result<()> {
        let (width, height) = extent(side);
        let usage = TextureUsage::SAMPLED | TextureUsage::TRANSFER_DST;
        // Read back by the tests.
        #[cfg(test)]
        let usage = usage | TextureUsage::TRANSFER_SRC;
        let texture = device.create_texture(&TextureDesc {
            label: "recent previews",
            extent: Extent::new(width, height),
            format: TextureFormat::Rgba8Unorm,
            usage,
        })?;
        let image = renderer.add_image(&texture, ImageContent::Encoded)?;
        self.texture = Some(texture);
        self.image = Some((image, side));
        Ok(())
    }

    /// Gives back the atlas: its image is removed once the frame recorded last is done with
    /// it. The next is tried at any side.
    fn give_back(&mut self) {
        if let Some((image, _)) = self.image.take() {
            self.retired.push(image);
        }
        self.texture = None;
        self.refused = None;
    }

    /// The atlas's texture, for the tests reading it back.
    #[cfg(test)]
    pub(super) fn texture(&self) -> Option<&Texture> {
        self.texture.as_ref()
    }
}

/// Takes every preview of `previews` as not uploaded: a new atlas holds none of them.
fn forget(previews: &mut RecentPreviews) {
    for cell in &mut previews.cells {
        if let State::Read { is_uploaded, .. } = &mut cell.state {
            *is_uploaded = false;
        }
    }
}

/// Uploads the previews of `previews` not uploaded yet into `texture`, in
/// [`TextureState::TransferDst`], cleared first when `is_fresh`, through one staging buffer:
/// each fills its whole cell, transparent around it, whatever the cell held before. Returns
/// whether one was uploaded.
fn upload(
    device: &Device,
    encoder: &mut CommandEncoder<'_>,
    texture: &Texture,
    previews: &mut RecentPreviews,
    is_fresh: bool,
) -> koebi_gpu::Result<bool> {
    if is_fresh {
        // The space between the cells, and what no preview covers, stays transparent.
        encoder.clear_texture(texture, [0.0; 4])?;
        // The copies write over the clear.
        encoder.texture_barrier(
            texture,
            TextureState::TransferDst,
            TextureState::TransferDst,
        );
    }
    let count = previews.waiting_count();
    if count == 0 {
        return Ok(false);
    }
    let side = previews.side;
    let row = side as usize * 4;
    let mut padded = vec![0_u8; row * side as usize];
    let mut staging = device.create_buffer(&BufferDesc {
        label: "recent previews upload",
        size: (padded.len() * count) as u64,
        usage: BufferUsage::TRANSFER_SRC,
        location: MemoryLocation::CpuToGpu,
    })?;
    let mut offset = 0;
    for cell in &mut previews.cells {
        let State::Read {
            thumbnail,
            is_uploaded,
        } = &mut cell.state
        else {
            continue;
        };
        if *is_uploaded {
            continue;
        }
        // Its rows at the top left of the cell, nothing elsewhere.
        padded.fill(0);
        let width = thumbnail.width as usize * 4;
        for (from, to) in (thumbnail.rgba.chunks_exact(width)).zip(padded.chunks_exact_mut(row)) {
            to[..width].copy_from_slice(from);
        }
        let (x, y) = origin(cell.slot, side);
        staging.write(offset, &padded)?;
        encoder.copy_buffer_to_texture(
            &staging,
            BufferTexels {
                offset,
                bytes_per_row: side * 4,
            },
            texture,
            TextureRegion::new(x, y, side, side),
        )?;
        offset += padded.len() as u64;
        *is_uploaded = true;
    }
    // Dropped here, destroyed once the GPU is done with the copies.
    drop(staging);
    Ok(true)
}
