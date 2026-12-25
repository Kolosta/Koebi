//! What the editors of paints share: the rail of a path object's paints ([`rail`]) and the
//! panel of the paint chosen in it ([`settings`]). The Properties editor's Paint tab shows the
//! active object's; the Fill and Stroke editors ([`super::fill_stroke`]) the lead's, editing the
//! paints at the same place across the selection with them; the Strokes & Fills editor
//! ([`super::strokes_fills`]) the lead's stack of every paint.

pub(crate) mod rail;
pub(crate) mod settings;
