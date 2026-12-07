//! Icons: the size and stroke of line icons, how vector icons recolor their zones, and the
//! glyphs that stand for the pointer during a wrapped drag.

use super::*;
use crate::semantic;
use koebi_design::define::*;

koebi_design::tokens! {
    group ICON: Component, start = ICON_BUTTON::END;

    /// Icon: space between an icon and the edges of the interface unit it sits in, on each side:
    /// icons are the unit (`semantic.size.control-height`) less twice this.
    ICON_SIZE_MARGIN = "icon.size.margin": Dimension = px(1.0), range(0.0, 8.0);
    /// Icon: opacity of the secondary zones of a vector icon drawn in one color, which its
    /// primary zones take whole.
    ICON_ZONE_SECONDARY_OPACITY = "icon.zone.secondary.opacity": Number ->
        semantic::OPACITY_MODERATE;
    /// Icon: opacity of the tertiary zones of a vector icon drawn in one color.
    ICON_ZONE_TERTIARY_OPACITY = "icon.zone.tertiary.opacity": Number -> semantic::OPACITY_REDUCED;
    /// Icon: color of the accent zones of a vector icon drawn in one color.
    ICON_ZONE_ACCENT_COLOR = "icon.zone.accent.color": Color -> semantic::ICON_COLOR_ACCENT_DEFAULT;
    /// Icon: side of the glyph that stands for the pointer during a wrapped drag (a pan, a
    /// transform): move, rotate or scale.
    ICON_CURSOR_SIZE = "icon.cursor.size": Dimension = px(28.0), range(12.0, 64.0);
    /// Icon: color of the pointer's glyph during a wrapped drag.
    ICON_CURSOR_COLOR = "icon.cursor.color": Color -> semantic::STATIC_TEXT_COLOR_WHITE;
    /// Icon: outline of the pointer's glyph, which keeps it visible on light canvases.
    ICON_CURSOR_OUTLINE = "icon.cursor.outline": Color = hex("#000000C0");
}
