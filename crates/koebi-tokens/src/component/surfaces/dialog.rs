//! Dialogs: a question the application asks before going on (saving changes before closing),
//! over a scrim that dims the window behind it and takes every press.

use super::*;
use crate::semantic;
use koebi_design::define::*;

koebi_design::tokens! {
    group DIALOG: Component, start = TOOLTIP::END;

    /// Dialog: the scrim over the window behind it.
    DIALOG_SCRIM_COLOR_DEFAULT = "dialog.scrim.color.default": Color = hex("#00000066");
    /// Dialog: background color, a floating surface.
    DIALOG_BACKGROUND_COLOR_DEFAULT = "dialog.background.color.default": Color ->
        semantic::BACKGROUND_FLOATING_DEFAULT;
    /// Dialog: border color.
    DIALOG_BORDER_COLOR_DEFAULT = "dialog.border.color.default": Color ->
        semantic::BORDER_COLOR_SUBTLE_DEFAULT;
    /// Dialog: border width.
    DIALOG_BORDER_WIDTH_DEFAULT = "dialog.border.width.default": Dimension ->
        semantic::BORDER_WIDTH_FLOATING;
    /// Dialog: corner radius.
    DIALOG_CORNER_RADIUS_DEFAULT = "dialog.corner-radius.default": Dimension ->
        semantic::RADIUS_CONTROL;
    /// Dialog: space between its edges and its content.
    DIALOG_PADDING_DEFAULT = "dialog.padding.default": Dimension = px(16.0), range(4.0, 64.0);
    /// Dialog: space between its title, its message and its buttons, and between buttons.
    DIALOG_GAP_DEFAULT = "dialog.gap.default": Dimension = px(12.0), range(2.0, 48.0);
    /// Dialog: its width, at most the window's less its margins.
    DIALOG_WIDTH_DEFAULT = "dialog.width.default": Dimension = px(440.0), range(200.0, 1200.0);
    /// Dialog: title color.
    DIALOG_TITLE_COLOR_DEFAULT = "dialog.title.color.default": Color ->
        semantic::TEXT_COLOR_PRIMARY_DEFAULT;
    /// Dialog: message color.
    DIALOG_MESSAGE_COLOR_DEFAULT = "dialog.message.color.default": Color ->
        semantic::TEXT_COLOR_SECONDARY_DEFAULT;
}
