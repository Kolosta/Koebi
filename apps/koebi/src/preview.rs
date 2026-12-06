//! The preview a `.koebi` file carries (ADR 0031): the document's preview zone drawn by the
//! canvas, its longest side [`SIDE`] pixels, read back without waiting for the GPU and written
//! as a PNG in sRGB, transparent where the zone goes past the page.
//!
//! A save records the drawing and the copy into the frame of its window ([`Readback::record`]);
//! frames later, once that submission has completed, the pixels are read ([`Readback::png`])
//! and the file is written. `--thumbnail` reads the preview of a file without opening a window
//! ([`thumbnail`]).

use std::path::Path;

use koebi_canvas::{Canvas, View, ViewTarget};
use koebi_core::{Extent, LinearRgba};
use koebi_doc::eval::Program;
use koebi_geom::Rect;
use koebi_gpu::{
    Buffer, BufferDesc, BufferUsage, CommandEncoder, Device, MemoryLocation, TextureState,
};

/// The longest side of a preview, in pixels.
pub(crate) const SIDE: u32 = 512;

/// The view drawing `zone` (document units) with its longest side [`SIDE`] pixels; `None` for
/// an empty zone.
pub(crate) fn view_of(zone: Rect) -> Option<View> {
    let (width, height) = (zone.width(), zone.height());
    let longest = width.max(height);
    if !(longest.is_finite() && longest > 0.0) {
        return None;
    }
    let zoom = f64::from(SIDE) / longest;
    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "at most SIDE pixels"
    )]
    let pixels = |length: f64| ((length * zoom).round() as u32).clamp(1, SIDE);
    let view = View {
        center: zone.center(),
        zoom,
        extent: Extent::new(pixels(width), pixels(height)),
    };
    view.is_valid().then_some(view)
}

/// `bits`, a half-precision float, as an `f32`.
fn half(bits: u16) -> f32 {
    let sign = if bits & 0x8000 == 0 { 1.0 } else { -1.0 };
    let exponent = i32::from((bits >> 10) & 0x1f);
    let mantissa = f32::from(bits & 0x3ff);
    sign * match exponent {
        0 => mantissa * (-24.0_f32).exp2(),
        0x1f if mantissa == 0.0 => f32::INFINITY,
        0x1f => f32::NAN,
        _ => {
            (1.0 + mantissa / 1024.0) * f32::from(i16::try_from(exponent - 15).unwrap_or(0)).exp2()
        }
    }
}

/// Texels of the canvas's target (`Rgba16Float`, linear light, premultiplied alpha) as 8-bit
/// sRGB with straight alpha, as PNG files hold them.
pub(crate) fn rgba8(texels: &[[u16; 4]]) -> Vec<u8> {
    let mut out = Vec::with_capacity(texels.len() * 4);
    for texel in texels {
        let [r, g, b, a] = texel
            .map(half)
            .map(|value| if value.is_nan() { 0.0 } else { value });
        let a = a.clamp(0.0, 1.0);
        let straight = if a > 0.0 {
            LinearRgba::new(r / a, g / a, b / a, a)
        } else {
            LinearRgba::new(0.0, 0.0, 0.0, 0.0)
        };
        out.extend_from_slice(&straight.to_srgb().to_rgba8());
    }
    out
}

/// A preview a window's next frame draws: the view of the zone, the page's program, and the
/// readback once recorded.
#[derive(Debug)]
pub(crate) struct PreviewRequest {
    /// The zone's view.
    pub(crate) view: View,
    /// The program of the page it shows.
    pub(crate) program: std::sync::Arc<Program>,
    /// The drawing and its copy, once a frame recorded them.
    pub(crate) readback: Option<Readback>,
    /// The drawing could not be recorded: the file is saved without a new preview.
    pub(crate) failed: bool,
}

/// A preview drawn into a target of its own and copied to the host, read once the GPU is done.
pub(crate) struct Readback {
    /// Where the canvas draws it; kept until the copy is read.
    _target: ViewTarget,
    buffer: Buffer,
    extent: Extent,
    /// The submission the drawing and the copy belong to.
    submission: u64,
}

impl std::fmt::Debug for Readback {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Readback")
            .field("extent", &self.extent)
            .field("submission", &self.submission)
            .finish_non_exhaustive()
    }
}

impl Readback {
    /// Records into `encoder` the drawing of `program` through `view` and the copy of its
    /// pixels to the host.
    ///
    /// # Errors
    ///
    /// When the target or the buffer cannot be made, or the canvas cannot draw.
    pub(crate) fn record(
        device: &Device,
        encoder: &mut CommandEncoder<'_>,
        canvas: &mut Canvas,
        program: &Program,
        view: &View,
    ) -> koebi_gpu::Result<Self> {
        let mut target = ViewTarget::new(device, view.extent)?;
        canvas.render(encoder, &mut target, program, view)?;
        let texels = u64::from(view.extent.width) * u64::from(view.extent.height);
        let buffer = device.create_buffer(&BufferDesc {
            label: "preview readback",
            size: texels * 8,
            usage: BufferUsage::TRANSFER_DST,
            location: MemoryLocation::GpuToCpu,
        })?;
        encoder.texture_barrier(
            target.texture(),
            TextureState::ShaderRead,
            TextureState::TransferSrc,
        );
        encoder.copy_texture_to_buffer(target.texture(), &buffer)?;
        // The target goes back to where the canvas leaves it, for its next drawing.
        encoder.texture_barrier(
            target.texture(),
            TextureState::TransferSrc,
            TextureState::ShaderRead,
        );
        Ok(Self {
            _target: target,
            buffer,
            extent: view.extent,
            submission: encoder.submission(),
        })
    }

    /// Whether the GPU has finished: the pixels can be read.
    pub(crate) fn is_ready(&self, device: &Device) -> bool {
        device.completed_submission() >= self.submission
    }

    /// The preview as a PNG. Read once [`Readback::is_ready`].
    ///
    /// # Errors
    ///
    /// When the buffer cannot be read or the image encoded.
    pub(crate) fn png(&self) -> Result<Vec<u8>, String> {
        let count = usize::try_from(u64::from(self.extent.width) * u64::from(self.extent.height))
            .map_err(|error| error.to_string())?;
        let mut texels = vec![[0_u16; 4]; count];
        self.buffer
            .read(0, &mut texels)
            .map_err(|error| error.to_string())?;
        koebi_image::encode_png(self.extent.width, self.extent.height, &rgba8(&texels))
            .map_err(|error| error.to_string())
    }
}

/// `rgba` (straight alpha), `width` × `height` pixels, shrunk to fit in a square of `size`
/// pixels by averaging the pixels each one covers, weighted by their alpha. An image that
/// already fits comes back as it is.
pub(crate) fn shrink(width: u32, height: u32, rgba: &[u8], size: u32) -> (u32, u32, Vec<u8>) {
    let size = size.max(1);
    if width <= size && height <= size {
        return (width, height, rgba.to_vec());
    }
    let scale = f64::from(size) / f64::from(width.max(height));
    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "at most `size` pixels"
    )]
    let fit = |length: u32| ((f64::from(length) * scale).round() as u32).clamp(1, size);
    let (out_width, out_height) = (fit(width), fit(height));
    let mut out = Vec::with_capacity((out_width * out_height * 4) as usize);
    let span = |index: u32, out: u32, length: u32| {
        let start = u64::from(index) * u64::from(length) / u64::from(out);
        let end = (u64::from(index + 1) * u64::from(length) / u64::from(out)).max(start + 1);
        start..end.min(u64::from(length))
    };
    for y in 0..out_height {
        for x in 0..out_width {
            let (mut sum, mut alpha, mut count) = ([0_u64; 3], 0_u64, 0_u64);
            for sy in span(y, out_height, height) {
                for sx in span(x, out_width, width) {
                    let at = usize::try_from((sy * u64::from(width) + sx) * 4).unwrap_or(0);
                    let pixel = &rgba[at..at + 4];
                    let a = u64::from(pixel[3]);
                    for (channel, value) in sum.iter_mut().zip(pixel) {
                        *channel += u64::from(*value) * a;
                    }
                    alpha += a;
                    count += 1;
                }
            }
            let channel =
                |value: u64| u8::try_from((value + alpha / 2) / alpha.max(1)).unwrap_or(u8::MAX);
            out.extend_from_slice(&[
                channel(sum[0]),
                channel(sum[1]),
                channel(sum[2]),
                u8::try_from((alpha + count / 2) / count.max(1)).unwrap_or(u8::MAX),
            ]);
        }
    }
    (out_width, out_height, out)
}

/// Writes the preview of the document `input` to the PNG `output`, shrunk to fit in a square
/// of `size` pixels: what the systems' file browsers show.
///
/// # Errors
///
/// When the document cannot be read, holds no preview, or the image cannot be written.
pub(crate) fn thumbnail(input: &Path, output: &Path, size: u32) -> Result<(), String> {
    let bytes = std::fs::read(input).map_err(|error| format!("{}: {error}", input.display()))?;
    let png = koebi_doc::file::read_preview(&bytes)
        .map_err(|error| format!("{}: {error}", input.display()))?
        .ok_or_else(|| format!("{} holds no preview", input.display()))?;
    let (width, height, rgba) =
        koebi_image::decode_png(png).map_err(|error| format!("{}: {error}", input.display()))?;
    let (width, height, rgba) = shrink(width, height, &rgba, size);
    let png = koebi_image::encode_png(width, height, &rgba).map_err(|error| error.to_string())?;
    crate::saved::write_atomically(output, &png, None)
        .map_err(|error| format!("{}: {error}", output.display()))
}

#[cfg(test)]
mod tests {
    use koebi_geom::Point;

    use super::*;

    #[test]
    fn the_preview_of_a_page_has_its_longest_side_at_512_pixels() {
        let page = Rect::new(Point::ORIGIN, Point::new(297.0, 210.0));
        let view = view_of(page).expect("a view");
        assert_eq!(view.extent, Extent::new(512, 362));
        assert_eq!(view.center, page.center());
        let tall = view_of(Rect::new(Point::ORIGIN, Point::new(10.0, 40.0))).unwrap();
        assert_eq!(tall.extent, Extent::new(128, 512));
        assert!(view_of(Rect::new(Point::ORIGIN, Point::ORIGIN)).is_none());
    }

    #[test]
    fn a_page_preview_is_drawn_read_back_and_encoded() {
        let Some(gpu) = koebi_testkit::gpu_or_skip("a_page_preview_is_drawn_read_back_and_encoded")
        else {
            return;
        };
        let mut document = crate::document::DocumentState::new();
        let (zone, program) = document.preview_zone().expect("the first page");
        let view = view_of(zone).expect("a view");
        let mut canvas = Canvas::new(&gpu.device).expect("a canvas");
        let readback = gpu
            .device
            .submit_and_wait(|encoder| {
                Readback::record(&gpu.device, encoder, &mut canvas, &program, &view)
            })
            .expect("submitted")
            .expect("recorded");
        assert!(readback.is_ready(&gpu.device));
        let png = readback.png().expect("encoded");
        let (width, height, rgba) = koebi_image::decode_png(&png).expect("a PNG");
        assert_eq!((width, height), (512, 362));
        // The white page fills the preview: the zone is the page.
        let middle = ((height / 2 * width + width / 2) * 4) as usize;
        assert_eq!(&rgba[middle..middle + 4], &[255, 255, 255, 255]);
        gpu.assert_no_validation_errors();
    }

    #[test]
    fn halves_decode_exactly() {
        assert_eq!(half(0x3c00), 1.0);
        assert_eq!(half(0x3800), 0.5);
        assert_eq!(half(0xc000), -2.0);
        assert_eq!(half(0x0001), (-24.0_f32).exp2());
        assert_eq!(half(0x7bff), 65504.0);
        assert!(half(0x7c00).is_infinite());
        assert!(half(0x7e00).is_nan());
    }

    #[test]
    fn premultiplied_linear_texels_become_straight_srgb() {
        let one = 0x3c00;
        let half_alpha = 0x3800;
        // Opaque white, nothing, and red at half coverage (premultiplied: 0.5, 0, 0, 0.5).
        let texels = [[one; 4], [0; 4], [half_alpha, 0, 0, half_alpha]];
        let bytes = rgba8(&texels);
        assert_eq!(&bytes[..4], &[255, 255, 255, 255]);
        assert_eq!(&bytes[4..8], &[0, 0, 0, 0]);
        assert_eq!(&bytes[8..12], &[255, 0, 0, 128]);
    }

    #[test]
    fn thumbnails_shrink_by_averaging_and_keep_small_images() {
        // 4 × 2: the left half red, the right half transparent.
        let red = [255, 0, 0, 255];
        let clear = [0, 0, 0, 0];
        let rgba: Vec<u8> = [red, red, clear, clear, red, red, clear, clear].concat();
        let (width, height, out) = shrink(4, 2, &rgba, 2);
        assert_eq!((width, height), (2, 1));
        // Transparent pixels add no color: red stays red, at its coverage.
        assert_eq!(&out[..4], &[255, 0, 0, 255]);
        assert_eq!(&out[4..], &[0, 0, 0, 0]);
        assert_eq!(shrink(4, 2, &rgba, 8), (4, 2, rgba.clone()));
        let (width, height, _) = shrink(4, 2, &rgba, 1);
        assert_eq!((width, height), (1, 1));
    }

    #[test]
    fn a_document_without_a_preview_has_no_thumbnail() {
        let dir = std::env::temp_dir().join(format!("koebi-thumbnail-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let input = dir.join("Plan.koebi");
        let (document, _) = koebi_doc::ops::new_document().unwrap();
        let mut file = koebi_doc::file::DocumentFile {
            document,
            ..koebi_doc::file::DocumentFile::default()
        };
        std::fs::write(&input, koebi_doc::file::write(&file)).unwrap();
        let output = dir.join("thumbnail.png");
        assert!(thumbnail(&input, &output, 64).is_err());
        // With a 4 × 2 preview, a thumbnail of 2 pixels across.
        let red = [255_u8, 0, 0, 255];
        file.preview = Some(koebi_image::encode_png(4, 2, &red.repeat(8)).unwrap());
        std::fs::write(&input, koebi_doc::file::write(&file)).unwrap();
        thumbnail(&input, &output, 2).unwrap();
        let (width, height, _) = koebi_image::decode_png(&std::fs::read(&output).unwrap()).unwrap();
        assert_eq!((width, height), (2, 1));
        std::fs::remove_dir_all(&dir).ok();
    }
}
