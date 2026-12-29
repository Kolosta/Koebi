//! Ports of nodes.

use super::*;
use crate::semantic;
use koebi_design::define::*;

koebi_design::tokens! {
    group NODE_PORT: Component, start = NODE_BOX::END;

    /// Node port: background color.
    NODE_PORT_BACKGROUND_COLOR_DEFAULT = "node-port.background.color.default": Color ->
        semantic::BORDER_COLOR_STRONG_DEFAULT;
    /// Node port: background color, hovered.
    NODE_PORT_BACKGROUND_COLOR_HOVER = "node-port.background.color.hover": Color ->
        semantic::BACKGROUND_ACCENT_DEFAULT;
    /// Node port: background color connected.
    NODE_PORT_BACKGROUND_COLOR_CONNECTED = "node-port.background.color.connected": Color ->
        semantic::BACKGROUND_POSITIVE_DEFAULT;
    /// Node port: background color incompatible.
    NODE_PORT_BACKGROUND_COLOR_INCOMPATIBLE = "node-port.background.color.incompatible": Color ->
        semantic::BACKGROUND_NEGATIVE_DEFAULT;
    /// Node port: border color.
    NODE_PORT_BORDER_COLOR_DEFAULT = "node-port.border.color.default": Color ->
        semantic::BORDER_COLOR_DEFAULT;
    /// Node port: border width.
    NODE_PORT_BORDER_WIDTH_DEFAULT = "node-port.border.width.default": Dimension ->
        semantic::BORDER_WIDTH_THIN;
    /// Node port: size.
    NODE_PORT_SIZE_DEFAULT = "node-port.size.default": Dimension = px(8.0), range(2.0, 32.0);
    /// Node port: space between the links' ends on a socket that takes several, in order.
    NODE_PORT_GAP_MULTI = "node-port.gap.multi": Dimension = px(4.0), range(0.0, 16.0);
    /// Node port: the color of sockets of switches.
    NODE_PORT_TYPE_COLOR_BOOL = "node-port.type.color.bool": Color ->
        semantic::BACKGROUND_PINK_VISUAL_DEFAULT;
    /// Node port: the color of sockets of whole numbers.
    NODE_PORT_TYPE_COLOR_INT = "node-port.type.color.int": Color ->
        semantic::BACKGROUND_SEAFOAM_VISUAL_DEFAULT;
    /// Node port: the color of sockets of numbers.
    NODE_PORT_TYPE_COLOR_FLOAT = "node-port.type.color.float": Color ->
        semantic::BACKGROUND_GRAY_VISUAL_DEFAULT;
    /// Node port: the color of sockets of vectors.
    NODE_PORT_TYPE_COLOR_VECTOR = "node-port.type.color.vector": Color ->
        semantic::BACKGROUND_INDIGO_VISUAL_DEFAULT;
    /// Node port: the color of sockets of colors.
    NODE_PORT_TYPE_COLOR_COLOR = "node-port.type.color.color": Color ->
        semantic::BACKGROUND_YELLOW_VISUAL_DEFAULT;
    /// Node port: the color of sockets of transforms.
    NODE_PORT_TYPE_COLOR_TRANSFORM = "node-port.type.color.transform": Color ->
        semantic::BACKGROUND_PURPLE_VISUAL_DEFAULT;
    /// Node port: the color of sockets of geometry.
    NODE_PORT_TYPE_COLOR_GEOMETRY = "node-port.type.color.geometry": Color ->
        semantic::BACKGROUND_TURQUOISE_VISUAL_DEFAULT;
    /// Node port: the color of sockets of paints.
    NODE_PORT_TYPE_COLOR_PAINT = "node-port.type.color.paint": Color ->
        semantic::BACKGROUND_ORANGE_VISUAL_DEFAULT;
    /// Node port: the color of sockets of layers.
    NODE_PORT_TYPE_COLOR_LAYER = "node-port.type.color.layer": Color ->
        semantic::BACKGROUND_BLUE_VISUAL_DEFAULT;
    /// Node port: the color of sockets of coverage.
    NODE_PORT_TYPE_COLOR_COVERAGE = "node-port.type.color.coverage": Color ->
        semantic::BACKGROUND_SILVER_VISUAL_DEFAULT;
    /// Node port: the color of sockets of text.
    NODE_PORT_TYPE_COLOR_TEXT = "node-port.type.color.text": Color ->
        semantic::BACKGROUND_CYAN_VISUAL_DEFAULT;
    /// Node port: the color of sockets of choices.
    NODE_PORT_TYPE_COLOR_ENUM = "node-port.type.color.enum": Color ->
        semantic::BACKGROUND_CELERY_VISUAL_DEFAULT;
    /// Node port: the color of sockets of values of a type this version does not know.
    NODE_PORT_TYPE_COLOR_ANY = "node-port.type.color.any": Color ->
        semantic::BACKGROUND_BROWN_VISUAL_DEFAULT;
    /// Node port: the color of sockets of objects (ADR 0042).
    NODE_PORT_TYPE_COLOR_OBJECT = "node-port.type.color.object": Color ->
        semantic::BACKGROUND_MAGENTA_VISUAL_DEFAULT;
}
