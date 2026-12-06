//! Shrinking images by averaging, for thumbnails.

use crate::PngError;

/// `rgba`, `width` × `height` pixels of 8-bit RGBA with straight alpha, shrunk to fit in a
/// square of `side` pixels (at least one), its proportions kept. Each pixel averages the pixels
/// it covers, weighted by their alpha so that transparent pixels add no color. An image that
/// fits already comes back as it is. Returns the new width, height and pixels.
///
/// # Errors
///
/// [`PngError::Size`] when `rgba` does not hold `width` × `height` pixels.
pub fn shrink(
    width: u32,
    height: u32,
    rgba: &[u8],
    side: u32,
) -> Result<(u32, u32, Vec<u8>), PngError> {
    let expected = u64::from(width) * u64::from(height) * 4;
    if u64::try_from(rgba.len()).ok() != Some(expected) {
        return Err(PngError::Size {
            width,
            height,
            bytes: rgba.len(),
        });
    }
    let side = side.max(1);
    if width <= side && height <= side {
        return Ok((width, height, rgba.to_vec()));
    }
    let scale = f64::from(side) / f64::from(width.max(height));
    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "at most `side` pixels"
    )]
    let fit = |length: u32| ((f64::from(length) * scale).round() as u32).clamp(1, side);
    let (out_width, out_height) = (fit(width), fit(height));
    let pixels = u64::from(out_width) * u64::from(out_height);
    let mut out = Vec::with_capacity(usize::try_from(pixels * 4).unwrap_or(0));
    // The source pixels `index` covers along a length shrunk to `out`: never none.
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
                    // In bounds: `sx` < width and `sy` < height, and `rgba` holds them all.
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
    Ok((out_width, out_height, out))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn images_shrink_by_averaging_and_small_ones_stay() {
        // 4 × 2: the left half red, the right half transparent.
        let red = [255, 0, 0, 255];
        let clear = [0, 0, 0, 0];
        let rgba: Vec<u8> = [red, red, clear, clear, red, red, clear, clear].concat();
        let (width, height, out) = shrink(4, 2, &rgba, 2).unwrap();
        assert_eq!((width, height), (2, 1));
        // Transparent pixels add no color: red stays red, at its coverage.
        assert_eq!(&out[..4], &[255, 0, 0, 255]);
        assert_eq!(&out[4..], &[0, 0, 0, 0]);
        assert_eq!(shrink(4, 2, &rgba, 8).unwrap(), (4, 2, rgba.clone()));
        let (width, height, out) = shrink(4, 2, &rgba, 1).unwrap();
        assert_eq!((width, height), (1, 1));
        assert_eq!(out, [255, 0, 0, 128]);
        // A side of zero is a side of one.
        assert_eq!(shrink(4, 2, &rgba, 0).unwrap().0, 1);
    }

    #[test]
    fn tall_images_keep_their_proportions() {
        let rgba = [10_u8, 20, 30, 255].repeat(3 * 9);
        let (width, height, out) = shrink(3, 9, &rgba, 3).unwrap();
        assert_eq!((width, height), (1, 3));
        assert_eq!(out, [10, 20, 30, 255].repeat(3));
    }

    #[test]
    fn pixels_that_do_not_fill_the_image_are_refused() {
        assert_eq!(
            shrink(2, 2, &[0; 15], 1),
            Err(PngError::Size {
                width: 2,
                height: 2,
                bytes: 15
            })
        );
    }
}
