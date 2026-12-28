//! Combine RGB, Combine HSV and Combine OKLCH nodes: a color made of its channels in a color
//! model, and its opacity. RGB is in linear light, as colors go through the graph; HSV over
//! gamma-encoded sRGB, as the color picker reads it; OKLCH perceptual, a color past sRGB's
//! gamut brought into it by less chroma, its lightness and hue kept. Hues are angles; the other
//! channels go from 0 to 1, but RGB's, kept even past 1 or below 0, and OKLCH's chroma, about
//! 0.32 at most in sRGB. The opacity is kept between 0 and 1, and a channel that is no finite
//! number is 0. The graph alone decides them: evaluation and what an editor shows of an input
//! they drive read them alike ([`rgb()`], [`hsv()`], [`oklch()`]). Muted, they give nothing:
//! none of their inputs is a color.

use core::f64::consts::TAU;

use koebi_core::{Hsv, Oklch};

use super::*;
use crate::kinds::math::finite;

/// More chroma than any color of sRGB has: where the search for the most within it starts, so
/// that however much is asked, it finds it.
const MOST_CHROMA: f32 = 0.5;

/// `value` as a color's channel holds it: 0 when it is no finite number, and within the reach
/// of an `f32`.
fn narrow(value: f64) -> f32 {
    #[allow(
        clippy::cast_possible_truncation,
        reason = "a color channel needs no more than f32, the value kept within its reach"
    )]
    let narrowed = finite(value).clamp(f64::from(f32::MIN), f64::from(f32::MAX)) as f32;
    narrowed
}

/// `alpha` as a color's opacity: between 0 and 1.
fn opacity(alpha: f64) -> f32 {
    narrow(finite(alpha).clamp(0.0, 1.0))
}

/// The color of red, green and blue in linear light, and opacity `alpha`.
#[must_use]
pub fn rgb([red, green, blue, alpha]: [f64; 4]) -> LinearRgba {
    LinearRgba::new(narrow(red), narrow(green), narrow(blue), opacity(alpha))
}

/// The color of hue `hue` (an angle), saturation and brightness (HSV's value) over
/// gamma-encoded sRGB, and opacity `alpha`.
#[must_use]
pub fn hsv([hue, saturation, brightness, alpha]: [f64; 4]) -> LinearRgba {
    let turns = finite(hue / TAU).rem_euclid(1.0);
    let hsv = Hsv {
        h: narrow(turns),
        s: narrow(saturation),
        v: narrow(brightness),
    };
    hsv.to_color(opacity(alpha)).to_linear()
}

/// The color of lightness, chroma and hue `hue` (an angle) in OKLCH, and opacity `alpha`; past
/// sRGB's gamut, the one of its lightness and hue with the most chroma within it.
#[must_use]
pub fn oklch([lightness, chroma, hue, alpha]: [f64; 4]) -> LinearRgba {
    let degrees = finite(hue.to_degrees()).rem_euclid(360.0);
    let chroma = narrow(chroma).min(MOST_CHROMA);
    let lch = Oklch::new(narrow(lightness), chroma, narrow(degrees));
    lch.with_alpha(opacity(alpha)).to_color().to_linear()
}

/// Whether `kind` is one of these nodes.
pub(crate) fn is_one(kind: &NodeKind) -> bool {
    [rgb::KIND, hsv::KIND, oklch::KIND]
        .iter()
        .any(|of| of.id == kind.id)
}

/// What output `output` of a node of `kind` gives, `read` giving the value each input takes,
/// each 0 when it gives none. `None` for another kind, or an output it does not have.
pub(crate) fn computed(
    kind: &NodeKind,
    output: usize,
    mut read: impl FnMut(usize) -> Option<Value>,
) -> Option<Value> {
    if output != 0 || !is_one(kind) {
        return None;
    }
    let mut channel = |input: usize| {
        (read(input).as_ref())
            .and_then(f64::from_value)
            .unwrap_or(0.0)
    };
    let channels = [channel(0), channel(1), channel(2), channel(3)];
    let color = if kind.id == rgb::KIND.id {
        rgb(channels)
    } else if kind.id == hsv::KIND.id {
        hsv(channels)
    } else {
        oklch(channels)
    };
    Some(Value::Color(color))
}

/// A Combine RGB node.
pub mod rgb {
    use super::*;
    kind!(CombineRgb);
    /// Red, in linear light.
    pub const RED: In<CombineRgb, f64> = In::new(0);
    /// Green.
    pub const GREEN: In<CombineRgb, f64> = In::new(1);
    /// Blue.
    pub const BLUE: In<CombineRgb, f64> = In::new(2);
    /// Opacity.
    pub const OPACITY: In<CombineRgb, f64> = In::new(3);
    /// The color.
    pub const COLOR: Out<CombineRgb, LinearRgba> = Out::new(0);
    /// Its definition.
    pub const KIND: &NodeKind = &NodeKind {
        id: "koebi.convert.combine_rgb",
        name: "Combine RGB",
        family: Family::Conversion,
        inputs: &[
            RED.decl("Red").initial(Initial::Float(0.0)),
            GREEN.decl("Green").initial(Initial::Float(0.0)),
            BLUE.decl("Blue").initial(Initial::Float(0.0)),
            OPACITY
                .decl("Opacity")
                .quantity(Quantity::Percent)
                .initial(Initial::Float(1.0)),
        ],
        outputs: &[COLOR.decl("Color")],
    };
}

/// A Combine HSV node.
pub mod hsv {
    use super::*;
    kind!(CombineHsv);
    /// Hue.
    pub const HUE: In<CombineHsv, f64> = In::new(0);
    /// Saturation.
    pub const SATURATION: In<CombineHsv, f64> = In::new(1);
    /// Brightness: HSV's value.
    pub const BRIGHTNESS: In<CombineHsv, f64> = In::new(2);
    /// Opacity.
    pub const OPACITY: In<CombineHsv, f64> = In::new(3);
    /// The color.
    pub const COLOR: Out<CombineHsv, LinearRgba> = Out::new(0);
    /// Its definition.
    pub const KIND: &NodeKind = &NodeKind {
        id: "koebi.convert.combine_hsv",
        name: "Combine HSV",
        family: Family::Conversion,
        inputs: &[
            HUE.decl("Hue")
                .quantity(Quantity::Angle)
                .initial(Initial::Float(0.0)),
            SATURATION
                .decl("Saturation")
                .quantity(Quantity::Percent)
                .initial(Initial::Float(1.0)),
            BRIGHTNESS
                .decl("Brightness")
                .quantity(Quantity::Percent)
                .initial(Initial::Float(1.0)),
            OPACITY
                .decl("Opacity")
                .quantity(Quantity::Percent)
                .initial(Initial::Float(1.0)),
        ],
        outputs: &[COLOR.decl("Color")],
    };
}

/// A Combine OKLCH node.
pub mod oklch {
    use super::*;
    kind!(CombineOklch);
    /// Perceived lightness.
    pub const LIGHTNESS: In<CombineOklch, f64> = In::new(0);
    /// Chroma.
    pub const CHROMA: In<CombineOklch, f64> = In::new(1);
    /// Hue.
    pub const HUE: In<CombineOklch, f64> = In::new(2);
    /// Opacity.
    pub const OPACITY: In<CombineOklch, f64> = In::new(3);
    /// The color.
    pub const COLOR: Out<CombineOklch, LinearRgba> = Out::new(0);
    /// Its definition.
    pub const KIND: &NodeKind = &NodeKind {
        id: "koebi.convert.combine_oklch",
        name: "Combine OKLCH",
        family: Family::Conversion,
        inputs: &[
            LIGHTNESS
                .decl("Lightness")
                .quantity(Quantity::Percent)
                .initial(Initial::Float(0.7)),
            CHROMA.decl("Chroma").initial(Initial::Float(0.15)),
            HUE.decl("Hue")
                .quantity(Quantity::Angle)
                .initial(Initial::Float(0.0)),
            OPACITY
                .decl("Opacity")
                .quantity(Quantity::Percent)
                .initial(Initial::Float(1.0)),
        ],
        outputs: &[COLOR.decl("Color")],
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    fn near(a: LinearRgba, b: LinearRgba) -> bool {
        [a.r - b.r, a.g - b.g, a.b - b.b, a.a - b.a]
            .iter()
            .all(|d| d.abs() < 1e-4)
    }

    #[test]
    fn rgb_keeps_its_channels_and_bounds_its_opacity() {
        assert_eq!(
            rgb([0.25, 2.0, -1.0, 3.0]),
            LinearRgba::new(0.25, 2.0, -1.0, 1.0)
        );
        assert_eq!(
            rgb([f64::NAN, f64::INFINITY, 1e300, -0.5]),
            LinearRgba::new(0.0, 0.0, f32::MAX, 0.0)
        );
    }

    #[test]
    fn hsv_turns_its_hue_around_the_wheel() {
        let red = LinearRgba::new(1.0, 0.0, 0.0, 1.0);
        assert!(near(hsv([0.0, 1.0, 1.0, 1.0]), red));
        assert!(near(hsv([TAU, 1.0, 1.0, 1.0]), red));
        assert!(near(hsv([-TAU, 1.0, 1.0, 1.0]), red));
        let green = hsv([TAU / 3.0, 1.0, 1.0, 0.5]);
        assert!(
            near(green, LinearRgba::new(0.0, 1.0, 0.0, 0.5)),
            "{green:?}"
        );
        // No saturation: a gray of its value, in sRGB.
        let gray = hsv([1.0, 0.0, 0.5, 1.0]);
        assert!(
            (gray.r - gray.b).abs() < 1e-6 && (gray.r - gray.g).abs() < 1e-6 && gray.r < 0.5,
            "{gray:?}"
        );
        // A negative saturation is none.
        assert_eq!(hsv([1.0, -2.0, 0.5, 1.0]), gray);
    }

    #[test]
    fn oklch_keeps_lightness_and_hue_bringing_chroma_into_srgb() {
        let white = oklch([1.0, 0.0, 0.0, 1.0]);
        assert!(
            near(white, LinearRgba::new(1.0, 1.0, 1.0, 1.0)),
            "{white:?}"
        );
        // Far too much chroma: the most within sRGB at that lightness and hue.
        let vivid = oklch([0.6, 5.0, 0.5, 1.0]);
        let channels = [vivid.r, vivid.g, vivid.b];
        assert!(
            channels.iter().all(|c| (-1e-3..=1.0 + 1e-3).contains(c)),
            "{vivid:?}"
        );
        assert!(channels.iter().any(|c| *c > 0.5), "chroma kept: {vivid:?}");
        // However much chroma, the most within sRGB; none, or no number, a gray.
        assert_eq!(oklch([0.6, 1e9, 0.5, 1.0]), vivid);
        assert_eq!(oklch([0.6, f64::MAX, 0.5, 1.0]), vivid);
        let gray = oklch([0.6, 0.0, 0.5, 1.0]);
        assert_eq!(oklch([0.6, -1.0, 0.5, 1.0]), gray);
        assert_eq!(oklch([0.6, f64::NAN, 0.5, 1.0]), gray);
    }

    #[test]
    fn each_kind_computes_its_color_from_its_initial_values() {
        for kind in [rgb::KIND, hsv::KIND, oklch::KIND] {
            let read = |index: usize| kind.inputs.get(index).map(|input| input.initial.value());
            assert!(
                matches!(computed(kind, 0, read), Some(Value::Color(_))),
                "{}",
                kind.id
            );
            assert_eq!(computed(kind, 1, |_| None), None);
            assert_eq!(kind.muted_input(0), None);
        }
        assert_eq!(computed(float::KIND, 0, |_| None), None);
    }
}
