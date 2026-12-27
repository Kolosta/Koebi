//! The components: one module per component, holding its style and its builder or drawing
//! function, and the parts they share ([`parts`]).
//!
//! A component is a builder shown in a rectangle ([`Button`]) or a method of
//! [`Ui`](crate::Ui) ([`Ui::menu`](crate::Ui::menu)): it interacts, draws with its style and
//! the call's overrides, and returns what happened. Styles are plain data resolved from
//! tokens, so a component never reads the design system while drawing.

mod app_bar;
mod button;
mod capture_field;
mod checkbox;
mod collapsible;
mod color;
mod curve_editor;
mod dialog;
mod dropdown;
mod field_group;
mod key_caps;
mod list;
mod menu;
mod menu_bar;
mod number_field;
mod panel;
mod parts;
mod pie;
mod property_group;
mod reorder;
mod reset_dot;
mod scroll;
mod scrollbar;
mod separator;
mod sidebar;
mod status_bar;
mod swatch;
mod text_field;
mod theme_card;
mod tooltip;

pub use app_bar::{AppBar, AppBarResponse, AppBarStyle, WindowCommand, WindowGlyph};
pub use button::{Activation, Button, ButtonGroup, ButtonStyle, GroupCell, GroupResponse, Track};
pub(crate) use button::{MAX_TRACKS, size_tracks};
pub use capture_field::{
    CAPTURE, Capture, CaptureField, CaptureFieldStyle, CaptureResponse, CaptureState,
};
pub use checkbox::{Checkbox, CheckboxStyle};
pub use collapsible::{
    CollapsiblePanel, CollapsiblePanelResponse, CollapsiblePanelState, CollapsiblePanelStyle,
};
pub use color::{
    ColorField, ColorFieldResponse, ColorFieldState, ColorFieldStyle, ColorMode, ColorPalette,
    ColorPicker, ColorPickerState, ColorPickerStyle, ColorStrip, ColorStripState, OKLCH_CHROMA,
    PICKER_SECTIONS, PaletteChoice, PickerResponse, PickerSection, PickerShape, RING_INNER,
    StripFill, StripResponse, Transparency,
};
pub use curve_editor::{CurveEditor, CurveEditorState, CurveEditorStyle};
pub use dialog::{
    DIALOG, DIALOG_ACTIONS, DIALOG_CANCEL, DIALOG_CONFIRM, Dialog, DialogStyle, MAX_BUTTONS,
};
pub use dropdown::{Dropdown, DropdownStyle};
pub use field_group::FieldGroup;
pub use key_caps::{Cap, CapLabel, KEY_SIGNS, KeyCapStyle, Keyboard, ShortcutCaps, key_cap};
pub use list::{
    DropPlace, FoundColors, ItemMark, ItemPreview, LIST, LIST_ACTIONS, LIST_EXTEND_NEXT,
    LIST_EXTEND_PREVIOUS, LIST_FOLD, LIST_NEXT, LIST_PREVIOUS, LIST_SELECT_ALL, LIST_UNFOLD,
    Landing, ListContextMenu, ListDelegate, ListItem, ListOptions, ListResponse, ListSelection,
    ListState, ListStyle, RowSummary, SummaryPart, TreeGuide,
};
pub use menu::{
    MENU, MENU_ACTIONS, MENU_CHOOSE, MENU_CLOSE, MENU_CLOSE_SUBMENU, MENU_NEXT, MENU_OPEN_SUBMENU,
    MENU_PREVIOUS, MenuAction, MenuChoice, MenuItem, MenuItems, MenuMark, MenuState, MenuStyle,
    Submenu,
};
pub use menu_bar::{MenuBarEntry, MenuBarState};
pub(crate) use number_field::NumberState;
pub use number_field::{
    BarMapping, FineMode, NumberField, NumberFieldResponse, NumberFieldStyle, Numeric, ValueText,
};
pub use panel::{PanelLevel, PanelStyle};
pub use parts::{
    Content, ControlState, Hue, HueColors, PanelAlign, Placed, Placement, Shades, Side, States,
    Tone, ToneColors, Variant,
};
pub use pie::{
    PIE, PIE_ACTIONS, PIE_CHOOSE, PIE_CLOSE, PieItem, PieState, PieStyle, SLOTS as PIE_SLOTS,
};
pub use property_group::{PropertyGroup, PropertyGroupStyle};
pub use reorder::{Reorder, ReorderState};
pub use reset_dot::ResetDotStyle;
pub use scroll::{SCROLL, ScrollAxes, ScrollContent, ScrollState, ScrollStyle};
pub use scrollbar::{ScrollAxis, Scrollbar, ScrollbarResponse, ScrollbarState};
pub use separator::SeparatorStyle;
pub use sidebar::{Sidebar, SidebarResponse, SidebarStage, SidebarState, SidebarStyle, SidebarTab};
pub use status_bar::{StatusBadge, StatusBarStyle, StatusEntry};
pub use swatch::{SwatchStyle, checkerboard};
pub(crate) use text_field::TextState;
pub use text_field::{
    EditEnd, OutsidePress, SelectOnFocus, TEXT, TEXT_ACTIONS, TEXT_CANCEL, TEXT_CONFIRM, TEXT_COPY,
    TEXT_CUT, TEXT_DELETE_BACKWARD, TEXT_DELETE_FORWARD, TEXT_DELETE_WORD_BACKWARD,
    TEXT_DELETE_WORD_FORWARD, TEXT_END, TEXT_LEFT, TEXT_NEXT_FIELD, TEXT_PASTE,
    TEXT_PREVIOUS_FIELD, TEXT_REDO, TEXT_RIGHT, TEXT_SELECT_ALL, TEXT_SELECT_END, TEXT_SELECT_LEFT,
    TEXT_SELECT_RIGHT, TEXT_SELECT_START, TEXT_SELECT_WORD_LEFT, TEXT_SELECT_WORD_RIGHT,
    TEXT_START, TEXT_UNDO, TEXT_WORD_LEFT, TEXT_WORD_RIGHT, TextField, TextFieldResponse,
    TextFieldStyle,
};
pub use theme_card::{CardResponse, ThemeCardStyle, ThemePreview};
pub(crate) use tooltip::TooltipState;
pub use tooltip::TooltipStyle;

use koebi_core::Rect;
use koebi_core::input::Key;
use koebi_input::{KeyTrigger, Shortcut, Trigger};

/// The press of `key`, repeating while it is held: moving through items.
pub(crate) const fn repeating(key: Key) -> Shortcut {
    Shortcut::new(Trigger::Key {
        key,
        when: KeyTrigger::Press,
        repeat: true,
    })
}

/// `rect` with each edge on the physical pixel edge of `grid` where it is drawn: what a
/// component lays out inside lines up with what shows ([`PixelGrid::snap_rect`]).
///
/// [`PixelGrid::snap_rect`]: crate::pixel::PixelGrid::snap_rect
pub(crate) fn snap(rect: Rect, grid: crate::pixel::PixelGrid) -> Rect {
    grid.snap_rect(rect)
}
