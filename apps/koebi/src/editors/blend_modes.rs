//! The blend modes as the editors name them, in the order they list them: the Marks tab's
//! dropdown and the Outliner's *Blend Mode* menu.

use koebi_doc::BlendMode;
use koebi_i18n::nc_;

/// The context of the blend modes' names.
pub(super) const BLEND: &str = "blend mode";

/// The blend modes, with their names (messages to translate in [`BLEND`]).
pub(super) const BLENDS: [(BlendMode, &str); 17] = [
    (BlendMode::Normal, nc_!("blend mode", "Normal")),
    (BlendMode::Multiply, nc_!("blend mode", "Multiply")),
    (BlendMode::Screen, nc_!("blend mode", "Screen")),
    (BlendMode::Overlay, nc_!("blend mode", "Overlay")),
    (BlendMode::Darken, nc_!("blend mode", "Darken")),
    (BlendMode::Lighten, nc_!("blend mode", "Lighten")),
    (BlendMode::ColorDodge, nc_!("blend mode", "Color Dodge")),
    (BlendMode::ColorBurn, nc_!("blend mode", "Color Burn")),
    (BlendMode::HardLight, nc_!("blend mode", "Hard Light")),
    (BlendMode::SoftLight, nc_!("blend mode", "Soft Light")),
    (BlendMode::Difference, nc_!("blend mode", "Difference")),
    (BlendMode::Exclusion, nc_!("blend mode", "Exclusion")),
    (BlendMode::Hue, nc_!("blend mode", "Hue")),
    (BlendMode::Saturation, nc_!("blend mode", "Saturation")),
    (BlendMode::Color, nc_!("blend mode", "Color")),
    (BlendMode::Luminosity, nc_!("blend mode", "Luminosity")),
    (BlendMode::Erase, nc_!("blend mode", "Erase")),
];
