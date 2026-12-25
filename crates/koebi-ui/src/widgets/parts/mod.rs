//! The parts components are built from: visual states ([`ControlState`], [`States`]), colors
//! by role and family ([`Tone`]), content ([`Content`]), where floating panels open
//! ([`Placement`]), animations along token curves (`Tween`), and the mark of a mixed value
//! (`MIXED`).

mod content;
mod placement;
mod states;
mod tone;
mod tween;

pub use content::Content;
pub(crate) use content::{ContentColors, ContentMetrics};
pub use placement::{PanelAlign, Placed, Placement, Side};
pub use states::{ControlState, States};
pub use tone::{Hue, HueColors, Shades, Tone, ToneColors, Variant};
pub(crate) use tone::{HueLadders, shade};
pub(crate) use tween::Tween;

/// What a field shows in place of a value the things it stands for disagree on: a dash, the
/// same in every language.
pub(crate) const MIXED: &str = "\u{2013}";
