//! Rows of lists and trees.

use super::*;
use crate::semantic;
use koebi_design::define::*;

koebi_design::tokens! {
    group LIST_ROW: Component, start = OUTLINER::END;

    /// List row: reorder duration.
    LIST_ROW_REORDER_DURATION = "list-row.reorder.duration": Duration ->
        semantic::ANIMATION_DURATION_ENTER;
    /// List row: drag background.
    LIST_ROW_DRAG_BACKGROUND = "list-row.drag.background": Color ->
        semantic::ACCENT_COLOR_HOVER_DEFAULT;
    /// List row: drag opacity.
    LIST_ROW_DRAG_OPACITY = "list-row.drag.opacity": Number = 0.55, range(0.0, 1.0);
    /// List row: drop slot background.
    LIST_ROW_DROP_SLOT_BACKGROUND = "list-row.drop-slot.background": Color ->
        semantic::BACKGROUND_NOTICE_DEFAULT;
    /// List row: height of a row, one interface unit; lists may ask for taller rows.
    LIST_ROW_HEIGHT_DEFAULT = "list-row.height.default": Dimension ->
        semantic::SIZE_CONTROL_HEIGHT;
    /// List row: indentation of each tree level, also the width of the fold arrow's slot.
    LIST_ROW_INDENT_DEFAULT = "list-row.indent.default": Dimension = px(16.0), range(0.0, 64.0);
    /// List row: space between the row's sides and its content.
    LIST_ROW_PADDING_HORIZONTAL_DEFAULT = "list-row.padding.horizontal.default": Dimension =
        px(4.0), range(0.0, 32.0);
    /// List row: space between the parts of a row (mark, label, count, end items).
    LIST_ROW_GAP_DEFAULT = "list-row.gap.default": Dimension = px(4.0), range(0.0, 32.0);
    /// List row: side of the fold arrow.
    LIST_ROW_FOLD_SIZE_DEFAULT = "list-row.fold.size.default": Dimension =
        px(12.5), range(4.0, 32.0);
    /// List row: color of the fold arrow.
    LIST_ROW_FOLD_COLOR_DEFAULT = "list-row.fold.color.default": Color ->
        semantic::TEXT_COLOR_SECONDARY_DEFAULT;
    /// List row: duration of a fold opening.
    LIST_ROW_EXPAND_DURATION = "list-row.expand.duration": Duration ->
        semantic::ANIMATION_DURATION_ENTER;
    /// List row: duration of a fold closing.
    LIST_ROW_COLLAPSE_DURATION = "list-row.collapse.duration": Duration ->
        semantic::ANIMATION_DURATION_EXIT;
    /// List row: curve of a fold opening; values past 0 and 1 hold at the ends.
    LIST_ROW_EXPAND_CURVE = "list-row.expand.curve": Curve -> semantic::ANIMATION_CURVE_EXPAND;
    /// List row: curve of a fold closing; values past 0 and 1 hold at the ends.
    LIST_ROW_COLLAPSE_CURVE = "list-row.collapse.curve": Curve ->
        semantic::ANIMATION_CURVE_COLLAPSE;
    /// List row: side of a color mark.
    LIST_ROW_SWATCH_SIZE_DEFAULT = "list-row.swatch.size.default": Dimension =
        px(12.0), range(4.0, 32.0);
    /// List row: corner radius of a color mark.
    LIST_ROW_SWATCH_CORNER_RADIUS_DEFAULT = "list-row.swatch.corner-radius.default": Dimension ->
        semantic::RADIUS_XS;
    /// List row: space between a taller row's top and bottom and the preview it shows of what
    /// it stands for.
    LIST_ROW_PREVIEW_INSET_DEFAULT = "list-row.preview.inset.default": Dimension =
        px(4.0), range(0.0, 32.0);
    /// List row: space between a preview's sides and its picture.
    LIST_ROW_PREVIEW_PADDING_DEFAULT = "list-row.preview.padding.default": Dimension =
        px(2.0), range(0.0, 16.0);
    /// List row: corner radius of a preview.
    LIST_ROW_PREVIEW_CORNER_RADIUS_DEFAULT = "list-row.preview.corner-radius.default":
        Dimension -> semantic::RADIUS_XS;
    /// List row: light squares of the checkerboard behind a preview, where its picture is
    /// transparent.
    LIST_ROW_PREVIEW_CHECKER_COLOR_LIGHT = "list-row.preview.checker.color.light": Color ->
        semantic::NEUTRAL_COLOR_500;
    /// List row: dark squares of that checkerboard.
    LIST_ROW_PREVIEW_CHECKER_COLOR_DARK = "list-row.preview.checker.color.dark": Color ->
        semantic::NEUTRAL_COLOR_350;
    /// List row: size of that checkerboard's squares.
    LIST_ROW_PREVIEW_CHECKER_SIZE_DEFAULT = "list-row.preview.checker.size.default": Dimension =
        px(5.0), range(1.0, 32.0);
    /// List row: color of the number of items a folded row hides.
    LIST_ROW_COUNT_COLOR_DEFAULT = "list-row.count.color.default": Color ->
        semantic::TEXT_COLOR_SECONDARY_DEFAULT;
    /// List row: background of a kind of a folded row's summary that holds a selected row,
    /// as selected rows are.
    LIST_ROW_SUMMARY_SELECTED_BACKGROUND = "list-row.summary.selected.background": Color ->
        semantic::ACCENT_COLOR_SELECTED_DEFAULT;
    /// List row: space between that background and the kind's icon.
    LIST_ROW_SUMMARY_SELECTED_PADDING = "list-row.summary.selected.padding": Dimension =
        px(1.5), range(0.0, 8.0);
    /// List row: corner radius of that background.
    LIST_ROW_SUMMARY_SELECTED_CORNER_RADIUS = "list-row.summary.selected.corner-radius":
        Dimension -> semantic::RADIUS_XS;
    /// List row: space between the row's top and bottom and its highlight (hovered, selected or
    /// active). The whole row stays under the pointer's reach.
    LIST_ROW_HIGHLIGHT_MARGIN_VERTICAL = "list-row.highlight.margin.vertical": Dimension =
        px(1.0), range(0.0, 8.0);
    /// List row: space between the row's sides and its highlight.
    LIST_ROW_HIGHLIGHT_MARGIN_HORIZONTAL = "list-row.highlight.margin.horizontal": Dimension =
        px(2.0), range(0.0, 16.0);
    /// List row: corner radius of the highlight.
    LIST_ROW_HIGHLIGHT_CORNER_RADIUS = "list-row.highlight.corner-radius": Dimension ->
        semantic::RADIUS_XS;
    /// List row: color of the line where dragged rows would be inserted.
    LIST_ROW_DROP_LINE_COLOR_DEFAULT = "list-row.drop-line.color.default": Color ->
        semantic::BACKGROUND_ACCENT_DEFAULT;
    /// List row: width of that line.
    LIST_ROW_DROP_LINE_WIDTH_DEFAULT = "list-row.drop-line.width.default": Dimension =
        px(2.0), range(1.0, 6.0);
    /// List row: highlight of the row dragged rows would go into, a step above a hovered row's.
    LIST_ROW_DROP_TARGET_BACKGROUND = "list-row.drop-target.background": Color ->
        semantic::BACKGROUND_NEUTRAL_HOVER;
    /// List row: opacity of a dimmed row's content (an object hidden, or inside what is).
    LIST_ROW_DIMMED_OPACITY = "list-row.dimmed.opacity": Number -> semantic::OPACITY_DISABLED;
    /// List row: width of the column of dots before the rows, in lists that mark rows by one.
    LIST_ROW_DOT_SLOT_DEFAULT = "list-row.dot.slot.default": Dimension =
        px(10.0), range(4.0, 32.0);
    /// List row: diameter of a row's dot.
    LIST_ROW_DOT_SIZE_DEFAULT = "list-row.dot.size.default": Dimension =
        px(5.0), range(2.0, 16.0);
    /// List row: color of a row's dot: the active object's, as its contour in the viewports.
    LIST_ROW_DOT_COLOR_DEFAULT = "list-row.dot.color.default": Color ->
        VIEWPORT_SELECTION_ACTIVE;
    /// List row: width of the line across a struck row's mark and label, what is switched off
    /// (a muted paint), in its label's color.
    LIST_ROW_STRIKE_WIDTH_DEFAULT = "list-row.strike.width.default": Dimension =
        px(1.0), range(1.0, 4.0);
}
