//! Foundation layer of Koebi.
//!
//! `koebi-core` has no dependencies and no platform code. Every other crate builds on it:
//!
//! - [`math`]: small `#[repr(C)]` geometry types and the unit conventions used everywhere
//!   (logical pixels for layout, physical pixels for framebuffers).
//! - [`color`]: color science for the design system: gamma-encoded sRGB (what designers
//!   pick), linear light, perceptual OKLab/OKLCH, gamut mapping and WCAG contrast.
//! - [`checksum`]: CRC-32, for PNG chunks, the design state and `.koebi` sections.
//! - [`color_vision`]: simulation and correction matrices for color vision deficiencies.
//! - [`expr`]: arithmetic expressions with units, for number fields.
//! - [`hash`]: a fast hasher for the ids, indices and addresses the program makes itself.
//! - [`log`]: a minimal logging facade with a pluggable sink (stderr by default, logcat on
//!   Android).
//!
//! Because nothing here touches the GPU or the windowing system, the whole crate is
//! unit-testable on every target, including the Android emulator and the iOS simulator.

pub mod checksum;
pub mod color;
pub mod color_model;
pub mod color_vision;
pub mod expr;
pub mod hash;
pub mod input;
pub mod log;
pub mod math;
pub mod palette;
pub mod profile;

pub use color::{Color, LinearRgba, Oklab, Oklch, ParseColorError};
pub use color_model::{Cmyk, Hsl, Hsv};
pub use color_vision::{ColorMatrix, Deficiency};
pub use math::{Extent, Rect, Space, Vec2};
