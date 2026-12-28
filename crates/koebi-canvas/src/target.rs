//! [`ViewTarget`]: the texture a view is drawn into, with room to spare.
//!
//! A view that changes size (an area resized, a window dragged larger) keeps its texture while
//! the new size fits in it: the view lies in its top-left corner, and the interface shows that
//! part ([`ViewTarget::shown_part`]). Making a texture costs a device allocation, an image
//! descriptor and the group targets made anew, so a resize that made one on every pixel of a
//! drag cost a frame each time (#496).
//!
//! - **Capacity** ([`ViewTarget::capacity_for`]): a texture is made in steps of
//!   [`ViewTarget::STEP`] pixels on each side, so a drag makes one only every few hundred
//!   pixels.
//! - **Shrinking** happens once the view leaves more than a step unused beyond its own rounding
//!   on a side: a view made smaller does not keep a large texture, and a drag back and forth
//!   around a step does not make one on each crossing.

use koebi_core::Extent;
use koebi_gpu::{BufferUsage, Device, Error, Result, Texture, TextureDesc, TextureUsage};

use crate::canvas::{Stream, TARGET_FORMAT};
use crate::compose::Groups;
use crate::frame::Frame;
use crate::view::View;

/// The target a view renders into: `Rgba16Float`, linear light and premultiplied, sampled by
/// the interface as an image once drawn. It keeps the view's instances and what it shows.
#[derive(Debug)]
pub struct ViewTarget {
    /// The texture: at least the view's size, the view in its top-left corner.
    pub(crate) texture: Texture,
    /// The size of the view it holds, in physical pixels.
    pub(crate) extent: Extent,
    /// The layers and instances of the last render.
    pub(crate) frame: Frame,
    pub(crate) instances: Stream,
    /// The view it shows its pages through, once drawn whole: its frame says which pages.
    pub(crate) shown: Option<View>,
    /// Its group targets, pooled, of the texture's size.
    pub(crate) groups: Groups,
}

impl ViewTarget {
    /// The size, in physical pixels, a target's texture grows by on each side.
    pub const STEP: u32 = 256;

    /// A target of exactly `extent` physical pixels: [`Self::set_extent`] gives it room once its
    /// view changes size.
    ///
    /// # Errors
    ///
    /// Fails for an empty extent or when the device cannot create the texture.
    pub fn new(device: &Device, extent: Extent) -> Result<Self> {
        Ok(Self {
            texture: make_texture(device, extent)?,
            extent,
            frame: Frame::default(),
            instances: Stream::new("canvas instances", BufferUsage::VERTEX),
            shown: None,
            groups: Groups::default(),
        })
    }

    /// The size of the texture a target of `capacity` takes to hold a view of `extent`: the
    /// same while it fits and wastes no more than a [`Self::STEP`] beyond its rounding on a side,
    /// else `extent` rounded up to steps: a drag makes a texture only every few hundred pixels,
    /// and a drag back and forth across a step makes one once.
    pub fn capacity_for(capacity: Extent, extent: Extent) -> Extent {
        let rounded = |side: u32| {
            side.div_ceil(Self::STEP)
                .saturating_mul(Self::STEP)
                .max(Self::STEP)
        };
        let keeps =
            |kept: u32, side: u32| side <= kept && kept <= rounded(side).saturating_add(Self::STEP);
        if keeps(capacity.width, extent.width) && keeps(capacity.height, extent.height) {
            capacity
        } else {
            Extent::new(rounded(extent.width), rounded(extent.height))
        }
    }

    /// Makes the target hold a view of `extent`: in its texture while it fits
    /// ([`Self::capacity_for`]), else in a new one, its group targets made anew. Returns
    /// `true` when the texture is new: whatever showed the old one must show this one. Either
    /// way, the next render draws the view again.
    ///
    /// # Errors
    ///
    /// Fails for an empty extent or when the device cannot create the texture. The target
    /// then keeps its texture and its size.
    pub fn set_extent(&mut self, device: &Device, extent: Extent) -> Result<bool> {
        if extent.is_empty() {
            return Err(Error::InvalidArgument("a view target of no pixels".into()));
        }
        if extent == self.extent {
            return Ok(false);
        }
        let capacity = Self::capacity_for(self.capacity(), extent);
        let made = capacity != self.capacity();
        if made {
            // Dropped, the old texture and group targets wait for the GPU to be done with them.
            self.texture = make_texture(device, capacity)?;
            self.groups = Groups::default();
        }
        self.extent = extent;
        self.shown = None;
        Ok(made)
    }

    /// The texture: in [`koebi_gpu::TextureState::ShaderRead`] once [`crate::Canvas::render`]
    /// has drawn it. The view lies in its top-left [`Self::extent`]; nothing shows the rest,
    /// transparent in a new texture, else what a larger view drew there before it shrank.
    pub fn texture(&self) -> &Texture {
        &self.texture
    }

    /// The size of the view it holds, in physical pixels.
    pub fn extent(&self) -> Extent {
        self.extent
    }

    /// The size of its texture, in physical pixels: at least [`Self::extent`].
    pub fn capacity(&self) -> Extent {
        self.texture.extent()
    }

    /// The part of the texture that shows the view, as fractions of its width and height from
    /// its top-left corner: what an image of the texture samples.
    pub fn shown_part(&self) -> [f32; 2] {
        Self::part(self.capacity(), self.extent)
    }

    /// The part of a texture of `capacity` that a view of `extent` covers, as fractions.
    pub fn part(capacity: Extent, extent: Extent) -> [f32; 2] {
        #[allow(
            clippy::cast_precision_loss,
            reason = "texture sizes are far below f32's exact range"
        )]
        let fraction = |side: u32, of: u32| side as f32 / of.max(1) as f32;
        [
            fraction(extent.width, capacity.width),
            fraction(extent.height, capacity.height),
        ]
    }

    /// The view it shows its pages through, once drawn whole.
    pub fn shown(&self) -> Option<View> {
        self.shown
    }

    /// The topmost object it shows at `pixel` (physical pixels of the target), exactly: inside
    /// the outline drawn under its fill rule, or within `tolerance` pixels of its edges (8 at
    /// most). `None` over nothing, or before the first render.
    ///
    /// The first pick after a render files what it drew by an index of their bounds over the
    /// view; picks then test only the layers near the point, and allocate nothing once its
    /// storage has grown.
    pub fn pick(&mut self, pixel: [f64; 2], tolerance: f64) -> Option<koebi_doc::NodeId> {
        // Only what a render drew whole: a failed one leaves nothing shown.
        self.shown?;
        self.frame.pick(pixel, tolerance)
    }
}

/// A target's texture of `extent`.
fn make_texture(device: &Device, extent: Extent) -> Result<Texture> {
    device.create_texture(&TextureDesc {
        label: "view target",
        extent,
        format: TARGET_FORMAT,
        usage: TextureUsage::COLOR_ATTACHMENT | TextureUsage::SAMPLED | TextureUsage::TRANSFER_SRC,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn capacity_rounds_up_to_steps_and_keeps_while_the_view_fits() {
        let made = ViewTarget::capacity_for(Extent::new(800, 600), Extent::new(801, 600));
        assert_eq!(made, Extent::new(1024, 768));
        // Within it, at most a step beyond the rounding: kept.
        for width in [513, 700, 801, 1024] {
            let kept = ViewTarget::capacity_for(made, Extent::new(width, 600));
            assert_eq!(kept, made, "{width}");
        }
        // Two steps unused: made smaller.
        assert_eq!(
            ViewTarget::capacity_for(made, Extent::new(512, 600)),
            Extent::new(512, 768)
        );
        // Larger on a side: made larger.
        assert_eq!(
            ViewTarget::capacity_for(made, Extent::new(1025, 600)),
            Extent::new(1280, 768)
        );
    }

    #[test]
    fn a_drag_across_a_step_does_not_make_a_texture_on_each_crossing() {
        let mut capacity = Extent::new(1024, 512);
        let mut made = 0;
        for _ in 0..5 {
            for width in (990..=1060).chain((990..1060).rev()) {
                let next = ViewTarget::capacity_for(capacity, Extent::new(width, 400));
                made += usize::from(next != capacity);
                capacity = next;
            }
        }
        // Made larger once, on the first crossing of 1024, then kept both ways.
        assert_eq!(made, 1, "{capacity:?}");
        assert_eq!(capacity, Extent::new(1280, 512));
    }

    #[test]
    fn the_shown_part_is_the_view_over_the_texture() {
        assert_eq!(
            ViewTarget::part(Extent::new(1024, 512), Extent::new(512, 512)),
            [0.5, 1.0]
        );
        assert_eq!(
            ViewTarget::part(Extent::new(0, 0), Extent::new(0, 0)),
            [0.0, 0.0]
        );
    }
}
