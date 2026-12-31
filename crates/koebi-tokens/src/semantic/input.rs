//! Input settings: how far a press moves before it drags, how fast a double click is, how long
//! the pointer rests before tooltips and hover previews appear, how keys repeat. They are
//! preferences: a theme or the user can change them like any token.

use super::*;
use crate::primitive;

koebi_design::tokens! {
    group INPUT: Semantic, start = MOTION::END;

    /// Distance the pointer moves with a button down before the press becomes a drag.
    INPUT_DRAG_THRESHOLD = "input.drag-threshold": Dimension -> primitive::SPACING_100;
    /// Longest time between the two presses of a double click.
    INPUT_DOUBLE_CLICK_TIME = "input.double-click.time": Duration -> primitive::DURATION_SLOWER;
    /// Time the pointer rests on an element before its tooltip appears.
    INPUT_TOOLTIP_DELAY = "input.tooltip.delay": Duration -> primitive::DURATION_SLOWER;
    /// Time before the tooltip of the next element appears while a tooltip is shown.
    INPUT_TOOLTIP_DELAY_SHORT = "input.tooltip.delay-short": Duration -> primitive::DURATION_FAST;
    /// Time the pointer must stay still before a tooltip appears.
    INPUT_TOOLTIP_DELAY_STATIONARY = "input.tooltip.delay-stationary": Duration ->
        primitive::DURATION_SLOW;
    /// Time the pointer rests on a hover-revealed element (the band of a gutter) before it
    /// appears.
    INPUT_HOVER_DELAY = "input.hover.delay": Duration -> primitive::DURATION_SLOWER;
    /// Time a button is held before an action repeats.
    INPUT_REPEAT_DELAY = "input.repeat.delay": Duration -> primitive::DURATION_SLOWER;
    /// Time between two repetitions of a held action.
    INPUT_REPEAT_INTERVAL = "input.repeat.interval": Duration -> primitive::DURATION_FAST;
    /// Time the pointer rests on the item of a submenu before the submenu opens, none being
    /// open beside it.
    INPUT_SUBMENU_DELAY = "input.submenu.delay": Duration -> primitive::DURATION_SLOW;
    /// Time the pointer rests on another item while a submenu is open before that item's
    /// submenu takes its place; and how long it stays still on its way to the open submenu
    /// before the item under it takes over.
    INPUT_SUBMENU_SWITCH_DELAY = "input.submenu.switch-delay": Duration ->
        primitive::DURATION_FAST;
    /// Longest time an open submenu waits for the pointer heading towards it across other
    /// items, from when it left the submenu's item.
    INPUT_SUBMENU_GRACE = "input.submenu.grace": Duration -> primitive::DURATION_SLOW;
    /// Distance from the open menus, and from the control that opened them, past which the
    /// pointer closes the menus; 0 keeps them open until a press outside.
    INPUT_MENU_CLOSE_DISTANCE = "input.menu.close-distance": Dimension -> primitive::SIZE_400;
}
