//! The colors and metrics of lists, from their tokens.

use core::time::Duration;

use koebi_core::Color;
use koebi_design::Resolve;
use koebi_design::value::Curve;
use koebi_tokens::{component, semantic};

/// Colors and metrics of [`Ui::list`](crate::Ui::list), from the `component.list-row.*`,
/// `component.outliner.*` and `component.table.row.*` tokens.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ListStyle {
    /// Height of a row.
    pub row_height: f32,
    /// Indentation of each level, and width of the fold arrow's slot.
    pub indent: f32,
    /// Space between the rows' sides and their content.
    pub padding: f32,
    /// Space between the parts of a row.
    pub gap: f32,
    /// Backgrounds of even and odd rows.
    pub zebra: [Color; 2],
    /// Background of the row under the pointer.
    pub hover: Color,
    /// Background of selected rows.
    pub selected: Color,
    /// Background of a selected row under the pointer.
    pub selected_hover: Color,
    /// Background of the active row.
    pub active: Color,
    /// Background of the active row under the pointer.
    pub active_hover: Color,
    /// Color of labels and icons.
    pub label: Color,
    /// Side of the fold arrow.
    pub fold_size: f32,
    /// Color of the fold arrow.
    pub fold_color: Color,
    /// How long a fold takes to open.
    pub expand: Duration,
    /// How long a fold takes to close.
    pub collapse: Duration,
    /// Curve of a fold opening.
    pub expand_curve: Curve,
    /// Curve of a fold closing.
    pub collapse_curve: Curve,
    /// Side of a color mark.
    pub swatch_size: f32,
    /// Corner radius of a color mark.
    pub swatch_radius: f32,
    /// Space between a taller row's top and bottom and its preview.
    pub preview_inset: f32,
    /// Space between a preview's sides and its picture.
    pub preview_padding: f32,
    /// Corner radius of a preview.
    pub preview_radius: f32,
    /// Light squares of the checkerboard behind a preview.
    pub preview_checker_light: Color,
    /// Dark squares of that checkerboard.
    pub preview_checker_dark: Color,
    /// Side of that checkerboard's squares.
    pub preview_checker_size: f32,
    /// Color of the number of rows a folded row hides, and of a summary's numbers.
    pub count: Color,
    /// Background of a kind of a summary holding a selected row.
    pub summary_selected: Color,
    /// Space between that background and the kind's icon.
    pub summary_padding: f32,
    /// Corner radius of that background.
    pub summary_radius: f32,
    /// Color of the lines from parents along their children.
    pub line: Color,
    /// Width of those lines.
    pub line_width: f32,
    /// Space those lines leave below the parent and after the last child.
    pub line_inset: f32,
    /// Color of the dotted lines.
    pub line_dotted: Color,
    /// Length of the dashes of the dotted lines.
    pub line_dash: f32,
    /// Length of the gaps of the dotted lines.
    pub line_gap: f32,
    /// Space between a row's top and bottom and its highlight.
    pub highlight_margin_vertical: f32,
    /// Space between a row's sides and its highlight.
    pub highlight_margin_horizontal: f32,
    /// Corner radius of the highlight.
    pub highlight_radius: f32,
    /// The line where dragged rows would be inserted.
    pub drop_line: Color,
    /// Width of that line.
    pub drop_line_width: f32,
    /// Highlight of the row dragged rows would go into.
    pub drop_target: Color,
    /// Background of the dragged rows' label, near the pointer.
    pub drag_background: Color,
    /// Opacity of that label, and of the dragged rows' labels in the list.
    pub drag_opacity: f32,
    /// How far the pointer moves before a press drags rows.
    pub drag_threshold: f32,
    /// Longest time between the two clicks of a double click.
    pub double_click: Duration,
    /// Opacity of a dimmed row's content.
    pub dimmed_opacity: f32,
    /// Width of the line across a struck row's mark and label.
    pub strike_width: f32,
    /// Width of the column of dots.
    pub dot_slot: f32,
    /// Diameter of a dot.
    pub dot_size: f32,
    /// Color of a dot.
    pub dot: Color,
    /// The colors of a row a search found.
    pub found: FoundColors,
}

/// The colors of a row a search found ([`ListItem::found`](super::ListItem::found)), from the
/// `component.outliner.row.search.*` tokens: a background in every state, and its label's.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FoundColors {
    /// Background of the row, neither selected nor under the pointer.
    pub background: Color,
    /// Background of the row under the pointer.
    pub hover: Color,
    /// Background of the row selected.
    pub selected: Color,
    /// Background of the row selected and under the pointer.
    pub selected_hover: Color,
    /// Background of the row active.
    pub active: Color,
    /// Background of the row active and under the pointer.
    pub active_hover: Color,
    /// Color of its label.
    pub label: Color,
    /// Color of its label while it is active, on its stronger fill.
    pub active_label: Color,
}

impl FoundColors {
    /// Reads the colors from `tokens`.
    pub fn resolve(tokens: &impl Resolve) -> Self {
        Self {
            background: tokens.get(component::OUTLINER_ROW_SEARCH_BACKGROUND_VISUAL),
            hover: tokens.get(component::OUTLINER_ROW_SEARCH_BACKGROUND_HOVER),
            selected: tokens.get(component::OUTLINER_ROW_SEARCH_BACKGROUND_SELECTED),
            selected_hover: tokens.get(component::OUTLINER_ROW_SEARCH_BACKGROUND_SELECTED_HOVER),
            active: tokens.get(component::OUTLINER_ROW_SEARCH_BACKGROUND_ACTIVE),
            active_hover: tokens.get(component::OUTLINER_ROW_SEARCH_BACKGROUND_ACTIVE_HOVER),
            label: tokens.get(component::OUTLINER_ROW_SEARCH_TEXT_DEFAULT),
            active_label: tokens.get(component::OUTLINER_ROW_SEARCH_TEXT_ACTIVE),
        }
    }
}

impl ListStyle {
    /// Reads the style from `tokens`.
    pub fn resolve(tokens: &impl Resolve) -> Self {
        Self {
            row_height: tokens.get(component::LIST_ROW_HEIGHT_DEFAULT),
            indent: tokens.get(component::LIST_ROW_INDENT_DEFAULT),
            padding: tokens.get(component::LIST_ROW_PADDING_HORIZONTAL_DEFAULT),
            gap: tokens.get(component::LIST_ROW_GAP_DEFAULT),
            zebra: [
                tokens.get(component::TABLE_ROW_BACKGROUND_COLOR_DEFAULT),
                tokens.get(component::TABLE_ROW_BACKGROUND_COLOR_ALT),
            ],
            hover: tokens.get(component::OUTLINER_ROW_BACKGROUND_HOVER),
            selected: tokens.get(component::OUTLINER_ROW_BACKGROUND_SELECTED),
            selected_hover: tokens.get(component::OUTLINER_ROW_BACKGROUND_SELECTED_HOVER),
            active: tokens.get(component::OUTLINER_ROW_BACKGROUND_ACTIVE),
            active_hover: tokens.get(component::OUTLINER_ROW_BACKGROUND_ACTIVE_HOVER),
            label: tokens.get(component::OUTLINER_ROW_TEXT_DEFAULT),
            fold_size: tokens.get(component::LIST_ROW_FOLD_SIZE_DEFAULT),
            fold_color: tokens.get(component::LIST_ROW_FOLD_COLOR_DEFAULT),
            expand: tokens.get(component::LIST_ROW_EXPAND_DURATION),
            collapse: tokens.get(component::LIST_ROW_COLLAPSE_DURATION),
            expand_curve: tokens.get(component::LIST_ROW_EXPAND_CURVE),
            collapse_curve: tokens.get(component::LIST_ROW_COLLAPSE_CURVE),
            swatch_size: tokens.get(component::LIST_ROW_SWATCH_SIZE_DEFAULT),
            swatch_radius: tokens.get(component::LIST_ROW_SWATCH_CORNER_RADIUS_DEFAULT),
            preview_inset: tokens.get(component::LIST_ROW_PREVIEW_INSET_DEFAULT),
            preview_padding: tokens.get(component::LIST_ROW_PREVIEW_PADDING_DEFAULT),
            preview_radius: tokens.get(component::LIST_ROW_PREVIEW_CORNER_RADIUS_DEFAULT),
            preview_checker_light: tokens.get(component::LIST_ROW_PREVIEW_CHECKER_COLOR_LIGHT),
            preview_checker_dark: tokens.get(component::LIST_ROW_PREVIEW_CHECKER_COLOR_DARK),
            preview_checker_size: tokens.get(component::LIST_ROW_PREVIEW_CHECKER_SIZE_DEFAULT),
            count: tokens.get(component::LIST_ROW_COUNT_COLOR_DEFAULT),
            summary_selected: tokens.get(component::LIST_ROW_SUMMARY_SELECTED_BACKGROUND),
            summary_padding: tokens.get(component::LIST_ROW_SUMMARY_SELECTED_PADDING),
            summary_radius: tokens.get(component::LIST_ROW_SUMMARY_SELECTED_CORNER_RADIUS),
            line: tokens.get(component::OUTLINER_TREE_LINE_COLOR_DEFAULT),
            line_width: tokens.get(component::OUTLINER_TREE_LINE_WIDTH_DEFAULT),
            line_inset: tokens.get(component::OUTLINER_TREE_LINE_INSET_DEFAULT),
            line_dotted: tokens.get(component::OUTLINER_TREE_LINE_COLOR_DOTTED),
            line_dash: tokens.get(component::OUTLINER_TREE_LINE_DASH_DEFAULT),
            line_gap: tokens.get(component::OUTLINER_TREE_LINE_GAP_DEFAULT),
            highlight_margin_vertical: tokens.get(component::LIST_ROW_HIGHLIGHT_MARGIN_VERTICAL),
            highlight_margin_horizontal: tokens
                .get(component::LIST_ROW_HIGHLIGHT_MARGIN_HORIZONTAL),
            highlight_radius: tokens.get(component::LIST_ROW_HIGHLIGHT_CORNER_RADIUS),
            drop_line: tokens.get(component::LIST_ROW_DROP_LINE_COLOR_DEFAULT),
            drop_line_width: tokens.get(component::LIST_ROW_DROP_LINE_WIDTH_DEFAULT),
            drop_target: tokens.get(component::LIST_ROW_DROP_TARGET_BACKGROUND),
            drag_background: tokens.get(component::LIST_ROW_DRAG_BACKGROUND),
            drag_opacity: tokens.get(component::LIST_ROW_DRAG_OPACITY),
            drag_threshold: tokens.get(semantic::INPUT_DRAG_THRESHOLD),
            double_click: tokens.get(semantic::INPUT_DOUBLE_CLICK_TIME),
            dimmed_opacity: tokens.get(component::LIST_ROW_DIMMED_OPACITY),
            strike_width: tokens.get(component::LIST_ROW_STRIKE_WIDTH_DEFAULT),
            dot_slot: tokens.get(component::LIST_ROW_DOT_SLOT_DEFAULT),
            dot_size: tokens.get(component::LIST_ROW_DOT_SIZE_DEFAULT),
            dot: tokens.get(component::LIST_ROW_DOT_COLOR_DEFAULT),
            found: FoundColors::resolve(tokens),
        }
    }
}
