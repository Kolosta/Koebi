//! The Node Graph's own actions: framing, zooming and panning its canvas, and the switch
//! hiding every node's unused sockets; with the actions of its parts and of its operations,
//! the group the keymap lists ([`ACTIONS`]).

use koebi_core::input::{Key, ModifierKey, MouseButton};
use koebi_i18n::n_;
use koebi_input::{
    ActionDef, ActionGroup, ActionKind, ButtonTrigger, Hint, ModifierRule, PinchDirection,
    Shortcut, Trigger, WheelDirection,
};

use super::{NODE_GRAPH, adding, context, cutting, levels, moving, select};
use crate::editors::navigation::Actions;

/// The wheel turned `direction`, without a modifier.
const fn wheel(direction: WheelDirection) -> Shortcut {
    Shortcut::new(Trigger::Wheel(direction))
}

/// Frames every node.
pub(crate) static FRAME_ALL: ActionDef = ActionDef {
    id: "node-graph.frame-all",
    label: n_!("Frame All"),
    description: n_!("Zooms and pans so that every node shows."),
    context: NODE_GRAPH,
    defaults: &[Shortcut::key(Key::Home)],
    repeats: false,
    when: None,
    hint: Some(Hint::new(ActionKind::View, 7)),
};

/// Zooms in: on the middle of the view from a key, around the pointer from the wheel or a
/// pinch.
pub(crate) static ZOOM_IN: ActionDef = ActionDef {
    id: "node-graph.zoom-in",
    label: n_!("Zoom in"),
    description: n_!("Zooms in by one step, around the pointer from the wheel or a pinch."),
    context: NODE_GRAPH,
    defaults: &[
        Shortcut::key(Key::KeypadPlus),
        wheel(WheelDirection::Up),
        Shortcut::new(Trigger::Pinch(PinchDirection::In)),
    ],
    repeats: true,
    when: None,
    hint: Some(Hint::new(ActionKind::View, 6)),
};

/// Zooms out: from the middle of the view from a key, around the pointer from the wheel or a
/// pinch.
pub(crate) static ZOOM_OUT: ActionDef = ActionDef {
    id: "node-graph.zoom-out",
    label: n_!("Zoom out"),
    description: n_!("Zooms out by one step, around the pointer from the wheel or a pinch."),
    context: NODE_GRAPH,
    defaults: &[
        Shortcut::key(Key::KeypadMinus),
        wheel(WheelDirection::Down),
        Shortcut::new(Trigger::Pinch(PinchDirection::Out)),
    ],
    repeats: true,
    when: None,
    hint: Some(Hint::new(ActionKind::View, 6)),
};

/// Drags the canvas while the button or key that started it stays down.
pub(crate) static PAN: ActionDef = ActionDef {
    id: "node-graph.pan",
    label: n_!("Pan"),
    description: n_!(
        "Drags the canvas with the pointer while the button stays down, whatever modifiers are \
        held. Pressed during the drag, Shift slows it to a tenth and Ctrl moves it by steps of \
        the grid."
    ),
    context: NODE_GRAPH,
    defaults: &[
        Shortcut::button(MouseButton::Middle, ButtonTrigger::Press).modifiers(ModifierRule::ANY)
    ],
    repeats: false,
    when: None,
    hint: Some(Hint::new(ActionKind::View, 7)),
};

/// Moves the view left.
pub(crate) static PAN_LEFT: ActionDef = ActionDef {
    id: "node-graph.pan-left",
    label: n_!("Pan left"),
    description: n_!("Moves the view to the left."),
    context: NODE_GRAPH,
    defaults: &[
        wheel(WheelDirection::Left),
        wheel(WheelDirection::Up).with(ModifierKey::Ctrl),
        Shortcut::key(Key::Keypad4).with(ModifierKey::Ctrl),
    ],
    repeats: true,
    when: None,
    hint: Some(Hint::new(ActionKind::View, 3)),
};

/// Moves the view right.
pub(crate) static PAN_RIGHT: ActionDef = ActionDef {
    id: "node-graph.pan-right",
    label: n_!("Pan right"),
    description: n_!("Moves the view to the right."),
    context: NODE_GRAPH,
    defaults: &[
        wheel(WheelDirection::Right),
        wheel(WheelDirection::Down).with(ModifierKey::Ctrl),
        Shortcut::key(Key::Keypad6).with(ModifierKey::Ctrl),
    ],
    repeats: true,
    when: None,
    hint: Some(Hint::new(ActionKind::View, 3)),
};

/// Moves the view up.
pub(crate) static PAN_UP: ActionDef = ActionDef {
    id: "node-graph.pan-up",
    label: n_!("Pan up"),
    description: n_!("Moves the view up."),
    context: NODE_GRAPH,
    defaults: &[
        wheel(WheelDirection::Up).with(ModifierKey::Shift),
        Shortcut::key(Key::Keypad8).with(ModifierKey::Ctrl),
    ],
    repeats: true,
    when: None,
    hint: Some(Hint::new(ActionKind::View, 3)),
};

/// Moves the view down.
pub(crate) static PAN_DOWN: ActionDef = ActionDef {
    id: "node-graph.pan-down",
    label: n_!("Pan down"),
    description: n_!("Moves the view down."),
    context: NODE_GRAPH,
    defaults: &[
        wheel(WheelDirection::Down).with(ModifierKey::Shift),
        Shortcut::key(Key::Keypad2).with(ModifierKey::Ctrl),
    ],
    repeats: true,
    when: None,
    hint: Some(Hint::new(ActionKind::View, 3)),
};

/// Hides every node's unused sockets in the editor, or shows them again, without editing the
/// document.
pub(crate) static TOGGLE_UNUSED: ActionDef = ActionDef {
    id: "node-graph.toggle-unused-sockets",
    label: n_!("Toggle All Unused Sockets"),
    description: n_!(
        "Hides every node's sockets no link uses and no field shows in this editor, or shows them \
        again, without changing the document."
    ),
    context: NODE_GRAPH,
    defaults: &[],
    repeats: false,
    when: None,
    hint: Some(Hint::new(ActionKind::View, 4)),
};

/// The Node Graph's actions, for the keymap.
pub(crate) static ACTIONS: ActionGroup = ActionGroup {
    name: n_!("Node Graph"),
    actions: &[
        &FRAME_ALL,
        &ZOOM_IN,
        &ZOOM_OUT,
        &PAN,
        &PAN_LEFT,
        &PAN_RIGHT,
        &PAN_UP,
        &PAN_DOWN,
        &TOGGLE_UNUSED,
        &levels::EDIT_GROUP,
        &levels::EXIT_GROUP,
        &select::CLICK,
        &select::EXTEND,
        &select::DRAG,
        &select::DRAG_EXTEND,
        &moving::MOVE,
        &adding::ADD,
        &cutting::CUT,
        &crate::operations::node_graph::DELETE,
        &crate::operations::node_graph::DELETE_WITH_INPUTS,
        &crate::operations::node_graph::MUTE,
        &crate::operations::node_graph::HIDE_UNUSED,
        &crate::operations::node_graph::SHOW_PREVIEWS,
        &crate::operations::node_graph::GROUP,
        &crate::operations::node_graph::UNGROUP,
        &crate::operations::node_graph::ARRANGE,
        &crate::operations::node_graph::SELECT_ALL,
        &crate::operations::node_graph::DESELECT_ALL,
        &crate::operations::node_graph::SELECT_INVERT,
        &context::CONTEXT_MENU,
    ],
};

/// The canvas's navigation, through the Node Graph's actions.
pub(super) static NAVIGATION: Actions = Actions {
    pan: &PAN,
    zoom_in: &ZOOM_IN,
    zoom_out: &ZOOM_OUT,
    pan_left: &PAN_LEFT,
    pan_right: &PAN_RIGHT,
    pan_up: &PAN_UP,
    pan_down: &PAN_DOWN,
};
