//! The Properties editor.

use super::*;
use crate::semantic;
use koebi_design::define::*;

koebi_design::tokens! {
    group PROPERTIES: Component, start = TIMELINE::END;

    /// Properties: the toggle at the end of a paint's row that is on: the paint paints.
    PROPERTIES_PAINT_TOGGLE_COLOR_DEFAULT = "properties.paint-toggle.color.default": Color ->
        semantic::TEXT_COLOR_SECONDARY_DEFAULT;
    /// Properties: a paint's toggle under the pointer.
    PROPERTIES_PAINT_TOGGLE_COLOR_HOVER = "properties.paint-toggle.color.hover": Color ->
        semantic::TEXT_COLOR_PRIMARY_DEFAULT;
    /// Properties: a paint's toggle that is off: the paint is muted.
    PROPERTIES_PAINT_TOGGLE_COLOR_OFF = "properties.paint-toggle.color.off": Color ->
        semantic::TEXT_COLOR_DISABLED_DEFAULT;
    /// Properties: height of a paint's row in the Paint tab's rails, about 1.6 list rows: room
    /// for the vignette of what it paints.
    PROPERTIES_PAINT_ROW_HEIGHT_DEFAULT = "properties.paint.row-height.default": Dimension =
        px(32.0), range(20.0, 96.0);
    /// Properties: gap between a rail of the Paint tab and the column of buttons beside it.
    PROPERTIES_PAINT_RAIL_GAP_DEFAULT = "properties.paint.rail.gap.default": Dimension =
        px(4.0), range(0.0, 24.0);
    /// Properties: gap between two buttons of the column beside a rail (add, remove).
    PROPERTIES_PAINT_BUTTONS_GAP_DEFAULT = "properties.paint.buttons.gap.default": Dimension =
        px(4.0), range(0.0, 24.0);
}
