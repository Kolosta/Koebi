//! The outliner.

use super::*;
use crate::semantic;
use koebi_design::define::*;

koebi_design::tokens! {
    group OUTLINER: Component, start = LINE_MARK::END;

    /// Outliner: row background, hovered.
    OUTLINER_ROW_BACKGROUND_HOVER = "outliner.row.background.hover": Color ->
        semantic::ACCENT_COLOR_HOVER_DEFAULT;
    /// Outliner: row background, selected.
    OUTLINER_ROW_BACKGROUND_SELECTED = "outliner.row.background.selected": Color ->
        semantic::ACCENT_COLOR_SELECTED_DEFAULT;
    /// Outliner: row background, selected and hovered.
    OUTLINER_ROW_BACKGROUND_SELECTED_HOVER = "outliner.row.background.selected-hover": Color ->
        semantic::ACCENT_COLOR_HOVER_SELECTED_DEFAULT;
    /// Outliner: row background, active.
    OUTLINER_ROW_BACKGROUND_ACTIVE = "outliner.row.background.active": Color ->
        semantic::ACCENT_COLOR_ACTIVE_DEFAULT;
    /// Outliner: row background, active and hovered.
    OUTLINER_ROW_BACKGROUND_ACTIVE_HOVER = "outliner.row.background.active-hover": Color ->
        semantic::ACCENT_COLOR_ACTIVE_DEFAULT;
    /// Outliner: row text color.
    OUTLINER_ROW_TEXT_DEFAULT = "outliner.row.text.default": Color ->
        semantic::TEXT_COLOR_PRIMARY_DEFAULT;
    /// Outliner: tree line inset.
    OUTLINER_TREE_LINE_INSET_DEFAULT = "outliner.tree-line.inset.default": Dimension =
        px(4.0), range(0.0, 16.0);
    /// Outliner: color of the lines joining a row to its children.
    OUTLINER_TREE_LINE_COLOR_DEFAULT = "outliner.tree-line.color.default": Color ->
        semantic::BORDER_COLOR_TREE_LINE_DEFAULT;
    /// Outliner: width of those lines, a value of their own: they show the structure of a tree,
    /// and stay in a theme that turns the borders of controls off.
    OUTLINER_TREE_LINE_WIDTH_DEFAULT = "outliner.tree-line.width.default": Dimension =
        px(1.0), range(0.0, 8.0);
    /// Outliner: color of the dotted lines.
    OUTLINER_TREE_LINE_COLOR_DOTTED = "outliner.tree-line.color.dotted": Color ->
        semantic::TEXT_COLOR_SECONDARY_DEFAULT;
    /// Outliner: length of the dashes of the dotted lines.
    OUTLINER_TREE_LINE_DASH_DEFAULT = "outliner.tree-line.dash.default": Dimension =
        px(2.0), range(1.0, 16.0);
    /// Outliner: length of the gaps of the dotted lines.
    OUTLINER_TREE_LINE_GAP_DEFAULT = "outliner.tree-line.gap.default": Dimension =
        px(2.0), range(1.0, 16.0);
    /// Outliner: background of a row a search found, at rest. Its states go a step at a time
    /// from the background, low enough that its text keeps the high-contrast theme's 7:1 on
    /// every one, the selection two steps from rest so that it shows.
    OUTLINER_ROW_SEARCH_BACKGROUND_VISUAL = "outliner.row.search.background.visual": Color ->
        semantic::POSITIVE_COLOR_200;
    /// Outliner: row search background, hovered.
    OUTLINER_ROW_SEARCH_BACKGROUND_HOVER = "outliner.row.search.background.hover": Color ->
        semantic::POSITIVE_COLOR_300;
    /// Outliner: row search background, selected.
    OUTLINER_ROW_SEARCH_BACKGROUND_SELECTED = "outliner.row.search.background.selected": Color ->
        semantic::POSITIVE_COLOR_400;
    /// Outliner: row search background, selected and hovered.
    OUTLINER_ROW_SEARCH_BACKGROUND_SELECTED_HOVER =
        "outliner.row.search.background.selected-hover": Color -> semantic::POSITIVE_COLOR_500;
    /// Outliner: row search background, active: the positive role's pressed fill, which its
    /// content reads on (`outliner.row.search.text.active`).
    OUTLINER_ROW_SEARCH_BACKGROUND_ACTIVE = "outliner.row.search.background.active": Color ->
        semantic::BACKGROUND_POSITIVE_PRESSED;
    /// Outliner: row search background, active and hovered.
    OUTLINER_ROW_SEARCH_BACKGROUND_ACTIVE_HOVER =
        "outliner.row.search.background.active-hover": Color ->
        semantic::BACKGROUND_POSITIVE_PRESSED;
    /// Outliner: row search text color.
    OUTLINER_ROW_SEARCH_TEXT_DEFAULT = "outliner.row.search.text.default": Color ->
        semantic::ACCENT_COLOR_TEXT_POSITIVE;
    /// Outliner: text color of the active row a search found, on its fill.
    OUTLINER_ROW_SEARCH_TEXT_ACTIVE = "outliner.row.search.text.active": Color ->
        semantic::TEXT_COLOR_ON_POSITIVE_DEFAULT;
    /// Outliner: a row's toggle (eye, selectable) that is on.
    OUTLINER_TOGGLE_COLOR_DEFAULT = "outliner.toggle.color.default": Color ->
        semantic::TEXT_COLOR_SECONDARY_DEFAULT;
    /// Outliner: a row's toggle under the pointer.
    OUTLINER_TOGGLE_COLOR_HOVER = "outliner.toggle.color.hover": Color ->
        semantic::TEXT_COLOR_PRIMARY_DEFAULT;
    /// Outliner: a row's toggle that is off: what it shows is hidden, or cannot be selected.
    OUTLINER_TOGGLE_COLOR_OFF = "outliner.toggle.color.off": Color ->
        semantic::TEXT_COLOR_DISABLED_DEFAULT;
    /// Outliner: color of a collection tagged red, its icon and the line along its rows.
    OUTLINER_COLLECTION_RED = "outliner.collection.red": Color -> semantic::TEXT_COLOR_RED_DEFAULT;
    /// Outliner: color of a collection tagged orange.
    OUTLINER_COLLECTION_ORANGE = "outliner.collection.orange": Color ->
        semantic::TEXT_COLOR_ORANGE_DEFAULT;
    /// Outliner: color of a collection tagged yellow.
    OUTLINER_COLLECTION_YELLOW = "outliner.collection.yellow": Color ->
        semantic::TEXT_COLOR_YELLOW_DEFAULT;
    /// Outliner: color of a collection tagged green.
    OUTLINER_COLLECTION_GREEN = "outliner.collection.green": Color ->
        semantic::TEXT_COLOR_GREEN_DEFAULT;
    /// Outliner: color of a collection tagged blue.
    OUTLINER_COLLECTION_BLUE = "outliner.collection.blue": Color ->
        semantic::TEXT_COLOR_BLUE_DEFAULT;
    /// Outliner: color of a collection tagged violet.
    OUTLINER_COLLECTION_VIOLET = "outliner.collection.violet": Color ->
        semantic::TEXT_COLOR_PURPLE_DEFAULT;
    /// Outliner: color of a collection tagged pink.
    OUTLINER_COLLECTION_PINK = "outliner.collection.pink": Color ->
        semantic::TEXT_COLOR_MAGENTA_DEFAULT;
    /// Outliner: color of a collection tagged brown.
    OUTLINER_COLLECTION_BROWN = "outliner.collection.brown": Color ->
        semantic::TEXT_COLOR_BROWN_DEFAULT;
    /// Outliner: height of a row in Layers mode, about 2.4 list rows: room for the preview of
    /// what it stands for.
    OUTLINER_LAYERS_ROW_HEIGHT_DEFAULT = "outliner.layers.row-height.default": Dimension =
        px(48.0), range(20.0, 128.0);
    /// Outliner: widest the search field of the top bar grows, filling the bar up to it.
    OUTLINER_SEARCH_WIDTH_MAX = "outliner.search.width.max": Dimension =
        px(240.0), range(80.0, 1200.0);
    /// Outliner: what covers a viewport under the pointer while the Outliner waits for the one
    /// to sync with.
    OUTLINER_SYNC_HIGHLIGHT = "outliner.sync.highlight": Color -> ZONE_OVERLAY_JOIN_KEEP;
    /// Outliner: the outline of that viewport.
    OUTLINER_SYNC_FRAME = "outliner.sync.frame": Color -> ZONE_OVERLAY_JOIN_FRAME;
    /// Outliner: width of that outline.
    OUTLINER_SYNC_FRAME_WIDTH = "outliner.sync.frame-width": Dimension ->
        ZONE_OVERLAY_JOIN_FRAME_WIDTH;
    /// Outliner: radius of that viewport's bottom corners, those of its area.
    OUTLINER_SYNC_RADIUS = "outliner.sync.radius": Dimension -> EDITOR_CORNER_RADIUS_DEFAULT;
}
