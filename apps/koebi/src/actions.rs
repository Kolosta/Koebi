//! The application's own actions, and the translation of platform events for the keymap.

use koebi_core::Vec2;
use koebi_core::input::{Key, ModifierKey};
use koebi_i18n::n_;
use koebi_input::{
    ActionDef, ActionGroup, ActionKind, Context, ContextInfo, GestureKind, Hint, InputEvent,
    Shortcut, Within, Zones,
};
use koebi_platform::{Event, GesturePhase, MouseButton, WindowEvent};
use koebi_ui::{Amount, PointerButton};

/// The whole window: actions available wherever the pointer is.
pub(crate) const APP: Context = Context::new("app");

/// Shows or hides the frame-time overlay.
pub(crate) static FRAME_TIMES: ActionDef = ActionDef {
    id: "app.frame-times",
    label: n_!("Frame times"),
    description: n_!("Shows or hides the frame rate and the CPU and GPU time of a frame."),
    context: APP,
    defaults: &[Shortcut::key(Key::F12)],
    repeats: false,
    when: None,
    hint: Some(Hint::new(ActionKind::Window, 1)),
};

/// Quits the application.
pub(crate) static QUIT: ActionDef = ActionDef {
    id: "app.quit",
    label: n_!("Quit"),
    description: n_!("Closes every window and quits."),
    context: APP,
    defaults: &[Shortcut::key(Key::Q).primary()],
    repeats: false,
    when: None,
    hint: Some(Hint::new(ActionKind::Window, 2)),
};

/// Enters or leaves fullscreen.
pub(crate) static FULLSCREEN: ActionDef = ActionDef {
    id: "app.fullscreen",
    label: n_!("Fullscreen"),
    description: n_!("Shows the window alone on its display, or brings it back."),
    context: APP,
    defaults: &[Shortcut::key(Key::F11)],
    repeats: false,
    when: None,
    hint: Some(Hint::new(ActionKind::Window, 2)),
};

/// Opens the settings.
pub(crate) static SETTINGS: ActionDef = ActionDef {
    id: "app.settings",
    label: n_!("Settings"),
    description: n_!("Opens the settings window, or brings it to the front."),
    context: APP,
    defaults: &[Shortcut::key(Key::Comma).primary()],
    repeats: false,
    when: None,
    hint: Some(Hint::new(ActionKind::Window, 3)),
};

/// Replaces the document with a new one.
pub(crate) static NEW: ActionDef = ActionDef {
    id: "file.new",
    label: n_!("New"),
    description: n_!("Replaces the document with a new one, asking first to save its changes."),
    context: APP,
    defaults: &[Shortcut::key(Key::N).primary()],
    repeats: false,
    when: None,
    hint: Some(Hint::new(ActionKind::Window, 3)),
};

/// Opens a document.
pub(crate) static OPEN: ActionDef = ActionDef {
    id: "file.open",
    label: n_!("Open"),
    description: n_!("Opens a document in place of this one, asking first to save its changes."),
    context: APP,
    defaults: &[Shortcut::key(Key::O).primary()],
    repeats: false,
    when: None,
    hint: Some(Hint::new(ActionKind::Window, 3)),
};

/// Saves the document.
pub(crate) static SAVE: ActionDef = ActionDef {
    id: "file.save",
    label: n_!("Save"),
    description: n_!("Saves the document to its file, or asks where the first time."),
    context: APP,
    defaults: &[Shortcut::key(Key::S).primary()],
    repeats: false,
    when: None,
    hint: Some(Hint::new(ActionKind::Window, 4)),
};

/// Saves the document to another file.
pub(crate) static SAVE_AS: ActionDef = ActionDef {
    id: "file.save-as",
    label: n_!("Save As"),
    description: n_!("Saves the document to a file you choose, which becomes its file."),
    context: APP,
    defaults: &[Shortcut::key(Key::S).primary().with(ModifierKey::Shift)],
    repeats: false,
    when: None,
    hint: Some(Hint::new(ActionKind::Window, 3)),
};

/// The application's actions.
pub(crate) static GROUP: ActionGroup = ActionGroup {
    name: n_!("Application"),
    actions: &[
        &NEW,
        &OPEN,
        &SAVE,
        &SAVE_AS,
        &FRAME_TIMES,
        &QUIT,
        &FULLSCREEN,
        &SETTINGS,
    ],
};

/// Every action group of the application, for the keymap.
pub(crate) static GROUPS: [&ActionGroup; 28] = [
    &GROUP,
    &crate::operations::ACTIONS,
    &crate::operations::object::ACTIONS,
    &crate::operations::edit::ACTIONS,
    &crate::operations::edit::select::ACTIONS,
    &crate::operations::edit::element_mode::ACTIONS,
    &crate::operations::line_mark::ACTIONS,
    &crate::tools::select::ACTIONS,
    &crate::tools::cursor::ACTIONS,
    &crate::tools::shape::ACTIONS,
    &crate::tools::curve::ACTIONS,
    &crate::tools::mark::ACTIONS,
    &crate::tools::pen::ACTIONS,
    &crate::editors::viewport::modal::ACTIONS,
    &crate::editors::viewport::snap_pie::ACTIONS,
    &koebi_ui::MENU_ACTIONS,
    &koebi_ui::PIE_ACTIONS,
    &koebi_ui::DIALOG_ACTIONS,
    &crate::splash::ACTIONS,
    &koebi_ui::TEXT_ACTIONS,
    &koebi_ui::OPERATION_ACTIONS,
    &koebi_ui::LIST_ACTIONS,
    &crate::editors::viewport::ACTIONS,
    &crate::editors::viewport::ZONE_ACTIONS,
    &crate::editors::outliner::ACTIONS,
    &crate::editors::info::ACTIONS,
    &crate::editors::timeline::ACTIONS,
    &crate::editors::node_graph::ACTIONS,
];

/// Where the contexts of the shortcuts lie, for the shortcut editor and its conflicts: the
/// window holds the workspace, which holds the editors; lists lie in any zone. Menus, fields
/// being edited and operations take the whole input while they last: they never meet a zone.
pub(crate) static CONTEXTS: [ContextInfo; 27] = [
    ContextInfo {
        context: APP,
        label: n_!("Application"),
        within: Within::Root,
    },
    ContextInfo {
        context: koebi_ui::WORKSPACE,
        label: n_!("Workspace"),
        within: Within::Zone(APP),
    },
    ContextInfo {
        context: crate::editors::viewport::VIEWPORT,
        label: n_!("Viewport"),
        within: Within::Zone(koebi_ui::WORKSPACE),
    },
    ContextInfo {
        context: crate::editors::node_graph::NODE_GRAPH,
        label: n_!("Node Graph"),
        within: Within::Zone(koebi_ui::WORKSPACE),
    },
    ContextInfo {
        context: crate::editors::viewport::OBJECT_MODE,
        label: n_!("Object Mode"),
        within: Within::Zone(crate::editors::viewport::VIEWPORT),
    },
    ContextInfo {
        context: crate::editors::viewport::EDIT_MODE,
        label: n_!("Edit Mode"),
        within: Within::Zone(crate::editors::viewport::VIEWPORT),
    },
    ContextInfo {
        context: crate::editors::viewport::LINE_MARK_MODE,
        label: n_!("Line Mark Mode"),
        within: Within::Zone(crate::editors::viewport::VIEWPORT),
    },
    ContextInfo {
        context: crate::tools::select::SELECT_CONTEXT,
        label: n_!("Select Tool"),
        within: Within::Zone(crate::editors::viewport::VIEWPORT),
    },
    ContextInfo {
        context: crate::tools::cursor::CURSOR_CONTEXT,
        label: n_!("2D Cursor Tool"),
        within: Within::Zone(crate::editors::viewport::VIEWPORT),
    },
    ContextInfo {
        context: crate::tools::shape::SHAPE_CONTEXT,
        label: n_!("Shape Tool"),
        within: Within::Zone(crate::editors::viewport::OBJECT_MODE),
    },
    ContextInfo {
        context: crate::tools::curve::CURVE_CONTEXT,
        label: n_!("Curve Tool"),
        within: Within::Zone(crate::editors::viewport::OBJECT_MODE),
    },
    ContextInfo {
        context: crate::tools::mark::MARK_CONTEXT,
        label: n_!("Mark Tool"),
        within: Within::Zone(crate::editors::viewport::LINE_MARK_MODE),
    },
    ContextInfo {
        context: crate::tools::mark::PASTING,
        label: n_!("Mark Tool, while pasting marks"),
        within: Within::Zone(crate::tools::mark::MARK_CONTEXT),
    },
    // Over the canvas of the viewport drawing, inside the tool's zone, whichever the mode.
    ContextInfo {
        context: crate::tools::pen::PEN,
        label: n_!("Pen, while drawing a curve"),
        within: Within::Zone(crate::editors::viewport::VIEWPORT),
    },
    ContextInfo {
        context: crate::editors::outliner::OUTLINER,
        label: n_!("Outliner"),
        within: Within::Zone(koebi_ui::WORKSPACE),
    },
    ContextInfo {
        context: crate::editors::timeline::TIMELINE,
        label: n_!("Timeline"),
        within: Within::Zone(koebi_ui::WORKSPACE),
    },
    ContextInfo {
        context: crate::editors::info::INFO,
        label: n_!("Info"),
        within: Within::Zone(koebi_ui::WORKSPACE),
    },
    ContextInfo {
        context: koebi_ui::LIST,
        label: n_!("Lists"),
        within: Within::AnyZone,
    },
    ContextInfo {
        context: koebi_ui::MENU,
        label: n_!("Open menus"),
        within: Within::Root,
    },
    ContextInfo {
        context: koebi_ui::PIE,
        label: n_!("Open pie menus"),
        within: Within::Root,
    },
    ContextInfo {
        context: crate::editors::viewport::PREVIEW_ZONE,
        label: n_!("Preview zone tool"),
        within: Within::Root,
    },
    ContextInfo {
        context: crate::editors::outliner::sync::SYNC,
        label: n_!("Outliner waiting for a viewport"),
        within: Within::Root,
    },
    ContextInfo {
        context: crate::editors::viewport::modal::TRANSFORM,
        label: n_!("Transforms"),
        within: Within::Root,
    },
    ContextInfo {
        context: koebi_ui::DIALOG,
        label: n_!("Dialogs"),
        within: Within::Root,
    },
    ContextInfo {
        context: crate::splash::SPLASH,
        label: n_!("Splash screen"),
        within: Within::Root,
    },
    ContextInfo {
        context: koebi_ui::TEXT,
        label: n_!("Editing text"),
        within: Within::Root,
    },
    ContextInfo {
        context: koebi_ui::OPERATION,
        label: n_!("Operations in progress (drags, resizes, picks)"),
        within: Within::Root,
    },
];

/// The zones of [`CONTEXTS`].
pub(crate) const ZONES: Zones = Zones::new(&CONTEXTS);

/// The interface's button for a mouse button, if components react to it.
pub(crate) fn pointer_button(button: MouseButton) -> Option<PointerButton> {
    match button {
        MouseButton::Left => Some(PointerButton::Primary),
        MouseButton::Right => Some(PointerButton::Secondary),
        MouseButton::Middle => Some(PointerButton::Middle),
        _ => None,
    }
}

/// `event` for the keymap, and where it happened; `pointer` stands in for events without a
/// position. `None` for events shortcuts never see.
pub(crate) fn input_event(
    event: &Event,
    pointer: Option<Vec2>,
) -> Option<(InputEvent, Option<Vec2>)> {
    Some(match *event {
        Event::Key {
            key,
            down,
            repeat,
            modifiers,
            ..
        } => (
            InputEvent::Key {
                key,
                down,
                repeat,
                modifiers,
            },
            pointer,
        ),
        Event::MouseMotion {
            position,
            modifiers,
            ..
        } => (
            InputEvent::PointerMove {
                position,
                modifiers,
            },
            Some(position),
        ),
        Event::MouseButton {
            button,
            down,
            clicks,
            position,
            modifiers,
            ..
        } => (
            InputEvent::Button {
                button,
                down,
                clicks,
                position,
                modifiers,
            },
            Some(position),
        ),
        Event::MouseWheel {
            delta,
            position,
            modifiers,
            ..
        } => (
            InputEvent::Wheel {
                delta,
                position,
                modifiers,
            },
            Some(position),
        ),
        Event::Pinch {
            phase: GesturePhase::Update,
            scale,
            ..
        } => {
            let position = pointer.unwrap_or_default();
            let modifiers = koebi_core::input::Modifiers::default();
            (
                InputEvent::Pinch {
                    scale,
                    position,
                    modifiers,
                },
                Some(position),
            )
        }
        Event::Window {
            event: WindowEvent::FocusLost,
            ..
        } => (InputEvent::FocusLost, None),
        _ => return None,
    })
}

/// How much `gesture` asks of the action it triggers: the wheel's notches, the pinch's scale,
/// once for anything else.
pub(crate) fn amount(gesture: GestureKind) -> Amount {
    match gesture {
        GestureKind::Wheel { amount, .. } => Amount::Notches(amount),
        GestureKind::Pinch { scale, .. } => Amount::Scale(scale),
        GestureKind::Key { .. } | GestureKind::Button { .. } | GestureKind::PointerMove => {
            Amount::Once
        }
    }
}

#[cfg(test)]
mod tests {
    use koebi_core::input::Modifiers;
    use koebi_input::{Keymap, ModifierRule};
    use koebi_platform::WindowId;

    use super::*;

    #[test]
    fn every_context_of_an_action_lies_somewhere() {
        for group in &GROUPS {
            for action in group.actions {
                assert!(
                    ZONES.info(action.context).is_some(),
                    "{} lies in {}, which the zones do not describe",
                    action.id,
                    action.context
                );
            }
        }
    }

    #[test]
    fn the_application_keymap_has_no_conflict() {
        let keymap = Keymap::new(&GROUPS).expect("the default shortcuts do not conflict");
        assert_eq!(keymap.action("app.frame-times"), Some(&FRAME_TIMES));
    }

    /// #417: an operation reads the modifiers held (precision, snapping, a cut's Ctrl), so what
    /// ends one must not ask that none is.
    #[test]
    fn what_ends_an_operation_ignores_the_modifiers_held() {
        // What Escape also closes, and no modifier changes: not operations.
        let others = [
            koebi_ui::MENU,
            koebi_ui::DIALOG,
            koebi_ui::TEXT,
            crate::splash::SPLASH,
        ];
        let actions = || GROUPS.iter().flat_map(|group| group.actions);
        let escapes = |action: &ActionDef| {
            let mut defaults = action.defaults.iter();
            defaults.any(|shortcut| shortcut.trigger == Shortcut::key(Key::Escape).trigger)
        };
        let mut operations: Vec<Context> = actions()
            .filter(|action| escapes(action) && !others.contains(&action.context))
            .map(|action| action.context)
            .collect();
        operations.dedup();
        assert!(operations.contains(&koebi_ui::OPERATION), "{operations:?}");
        for action in actions().filter(|action| {
            operations.contains(&action.context)
                && action
                    .hint
                    .is_some_and(|hint| hint.kind == ActionKind::Confirm)
        }) {
            for shortcut in action.defaults {
                // Shift with the right button places the 2D cursor under any tool.
                assert!(
                    shortcut.modifiers == ModifierRule::ANY
                        || *shortcut == crate::tools::CANCEL_BUTTON,
                    "{shortcut} of {}",
                    action.id
                );
            }
        }
    }

    /// #475: a pan right after a precise or snapped move finds Shift or Ctrl still held.
    #[test]
    fn the_middle_button_pans_whatever_modifiers_are_held() {
        use crate::editors::{node_graph, viewport};

        let settings = koebi_input::InputSettings::default();
        for (context, pan) in [
            (viewport::VIEWPORT, "viewport.pan"),
            (node_graph::NODE_GRAPH, "node-graph.pan"),
        ] {
            for modifiers in [
                Modifiers::NONE,
                Modifiers::LEFT_SHIFT,
                Modifiers::RIGHT_CTRL,
                Modifiers::LEFT_ALT,
                Modifiers::LEFT_SHIFT.union(Modifiers::LEFT_CTRL),
            ] {
                let mut keymap = Keymap::new(&GROUPS).expect("no conflict");
                let press = InputEvent::Button {
                    button: MouseButton::Middle,
                    down: true,
                    clicks: 1,
                    position: Vec2::ZERO,
                    modifiers,
                };
                let now = std::time::Instant::now();
                let triggers = keymap.handle(press, &[context, APP], &settings, now);
                let actions: Vec<_> = triggers.iter().map(|t| t.action.id).collect();
                assert_eq!(actions, [pan], "with {modifiers:?}");
            }
        }
    }

    #[test]
    fn f12_shows_the_frame_times_wherever_the_pointer_is() {
        let mut keymap = Keymap::new(&GROUPS).expect("the default shortcuts do not conflict");
        let press = InputEvent::Key {
            key: Key::F12,
            down: true,
            repeat: false,
            modifiers: Modifiers::default(),
        };
        let settings = koebi_input::InputSettings::default();
        let now = std::time::Instant::now();
        let triggers = keymap.handle(press, &[APP], &settings, now);
        let actions: Vec<_> = triggers.iter().map(|t| t.action.id).collect();
        assert_eq!(actions, ["app.frame-times"]);
    }

    #[test]
    fn list_keys_apply_over_lists_and_during_their_drags() {
        let mut keymap = Keymap::new(&GROUPS).expect("the default shortcuts do not conflict");
        let settings = koebi_input::InputSettings::default();
        let now = std::time::Instant::now();
        let mut actions = |key: Key, modifiers: Modifiers, chain: &[Context]| -> Vec<&str> {
            let press = InputEvent::Key {
                key,
                down: true,
                repeat: false,
                modifiers,
            };
            let triggers = keymap.handle(press, chain, &settings, now);
            triggers.iter().map(|trigger| trigger.action.id).collect()
        };
        // The chain under the pointer over a list: its scroll area, the list, the window.
        let over_list = [koebi_ui::SCROLL, koebi_ui::LIST, APP];
        assert_eq!(
            actions(Key::Down, Modifiers::NONE, &over_list),
            ["list.next"]
        );
        assert_eq!(
            actions(Key::Down, Modifiers::LEFT_SHIFT, &over_list),
            ["list.extend-next"]
        );
        assert_eq!(
            actions(Key::Down, Modifiers::NONE, &[APP]),
            Vec::<&str>::new()
        );
        // An operation takes the keyboard: Escape cancels it wherever the pointer is, whatever
        // drags or resizes.
        let operating = [koebi_ui::OPERATION];
        assert_eq!(
            actions(Key::Escape, Modifiers::NONE, &operating),
            ["operation.cancel"]
        );
    }

    #[test]
    fn platform_events_reach_the_keymap_with_their_position() {
        let window = WindowId(1);
        let at = Vec2::new(3.0, 4.0);
        let key = Event::Key {
            window,
            key: Key::F12,
            scancode: 0,
            down: true,
            repeat: false,
            modifiers: Modifiers::LEFT_CTRL,
        };
        let (translated, position) = input_event(&key, Some(at)).unwrap();
        assert_eq!(
            translated,
            InputEvent::Key {
                key: Key::F12,
                down: true,
                repeat: false,
                modifiers: Modifiers::LEFT_CTRL,
            }
        );
        // Keys happen where the pointer is.
        assert_eq!(position, Some(at));
        let button = Event::MouseButton {
            window,
            button: MouseButton::Right,
            down: true,
            clicks: 1,
            position: at,
            modifiers: Modifiers::default(),
        };
        assert_eq!(input_event(&button, None).unwrap().1, Some(at));
        assert_eq!(
            pointer_button(MouseButton::Right),
            Some(PointerButton::Secondary)
        );
        assert_eq!(pointer_button(MouseButton::Back), None);
        let begin = Event::Pinch {
            window,
            phase: GesturePhase::Begin,
            scale: 1.0,
        };
        assert_eq!(input_event(&begin, Some(at)), None);
        assert_eq!(input_event(&Event::Quit, Some(at)), None);
    }
}
