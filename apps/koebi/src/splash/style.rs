//! How the splash screen looks: its style, read from the `component.splash.*` tokens.

use koebi_core::Color;
use koebi_design::DesignSystem;
use koebi_tokens::component;

/// How the splash screen looks, from the `component.splash.*` tokens.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct SplashStyle {
    pub(super) background: Color,
    pub(super) band: Color,
    pub(super) band_height: f32,
    pub(super) logo: f32,
    pub(super) name: Color,
    pub(super) name_size: f32,
    pub(super) border: Color,
    pub(super) border_width: f32,
    pub(super) radius: f32,
    pub(super) padding: f32,
    pub(super) gap: f32,
    pub(super) column: f32,
    pub(super) row_padding: f32,
    pub(super) row_gap: f32,
    pub(super) row_radius: f32,
    pub(super) row_hover: Color,
    pub(super) row_name: Color,
    pub(super) row_description: Color,
    pub(super) link: Color,
    pub(super) version: Color,
    pub(super) title_height: f32,
    pub(super) field_gap: f32,
    pub(super) link_height: f32,
    pub(super) column_gap: f32,
    pub(super) recent_width: f32,
    pub(super) row_disabled: Color,
    pub(super) actions_gap: f32,
    pub(super) preview: f32,
    pub(super) preview_radius: f32,
}

impl SplashStyle {
    /// Reads the style from the design's tokens.
    pub(crate) fn resolve(design: &DesignSystem) -> Self {
        Self {
            background: design.get(component::SPLASH_BACKGROUND_COLOR_DEFAULT),
            band: design.get(component::SPLASH_BAND_COLOR_DEFAULT),
            band_height: design.get(component::SPLASH_BAND_HEIGHT_DEFAULT),
            logo: design.get(component::SPLASH_LOGO_SIZE_DEFAULT),
            name: design.get(component::SPLASH_NAME_COLOR_DEFAULT),
            name_size: design.get(component::SPLASH_NAME_SIZE_DEFAULT),
            border: design.get(component::SPLASH_BORDER_COLOR_DEFAULT),
            border_width: design.get(component::SPLASH_BORDER_WIDTH_DEFAULT),
            radius: design.get(component::SPLASH_CORNER_RADIUS_DEFAULT),
            padding: design.get(component::SPLASH_PADDING_DEFAULT),
            gap: design.get(component::SPLASH_GAP_DEFAULT),
            column: design.get(component::SPLASH_COLUMN_WIDTH_DEFAULT),
            row_padding: design.get(component::SPLASH_ROW_PADDING_DEFAULT),
            row_gap: design.get(component::SPLASH_ROW_GAP_DEFAULT),
            row_radius: design.get(component::SPLASH_ROW_CORNER_RADIUS_DEFAULT),
            row_hover: design.get(component::SPLASH_ROW_BACKGROUND_COLOR_HOVER),
            row_name: design.get(component::SPLASH_ROW_NAME_COLOR_DEFAULT),
            row_description: design.get(component::SPLASH_ROW_DESCRIPTION_COLOR_DEFAULT),
            link: design.get(component::SPLASH_LINK_COLOR_DEFAULT),
            version: design.get(component::SPLASH_VERSION_TEXT_COLOR_DEFAULT),
            title_height: design.get(component::SPLASH_TITLE_HEIGHT_DEFAULT),
            field_gap: design.get(component::SPLASH_FIELD_GAP_DEFAULT),
            link_height: design.get(component::SPLASH_LINK_HEIGHT_DEFAULT),
            column_gap: design.get(component::SPLASH_COLUMN_GAP_DEFAULT),
            recent_width: design.get(component::SPLASH_RECENT_WIDTH_DEFAULT),
            row_disabled: design.get(component::SPLASH_ROW_NAME_COLOR_DISABLED),
            actions_gap: design.get(component::SPLASH_ROW_ACTIONS_GAP_DEFAULT),
            preview: design.get(component::SPLASH_PREVIEW_SIZE_DEFAULT),
            preview_radius: design.get(component::SPLASH_PREVIEW_CORNER_RADIUS_DEFAULT),
        }
    }
}
