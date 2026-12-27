//! The splash screen: a floating panel over the window at launch, with the application's band
//! (logo, name, version), its sections and their rows (presets, recent documents), and its links.

use super::*;
use crate::semantic;
use koebi_design::define::*;

koebi_design::tokens! {
    group SPLASH: Component, start = PREFERENCES_TITLE_BAR::END;

    /// Splash: background color, a floating surface.
    SPLASH_BACKGROUND_COLOR_DEFAULT = "splash.background.color.default": Color ->
        semantic::BACKGROUND_FLOATING_DEFAULT;
    /// Splash: the band at its top, behind the logo, the name and the version.
    SPLASH_BAND_COLOR_DEFAULT = "splash.band.color.default": Color ->
        semantic::BACKGROUND_ACCENT_SUBTLE_DEFAULT;
    /// Splash: the band's height.
    SPLASH_BAND_HEIGHT_DEFAULT = "splash.band.height.default": Dimension = px(72.0),
        range(40.0, 240.0);
    /// Splash: the logo's side, in the band.
    SPLASH_LOGO_SIZE_DEFAULT = "splash.logo.size.default": Dimension = px(40.0),
        range(16.0, 160.0);
    /// Splash: the application's name's size, in the band.
    SPLASH_NAME_SIZE_DEFAULT = "splash.name.size.default": Dimension = px(22.0),
        range(10.0, 72.0);
    /// Splash: the application's name, in the band.
    SPLASH_NAME_COLOR_DEFAULT = "splash.name.color.default": Color ->
        semantic::TEXT_COLOR_PRIMARY_DEFAULT;
    /// Splash: border color.
    SPLASH_BORDER_COLOR_DEFAULT = "splash.border.color.default": Color ->
        semantic::BORDER_COLOR_SUBTLE_DEFAULT;
    /// Splash: border width.
    SPLASH_BORDER_WIDTH_DEFAULT = "splash.border.width.default": Dimension ->
        semantic::BORDER_WIDTH_FLOATING;
    /// Splash: corner radius.
    SPLASH_CORNER_RADIUS_DEFAULT = "splash.corner-radius.default": Dimension ->
        semantic::RADIUS_M;
    /// Splash: space between its edges and its content, and around the band's content.
    SPLASH_PADDING_DEFAULT = "splash.padding.default": Dimension = px(16.0), range(4.0, 64.0);
    /// Splash: space between its sections.
    SPLASH_GAP_DEFAULT = "splash.gap.default": Dimension = px(12.0), range(2.0, 48.0);
    /// Splash: the narrowest a column is, whatever its texts.
    SPLASH_COLUMN_WIDTH_DEFAULT = "splash.column.width.default": Dimension = px(256.0),
        range(120.0, 800.0);
    /// Splash: the narrowest Recent Files is, whatever its documents: room for a name, its
    /// folder, when it was saved and its buttons.
    SPLASH_RECENT_WIDTH_DEFAULT = "splash.recent.width.default": Dimension = px(360.0),
        range(160.0, 960.0);
    /// Splash: space between its two columns, New File and Recent Files, in a window that has
    /// room for both.
    SPLASH_COLUMN_GAP_DEFAULT = "splash.column.gap.default": Dimension = px(24.0),
        range(0.0, 96.0);
    /// Splash: space around a row's content.
    SPLASH_ROW_PADDING_DEFAULT = "splash.row.padding.default": Dimension = px(6.0),
        range(0.0, 24.0);
    /// Splash: space between a row's icon and its texts.
    SPLASH_ROW_GAP_DEFAULT = "splash.row.gap.default": Dimension = px(10.0), range(0.0, 32.0);
    /// Splash: a section's title, the line it takes.
    SPLASH_TITLE_HEIGHT_DEFAULT = "splash.title.height.default": Dimension = px(24.0),
        range(12.0, 64.0);
    /// Splash: between the page size's menu and its width and height fields.
    SPLASH_FIELD_GAP_DEFAULT = "splash.field.gap.default": Dimension ->
        PROPERTY_GROUP_ROW_GAP_DEFAULT;
    /// Splash: a link's height.
    SPLASH_LINK_HEIGHT_DEFAULT = "splash.link.height.default": Dimension = px(24.0),
        range(16.0, 64.0);
    /// Splash: a row's corner radius.
    SPLASH_ROW_CORNER_RADIUS_DEFAULT = "splash.row.corner-radius.default": Dimension ->
        semantic::RADIUS_CONTROL;
    /// Splash: behind the row under the pointer or the arrows.
    SPLASH_ROW_BACKGROUND_COLOR_HOVER = "splash.row.background.color.hover": Color ->
        semantic::BACKGROUND_FLOATING_HOVER;
    /// Splash: a row's name.
    SPLASH_ROW_NAME_COLOR_DEFAULT = "splash.row.name.color.default": Color ->
        semantic::TEXT_COLOR_PRIMARY_DEFAULT;
    /// Splash: a recent document's name, its file not found.
    SPLASH_ROW_NAME_COLOR_DISABLED = "splash.row.name.color.disabled": Color ->
        semantic::TEXT_COLOR_DISABLED_DEFAULT;
    /// Splash: space between a recent document's buttons, pin and remove.
    SPLASH_ROW_ACTIONS_GAP_DEFAULT = "splash.row.actions.gap.default": Dimension = px(2.0),
        range(0.0, 16.0);
    /// Splash: the side of a recent document's preview, beside its name: the page it was
    /// saved with, fitted in.
    SPLASH_PREVIEW_SIZE_DEFAULT = "splash.preview.size.default": Dimension = px(32.0),
        range(16.0, 96.0);
    /// Splash: a recent document's preview's corner radius.
    SPLASH_PREVIEW_CORNER_RADIUS_DEFAULT = "splash.preview.corner-radius.default": Dimension ->
        semantic::RADIUS_XS;
    /// Splash: a row's description.
    SPLASH_ROW_DESCRIPTION_COLOR_DEFAULT = "splash.row.description.color.default": Color ->
        semantic::TEXT_COLOR_SECONDARY_DEFAULT;
    /// Splash: link color.
    SPLASH_LINK_COLOR_DEFAULT = "splash.link.color.default": Color ->
        semantic::TEXT_COLOR_LINK_DEFAULT;
    /// Splash: version text color.
    SPLASH_VERSION_TEXT_COLOR_DEFAULT = "splash.version-text.color.default": Color ->
        semantic::TEXT_COLOR_SECONDARY_DEFAULT;
}
