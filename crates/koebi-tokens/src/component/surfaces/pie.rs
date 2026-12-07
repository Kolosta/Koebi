//! Pie menus: items around the pointer, chosen by direction. Their items look like menu items.

use super::*;
use crate::semantic;
use koebi_design::define::*;

koebi_design::tokens! {
    group PIE: Component, start = ZOOM::END;

    /// Pie menu: distance from the center to where the items lie.
    PIE_RADIUS = "pie.radius": Dimension = px(100.0), range(40.0, 320.0);
    /// Pie menu: radius of the center, where the pointer chooses no direction.
    PIE_DEAD_ZONE = "pie.dead-zone": Dimension = px(14.0), range(4.0, 64.0);
    /// Pie menu: the ring about the center.
    PIE_RING_COLOR = "pie.ring.color": Color -> semantic::BACKGROUND_FLOATING_DEFAULT;
    /// Pie menu: width of the ring.
    PIE_RING_WIDTH = "pie.ring.width": Dimension = px(4.0), range(1.0, 16.0);
    /// Pie menu: the mark on the ring towards the pointer.
    PIE_INDICATOR_COLOR = "pie.indicator.color": Color -> semantic::BACKGROUND_ACCENT_DEFAULT;
}
