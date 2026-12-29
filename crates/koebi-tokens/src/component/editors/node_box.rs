//! Nodes of a node graph.

use super::*;
use crate::semantic;
use koebi_design::define::*;

koebi_design::tokens! {
    group NODE_BOX: Component, start = NODE_GRAPH::END;

    /// Node box: header background color.
    NODE_BOX_HEADER_BACKGROUND_COLOR_DEFAULT = "node-box.header.background.color.default": Color ->
        semantic::BACKGROUND_SURFACE_RAISED;
    /// Node box: header background color input.
    NODE_BOX_HEADER_BACKGROUND_COLOR_INPUT = "node-box.header.background.color.input": Color ->
        semantic::ACCENT_COLOR_VISUAL_INFO;
    /// Node box: header background color merge.
    NODE_BOX_HEADER_BACKGROUND_COLOR_MERGE = "node-box.header.background.color.merge": Color ->
        semantic::ACCENT_COLOR_VISUAL_NOTICE;
    /// Node box: header background color output.
    NODE_BOX_HEADER_BACKGROUND_COLOR_OUTPUT = "node-box.header.background.color.output": Color ->
        semantic::ACCENT_COLOR_VISUAL_NEUTRAL;
    /// Node box: header background color blend.
    NODE_BOX_HEADER_BACKGROUND_COLOR_BLEND = "node-box.header.background.color.blend": Color ->
        semantic::ACCENT_COLOR_VISUAL_BRAND;
    /// Node box: header background color clip mask.
    NODE_BOX_HEADER_BACKGROUND_COLOR_CLIP_MASK =
        "node-box.header.background.color.clip-mask": Color ->
        semantic::ACCENT_COLOR_VISUAL_POSITIVE;
    /// Node box: body background color.
    NODE_BOX_BODY_BACKGROUND_COLOR_DEFAULT = "node-box.body.background.color.default": Color ->
        semantic::BACKGROUND_BASE_DEFAULT;
    /// Node box: border color.
    NODE_BOX_BORDER_COLOR_DEFAULT = "node-box.border.color.default": Color ->
        semantic::BORDER_COLOR_DEFAULT;
    /// Node box: border color, selected.
    NODE_BOX_BORDER_COLOR_SELECTED = "node-box.border.color.selected": Color ->
        semantic::BACKGROUND_ACCENT_DEFAULT;
    /// Node box: border color of the active node, lighter than the others selected.
    NODE_BOX_BORDER_COLOR_ACTIVE = "node-box.border.color.active": Color ->
        semantic::BORDER_COLOR_ACCENT_DEFAULT;
    /// Node box: text color.
    NODE_BOX_TEXT_COLOR_DEFAULT = "node-box.text.color.default": Color ->
        semantic::TEXT_COLOR_PRIMARY_DEFAULT;
    /// Node box: header background color of a muted node, in place of its family's tint.
    NODE_BOX_HEADER_BACKGROUND_COLOR_MUTED = "node-box.header.background.color.muted": Color ->
        semantic::BACKGROUND_APP_DISABLED;
    /// Node box: text color of a muted node, its title and its labels.
    NODE_BOX_TEXT_COLOR_MUTED = "node-box.text.color.muted": Color ->
        semantic::TEXT_COLOR_DISABLED_DEFAULT;
    /// Node box: corner radius.
    NODE_BOX_CORNER_RADIUS_DEFAULT = "node-box.corner-radius.default": Dimension ->
        semantic::RADIUS_CONTROL;
    /// Node box: horizontal padding.
    NODE_BOX_PADDING_HORIZONTAL_DEFAULT = "node-box.padding.horizontal.default": Dimension =
        px(8.0), range(0.0, 32.0);
    /// Node box: vertical padding.
    NODE_BOX_PADDING_VERTICAL_DEFAULT = "node-box.padding.vertical.default": Dimension = px(6.0), range(0.0, 32.0);
    /// Node box: header height.
    NODE_BOX_HEADER_SIZE_HEIGHT = "node-box.header.size.height": Dimension ->
        semantic::SIZE_CONTROL_HEIGHT;
    /// Node box: how much of its family's color tints the header, from 0 (none) to 1.
    NODE_BOX_HEADER_TINT = "node-box.header.tint": Number = 0.35, range(0.0, 1.0);
    /// Node box: height of a row of sockets.
    NODE_BOX_ROW_SIZE_HEIGHT = "node-box.row.size.height": Dimension ->
        semantic::SIZE_CONTROL_HEIGHT;
    /// Node box: space between its rows, as between a panel's.
    NODE_BOX_ROW_GAP = "node-box.row.gap": Dimension ->
        crate::component::PROPERTY_GROUP_ROW_GAP_DEFAULT;
    /// Node box: space between a label and the field beside it, as in a panel.
    NODE_BOX_LABEL_GAP = "node-box.label.gap": Dimension ->
        crate::component::PROPERTY_GROUP_COLUMN_GAP_DEFAULT;
    /// Node box: the narrowest a field beside its label is (a color, a choice).
    NODE_BOX_FIELD_SIZE_WIDTH_MIN = "node-box.field.size.width.min": Dimension ->
        crate::component::NUMBER_FIELD_MIN_WIDTH_DEFAULT;
    /// Node box: the narrowest an object field's dropdown is, room for the object's icon and a
    /// short name; its buttons come after it (ADR 0042).
    NODE_BOX_OBJECT_FIELD_SIZE_WIDTH_MIN = "node-box.object-field.size.width.min": Dimension =
        px(96.0), range(32.0, 400.0);
    /// Node box: the narrowest a node is, whatever its labels.
    NODE_BOX_SIZE_WIDTH_MIN = "node-box.size.width.min": Dimension = px(140.0), range(40.0, 600.0);
    /// Node box: border width.
    NODE_BOX_BORDER_WIDTH_DEFAULT = "node-box.border.width.default": Dimension ->
        semantic::BORDER_WIDTH_THIN;
    /// Node box: border width of a selected node.
    NODE_BOX_BORDER_WIDTH_SELECTED = "node-box.border.width.selected": Dimension ->
        semantic::BORDER_WIDTH_MEDIUM;
    /// Node box: side of the square a node shows what a socket gives in, a picture or a
    /// value: a Preview node's, and a live preview's (ADR 0037).
    NODE_BOX_PREVIEW_SIZE = "node-box.preview.size": Dimension = px(120.0), range(32.0, 400.0);
    /// Node box: corner radius of that square, as a list row's preview.
    NODE_BOX_PREVIEW_CORNER_RADIUS_DEFAULT = "node-box.preview.corner-radius.default":
        Dimension -> LIST_ROW_PREVIEW_CORNER_RADIUS_DEFAULT;
    /// Node box: between the sides of a value that square shows and its text, as in a number
    /// field.
    NODE_BOX_PREVIEW_PADDING_HORIZONTAL_DEFAULT = "node-box.preview.padding.horizontal.default":
        Dimension -> crate::component::NUMBER_FIELD_PADDING_HORIZONTAL_DEFAULT;
    /// Node box: behind a value that square shows.
    NODE_BOX_PREVIEW_BACKGROUND_COLOR_DEFAULT = "node-box.preview.background.color.default":
        Color -> semantic::BACKGROUND_SUNKEN_DEFAULT;
    /// Node box: light squares of the checkerboard behind a picture, where it is transparent,
    /// as behind a list row's preview.
    NODE_BOX_PREVIEW_CHECKER_COLOR_LIGHT = "node-box.preview.checker.color.light": Color ->
        LIST_ROW_PREVIEW_CHECKER_COLOR_LIGHT;
    /// Node box: dark squares of that checkerboard.
    NODE_BOX_PREVIEW_CHECKER_COLOR_DARK = "node-box.preview.checker.color.dark": Color ->
        LIST_ROW_PREVIEW_CHECKER_COLOR_DARK;
    /// Node box: size of that checkerboard's squares.
    NODE_BOX_PREVIEW_CHECKER_SIZE_DEFAULT = "node-box.preview.checker.size.default":
        Dimension -> LIST_ROW_PREVIEW_CHECKER_SIZE_DEFAULT;
    /// Node box: what a picture fills a geometry with, and an outline a mask covers: they
    /// have no paint of their own.
    NODE_BOX_PREVIEW_FILL_COLOR_DEFAULT = "node-box.preview.fill.color.default": Color ->
        semantic::BACKGROUND_ACCENT_DEFAULT;
    /// Node box: the tint of the header of the document output.
    NODE_BOX_FAMILY_COLOR_DOCUMENT = "node-box.family.color.document": Color ->
        semantic::BACKGROUND_RED_VISUAL_DEFAULT;
    /// Node box: the tint of the header of pages.
    NODE_BOX_FAMILY_COLOR_PAGE = "node-box.family.color.page": Color ->
        semantic::BACKGROUND_CINNAMON_VISUAL_DEFAULT;
    /// Node box: the tint of the header of objects.
    NODE_BOX_FAMILY_COLOR_OBJECT = "node-box.family.color.object": Color ->
        semantic::BACKGROUND_ORANGE_VISUAL_DEFAULT;
    /// Node box: the tint of the header of geometry.
    NODE_BOX_FAMILY_COLOR_GEOMETRY = "node-box.family.color.geometry": Color ->
        semantic::BACKGROUND_TURQUOISE_VISUAL_DEFAULT;
    /// Node box: the tint of the header of instancing.
    NODE_BOX_FAMILY_COLOR_INSTANCING = "node-box.family.color.instancing": Color ->
        semantic::BACKGROUND_SEAFOAM_VISUAL_DEFAULT;
    /// Node box: the tint of the header of paints.
    NODE_BOX_FAMILY_COLOR_PAINT = "node-box.family.color.paint": Color ->
        semantic::BACKGROUND_MAGENTA_VISUAL_DEFAULT;
    /// Node box: the tint of the header of composition.
    NODE_BOX_FAMILY_COLOR_COMPOSITION = "node-box.family.color.composition": Color ->
        semantic::BACKGROUND_BLUE_VISUAL_DEFAULT;
    /// Node box: the tint of the header of values.
    NODE_BOX_FAMILY_COLOR_VALUE = "node-box.family.color.value": Color ->
        semantic::BACKGROUND_GRAY_VISUAL_DEFAULT;
    /// Node box: the tint of the header of math.
    NODE_BOX_FAMILY_COLOR_MATH = "node-box.family.color.math": Color ->
        semantic::BACKGROUND_INDIGO_VISUAL_DEFAULT;
    /// Node box: the tint of the header of conversions.
    NODE_BOX_FAMILY_COLOR_CONVERSION = "node-box.family.color.conversion": Color ->
        semantic::BACKGROUND_YELLOW_VISUAL_DEFAULT;
    /// Node box: the tint of the header of logic.
    NODE_BOX_FAMILY_COLOR_LOGIC = "node-box.family.color.logic": Color ->
        semantic::BACKGROUND_CELERY_VISUAL_DEFAULT;
    /// Node box: the tint of the header of inspection.
    NODE_BOX_FAMILY_COLOR_INSPECTION = "node-box.family.color.inspection": Color ->
        semantic::BACKGROUND_PURPLE_VISUAL_DEFAULT;
    /// Node box: the tint of the header of node groups.
    NODE_BOX_FAMILY_COLOR_GROUP = "node-box.family.color.group": Color ->
        semantic::BACKGROUND_GREEN_VISUAL_DEFAULT;
}
