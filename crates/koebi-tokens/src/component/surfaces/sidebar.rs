//! Sidebars: a panel against an editor's side, its tabs standing in a column, as a Viewport's
//! N panel.

use super::*;
use crate::component::{
    RESIZE_GRIP_COLOR_HOVER, RESIZE_GRIP_COLOR_PRESSED, TAB_BACKGROUND_COLOR_DEFAULT,
    TAB_BACKGROUND_COLOR_HOVER, TAB_BACKGROUND_COLOR_SELECTED, TAB_CORNER_RADIUS_DEFAULT,
};
use crate::semantic;
use koebi_design::define::*;

koebi_design::tokens! {
    group SIDEBAR: Component, start = SIDE_PANEL::END;

    /// Sidebar: width of the open panel's content, until resized.
    SIDEBAR_WIDTH_DEFAULT = "sidebar.width.default": Dimension = px(320.0), range(120.0, 960.0);
    /// Sidebar: the narrowest content; resized narrower, the panel folds back to its tabs.
    SIDEBAR_WIDTH_MIN = "sidebar.width.min": Dimension = px(160.0), range(80.0, 480.0);
    /// Sidebar: the widest the panel gets, as a share of its editor's width.
    SIDEBAR_WIDTH_MAX_SHARE = "sidebar.width.max-share": Number = 0.7, range(0.2, 1.0);
    /// Sidebar: room around its content, and above its tabs and its handle.
    SIDEBAR_PADDING = "sidebar.padding": Dimension -> PANEL_PADDING_DEFAULT;
    /// Sidebar: background color.
    SIDEBAR_BACKGROUND_COLOR = "sidebar.background.color": Color ->
        semantic::BACKGROUND_FLOATING_DEFAULT;
    /// Sidebar: opacity of its background over what lies under it.
    SIDEBAR_BACKGROUND_OPACITY = "sidebar.background.opacity": Number -> semantic::OPACITY_STRONG;
    /// Sidebar: color of its inner edge.
    SIDEBAR_BORDER_COLOR = "sidebar.border.color": Color -> semantic::BORDER_COLOR_SUBTLE_DEFAULT;
    /// Sidebar: width of its inner edge.
    SIDEBAR_BORDER_WIDTH = "sidebar.border.width": Dimension -> semantic::BORDER_WIDTH_FLOATING;
    /// Sidebar: width of the column of tabs.
    SIDEBAR_TAB_WIDTH = "sidebar.tab.width": Dimension = px(24.0), range(16.0, 48.0);
    /// Sidebar: room before and after a tab's label, along it.
    SIDEBAR_TAB_PADDING = "sidebar.tab.padding": Dimension = px(10.0), range(2.0, 32.0);
    /// Sidebar: gap between two tabs.
    SIDEBAR_TAB_GAP = "sidebar.tab.gap": Dimension = px(2.0), range(0.0, 16.0);
    /// Sidebar: corner radius of a tab.
    SIDEBAR_TAB_CORNER_RADIUS = "sidebar.tab.corner-radius": Dimension -> TAB_CORNER_RADIUS_DEFAULT;
    /// Sidebar: tab background color.
    SIDEBAR_TAB_BACKGROUND_COLOR_DEFAULT = "sidebar.tab.background.color.default": Color ->
        TAB_BACKGROUND_COLOR_DEFAULT;
    /// Sidebar: tab background color, hovered.
    SIDEBAR_TAB_BACKGROUND_COLOR_HOVER = "sidebar.tab.background.color.hover": Color ->
        TAB_BACKGROUND_COLOR_HOVER;
    /// Sidebar: tab background color, shown.
    SIDEBAR_TAB_BACKGROUND_COLOR_SELECTED = "sidebar.tab.background.color.selected": Color ->
        TAB_BACKGROUND_COLOR_SELECTED;
    /// Sidebar: tab label color.
    SIDEBAR_TAB_LABEL_COLOR_DEFAULT = "sidebar.tab.label.color.default": Color ->
        semantic::TEXT_COLOR_SECONDARY_DEFAULT;
    /// Sidebar: tab label color, hovered, on the hovered tab's accent.
    SIDEBAR_TAB_LABEL_COLOR_HOVER = "sidebar.tab.label.color.hover": Color ->
        semantic::TEXT_COLOR_ON_ACCENT_DEFAULT;
    /// Sidebar: tab label color, shown.
    SIDEBAR_TAB_LABEL_COLOR_SELECTED = "sidebar.tab.label.color.selected": Color ->
        semantic::TEXT_COLOR_ON_ACCENT_DEFAULT;
    /// Sidebar: width of the handle of a closed panel.
    SIDEBAR_HANDLE_WIDTH = "sidebar.handle.width": Dimension = px(14.0), range(8.0, 32.0);
    /// Sidebar: height of the handle of a closed panel.
    SIDEBAR_HANDLE_HEIGHT = "sidebar.handle.height": Dimension = px(32.0), range(16.0, 64.0);
    /// Sidebar: handle color.
    SIDEBAR_HANDLE_COLOR_DEFAULT = "sidebar.handle.color.default": Color -> SIDEBAR_BACKGROUND_COLOR;
    /// Sidebar: handle color, hovered.
    SIDEBAR_HANDLE_COLOR_HOVER = "sidebar.handle.color.hover": Color ->
        semantic::BACKGROUND_FLOATING_HOVER;
    /// Sidebar: color of the handle's chevron.
    SIDEBAR_HANDLE_ICON_COLOR = "sidebar.handle.icon.color": Color ->
        semantic::TEXT_COLOR_SECONDARY_DEFAULT;
    /// Sidebar: width of the edge a drag resizes the panel from.
    SIDEBAR_GRIP_WIDTH = "sidebar.grip.width": Dimension = px(6.0), range(2.0, 16.0);
    /// Sidebar: color of that edge, hovered.
    SIDEBAR_GRIP_COLOR_HOVER = "sidebar.grip.color.hover": Color -> RESIZE_GRIP_COLOR_HOVER;
    /// Sidebar: color of that edge, dragged.
    SIDEBAR_GRIP_COLOR_PRESSED = "sidebar.grip.color.pressed": Color -> RESIZE_GRIP_COLOR_PRESSED;
    /// Sidebar: duration of a panel opening.
    SIDEBAR_OPEN_DURATION = "sidebar.open.duration": Duration ->
        semantic::ANIMATION_DURATION_EXPAND;
    /// Sidebar: duration of a panel closing.
    SIDEBAR_CLOSE_DURATION = "sidebar.close.duration": Duration ->
        semantic::ANIMATION_DURATION_COLLAPSE;
    /// Sidebar: curve of a panel opening.
    SIDEBAR_OPEN_CURVE = "sidebar.open.curve": Curve -> semantic::ANIMATION_CURVE_EXPAND;
    /// Sidebar: curve of a panel closing.
    SIDEBAR_CLOSE_CURVE = "sidebar.close.curve": Curve -> semantic::ANIMATION_CURVE_COLLAPSE;
}
