//! The Properties editor.

use super::*;
use crate::semantic;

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
}
