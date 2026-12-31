//! [`Input`]: the pointer, the modifiers, the keys, typed text and the triggered actions as
//! components see them during one frame.
//!
//! Positions are in the window's logical pixels: components read them through [`Ui`], in the
//! units of the space they lie in ([`Ui::pointer`]).
//!
//! [`Ui`]: crate::Ui
//! [`Ui::pointer`]: crate::Ui::pointer

#![expect(
    clippy::disallowed_methods,
    reason = "the input defines the readings components make through `Ui`"
)]

use core::fmt;
use core::time::Duration;

use koebi_core::Vec2;
use koebi_core::input::{Key, Modifiers, MouseButton};
use koebi_input::ActionDef;

use crate::touch::Touches;

/// The keys pressed during a frame and the keys held, for what records a shortcut: a few at a
/// time, as hands hold.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Keys {
    pressed: [Option<Key>; Self::CAPACITY],
    held: [Option<Key>; Self::CAPACITY],
}

impl Keys {
    const CAPACITY: usize = 8;

    fn press(&mut self, key: Key) {
        if !self.pressed.contains(&Some(key))
            && let Some(slot) = self.pressed.iter_mut().find(|slot| slot.is_none())
        {
            *slot = Some(key);
        }
        if !self.held.contains(&Some(key))
            && let Some(slot) = self.held.iter_mut().find(|slot| slot.is_none())
        {
            *slot = Some(key);
        }
    }

    fn release(&mut self, key: Key) {
        for slot in &mut self.held {
            if *slot == Some(key) {
                *slot = None;
            }
        }
    }
}

/// The mouse buttons pressed during a frame, whatever they are (side buttons, numbered ones):
/// what records a shortcut reads.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Buttons {
    pressed: [Option<MouseButton>; Self::CAPACITY],
}

impl Buttons {
    const CAPACITY: usize = 4;

    fn press(&mut self, button: MouseButton) {
        if !self.pressed.contains(&Some(button))
            && let Some(slot) = self.pressed.iter_mut().find(|slot| slot.is_none())
        {
            *slot = Some(button);
        }
    }
}

/// A pointer button components react to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PointerButton {
    /// The left mouse button, or the first finger.
    Primary,
    /// The right mouse button: context menus.
    Secondary,
    /// The middle mouse button: panning.
    Middle,
}

impl PointerButton {
    const ALL: [Self; 3] = [Self::Primary, Self::Secondary, Self::Middle];

    fn index(self) -> usize {
        match self {
            Self::Primary => 0,
            Self::Secondary => 1,
            Self::Middle => 2,
        }
    }
}

/// One button's state during a frame.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct ButtonState {
    down: bool,
    pressed_at: Option<Vec2>,
    released: bool,
}

/// The most actions a frame holds: more between two frames are dropped, as a person cannot
/// trigger that many.
pub(crate) const MAX_ACTIONS: usize = 16;

/// How much an input asked of an action: once for a key or a button, by the notches a wheel
/// turned (fractions for a touchpad), by the scale two fingers pinched to.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Amount {
    /// A key or a button: one step.
    Once,
    /// A wheel or a two-finger scroll, in notches: always positive, its direction is the
    /// shortcut's.
    Notches(f32),
    /// A pinch: the scale it made, above 1 apart and below 1 together.
    Scale(f32),
}

impl Amount {
    /// The same input repeated: notches add up and scales multiply; `None` for other kinds.
    fn merged(self, next: Self) -> Option<Self> {
        match (self, next) {
            (Self::Notches(a), Self::Notches(b)) => Some(Self::Notches(a + b)),
            (Self::Scale(a), Self::Scale(b)) => Some(Self::Scale(a * b)),
            _ => None,
        }
    }
}

/// Actions triggered during a frame, in order, each with how much text had been typed when it
/// came and how much its input asked: keys and typed text interleave in the order they
/// happened.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Actions {
    items: [Option<&'static ActionDef>; MAX_ACTIONS],
    typed_at: [u16; MAX_ACTIONS],
    amounts: [Amount; MAX_ACTIONS],
    len: usize,
}

impl Default for Actions {
    fn default() -> Self {
        Self {
            items: [None; MAX_ACTIONS],
            typed_at: [0; MAX_ACTIONS],
            amounts: [Amount::Once; MAX_ACTIONS],
            len: 0,
        }
    }
}

impl Actions {
    fn push(&mut self, action: &'static ActionDef, typed_at: usize, amount: Amount) {
        // Typed text holds at most `Typed::CAPACITY` bytes.
        let typed_at = u16::try_from(typed_at).unwrap_or(u16::MAX);
        // A touchpad scrolls in many small events: the same action again, with nothing typed
        // between, adds to the last one.
        if let Some(last) = self.len.checked_sub(1)
            && self.items[last].is_some_and(|known| known.id == action.id)
            && self.typed_at[last] == typed_at
            && let Some(merged) = self.amounts[last].merged(amount)
        {
            self.amounts[last] = merged;
            return;
        }
        if let Some(slot) = self.items.get_mut(self.len) {
            *slot = Some(action);
            self.typed_at[self.len] = typed_at;
            self.amounts[self.len] = amount;
            self.len += 1;
        } else {
            koebi_core::debug!("action {} dropped: too many in one frame", action.id);
        }
    }

    fn iter(&self) -> impl Iterator<Item = &'static ActionDef> + '_ {
        self.items[..self.len].iter().flatten().copied()
    }

    fn iter_typed(&self) -> impl Iterator<Item = (&'static ActionDef, usize)> + '_ {
        self.items[..self.len]
            .iter()
            .zip(self.typed_at)
            .filter_map(|(action, at)| Some(((*action)?, usize::from(at))))
    }

    fn amounts(&self, id: &'static str) -> impl Iterator<Item = Amount> + '_ {
        self.items[..self.len]
            .iter()
            .zip(self.amounts)
            .filter(move |(action, _)| action.is_some_and(|action| action.id == id))
            .map(|(_, amount)| amount)
    }
}

/// Text typed during a frame, kept inline so that input stays plain copyable data.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Typed {
    bytes: [u8; Typed::CAPACITY],
    len: usize,
}

impl Typed {
    /// More text between two frames is dropped: more than typing or an input method gives.
    const CAPACITY: usize = 256;

    /// Appends the whole characters of `text` that fit.
    fn push(&mut self, text: &str) {
        let room = Self::CAPACITY - self.len;
        let mut end = text.len().min(room);
        while !text.is_char_boundary(end) {
            end -= 1;
        }
        if end < text.len() {
            koebi_core::debug!("typed text dropped: too much in one frame");
        }
        self.bytes[self.len..self.len + end].copy_from_slice(&text.as_bytes()[..end]);
        self.len += end;
    }

    fn as_str(&self) -> &str {
        // Whole characters copied from `&str`s.
        core::str::from_utf8(&self.bytes[..self.len]).unwrap_or_default()
    }
}

impl Default for Typed {
    fn default() -> Self {
        Self {
            bytes: [0; Self::CAPACITY],
            len: 0,
        }
    }
}

impl fmt::Debug for Typed {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(self.as_str(), f)
    }
}

/// The input of one frame, fed by the application from platform events and from the keymap.
///
/// Positions are in logical pixels. Call [`Input::end_frame`] after each frame: presses,
/// releases, wheel turns and actions are reported to the next frame only. A press and its
/// release may both happen between two frames (a quick click); components still see the
/// click. Touch screens work through the mouse events the platform synthesizes from the first
/// finger; two or more fingers make a gesture of their own ([`Input::touched`]).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Input {
    pointer: Option<Vec2>,
    /// The fingers on a touch screen.
    touches: Touches,
    /// How far the pointer moved during the frame, locked or not.
    motion: Vec2,
    buttons: [ButtonState; 3],
    wheel: Vec2,
    typed: Typed,
    modifiers: Modifiers,
    keys: Keys,
    /// The mouse buttons pressed, all of them.
    mouse: Buttons,
    actions: Actions,
    /// When the frame is drawn, since a moment the application chose.
    time: Duration,
}

impl Input {
    /// No pointer, nothing pressed.
    pub fn new() -> Self {
        Self::default()
    }

    /// The pointer moved to `position`.
    pub fn pointer_moved(&mut self, position: Vec2) {
        self.pointer = Some(position);
    }

    /// The pointer moved by `delta`: what a locked pointer reports while its position stays.
    /// Motions add up until the frame ends.
    pub fn pointer_moved_by(&mut self, delta: Vec2) {
        self.motion += delta;
    }

    /// `text` was typed. Typed text adds up until the frame ends (up to 256 bytes a frame).
    pub fn typed(&mut self, text: &str) {
        self.typed.push(text);
    }

    /// The pointer left the window: nothing is under it any more.
    pub fn pointer_left(&mut self) {
        self.pointer = None;
    }

    /// `button` went down or up at `position`.
    ///
    /// A release without a press seen first (pressed outside the window) is ignored.
    pub fn button(&mut self, button: PointerButton, down: bool, position: Vec2) {
        self.pointer = Some(position);
        let state = &mut self.buttons[button.index()];
        if down && !state.down {
            state.pressed_at = Some(position);
        }
        if !down && state.down {
            state.released = true;
        }
        state.down = down;
    }

    /// `button` went up over another window: its press ends here too, the pointer staying where
    /// this window saw it last. Returns whether the button was down here.
    pub fn button_released_elsewhere(&mut self, button: PointerButton) -> bool {
        let state = &mut self.buttons[button.index()];
        let was_down = core::mem::take(&mut state.down);
        state.released |= was_down;
        was_down
    }

    /// The primary button went down or up at `position` (see [`Input::button`]).
    pub fn primary_button(&mut self, down: bool, position: Vec2) {
        self.button(PointerButton::Primary, down, position);
    }

    /// The wheel turned by `delta` notches (fractions for touchpads): positive `y` away from
    /// the user, positive `x` to the right. Turns add up until the frame ends.
    pub fn scrolled(&mut self, delta: Vec2) {
        self.wheel += delta;
    }

    /// The modifier keys held now.
    pub fn set_modifiers(&mut self, modifiers: Modifiers) {
        self.modifiers = modifiers;
    }

    /// `key` went down or up; repeats are not presses. What records shortcuts reads them
    /// ([`Input::keys_pressed`]); everything else goes through the keymap's actions.
    pub fn key(&mut self, key: Key, down: bool) {
        if down {
            self.keys.press(key);
        } else {
            self.keys.release(key);
        }
    }

    /// A mouse button went down or up, whichever it is; [`Input::button`] tells components
    /// about the three they react to. What records shortcuts reads the presses
    /// ([`Input::mouse_buttons_pressed`]).
    pub fn mouse_button(&mut self, button: MouseButton, down: bool) {
        if down {
            self.mouse.press(button);
        }
    }

    /// The mouse buttons that went down during the frame, in order.
    pub fn mouse_buttons_pressed(&self) -> impl Iterator<Item = MouseButton> + '_ {
        self.mouse.pressed.iter().flatten().copied()
    }

    /// The keys that went down during the frame, in order.
    pub fn keys_pressed(&self) -> impl Iterator<Item = Key> + '_ {
        self.keys.pressed.iter().flatten().copied()
    }

    /// The keys held down now, in the order they went down.
    pub fn keys_held(&self) -> impl Iterator<Item = Key> + '_ {
        self.keys.held.iter().flatten().copied()
    }

    /// The keymap triggered `action`, by a key or a button.
    pub fn trigger(&mut self, action: &'static ActionDef) {
        self.trigger_by(action, Amount::Once);
    }

    /// The keymap triggered `action` with `amount`: the wheel's notches or the pinch's scale.
    pub fn trigger_by(&mut self, action: &'static ActionDef, amount: Amount) {
        self.actions.push(action, self.typed.len, amount);
    }

    /// Sets the time of the frame about to be drawn, measured from a fixed moment (the
    /// application's start): delays and animations count from it.
    pub fn set_time(&mut self, time: Duration) {
        self.time = time;
    }

    /// The time of this frame (see [`Input::set_time`]).
    pub fn time(&self) -> Duration {
        self.time
    }

    /// Forgets the presses, releases, wheel turns and actions reported to the frame that just
    /// ended.
    pub fn end_frame(&mut self) {
        *self = self.settled();
    }

    /// The same pointer, buttons held and modifiers, without this frame's presses, releases,
    /// wheel turns and actions.
    ///
    /// When a frame changes what components look like (a field edits a token, a card
    /// switches the theme), draw it again with this input: components show the new state in
    /// the same frame, without handling anything twice.
    #[must_use]
    pub fn settled(&self) -> Self {
        let mut settled = Self {
            motion: Vec2::ZERO,
            wheel: Vec2::ZERO,
            typed: Typed::default(),
            actions: Actions::default(),
            keys: Keys {
                pressed: [None; Keys::CAPACITY],
                ..self.keys
            },
            mouse: Buttons::default(),
            touches: self.touches.settled(),
            ..*self
        };
        for state in &mut settled.buttons {
            state.pressed_at = None;
            state.released = false;
        }
        settled
    }

    /// Where the pointer is, if it is over the window.
    pub fn pointer(&self) -> Option<Vec2> {
        self.pointer
    }

    /// The finger `finger` touched the screen at `position`.
    pub fn touched(&mut self, finger: u64, position: Vec2) {
        self.touches.touched(finger, position);
    }

    /// The finger `finger` moved to `position`: with another finger down, their gesture pans
    /// and spreads ([`Input::touch_moved`], [`Input::touch_spread`]).
    pub fn finger_moved(&mut self, finger: u64, position: Vec2) {
        self.touches.moved_to(finger, position);
    }

    /// The finger `finger` left the screen.
    pub fn lifted(&mut self, finger: u64) {
        self.touches.lifted(finger);
    }

    /// The system reported a pinch: while two or more fingers stay down, it zooms, and their
    /// spread does not.
    pub fn system_pinched(&mut self) {
        self.touches.pinched();
    }

    /// How many fingers are on the screen.
    pub fn touch_count(&self) -> usize {
        self.touches.count()
    }

    /// The middle of the fingers on the screen, if any.
    pub fn touch_middle(&self) -> Option<Vec2> {
        self.touches.middle()
    }

    /// How far the middle of two or more fingers moved since the last frame.
    pub fn touch_moved(&self) -> Vec2 {
        self.touches.moved()
    }

    /// How much two or more fingers spread apart since the last frame: above 1 apart, 1
    /// without a gesture or when the system reports the pinch.
    pub fn touch_spread(&self) -> f32 {
        self.touches.spread()
    }

    /// `true` while `button` is down.
    pub fn is_button_down(&self, button: PointerButton) -> bool {
        self.buttons[button.index()].down
    }

    /// Where `button` went down since the last frame, if it did.
    pub fn button_pressed_at(&self, button: PointerButton) -> Option<Vec2> {
        self.buttons[button.index()].pressed_at
    }

    /// `true` when `button` went up since the last frame.
    pub fn button_released(&self, button: PointerButton) -> bool {
        self.buttons[button.index()].released
    }

    /// `true` while the primary button is down.
    pub fn is_down(&self) -> bool {
        self.is_button_down(PointerButton::Primary)
    }

    /// Where the primary button went down since the last frame, if it did.
    pub fn pressed_at(&self) -> Option<Vec2> {
        self.button_pressed_at(PointerButton::Primary)
    }

    /// `true` when the primary button went up since the last frame.
    pub fn released(&self) -> bool {
        self.button_released(PointerButton::Primary)
    }

    /// `true` when any button went down since the last frame.
    pub fn any_pressed(&self) -> bool {
        PointerButton::ALL
            .iter()
            .any(|button| self.button_pressed_at(*button).is_some())
    }

    /// `true` when something happened since the last frame besides pointer moves: a button
    /// went down or up, the wheel turned, or the keymap triggered an action. Such a frame may
    /// change what parts drawn before the change show.
    pub fn has_events(&self) -> bool {
        self.any_pressed()
            || PointerButton::ALL
                .iter()
                .any(|button| self.button_released(*button))
            || self.wheel != Vec2::ZERO
            || self.typed.len > 0
            || self.actions.len > 0
            || self.keys.pressed.iter().any(Option::is_some)
    }

    /// How far the pointer moved since the last frame, in logical pixels: the drag of a
    /// locked pointer.
    pub fn motion(&self) -> Vec2 {
        self.motion
    }

    /// The text typed since the last frame.
    pub fn text(&self) -> &str {
        self.typed.as_str()
    }

    /// The wheel turns since the last frame, in notches.
    pub fn wheel(&self) -> Vec2 {
        self.wheel
    }

    /// The modifier keys held.
    pub fn modifiers(&self) -> Modifiers {
        self.modifiers
    }

    /// `true` when the keymap triggered `action` since the last frame.
    pub fn triggered(&self, action: &ActionDef) -> bool {
        self.actions.iter().any(|triggered| triggered == action)
    }

    /// The actions triggered since the last frame, in order.
    pub fn actions(&self) -> impl Iterator<Item = &'static ActionDef> + '_ {
        self.actions.iter()
    }

    /// The actions triggered since the last frame, in order, each with the length of
    /// [`Input::text`] when it came: what was typed before it is `text()[..at]`.
    pub fn actions_in_text(&self) -> impl Iterator<Item = (&'static ActionDef, usize)> + '_ {
        self.actions.iter_typed()
    }

    /// How much each trigger of `action` since the last frame asked, in order: none when it
    /// was not triggered.
    pub fn amounts(&self, action: &'static ActionDef) -> impl Iterator<Item = Amount> + '_ {
        self.actions.amounts(action.id)
    }
}

#[cfg(test)]
mod tests {
    use koebi_core::input::Key;
    use koebi_input::{Context, Shortcut};

    use super::*;

    const AT: Vec2 = Vec2::new(4.0, 2.0);

    static CLOSE: ActionDef = ActionDef {
        id: "test.close",
        label: "Close",
        description: "Closes.",
        context: Context::new("test"),
        defaults: &[Shortcut::key(Key::Escape)],
        repeats: false,
        when: None,
        hint: None,
    };

    static OPEN: ActionDef = ActionDef {
        id: "test.open",
        label: "Open",
        description: "Opens.",
        context: Context::new("test"),
        defaults: &[Shortcut::key(Key::O)],
        repeats: false,
        when: None,
        hint: None,
    };

    #[test]
    fn repeated_wheel_turns_and_pinches_add_up_into_one_trigger() {
        let mut input = Input::new();
        input.trigger_by(&CLOSE, Amount::Notches(0.25));
        input.trigger_by(&CLOSE, Amount::Notches(0.5));
        input.trigger(&OPEN);
        input.trigger_by(&CLOSE, Amount::Scale(1.5));
        input.trigger_by(&CLOSE, Amount::Scale(2.0));
        input.trigger(&CLOSE);
        let amounts: Vec<Amount> = input.amounts(&CLOSE).collect();
        assert_eq!(
            amounts,
            [Amount::Notches(0.75), Amount::Scale(3.0), Amount::Once]
        );
        assert_eq!(input.amounts(&OPEN).collect::<Vec<_>>(), [Amount::Once]);
        assert_eq!(input.actions().count(), 4);
        input.end_frame();
        assert_eq!(input.amounts(&CLOSE).count(), 0);
    }

    #[test]
    fn keys_pressed_last_one_frame_and_keys_held_until_released() {
        let mut input = Input::new();
        input.key(Key::Space, true);
        input.key(Key::G, true);
        assert_eq!(
            input.keys_pressed().collect::<Vec<_>>(),
            [Key::Space, Key::G]
        );
        assert!(input.has_events());
        input.end_frame();
        assert_eq!(input.keys_pressed().count(), 0);
        assert_eq!(input.keys_held().collect::<Vec<_>>(), [Key::Space, Key::G]);
        input.key(Key::Space, false);
        assert_eq!(input.keys_held().collect::<Vec<_>>(), [Key::G]);
        // A key pressed twice in a frame counts once.
        input.key(Key::A, true);
        input.key(Key::A, false);
        input.key(Key::A, true);
        assert_eq!(input.keys_pressed().collect::<Vec<_>>(), [Key::A]);
        assert!(!input.settled().has_events());
    }

    #[test]
    fn presses_and_releases_last_one_frame() {
        let mut input = Input::new();
        input.primary_button(true, AT);
        assert_eq!((input.pressed_at(), input.is_down()), (Some(AT), true));
        input.end_frame();
        assert_eq!((input.pressed_at(), input.is_down()), (None, true));
        input.primary_button(false, AT);
        assert!(input.released() && !input.is_down());
        input.end_frame();
        assert!(!input.released());
    }

    #[test]
    fn a_quick_click_reports_both_transitions() {
        let mut input = Input::new();
        input.primary_button(true, AT);
        input.primary_button(false, AT);
        assert_eq!(input.pressed_at(), Some(AT));
        assert!(input.released() && !input.is_down());
    }

    #[test]
    fn buttons_are_tracked_separately() {
        let mut input = Input::new();
        input.button(PointerButton::Secondary, true, AT);
        assert_eq!(input.button_pressed_at(PointerButton::Secondary), Some(AT));
        assert_eq!(input.pressed_at(), None);
        assert!(input.any_pressed() && !input.is_down());
        input.button(PointerButton::Middle, true, AT);
        input.end_frame();
        assert!(!input.any_pressed());
        assert!(input.is_button_down(PointerButton::Middle));
        input.button(PointerButton::Secondary, false, AT);
        assert!(input.button_released(PointerButton::Secondary));
        assert!(!input.button_released(PointerButton::Middle));
    }

    #[test]
    fn settled_input_keeps_the_pointer_but_not_the_transitions() {
        let mut input = Input::new();
        input.primary_button(true, AT);
        input.scrolled(Vec2::new(0.0, 1.0));
        input.scrolled(Vec2::new(0.5, 1.0));
        input.trigger(&CLOSE);
        input.set_modifiers(Modifiers::LEFT_SHIFT);
        assert_eq!(input.wheel(), Vec2::new(0.5, 2.0));
        assert!(input.triggered(&CLOSE));
        let settled = input.settled();
        assert_eq!((settled.pressed_at(), settled.is_down()), (None, true));
        assert_eq!(settled.pointer(), Some(AT));
        assert_eq!(settled.wheel(), Vec2::ZERO);
        assert!(!settled.triggered(&CLOSE));
        assert_eq!(settled.modifiers(), Modifiers::LEFT_SHIFT);
        input.primary_button(false, AT);
        assert!(!input.settled().released());
    }

    #[test]
    fn a_release_over_another_window_ends_the_press() {
        let mut input = Input::new();
        assert!(!input.button_released_elsewhere(PointerButton::Primary));
        assert!(!input.released());
        input.primary_button(true, AT);
        input.end_frame();
        assert!(input.button_released_elsewhere(PointerButton::Primary));
        assert!(input.released() && !input.is_down());
        assert_eq!(input.pointer(), Some(AT));
        // The next press counts: a button still held would swallow it.
        input.end_frame();
        input.primary_button(true, AT);
        assert_eq!(input.pressed_at(), Some(AT));
    }

    #[test]
    fn a_release_without_a_press_is_ignored() {
        let mut input = Input::new();
        input.primary_button(false, AT);
        assert!(!input.released());
        assert_eq!(input.pointer(), Some(AT));
        input.pointer_left();
        assert_eq!(input.pointer(), None);
    }

    #[test]
    fn actions_beyond_the_capacity_are_dropped() {
        let mut input = Input::new();
        for _ in 0..MAX_ACTIONS + 3 {
            input.trigger(&CLOSE);
        }
        assert_eq!(input.actions().count(), MAX_ACTIONS);
        input.end_frame();
        assert_eq!(input.actions().count(), 0);
    }

    #[test]
    fn motion_and_typed_text_add_up_until_the_frame_ends() {
        let mut input = Input::new();
        input.pointer_moved_by(Vec2::new(2.0, -1.0));
        input.pointer_moved_by(Vec2::new(3.0, 1.0));
        input.typed("1.5");
        input.typed("\u{b0}");
        assert_eq!(input.motion(), Vec2::new(5.0, 0.0));
        assert_eq!(input.text(), "1.5\u{b0}");
        assert!(input.has_events());
        input.end_frame();
        assert_eq!((input.motion(), input.text()), (Vec2::ZERO, ""));
        // Text past the capacity is dropped whole characters at a time.
        input.typed(&"\u{e9}".repeat(200));
        assert_eq!(input.text().len(), 256);
        assert!(input.text().chars().all(|c| c == '\u{e9}'));
    }
}
