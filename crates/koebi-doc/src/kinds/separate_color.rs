//! Separate RGB, Separate HSV and Separate OKLCH nodes: a color's channels in a color model,
//! and its opacity, as the Combine nodes take them ([`super::combine_color`]): RGB in linear
//! light, HSV over gamma-encoded sRGB (a color past sRGB's range taken within it first), OKLCH
//! perceptual. Hues are angles, from 0 to short of a full turn, a gray's 0; a channel that is no
//! finite number is 0. The graph alone decides them: evaluation and what an editor shows of an
//! input they drive read them alike ([`rgb()`], [`hsv()`], [`oklch()`]). Muted, they give
//! nothing: their input is no number.

use core::f64::consts::TAU;

use koebi_core::{Color, Hsv, Oklab};

use super::*;
use crate::kinds::math::finite;

/// The red, green and blue of `color` in linear light, and its opacity.
#[must_use]
pub fn rgb(color: LinearRgba) -> [f64; 4] {
    [color.r, color.g, color.b, color.a].map(|channel| finite(f64::from(channel)))
}

/// The hue (an angle), saturation and brightness (HSV's value) of `color` over gamma-encoded
/// sRGB, and its opacity.
#[must_use]
pub fn hsv(color: LinearRgba) -> [f64; 4] {
    let srgb = color.to_srgb();
    let within = |channel: f32| channel.clamp(0.0, 1.0);
    let srgb = Color::new(within(srgb.r), within(srgb.g), within(srgb.b), srgb.a);
    let hsv = Hsv::from_color(srgb);
    let hue = (f64::from(hsv.h) * TAU).rem_euclid(TAU);
    [hue, f64::from(hsv.s), f64::from(hsv.v), f64::from(color.a)].map(finite)
}

/// The lightness, chroma and hue (an angle) of `color` in OKLCH, and its opacity.
#[must_use]
pub fn oklch(color: LinearRgba) -> [f64; 4] {
    let lch = Oklab::from_linear(color).to_oklch();
    let hue = f64::from(lch.h).to_radians().rem_euclid(TAU);
    [f64::from(lch.l), f64::from(lch.c), hue, f64::from(color.a)].map(finite)
}

/// Whether `kind` is one of these nodes.
pub(crate) fn is_one(kind: &NodeKind) -> bool {
    [rgb::KIND, hsv::KIND, oklch::KIND]
        .iter()
        .any(|of| of.id == kind.id)
}

/// What output `output` of a node of `kind` gives, `read` giving the value its input takes,
/// transparent black when it gives none. `None` for another kind, or an output it does not
/// have.
pub(crate) fn computed(
    kind: &NodeKind,
    output: usize,
    mut read: impl FnMut(usize) -> Option<Value>,
) -> Option<Value> {
    if output > rgb::OPACITY.index() || !is_one(kind) {
        return None;
    }
    let color = (read(0).as_ref())
        .and_then(LinearRgba::from_value)
        .unwrap_or_default();
    let channels = if kind.id == rgb::KIND.id {
        rgb(color)
    } else if kind.id == hsv::KIND.id {
        hsv(color)
    } else {
        oklch(color)
    };
    channels.get(output).copied().map(Value::Float)
}

/// A Separate RGB node.
pub mod rgb {
    use super::*;
    kind!(SeparateRgb);
    /// The color it takes apart.
    pub const COLOR: In<SeparateRgb, LinearRgba> = In::new(0);
    /// Red, in linear light.
    pub const RED: Out<SeparateRgb, f64> = Out::new(0);
    /// Green.
    pub const GREEN: Out<SeparateRgb, f64> = Out::new(1);
    /// Blue.
    pub const BLUE: Out<SeparateRgb, f64> = Out::new(2);
    /// Opacity.
    pub const OPACITY: Out<SeparateRgb, f64> = Out::new(3);
    /// Its definition.
    pub const KIND: &NodeKind = &NodeKind {
        id: "koebi.convert.separate_rgb",
        name: "Separate RGB",
        family: Family::Conversion,
        inputs: &[COLOR.decl("Color").initial(WHITE)],
        outputs: &[
            RED.decl("Red"),
            GREEN.decl("Green"),
            BLUE.decl("Blue"),
            OPACITY.decl("Opacity"),
        ],
    };
}

/// A Separate HSV node.
pub mod hsv {
    use super::*;
    kind!(SeparateHsv);
    /// The color it takes apart.
    pub const COLOR: In<SeparateHsv, LinearRgba> = In::new(0);
    /// Hue.
    pub const HUE: Out<SeparateHsv, f64> = Out::new(0);
    /// Saturation.
    pub const SATURATION: Out<SeparateHsv, f64> = Out::new(1);
    /// Brightness: HSV's value.
    pub const BRIGHTNESS: Out<SeparateHsv, f64> = Out::new(2);
    /// Opacity.
    pub const OPACITY: Out<SeparateHsv, f64> = Out::new(3);
    /// Its definition.
    pub const KIND: &NodeKind = &NodeKind {
        id: "koebi.convert.separate_hsv",
        name: "Separate HSV",
        family: Family::Conversion,
        inputs: &[COLOR.decl("Color").initial(WHITE)],
        outputs: &[
            HUE.decl("Hue"),
            SATURATION.decl("Saturation"),
            BRIGHTNESS.decl("Brightness"),
            OPACITY.decl("Opacity"),
        ],
    };
}

/// A Separate OKLCH node.
pub mod oklch {
    use super::*;
    kind!(SeparateOklch);
    /// The color it takes apart.
    pub const COLOR: In<SeparateOklch, LinearRgba> = In::new(0);
    /// Perceived lightness.
    pub const LIGHTNESS: Out<SeparateOklch, f64> = Out::new(0);
    /// Chroma.
    pub const CHROMA: Out<SeparateOklch, f64> = Out::new(1);
    /// Hue.
    pub const HUE: Out<SeparateOklch, f64> = Out::new(2);
    /// Opacity.
    pub const OPACITY: Out<SeparateOklch, f64> = Out::new(3);
    /// Its definition.
    pub const KIND: &NodeKind = &NodeKind {
        id: "koebi.convert.separate_oklch",
        name: "Separate OKLCH",
        family: Family::Conversion,
        inputs: &[COLOR.decl("Color").initial(WHITE)],
        outputs: &[
            LIGHTNESS.decl("Lightness"),
            CHROMA.decl("Chroma"),
            HUE.decl("Hue"),
            OPACITY.decl("Opacity"),
        ],
    };
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::kinds::combine_color;

    /// Colors within sRGB, opaque or not.
    const COLORS: [LinearRgba; 5] = [
        LinearRgba::new(1.0, 0.0, 0.0, 1.0),
        LinearRgba::new(0.2, 0.5, 0.8, 0.5),
        LinearRgba::new(0.9, 0.9, 0.1, 1.0),
        LinearRgba::new(0.05, 0.3, 0.05, 0.25),
        LinearRgba::new(0.5, 0.5, 0.5, 1.0),
    ];

    fn near(a: LinearRgba, b: LinearRgba) -> bool {
        [a.r - b.r, a.g - b.g, a.b - b.b, a.a - b.a]
            .iter()
            .all(|d| d.abs() < 2e-3)
    }

    #[test]
    fn combining_the_channels_taken_apart_gives_the_color_back() {
        for color in COLORS {
            assert!(near(combine_color::rgb(rgb(color)), color), "{color:?}");
            assert!(near(combine_color::hsv(hsv(color)), color), "{color:?}");
            assert!(near(combine_color::oklch(oklch(color)), color), "{color:?}");
        }
    }

    #[test]
    fn channels_read_as_their_models_say() {
        let red = LinearRgba::new(1.0, 0.0, 0.0, 0.5);
        assert_eq!(rgb(red), [1.0, 0.0, 0.0, 0.5]);
        let [hue, saturation, brightness, alpha] = hsv(LinearRgba::new(0.0, 1.0, 0.0, 1.0));
        assert!((hue - TAU / 3.0).abs() < 1e-5, "{hue}");
        assert_eq!([saturation, brightness, alpha], [1.0, 1.0, 1.0]);
        let [lightness, chroma, hue, _] = oklch(LinearRgba::new(1.0, 1.0, 1.0, 1.0));
        assert!(
            (lightness - 1.0).abs() < 1e-4 && chroma < 1e-4,
            "{lightness} {chroma}"
        );
        assert!((0.0..TAU).contains(&hue));
        let nan = LinearRgba::new(f32::NAN, 0.0, 0.0, f32::INFINITY);
        assert_eq!(rgb(nan), [0.0, 0.0, 0.0, 0.0]);
    }

    #[test]
    fn hsv_reads_a_color_past_srgb_within_it_and_its_hue_short_of_a_turn() {
        for color in [
            LinearRgba::new(1.0, -0.05, 0.0, 1.0),
            LinearRgba::new(2.0, 0.5, 0.5, 1.0),
        ] {
            let [_, saturation, brightness, _] = hsv(color);
            assert!((0.0..=1.0).contains(&saturation), "{color:?}: {saturation}");
            assert!((0.0..=1.0).contains(&brightness), "{color:?}: {brightness}");
        }
        let [hue, ..] = hsv(LinearRgba::new(1.0, 0.0, 1e-8, 1.0));
        assert!((0.0..TAU).contains(&hue), "{hue}");
    }

    #[test]
    fn a_gray_s_hue_and_saturation_are_0() {
        for gray in [0.0, 0.2, 1.0] {
            let color = LinearRgba::new(gray, gray, gray, 1.0);
            let [hue, saturation, ..] = hsv(color);
            assert_eq!([hue, saturation], [0.0, 0.0], "{gray}");
            let [_, chroma, hue, _] = oklch(color);
            assert!(chroma < 1e-4, "{gray}: {chroma}");
            assert!((0.0..TAU).contains(&hue), "{gray}: {hue}");
        }
    }

    #[test]
    fn each_kind_gives_its_four_channels() {
        for kind in [rgb::KIND, hsv::KIND, oklch::KIND] {
            let read = |index: usize| kind.inputs.get(index).map(|input| input.initial.value());
            for output in 0..4 {
                assert!(
                    matches!(computed(kind, output, read), Some(Value::Float(_))),
                    "{} {output}",
                    kind.id
                );
            }
            assert_eq!(computed(kind, 4, |_| None), None);
            assert_eq!(kind.muted_input(0), None);
        }
        let read = |_| Some(Value::Color(LinearRgba::new(0.25, 0.5, 0.75, 1.0)));
        assert_eq!(computed(rgb::KIND, 2, read), Some(Value::Float(0.75)));
    }
}
