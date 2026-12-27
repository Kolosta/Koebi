//! The splash screen's context and actions: the arrows move the highlight, Enter runs its row,
//! Escape closes it.

use koebi_core::input::Key;
use koebi_i18n::n_;
use koebi_input::{
    ActionDef, ActionGroup, ActionKind, Context, Hint, KeyTrigger, Shortcut, Trigger,
};

/// The splash screen showing: its keys apply wherever the pointer is.
pub(crate) const SPLASH: Context = Context::new("splash");

/// The press of `key`, repeating while it is held.
const fn repeating(key: Key) -> Shortcut {
    Shortcut::new(Trigger::Key {
        key,
        when: KeyTrigger::Press,
        repeat: true,
    })
}

/// Highlights the row below.
pub(crate) static SPLASH_NEXT: ActionDef = ActionDef {
    id: "splash.next",
    label: n_!("Next Row"),
    description: n_!("Highlights the splash screen's row below the highlighted one."),
    context: SPLASH,
    defaults: &[repeating(Key::Down)],
    repeats: true,
    when: None,
    hint: Some(Hint::new(ActionKind::Navigate, 6)),
};

/// Highlights the row above.
pub(crate) static SPLASH_PREVIOUS: ActionDef = ActionDef {
    id: "splash.previous",
    label: n_!("Previous Row"),
    description: n_!("Highlights the splash screen's row above the highlighted one."),
    context: SPLASH,
    defaults: &[repeating(Key::Up)],
    repeats: true,
    when: None,
    hint: Some(Hint::new(ActionKind::Navigate, 5)),
};

/// Runs the highlighted row.
pub(crate) static SPLASH_RUN: ActionDef = ActionDef {
    id: "splash.run",
    label: n_!("Run Row"),
    description: n_!("Runs the splash screen's highlighted row: a new document, or a link."),
    context: SPLASH,
    defaults: &[Shortcut::key(Key::Enter), Shortcut::key(Key::KeypadEnter)],
    repeats: false,
    when: None,
    hint: Some(Hint::new(ActionKind::Confirm, 9)),
};

/// Closes the splash screen.
pub(crate) static SPLASH_CLOSE: ActionDef = ActionDef {
    id: "splash.close",
    label: n_!("Close"),
    description: n_!("Closes the splash screen."),
    context: SPLASH,
    defaults: &[Shortcut::key(Key::Escape)],
    repeats: false,
    when: None,
    hint: Some(Hint::new(ActionKind::Confirm, 8)),
};

/// The splash screen's actions, for the keymap.
pub(crate) static ACTIONS: ActionGroup = ActionGroup {
    name: n_!("Splash Screen"),
    actions: &[&SPLASH_NEXT, &SPLASH_PREVIOUS, &SPLASH_RUN, &SPLASH_CLOSE],
};
