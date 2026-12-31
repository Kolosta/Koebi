//! [`Ui`]: one frame of immediate-mode interface, and the interaction state between frames.
//!
//! The interface keeps what it routes (regions, clips, the press, what it asks of the platform)
//! in the window's logical pixels, and maps what components give in the local units of a
//! zoomable space ([`Ui::space`]) as they give it.

#![expect(
    clippy::disallowed_methods,
    reason = "the interface's core reads the input in window units, which components may not"
)]

use core::time::Duration;

use koebi_core::input::CursorShape;
use koebi_core::{Rect, Vec2};
use koebi_input::{ActionDef, Context};
use koebi_render::{Corners, Scene};
use koebi_text::{Fonts, TextLine};

use crate::id::WidgetId;
use crate::input::{Input, PointerButton};
use crate::routing::{Layer, Region, Regions};
use crate::style::Styles;
use crate::widgets::{Keyboard, NumberState, TextState, TooltipState};

/// What must outlive a frame: the widget that holds the pointer, where it took it, and the
/// regions of the last frame, which decide what is under the pointer.
///
/// Keep one per window and pass it to every [`Ui`].
#[derive(Clone, Debug, Default)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "independent facts, each kept for the last frame and for the frame being built"
)]
pub struct UiState {
    active: Option<WidgetId>,
    /// Pointer position when the active widget was pressed.
    press_origin: Vec2,
    /// When the active widget was pressed, and when it repeats next while held.
    press_time: Duration,
    next_repeat: Option<Duration>,
    /// The last press, by widget, time and place: the next press on it soon after, near the
    /// same place, completes a double click.
    last_press: Option<(WidgetId, Duration, Vec2)>,
    /// Whether the active widget took part in the current frame.
    active_seen: bool,
    /// The press ran its action and its widget is gone, the button still down: until its
    /// release it hovers, presses and drags nothing of what lies there now.
    spent: bool,
    /// Where the primary button went down, for this frame's components.
    press: Option<Vec2>,
    /// A press that ended the edit of a text field elsewhere, and its widget: it acts in the next
    /// frame, once what was typed is applied, whatever the order they are drawn in.
    late_press: Option<(Vec2, WidgetId)>,
    /// The regions of the last complete frame, and of the frame being built.
    previous: Regions,
    current: Regions,
    /// The labels cut short in the last complete frame, and in the frame being built: a label
    /// under the pointer shows its whole text in a tooltip ([`Ui::label`]).
    pub(crate) truncated: Truncated,
    truncated_previous: Truncated,
    /// The widget on top under the pointer, and under the press, resolved when a frame starts.
    hovered: Option<WidgetId>,
    press_target: Option<WidgetId>,
    /// The widget on top where the secondary button went down.
    secondary_target: Option<WidgetId>,
    cursor: CursorShape,
    /// Contexts that take the keyboard whatever the pointer is over (an open menu), from the
    /// last complete frame and from the frame being built, innermost last.
    grabs: Vec<Context>,
    grabbing: Vec<Context>,
    /// Contexts whose shortcuts come first wherever the pointer is, before those under it, the
    /// pointer staying free (a session: [`Ui::lead`]), from the last complete frame and from the
    /// frame being built, innermost last.
    leads: Vec<Context>,
    leading: Vec<Context>,
    /// A component takes the wheel with the modifiers held ([`Ui::claim_wheel`]), in the last
    /// complete frame and in the frame being built.
    wheel_claimed: bool,
    wheel_claiming: bool,
    /// Something holds the pointer without being a widget ([`Ui::hold_pointer`]), in the last
    /// complete frame and in the frame being built.
    holding: bool,
    holding_next: bool,
    /// Physical pixels per logical pixel of the window.
    scale_factor: Option<f32>,
    /// Whose keyboard keys are named for.
    keyboard: Keyboard,
    /// The fonts labels are laid out with, the lines laid out so far (labels and widths come
    /// from it, shaped once), a line reused for text being edited and a block for each
    /// paragraph.
    pub(crate) fonts: Fonts,
    pub(crate) lines: koebi_text::LineCache,
    pub(crate) line: TextLine,
    pub(crate) block: koebi_text::TextBlock,
    /// When the last frame wants to be drawn again, if it does.
    redraw_at: Option<Duration>,
    /// What the frame being built asks of the platform: a locked pointer and where it comes
    /// back, and text input in an area.
    pointer_lock: Option<Vec2>,
    text_area: Option<Rect>,
    /// Actions components used this frame ([`Ui::consume`]).
    consumed: Vec<&'static ActionDef>,
    /// The widget under the pointer for tooltips, and the last tooltip shown.
    pub(crate) tooltip: TooltipState,
    /// The text field editing text, the fields' order, and the clipboard exchanges.
    pub(crate) text: TextState,
    /// The number field being dragged or typed.
    pub(crate) number: NumberState,
    /// Where the frame being built wants the pixels of the screen read back (an eyedropper),
    /// in logical pixels, and the pixels read back last.
    pixels_wanted: Option<Vec2>,
    screen_pixels: Option<ScreenPixels>,
    /// The application cannot read its frames back: eyedroppers do not show.
    screen_unreadable: bool,
    /// This window's part of a session picking a color on the screen.
    pub(crate) pick: crate::screen_pick::PickState,
    /// The window's area in logical pixels, which tooltips stay inside.
    window: Option<Rect>,
}

/// Pixels of a frame the window showed, read back for an eyedropper: gamma-encoded RGBA, row by
/// row from the top left, positions in physical pixels.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ScreenPixels {
    /// The top left pixel's place in the window.
    pub origin: (u32, u32),
    /// The pixel asked for, under the pointer when it was read: the middle of the square, but
    /// at the window's edges, where the square stays inside.
    pub center: (u32, u32),
    /// Width and height, in pixels.
    pub width: u32,
    /// Height, in pixels.
    pub height: u32,
    /// The pixels.
    pub pixels: Vec<[u8; 4]>,
}

impl ScreenPixels {
    /// The pixel at `(x, y)` of the window, if the square read back holds it.
    pub fn at(&self, x: u32, y: u32) -> Option<[u8; 4]> {
        let column = x.checked_sub(self.origin.0)?;
        let row = y.checked_sub(self.origin.1)?;
        if column >= self.width || row >= self.height {
            return None;
        }
        let index =
            usize::try_from(u64::from(row) * u64::from(self.width) + u64::from(column)).ok()?;
        self.pixels.get(index).copied()
    }
}

/// The side, in physical pixels, of the square of the screen an eyedropper reads around the
/// pointer: what its magnifier shows.
pub const EYEDROPPER_PIXELS: u32 = 11;

impl UiState {
    /// Where the last frame wanted the screen read back (logical pixels), once: the
    /// application copies [`EYEDROPPER_PIXELS`] around it from the frame it presents, and
    /// gives them back with [`UiState::set_screen_pixels`].
    pub fn take_pixels_wanted(&mut self) -> Option<Vec2> {
        self.pixels_wanted.take()
    }

    /// The pixels the application read back from a frame the window showed.
    pub fn set_screen_pixels(&mut self, pixels: ScreenPixels) {
        self.screen_pixels = Some(pixels);
    }

    /// Forgets the pixels read back: a session picking starts or ends.
    pub(crate) fn forget_pixels(&mut self) {
        self.screen_pixels = None;
    }

    /// The window's area in logical pixels: tooltips stay inside it. Set it every frame,
    /// before building the interface.
    pub fn set_window(&mut self, area: Rect) {
        self.window = Some(area);
    }

    /// The window's area, once set.
    pub(crate) fn window(&self) -> Option<Rect> {
        self.window
    }

    /// Where the application writes the pixels it read back, in place: they count as read
    /// from now on, and their vector is reused from one read to the next.
    pub fn screen_pixels_to_fill(&mut self) -> &mut ScreenPixels {
        self.screen_pixels.get_or_insert_with(ScreenPixels::default)
    }

    /// Whether the application can read its frames back; eyedroppers show only when it can.
    /// Assumed until told otherwise.
    pub fn set_screen_readable(&mut self, readable: bool) {
        self.screen_unreadable = !readable;
    }

    /// Nothing holds the pointer.
    pub fn new() -> Self {
        Self::default()
    }

    /// The texts of the labels the last complete frame cut short with an ellipsis, in the
    /// order they were drawn. An interface built from measured widths cuts none: tests check
    /// screens with it.
    pub fn truncated_labels(&self) -> impl Iterator<Item = &str> {
        self.truncated_previous.texts()
    }

    /// The widget whose tooltip shows, if any. Tests check that help appears with it.
    pub fn tooltip_shown(&self) -> Option<WidgetId> {
        self.tooltip.shown.map(|shown| shown.widget)
    }

    /// Where widget `id` lay on the last complete frame, clipped as the pointer finds it; the
    /// last of its rectangles when it registered several. Tests press and drag widgets they did
    /// not lay out themselves with it.
    pub fn widget_rect(&self, id: WidgetId) -> Option<Rect> {
        self.previous.of_widget(id).map(|region| region.rect)
    }

    /// When the last frame asked to be drawn again (an animation, a delay running out), on the
    /// time scale of [`Input::time`]: the application redraws then, even without input.
    pub fn redraw_at(&self) -> Option<Duration> {
        self.redraw_at
    }

    /// Sets the fonts labels are laid out with: the collection the renderer rasterizes
    /// glyphs from. Without fonts, labels draw nothing.
    pub fn set_fonts(&mut self, fonts: Fonts) {
        self.fonts = fonts;
        self.lines.clear();
    }

    /// Sets the physical pixels per logical pixel of the window, for what is drawn on whole
    /// physical pixels.
    pub fn set_scale_factor(&mut self, scale: f32) {
        self.scale_factor = Some(scale);
    }

    /// Names keys as `keyboard` does: the platform's keyboard by default.
    pub fn set_keyboard(&mut self, keyboard: Keyboard) {
        self.keyboard = keyboard;
    }

    /// Whose keyboard keys are named for.
    pub fn keyboard(&self) -> Keyboard {
        self.keyboard
    }

    /// The physical pixels per logical pixel of the window: 1 until the application tells.
    pub fn scale_factor(&self) -> f32 {
        self.scale_factor
            .filter(|scale| *scale > 0.0)
            .unwrap_or(1.0)
    }

    /// What lies above the widget `widget` and inside its rectangle in the last complete frame,
    /// replacing the content of `rects`: what takes the pointer before it, like the controls on
    /// the bar of an application.
    pub fn covering(&self, widget: WidgetId, rects: &mut Vec<Rect>) {
        self.previous.covering(widget, rects);
    }

    /// Where the pointer comes back when its lock is released, while the last frame asked for
    /// a locked pointer ([`Ui::lock_pointer`]): the application locks it then, and releases it
    /// (moving it to the last position given) once frames stop asking.
    pub fn pointer_lock(&self) -> Option<Vec2> {
        self.pointer_lock
    }

    /// Where text is edited, while the last frame asked for text input ([`Ui::text_input`]):
    /// the application starts text input then (showing the on-screen keyboard of touch
    /// devices), and stops it once frames stop asking.
    pub fn text_input_area(&self) -> Option<Rect> {
        self.text_area
    }

    /// Text a field copied during the last frame (copy or cut): the application puts it on
    /// the clipboard.
    pub fn copied_text(&self) -> Option<&str> {
        self.text.copied.as_deref()
    }

    /// `true` when a field asked for the clipboard's text during the last frame: the
    /// application reads it and gives it with [`UiState::set_pasted_text`] before the next
    /// frame.
    pub fn paste_requested(&self) -> bool {
        self.text.paste_requested
    }

    /// The clipboard's text, answering [`UiState::paste_requested`]: the field editing text
    /// inserts it during the next frame.
    pub fn set_pasted_text(&mut self, text: String) {
        self.text.pasted = Some(text);
    }

    /// `true` while a text field edits text.
    pub fn is_editing_text(&self) -> bool {
        self.text.session.is_some()
    }

    /// The widget that holds the pointer: pressed, and not released yet.
    pub fn active(&self) -> Option<WidgetId> {
        self.active
    }

    /// The widget on top under the pointer when the frame started.
    pub fn hovered(&self) -> Option<WidgetId> {
        self.hovered
    }

    /// The cursor the interface asks for: the one of the widget that holds the pointer, or of
    /// what is on top under it.
    pub fn cursor(&self) -> CursorShape {
        self.cursor
    }

    /// The shortcut contexts under `point` in the last complete frame, innermost first,
    /// replacing the content of `chain` (pass the same vector every time: no allocation).
    pub fn contexts_at(&self, point: Vec2, chain: &mut Vec<Context>) {
        self.previous.contexts_at(point, chain);
    }

    /// `true` while an action is in progress: a widget holds the pointer (a drag), something
    /// else does ([`Ui::hold_pointer`]), or a part of the interface grabs the input
    /// ([`Ui::grab`]: an open menu). For as long as it lasts, inputs only concern the action.
    pub fn is_action_in_progress(&self) -> bool {
        self.is_pointer_held() || !self.grabs.is_empty()
    }

    /// `true` while a widget or something else holds the pointer.
    fn is_pointer_held(&self) -> bool {
        self.active.is_some() || self.spent || self.holding
    }

    /// Where the press a widget took began, in the window's logical pixels, until its release,
    /// the widget still there or not.
    pub(crate) fn held_press(&self) -> Option<Vec2> {
        (self.active.is_some() || self.spent).then_some(self.press_origin)
    }

    /// Where the primary button went down, for this frame's components, in the window's logical
    /// pixels.
    pub(crate) const fn press(&self) -> Option<Vec2> {
        self.press
    }

    /// The chain of contexts an input event at `point` goes through, innermost first: during an
    /// action only its own ([`Ui::grab`]), the pointer being nowhere for shortcuts; otherwise
    /// the contexts that lead ([`Ui::lead`]), then those under the point.
    pub fn chain_at(&self, point: Option<Vec2>, chain: &mut Vec<Context>) {
        chain.clear();
        if self.is_action_in_progress() {
            chain.extend(self.grabs.iter().rev());
            return;
        }
        if let Some(point) = point {
            self.previous.contexts_at(point, chain);
        }
        if !self.leads.is_empty() {
            chain.splice(0..0, self.leads.iter().rev().copied());
        }
    }
}

/// The visual state of a component.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum WidgetState {
    /// At rest.
    #[default]
    Normal,
    /// Under the pointer.
    Hovered,
    /// Held down by the pointer.
    Pressed,
}

/// What happened to a component this frame.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "independent facts that callers test one by one, as `response.clicked`"
)]
pub struct Response {
    /// The component is on top under the pointer, and no other component holds the pointer.
    pub hovered: bool,
    /// The primary button went down on the component this frame.
    pub pressed: bool,
    /// The component holds the pointer: it was pressed and is not released yet.
    pub held: bool,
    /// The component's action fired: on the press for the components that act on press, which
    /// is the rule. From [`Ui::interact`] itself, the pointer was released over the component
    /// after pressing it: what a drag source acts on, others reading `pressed`.
    pub clicked: bool,
    /// The secondary button went down on the component this frame: open its context menu.
    pub secondary_pressed: bool,
    /// This press followed another one on the component within the double-click time and the
    /// drag threshold: the second press of a double click (platforms report double clicks on
    /// the press).
    pub double_clicked: bool,
    /// The component let go of the pointer this frame: a click or the end of a drag.
    pub released: bool,
    /// The component changed its value this frame.
    pub changed: bool,
    /// How far the pointer moved since the press, while the component holds it, in local
    /// units: divided by the scale of the space it lies in.
    pub drag_delta: Vec2,
}

impl Response {
    /// The visual state of a push button: pressed while held under the pointer, hovered, or
    /// normal.
    pub fn state(&self) -> WidgetState {
        match (self.held, self.hovered) {
            (true, true) => WidgetState::Pressed,
            (_, true) => WidgetState::Hovered,
            _ => WidgetState::Normal,
        }
    }

    /// The visual state of a dragged component: pressed for the whole drag, wherever the
    /// pointer goes.
    pub fn drag_state(&self) -> WidgetState {
        if self.held {
            WidgetState::Pressed
        } else {
            self.state()
        }
    }

    /// Combines the responses of the parts of one component.
    #[must_use]
    pub(crate) fn merge(self, part: Self) -> Self {
        Self {
            hovered: self.hovered || part.hovered,
            pressed: self.pressed || part.pressed,
            held: self.held || part.held,
            clicked: self.clicked || part.clicked,
            secondary_pressed: self.secondary_pressed || part.secondary_pressed,
            double_clicked: self.double_clicked || part.double_clicked,
            released: self.released || part.released,
            changed: self.changed || part.changed,
            drag_delta: if self.held {
                self.drag_delta
            } else {
                part.drag_delta
            },
        }
    }
}

/// A label cut short, for its tooltip.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct CutLabel {
    pub(crate) id: WidgetId,
    /// What shows of it, its clip applied.
    pub(crate) rect: Rect,
    pub(crate) layer: Layer,
    /// Its text, in [`Truncated::text`].
    text: core::ops::Range<usize>,
}

/// The labels of a frame cut short, their texts one after the other: the storage stays from
/// frame to frame.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Truncated {
    labels: Vec<CutLabel>,
    text: String,
}

impl Truncated {
    fn clear(&mut self) {
        self.labels.clear();
        self.text.clear();
    }

    pub(crate) fn push(&mut self, id: WidgetId, rect: Rect, layer: Layer, text: &str) {
        let start = self.text.len();
        self.text.push_str(text);
        self.labels.push(CutLabel {
            id,
            rect,
            layer,
            text: start..self.text.len(),
        });
    }

    /// The label drawn last under `point`, on `floor` or above it: the layer of what is on top
    /// there.
    fn under(&self, point: Vec2, floor: Option<Layer>) -> Option<WidgetId> {
        self.labels
            .iter()
            .rev()
            .find(|label| {
                label.rect.contains(point) && floor.is_none_or(|floor| label.layer >= floor)
            })
            .map(|label| label.id)
    }

    fn texts(&self) -> impl Iterator<Item = &str> {
        self.labels
            .iter()
            .filter_map(|label| self.text.get(label.text.clone()))
    }
}

/// One frame of interface: components draw into a [`Scene`] and react to the [`Input`].
///
/// Create one per frame, call components on it, then drop it: dropping ends the frame for
/// the [`UiState`]. What is on top under the pointer receives it: the highest [`Layer`], then
/// the component drawn last (see [`crate::Layer`]); nothing under it is hovered or clicked.
///
/// Components work in the local units of the space they are drawn in ([`Ui::space`]): every
/// rectangle given to `Ui`, and every position it gives back (the pointer, drags, the clip),
/// is in those units. The exceptions say so: the `bounds` that keep menus, popups and pickers
/// inside the window, and the areas of the workspace and of a screen pick, which fill it, are
/// in the window's logical pixels.
#[derive(Debug)]
pub struct Ui<'a> {
    pub(crate) scene: &'a mut Scene,
    styles: &'a Styles,
    input: &'a Input,
    pub(crate) state: &'a mut UiState,
    layer: Layer,
    /// The innermost zone being drawn, by region index.
    zone: Option<u32>,
    /// Regions are clipped to this rectangle, in the window's logical pixels.
    pub(crate) clip: Option<Rect>,
    /// How many collapsible panels hold what is being drawn: the level a panel shown now takes.
    pub(crate) panel_depth: u8,
    /// Where the backgrounds of the panel holding what is being drawn start and end: a panel
    /// nested in it spans them, whatever its indent.
    pub(crate) panel_span: Option<(f32, f32)>,
    /// Whether what is being drawn takes no press ([`Ui::inert`]).
    pub(crate) inert: bool,
    /// Whether what is being drawn waits for another action ([`Ui::wait_while`]).
    pub(crate) waiting: bool,
}

impl<'a> Ui<'a> {
    /// Starts a frame. Clear the scene first, as components only add to it.
    pub fn new(
        scene: &'a mut Scene,
        styles: &'a Styles,
        input: &'a Input,
        state: &'a mut UiState,
    ) -> Self {
        state.active_seen = false;
        state.current.clear();
        let topmost = |point: Option<Vec2>| {
            point
                .and_then(|point| state.previous.topmost(point))
                .and_then(|(_, region)| region.widget)
        };
        state.hovered = topmost(input.pointer());
        state.truncated.clear();
        // A label cut short under the pointer, on top of what lies there, shows its whole
        // text: the tooltip follows it rather than the widget below.
        let cut_label = input.pointer().and_then(|point| {
            let floor = state
                .previous
                .topmost(point)
                .map(|(_, region)| region.layer);
            state.truncated_previous.under(point, floor)
        });
        let dismiss = input.any_pressed() || input.wheel() != Vec2::ZERO;
        state.tooltip.update(
            cut_label.or(state.hovered),
            input.pointer(),
            dismiss,
            styles.input.drag_threshold,
            input.time(),
        );
        if !input.is_down() || input.pressed_at().is_some() {
            state.spent = false;
        }
        let editing = state.text.session.as_ref().map(|session| session.id);
        let late = state.late_press.take();
        // The end of the edit may have moved what was pressed: the press stays its widget's.
        let (mut press, mut target) = match (input.pressed_at(), late) {
            (None, Some((at, target))) => (Some(at), Some(target)),
            (at, _) => (at, topmost(at)),
        };
        if let (Some(at), Some(field)) = (input.pressed_at(), editing)
            && let Some(pressed) = target.filter(|target| *target != field)
        {
            state.late_press = Some((at, pressed));
            (press, target) = (None, None);
        }
        state.press = press;
        // While the pointer is held, a press of another button reaches nothing but what holds
        // it, and it stays that way until its release: it never starts anything later.
        let held = state.is_pointer_held();
        let holder = state.active;
        let reach = |target: Option<WidgetId>| target.filter(|_| !held || target == holder);
        state.press_target = reach(target);
        state.secondary_target = reach(topmost(input.button_pressed_at(PointerButton::Secondary)));
        state.grabbing.clear();
        state.leading.clear();
        state.holding_next = false;
        state.wheel_claiming = false;
        state.redraw_at = None;
        state.pointer_lock = None;
        // The end of a number field's drag asks every pass drawn with its input to keep the
        // pointer where it comes back (the application may draw a frame twice).
        if let Some((at, time)) = state.number.release {
            if time == input.time() {
                state.pointer_lock = Some(at);
            } else {
                state.number.release = None;
            }
        }
        state.text_area = None;
        state.consumed.clear();
        state.text.begin_frame();
        state.number.begin_frame();
        // What the scene draws thinner than a pixel, or too small to see, is judged in the
        // window's pixels.
        scene.set_scale_factor(state.scale_factor());
        Self {
            scene,
            styles,
            input,
            state,
            layer: Layer::BASE,
            zone: None,
            clip: None,
            panel_depth: 0,
            panel_span: None,
            inert: false,
            waiting: false,
        }
    }

    /// The styles components draw with.
    pub fn styles(&self) -> &'a Styles {
        self.styles
    }

    /// The input of this frame.
    pub fn input(&self) -> &'a Input {
        self.input
    }

    /// `true` when the keymap triggered `action` since the last frame.
    pub fn triggered(&self, action: &ActionDef) -> bool {
        self.input.triggered(action) && !self.state.consumed.iter().any(|used| used.id == action.id)
    }

    /// How much each trigger of `action` this frame asked ([`Input::amounts`]): none when it
    /// was not triggered, or was used ([`Ui::consume`]).
    pub fn amounts(&self, action: &'static ActionDef) -> impl Iterator<Item = crate::Amount> + '_ {
        let used = self.state.consumed.iter().any(|used| used.id == action.id);
        self.input.amounts(action).filter(move |_| !used)
    }

    /// Marks `action` used this frame: components that ask after this one see it as not
    /// triggered (the menu open in a popup closes on Escape, not the popup).
    pub fn consume(&mut self, action: &'static ActionDef) {
        if !self.state.consumed.iter().any(|used| used.id == action.id) {
            self.state.consumed.push(action);
        }
    }

    /// Asks for the frame to be drawn again at `time` ([`Input::time`] scale), even without
    /// input: the end of a delay, the next step of an animation.
    pub fn request_redraw_at(&mut self, time: Duration) {
        let state = &mut *self.state;
        state.redraw_at = Some(state.redraw_at.map_or(time, |at| at.min(time)));
    }

    /// Asks for the frame to be drawn again `delay` after this one.
    pub fn request_redraw_after(&mut self, delay: Duration) {
        self.request_redraw_at(self.input.time() + delay);
    }

    /// Whose keyboard keys are named for ([`UiState::set_keyboard`]).
    pub fn keyboard(&self) -> Keyboard {
        self.state.keyboard()
    }

    /// Takes the input for an action in the next frame: an open menu, an operation in progress,
    /// a field editing text. Only the shortcuts of `context` apply, wherever the pointer is, and
    /// nothing under the pointer receives a shortcut. Call it every frame the action lasts;
    /// later grabs come first in the chain.
    pub fn grab(&mut self, context: Context) {
        self.state.grabbing.push(context);
    }

    /// Puts `context` first in the chain of the next frame, wherever the pointer is: its
    /// shortcuts come before those of what lies under the pointer, which keeps the others, and
    /// the pointer stays free. A session lasting across clicks (the object eyedropper's) keeps
    /// its keys this way while the user scrolls, pans and zooms. Call it every frame it lasts;
    /// later leads come first, and grabs ([`Ui::grab`]) replace them while they last.
    pub fn lead(&mut self, context: Context) {
        self.state.leading.push(context);
    }

    /// Holds the pointer in the next frame for an action that is not a widget's (panning a
    /// canvas with the middle button): nothing is hovered, no press reaches a component, and no
    /// shortcut applies. Widgets holding the pointer do not need it. Call it every frame it
    /// lasts.
    pub fn hold_pointer(&mut self) {
        self.state.holding_next = true;
    }

    /// Takes the wheel in the next frame from what would scroll around the pointer: a number
    /// field changing its value with Ctrl. Call it every frame the component would use it.
    pub(crate) fn claim_wheel(&mut self) {
        self.state.wheel_claiming = true;
    }

    /// `true` when a component under the pointer took the wheel in the last frame (a number
    /// field with Ctrl held over it): what scrolls, pans or zooms around it leaves the wheel's
    /// notches alone.
    pub fn is_wheel_claimed(&self) -> bool {
        self.state.wheel_claimed
    }

    /// `false` during an action ([`UiState::is_action_in_progress`]): what reads presses or the
    /// wheel straight from [`Input`] for what lies under the pointer leaves them alone then.
    pub fn pointer_is_free(&self) -> bool {
        !self.state.is_action_in_progress()
    }

    /// The widget the pointer hovers this frame: on top under it when the frame started, unless
    /// another one holds the pointer. What [`Ui::interact`] reports as hovered, known before any
    /// widget is laid out: a list settles which of its rows is lit before drawing them.
    pub fn hovered(&self) -> Option<WidgetId> {
        let held = self.state.is_pointer_held();
        self.state
            .hovered
            .filter(|id| !held || self.state.active == Some(*id))
    }

    /// The fonts labels are laid out with ([`UiState::set_fonts`]).
    pub fn fonts(&self) -> &Fonts {
        &self.state.fonts
    }

    /// The scene, for custom drawing between components.
    pub fn scene(&mut self) -> &mut Scene {
        self.scene
    }

    /// The clip in force: what components drawn now may show, in local units, `None` without
    /// one.
    pub fn clip_rect(&self) -> Option<Rect> {
        self.clip.map(|clip| self.window_space().unmap_rect(clip))
    }

    /// The layer components are drawn on.
    pub fn layer(&self) -> Layer {
        self.layer
    }

    /// Draws with `add` on `layer`, above or below what the current layer holds, whatever the
    /// drawing order: the scene draws its layers in order. A layer starts outside the clips in
    /// force: a menu opened from an area is not limited to it. [`Layer::FLOATING`] and above
    /// also start outside the spaces in force, at the window's scale and in its logical
    /// pixels: a menu opened from a zoomed node stays readable.
    pub fn on_layer<R>(&mut self, layer: Layer, add: impl FnOnce(&mut Self) -> R) -> R {
        let previous = core::mem::replace(&mut self.layer, layer);
        // Floating content starts outside the clips and the zones of what opened it: the
        // area's shortcuts, wheel and cursor stay with the area.
        let clip = self.clip.take();
        let zone = self.zone.take();
        let lifted = layer >= Layer::FLOATING;
        // An open menu or picker takes presses, whatever opened it.
        let inert = lifted && core::mem::take(&mut self.inert);
        let waiting = lifted && core::mem::take(&mut self.waiting);
        // Nor is it nested in the panel that opened it.
        let panels = lifted.then(|| {
            (
                core::mem::take(&mut self.panel_depth),
                self.panel_span.take(),
            )
        });
        self.scene.push_layer(layer.0);
        if lifted {
            self.scene.push_root_space();
        }
        let result = add(self);
        if lifted {
            self.scene.pop_space();
        }
        self.scene.pop_layer();
        if let Some((depth, span)) = panels {
            self.panel_depth = depth;
            self.panel_span = span;
        }
        self.zone = zone;
        self.clip = clip;
        self.layer = previous;
        self.inert |= inert;
        self.waiting |= waiting;
        result
    }

    /// `true` when nothing in `rect` can be seen or reached this frame: it lies outside the
    /// clip in force (scrolled out of view), and nothing holds the input (an open menu, an
    /// operation under way, text being edited), which a component there could own. What a
    /// caller would build there may then be skipped: a long page builds only what shows.
    pub fn is_hidden(&self, rect: Rect) -> bool {
        let rect = self.window_rect(rect);
        self.clip
            .is_some_and(|clip| clip.intersection(&rect).is_none())
            && self.state.grabs.is_empty()
    }

    /// `true` while a widget holds the input: one pressed and not released yet, or a text field
    /// editing text. A caller that knows none of its own menus or pickers is open may skip what
    /// lies outside the clip in force when this is `false`, whatever else holds the input (an
    /// operation under way, a menu of another part of the interface), where [`Ui::is_hidden`]
    /// skips nothing.
    pub fn is_widget_holding_input(&self) -> bool {
        self.state.active.is_some() || self.state.is_editing_text()
    }

    /// Draws with `add` clipped to `clip`, and hit tests its components only inside it (a
    /// scrolling list: rows scrolled out of view are neither drawn nor clicked).
    pub fn clipped<R>(&mut self, clip: Rect, add: impl FnOnce(&mut Self) -> R) -> R {
        let window = self.window_rect(clip);
        let window = match self.clip {
            Some(outer) => outer.intersection(&window).unwrap_or(Rect::ZERO),
            None => window,
        };
        let previous = self.clip.replace(window);
        self.scene.push_clip(clip);
        let result = add(self);
        self.scene.pop_clip();
        self.clip = previous;
        result
    }

    /// Draws what `add` draws in `styles` instead of the interface's: a preview of another
    /// theme or color vision mode, made of real components. It draws on the same scene and
    /// layer, inside the same clip, with `state` of its own (fonts and scale factor taken from
    /// this interface) and no input: what it shows never reacts, nor takes the pointer from
    /// what lies around it.
    pub fn preview<R>(
        &mut self,
        styles: &Styles,
        state: &mut UiState,
        add: impl FnOnce(&mut Ui<'_>) -> R,
    ) -> R {
        state.fonts.clone_from(&self.state.fonts);
        state.scale_factor = self.state.scale_factor;
        let input = Input::new();
        let mut preview = Ui::new(self.scene, styles, &input, state);
        preview.layer = self.layer;
        preview.clip = self.clip;
        add(&mut preview)
    }

    /// Like [`Self::clipped`], its content also cut at the corners of `clip`, each rounded by its
    /// radius: whatever draws inside disappears with them, without knowing about them. The
    /// pointer still hits the whole rectangle.
    pub fn clipped_rounded<R>(
        &mut self,
        clip: Rect,
        radii: Corners,
        add: impl FnOnce(&mut Self) -> R,
    ) -> R {
        let window = self.window_rect(clip);
        let inner = match self.clip {
            Some(outer) => outer.intersection(&window).unwrap_or(Rect::ZERO),
            None => window,
        };
        let previous = self.clip.replace(inner);
        self.scene.push_rounded_clip(clip, radii);
        let result = add(self);
        self.scene.pop_clip();
        self.clip = previous;
        result
    }

    fn register(
        &mut self,
        rect: Rect,
        widget: Option<WidgetId>,
        context: Option<Context>,
        cursor: Option<CursorShape>,
    ) -> u32 {
        let rect = self.window_rect(rect);
        let rect = match self.clip {
            Some(clip) => rect.intersection(&clip).unwrap_or(Rect::ZERO),
            None => rect,
        };
        self.state.current.push(Region {
            rect,
            layer: self.layer,
            widget,
            context,
            cursor,
            parent: self.zone,
        })
    }

    /// A zone: a part of the interface where the shortcuts of `context` apply, and that
    /// receives the pointer where no component of `add` does. Zones nest: the chain of zones
    /// under the pointer is the chain of contexts the keymap resolves, innermost first. An
    /// inert zone ([`Ui::inert`]) is none: the pointer reaches what lies beneath.
    pub fn zone<R>(&mut self, rect: Rect, context: Context, add: impl FnOnce(&mut Self) -> R) -> R {
        if self.inert {
            return add(self);
        }
        let index = self.register(rect, None, Some(context), None);
        let outer = self.zone.replace(index);
        let result = add(self);
        self.zone = outer;
        result
    }

    /// Like [`Self::zone`], showing `cursor` over the zone where nothing inside asks for
    /// another one.
    pub fn zone_with_cursor<R>(
        &mut self,
        rect: Rect,
        context: Context,
        cursor: CursorShape,
        add: impl FnOnce(&mut Self) -> R,
    ) -> R {
        if self.inert {
            return add(self);
        }
        let index = self.register(rect, None, Some(context), Some(cursor));
        let outer = self.zone.replace(index);
        let result = add(self);
        self.zone = outer;
        result
    }

    /// A zone identified by `id`, so that [`Ui::pointer_within`] can tell whether the pointer
    /// is over it or over what it holds: a scroll area receiving the wheel.
    pub(crate) fn identified_zone<R>(
        &mut self,
        rect: Rect,
        context: Context,
        id: WidgetId,
        add: impl FnOnce(&mut Self) -> R,
    ) -> R {
        if self.inert {
            return add(self);
        }
        let index = self.register(rect, Some(id), Some(context), None);
        let outer = self.zone.replace(index);
        let result = add(self);
        self.zone = outer;
        result
    }

    /// `true` when the pointer is over the zone `id` ([`Ui::identified_zone`]) or over what
    /// it holds, with nothing else on top, in the last frame, and nothing holds the pointer.
    pub(crate) fn pointer_within(&self, id: WidgetId) -> bool {
        !self.state.is_pointer_held()
            && self
                .input
                .pointer()
                .is_some_and(|point| self.state.previous.is_within(point, id))
    }

    /// Asks the application to read back the screen around `center` (local units) from the
    /// frame it presents: an eyedropper. Ask every frame while it picks.
    pub fn want_screen_pixels(&mut self, center: Vec2) {
        self.want_window_pixels(self.window_point(center));
    }

    /// Like [`Ui::want_screen_pixels`], `center` in the window's logical pixels.
    pub(crate) fn want_window_pixels(&mut self, center: Vec2) {
        self.state.pixels_wanted = Some(center);
    }

    /// The pixels the application read back last, if any.
    pub fn screen_pixels(&self) -> Option<&ScreenPixels> {
        self.state.screen_pixels.as_ref()
    }

    /// Forgets the pixels read back: an eyedropper starting or ending, so that the next one
    /// never shows the pixels of another time.
    pub fn forget_screen_pixels(&mut self) {
        self.state.screen_pixels = None;
    }

    /// Whether the application can read its frames back ([`UiState::set_screen_readable`]).
    pub fn can_read_screen(&self) -> bool {
        !self.state.screen_unreadable
    }

    /// Asks for a locked pointer during this frame: the cursor disappears and stays put, and the
    /// input reports relative motion ([`Ui::pointer_delta`]). Ask every frame while the lock is
    /// needed (a drag); when frames stop asking, the pointer comes back at the last
    /// `release_at` (local units).
    pub fn lock_pointer(&mut self, release_at: Vec2) {
        self.state.pointer_lock = Some(self.window_point(release_at));
    }

    /// Asks for text input during this frame, the text edited in `area` (local units): typed
    /// text arrives in [`Input::text`], and the input method shows beside `area` mapped to the
    /// window. Ask every frame while a field edits text.
    pub fn text_input(&mut self, area: Rect) {
        self.state.text_area = Some(self.window_rect(area));
    }

    /// Takes the pointer over `rect` without reacting to it: the background of a floating
    /// panel, so that what lies under the panel receives nothing. Inert ([`Ui::inert`]), it
    /// takes nothing.
    pub fn block(&mut self, rect: Rect) {
        if !self.inert {
            self.register(rect, None, None, None);
        }
    }

    /// Shows `cursor` over `rect` where nothing drawn after it lies: a canvas's tool cursor,
    /// which the components over the canvas do not show. Like [`Self::block`], it takes the
    /// pointer from what lies under it, and the zones it lies in keep their keys.
    pub fn cursor_over(&mut self, rect: Rect, cursor: CursorShape) {
        if !self.inert {
            self.register(rect, None, None, Some(cursor));
        }
    }

    /// Hit-tests `rect` for the widget `id` and tracks which widget holds the pointer: the
    /// building block of every interactive component.
    pub fn interact(&mut self, id: WidgetId, rect: Rect) -> Response {
        self.interact_inner(id, rect, None)
    }

    /// Like [`Self::interact`], showing `cursor` while the pointer is over the widget or the
    /// widget holds it (a gutter shows a resize cursor during the whole drag).
    pub fn interact_with_cursor(
        &mut self,
        id: WidgetId,
        rect: Rect,
        cursor: CursorShape,
    ) -> Response {
        self.interact_inner(id, rect, Some(cursor))
    }

    fn interact_inner(
        &mut self,
        id: WidgetId,
        rect: Rect,
        cursor: Option<CursorShape>,
    ) -> Response {
        // Inert, it takes nothing, unless it holds a press already.
        if self.is_inert() && self.state.active != Some(id) {
            // Waiting, it still keeps the pointer from what lies under it.
            self.block(rect);
            return Response::default();
        }
        self.register(rect, Some(id), None, cursor);
        let mut response = Response::default();
        if self.state.active.is_none()
            && self.state.press_target == Some(id)
            && let Some(origin) = self.state.press
        {
            let now = self.input.time();
            let input = &self.styles.input;
            response.double_clicked = self.state.last_press.is_some_and(|(widget, at, place)| {
                widget == id
                    && now.saturating_sub(at) <= input.double_click
                    && (origin - place).length() <= input.drag_threshold
            });
            // A double click ends the run: a third press starts over.
            self.state.last_press = (!response.double_clicked).then_some((id, now, origin));
            self.state.active = Some(id);
            self.state.press_origin = origin;
            self.state.press_time = now;
            self.state.next_repeat = None;
            response.pressed = true;
        }
        response.secondary_pressed = self.state.secondary_target == Some(id)
            && self
                .input
                .button_pressed_at(PointerButton::Secondary)
                .is_some();
        let on_top = self.state.hovered == Some(id);
        let active = self.state.active == Some(id);
        response.hovered = on_top && (active || !self.state.is_pointer_held());
        if active {
            self.state.active_seen = true;
            response.held = self.input.is_down();
            // In local units: what is dragged in a zoomed space follows the hand.
            let space = self.window_space();
            response.drag_delta = self.input.pointer().map_or(Vec2::ZERO, |pointer| {
                space.unmap_vector(pointer - self.state.press_origin)
            });
            if self.press_ends() {
                response.released = true;
                response.clicked = on_top;
                self.state.active = None;
            }
        }
        response
    }

    /// `true` when the press components hold ends this frame: the primary button went up, before
    /// they took the press if it came with the one that ended a text field's edit.
    pub(crate) fn press_ends(&self) -> bool {
        self.input.released() || (self.state.press.is_some() && !self.input.is_down())
    }

    /// `true` when the widget of `response`, held down under the pointer, repeats this frame:
    /// after the input settings' repeat delay since its press, then every repeat interval
    /// (step buttons). Repeats pause while the pointer is off the widget and resume when it
    /// comes back. Asks for the frame of the next repeat.
    pub fn repeats(&mut self, response: &Response) -> bool {
        if !response.held || response.pressed || !response.hovered {
            return false;
        }
        let now = self.input.time();
        let input = self.styles.input;
        let state = &mut *self.state;
        let next = *state
            .next_repeat
            .get_or_insert(state.press_time.saturating_add(input.repeat_delay));
        if now < next {
            self.request_redraw_at(next);
            return false;
        }
        // One repeat per frame, however long the frame took.
        let interval = input.repeat_interval.max(Duration::from_millis(1));
        let following = next.saturating_add(interval).max(now);
        self.state.next_repeat = Some(following);
        self.request_redraw_at(following);
        true
    }
}

impl Drop for Ui<'_> {
    fn drop(&mut self) {
        // A widget that was not drawn this frame cannot keep the pointer, and a release
        // always frees it (even when the holder skipped its `interact` call).
        let is_down = self.input.is_down() && !self.input.released();
        if !self.state.active_seen || !is_down {
            self.state.spent |= self.state.active.is_some() && is_down;
            self.state.active = None;
        }
        // The cursor shown until the next frame comes from what this frame drew: the widget
        // holding the pointer, or what is on top under it.
        let state = &mut *self.state;
        state.lines.end_frame();
        let held = state
            .active
            .and_then(|widget| state.current.of_widget(widget))
            .and_then(|region| region.cursor);
        state.cursor = held
            .or_else(|| {
                self.input
                    .pointer()
                    .and_then(|point| state.current.cursor_at(point))
            })
            .unwrap_or_default();
        // A frame that handled a press, a release, the wheel or an action may have changed
        // what parts drawn before the change show (a menu choice applied after the area that
        // shows it): it is drawn once more at once (#104).
        if self.input.has_events() || state.press.is_some() {
            let now = self.input.time();
            state.redraw_at = Some(state.redraw_at.map_or(now, |at| at.min(now)));
        }
        // The regions and grabs of this frame decide where the next one's input goes.
        core::mem::swap(&mut state.previous, &mut state.current);
        core::mem::swap(&mut state.truncated_previous, &mut state.truncated);
        core::mem::swap(&mut state.grabs, &mut state.grabbing);
        core::mem::swap(&mut state.leads, &mut state.leading);
        state.holding = core::mem::take(&mut state.holding_next);
        state.wheel_claimed = core::mem::take(&mut state.wheel_claiming);
        state.text.end_frame();
        state.number.end_frame();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: WidgetId = WidgetId::new("a");
    const B: WidgetId = WidgetId::new("b");

    fn rect(x: f32, y: f32, width: f32, height: f32) -> Rect {
        Rect::from_origin_size(Vec2::new(x, y), Vec2::new(width, height))
    }

    fn rect_a() -> Rect {
        rect(0.0, 0.0, 10.0, 10.0)
    }

    fn rect_b() -> Rect {
        rect(20.0, 0.0, 10.0, 10.0)
    }

    /// Runs one frame with widgets A and B, then ends the frame for the input. The first
    /// frame of a state only lays widgets out: hit testing uses the previous frame.
    fn frame(state: &mut UiState, input: &mut Input) -> (Response, Response) {
        let styles = crate::test_styles();
        let mut scene = Scene::new();
        let responses = {
            let mut ui = Ui::new(&mut scene, &styles, input, state);
            (ui.interact(A, rect_a()), ui.interact(B, rect_b()))
        };
        input.end_frame();
        responses
    }

    /// A state whose previous frame laid A and B out.
    fn laid_out() -> (UiState, Input) {
        let (mut state, mut input) = (UiState::new(), Input::new());
        frame(&mut state, &mut input);
        (state, input)
    }

    #[test]
    fn a_widget_is_found_where_the_last_complete_frame_laid_it_out() {
        let (mut state, mut input) = (UiState::new(), Input::new());
        assert_eq!(state.widget_rect(A), None);
        frame(&mut state, &mut input);
        assert_eq!(state.widget_rect(A), Some(rect_a()));
        assert_eq!(state.widget_rect(B), Some(rect_b()));
        assert_eq!(state.widget_rect(WidgetId::new("c")), None);
    }

    /// A frame that reads the widget hovered before laying A and B out.
    fn hovered_frame(
        state: &mut UiState,
        input: &mut Input,
    ) -> (Option<WidgetId>, Response, Response) {
        let styles = crate::test_styles();
        let mut scene = Scene::new();
        let seen = {
            let mut ui = Ui::new(&mut scene, &styles, input, state);
            let hovered = ui.hovered();
            (hovered, ui.interact(A, rect_a()), ui.interact(B, rect_b()))
        };
        input.end_frame();
        seen
    }

    #[test]
    fn the_widget_hovered_is_known_before_any_is_laid_out() {
        let (mut state, mut input) = laid_out();
        input.pointer_moved(Vec2::new(25.0, 5.0));
        let (hovered, _, b) = hovered_frame(&mut state, &mut input);
        assert_eq!(hovered, Some(B));
        assert!(b.hovered);
        // While A holds the pointer, nothing else is hovered.
        input.pointer_moved(Vec2::new(5.0, 5.0));
        input.primary_button(true, Vec2::new(5.0, 5.0));
        hovered_frame(&mut state, &mut input);
        input.pointer_moved(Vec2::new(25.0, 5.0));
        let (hovered, _, b) = hovered_frame(&mut state, &mut input);
        assert_eq!(hovered, None);
        assert!(!b.hovered);
        input.pointer_moved(Vec2::new(5.0, 5.0));
        let (hovered, a, _) = hovered_frame(&mut state, &mut input);
        assert_eq!(hovered, Some(A));
        assert!(a.hovered);
    }

    #[test]
    fn secondary_presses_reach_the_widget_on_top_only() {
        let (mut state, mut input) = laid_out();
        input.button(PointerButton::Secondary, true, Vec2::new(5.0, 5.0));
        let (a, b) = frame(&mut state, &mut input);
        assert!(a.secondary_pressed && !b.secondary_pressed);
        // The secondary button never takes the pointer.
        assert!(!a.pressed && state.active().is_none());
        let (a, _) = frame(&mut state, &mut input);
        assert!(!a.secondary_pressed);
    }

    #[test]
    fn a_press_during_an_action_reaches_nothing_under_the_pointer() {
        // Regression test: a right click during a drag selected the row under the pointer.
        let (mut state, mut input) = laid_out();
        input.primary_button(true, Vec2::new(5.0, 5.0));
        frame(&mut state, &mut input);
        input.pointer_moved(Vec2::new(25.0, 5.0));
        frame(&mut state, &mut input);
        input.button(PointerButton::Secondary, true, Vec2::new(25.0, 5.0));
        let (a, b) = frame(&mut state, &mut input);
        assert!(!b.secondary_pressed && !a.secondary_pressed);
        // Not with its release, nor once the action is over and the button is still down.
        input.primary_button(false, Vec2::new(25.0, 5.0));
        let (_, b) = frame(&mut state, &mut input);
        assert!(!b.pressed && !b.clicked && !b.secondary_pressed);
        input.button(PointerButton::Secondary, false, Vec2::new(25.0, 5.0));
        let (_, b) = frame(&mut state, &mut input);
        assert!(!b.pressed && !b.clicked && !b.secondary_pressed);
        // The action is over: the next press counts.
        input.button(PointerButton::Secondary, true, Vec2::new(25.0, 5.0));
        let (_, b) = frame(&mut state, &mut input);
        assert!(b.secondary_pressed);
    }

    #[test]
    fn the_widget_holding_the_pointer_still_sees_its_own_secondary_press() {
        let (mut state, mut input) = laid_out();
        input.primary_button(true, Vec2::new(5.0, 5.0));
        frame(&mut state, &mut input);
        input.button(PointerButton::Secondary, true, Vec2::new(5.0, 5.0));
        let (a, _) = frame(&mut state, &mut input);
        assert!(a.secondary_pressed && a.held);
    }

    #[test]
    fn during_an_action_the_pointer_is_nowhere_for_the_keymap() {
        let styles = crate::test_styles();
        let (mut scene, mut state, mut input) = (Scene::new(), UiState::new(), Input::new());
        let (app, drag) = (Context::new("app"), Context::new("drag"));
        let at = Vec2::new(5.0, 5.0);
        let mut chain = Vec::new();
        let mut draw = |state: &mut UiState, input: &mut Input, grab: bool| {
            {
                let mut ui = Ui::new(&mut scene, &styles, input, state);
                ui.zone(rect(0.0, 0.0, 100.0, 100.0), app, |ui| {
                    ui.interact(A, rect_a());
                    if grab {
                        ui.grab(drag);
                    }
                });
            }
            input.end_frame();
        };
        draw(&mut state, &mut input, false);
        state.chain_at(Some(at), &mut chain);
        assert_eq!(chain, [app]);
        // A widget holds the pointer: no action applies, whatever lies under the pointer.
        input.primary_button(true, at);
        draw(&mut state, &mut input, false);
        state.chain_at(Some(at), &mut chain);
        assert_eq!(chain, Vec::<Context>::new());
        // An action grabs: only its own shortcuts apply.
        draw(&mut state, &mut input, true);
        state.chain_at(Some(at), &mut chain);
        assert_eq!(chain, [drag]);
        // Over: the zones under the pointer again.
        input.primary_button(false, at);
        draw(&mut state, &mut input, false);
        state.chain_at(Some(at), &mut chain);
        assert_eq!(chain, [app]);
    }

    #[test]
    fn during_an_action_the_wheel_reaches_no_zone() {
        let styles = crate::test_styles();
        let (mut scene, mut state, mut input) = (Scene::new(), UiState::new(), Input::new());
        let zone = WidgetId::new("zone");
        let mut within = |state: &mut UiState, input: &mut Input| {
            let result = {
                let mut ui = Ui::new(&mut scene, &styles, input, state);
                ui.identified_zone(
                    rect(0.0, 0.0, 100.0, 100.0),
                    Context::new("z"),
                    zone,
                    |ui| {
                        ui.interact(A, rect_a());
                    },
                );
                ui.pointer_within(zone)
            };
            input.end_frame();
            result
        };
        input.pointer_moved(Vec2::new(5.0, 5.0));
        within(&mut state, &mut input);
        assert!(within(&mut state, &mut input));
        input.primary_button(true, Vec2::new(5.0, 5.0));
        within(&mut state, &mut input);
        assert!(!within(&mut state, &mut input));
    }

    #[test]
    fn a_held_pointer_keeps_presses_from_what_lies_under_it() {
        let styles = crate::test_styles();
        let (mut scene, mut state, mut input) = (Scene::new(), UiState::new(), Input::new());
        let mut draw = |state: &mut UiState, input: &mut Input, hold: bool| {
            let (response, free) = {
                let mut ui = Ui::new(&mut scene, &styles, input, state);
                let response = ui.interact(A, rect_a());
                if hold {
                    ui.hold_pointer();
                }
                (response, ui.pointer_is_free())
            };
            input.end_frame();
            (response, free)
        };
        input.pointer_moved(Vec2::new(5.0, 5.0));
        draw(&mut state, &mut input, false);
        assert!(draw(&mut state, &mut input, true).1);
        // A pan holds the pointer: nothing under it is hovered or pressed.
        input.primary_button(true, Vec2::new(5.0, 5.0));
        let (response, free) = draw(&mut state, &mut input, false);
        assert!(!free && !response.pressed && !response.hovered);
    }

    #[test]
    fn grabs_come_first_in_the_chain_for_the_next_frame() {
        let styles = crate::test_styles();
        let (mut scene, mut state, input) = (Scene::new(), UiState::new(), Input::new());
        let (app, menu, modal) = (
            Context::new("app"),
            Context::new("menu"),
            Context::new("modal"),
        );
        {
            let mut ui = Ui::new(&mut scene, &styles, &input, &mut state);
            ui.zone(rect(0.0, 0.0, 100.0, 100.0), app, |ui| {
                ui.grab(menu);
                ui.grab(modal);
            });
        }
        let mut chain = Vec::new();
        state.chain_at(Some(Vec2::new(5.0, 5.0)), &mut chain);
        assert_eq!(chain, [modal, menu]);
        state.chain_at(None, &mut chain);
        assert_eq!(chain, [modal, menu]);
        // A frame without grabs releases the keyboard.
        drop(Ui::new(&mut scene, &styles, &input, &mut state));
        state.chain_at(Some(Vec2::new(5.0, 5.0)), &mut chain);
        assert_eq!(chain, Vec::<Context>::new());
    }

    #[test]
    fn leads_come_before_the_zones_under_the_pointer_which_stays_free() {
        let styles = crate::test_styles();
        let (mut scene, mut state, input) = (Scene::new(), UiState::new(), Input::new());
        let (app, session, menu) = (
            Context::new("app"),
            Context::new("session"),
            Context::new("menu"),
        );
        let area = rect(0.0, 0.0, 100.0, 100.0);
        let frame = |state: &mut UiState, scene: &mut Scene, grab: bool| {
            let mut ui = Ui::new(scene, &styles, &input, state);
            ui.zone(area, app, |ui| {
                ui.lead(session);
                if grab {
                    ui.grab(menu);
                }
                ui.pointer_is_free()
            })
        };
        frame(&mut state, &mut scene, false);
        let mut chain = Vec::new();
        state.chain_at(Some(Vec2::new(5.0, 5.0)), &mut chain);
        assert_eq!(chain, [session, app]);
        state.chain_at(None, &mut chain);
        assert_eq!(chain, [session]);
        assert!(
            frame(&mut state, &mut scene, true),
            "a lead leaves the pointer free"
        );
        // A grab takes the keys alone while it lasts.
        state.chain_at(Some(Vec2::new(5.0, 5.0)), &mut chain);
        assert_eq!(chain, [menu]);
        // A frame without leads gives the keys back to the zones.
        drop(Ui::new(&mut scene, &styles, &input, &mut state));
        state.chain_at(Some(Vec2::new(5.0, 5.0)), &mut chain);
        assert_eq!(chain, Vec::<Context>::new());
    }

    #[test]
    fn what_lies_outside_the_clip_is_hidden_while_nothing_holds_the_input() {
        let styles = crate::test_styles();
        let (mut scene, mut state, input) = (Scene::new(), UiState::new(), Input::new());
        let view = rect(0.0, 0.0, 100.0, 100.0);
        let below = rect(0.0, 150.0, 100.0, 20.0);
        {
            let mut ui = Ui::new(&mut scene, &styles, &input, &mut state);
            // Without a clip, everything may show.
            assert!(!ui.is_hidden(below));
            ui.clipped(view, |ui| {
                assert!(ui.is_hidden(below));
                assert!(!ui.is_hidden(rect(0.0, 90.0, 100.0, 20.0)));
                // A menu opened from down there.
                ui.grab(Context::new("menu"));
            });
        }
        // The next frame: the menu holds the input, what lies below is built as ever.
        let mut ui = Ui::new(&mut scene, &styles, &input, &mut state);
        ui.clipped(view, |ui| assert!(!ui.is_hidden(below)));
    }

    #[test]
    fn hover_follows_the_pointer() {
        let (mut state, mut input) = laid_out();
        input.pointer_moved(Vec2::new(5.0, 5.0));
        let (a, b) = frame(&mut state, &mut input);
        assert!(a.hovered && !b.hovered);
        assert_eq!(a.state(), WidgetState::Hovered);
        assert_eq!(state.hovered(), Some(A));
    }

    #[test]
    fn press_then_release_inside_clicks() {
        let (mut state, mut input) = laid_out();
        input.primary_button(true, Vec2::new(5.0, 5.0));
        let (a, _) = frame(&mut state, &mut input);
        assert!(a.pressed && a.held && !a.clicked);
        assert_eq!(a.state(), WidgetState::Pressed);
        assert_eq!(state.active(), Some(A));

        let (a, _) = frame(&mut state, &mut input);
        assert!(!a.pressed && a.held);

        input.primary_button(false, Vec2::new(6.0, 6.0));
        let (a, _) = frame(&mut state, &mut input);
        assert!(a.clicked && a.released && !a.held);
        assert_eq!(state.active(), None);
    }

    #[test]
    fn a_widget_pressed_holds_the_input_until_it_is_released() {
        let (mut state, mut input) = laid_out();
        let styles = crate::test_styles();
        let mut scene = Scene::new();
        let mut is_holding = |state: &mut UiState, input: &Input| {
            Ui::new(&mut scene, &styles, input, state).is_widget_holding_input()
        };
        // A frame of its own would leave the next press nothing to reach: no check before it.
        input.primary_button(true, Vec2::new(5.0, 5.0));
        frame(&mut state, &mut input);
        assert!(is_holding(&mut state, &input));
        input.primary_button(false, Vec2::new(5.0, 5.0));
        frame(&mut state, &mut input);
        assert!(!is_holding(&mut state, &input));
    }

    #[test]
    fn releasing_elsewhere_cancels_the_click() {
        let (mut state, mut input) = laid_out();
        input.primary_button(true, Vec2::new(5.0, 5.0));
        frame(&mut state, &mut input);
        input.pointer_moved(Vec2::new(25.0, 5.0));
        let (a, b) = frame(&mut state, &mut input);
        // A keeps the pointer: B is not hovered, and A shows as hovered no more.
        assert!(a.held && !a.hovered && !b.hovered);
        assert_eq!(a.state(), WidgetState::Normal);
        assert_eq!(a.drag_state(), WidgetState::Pressed);
        assert_eq!(a.drag_delta, Vec2::new(20.0, 0.0));
        input.primary_button(false, Vec2::new(25.0, 5.0));
        let (a, b) = frame(&mut state, &mut input);
        assert!(a.released && !a.clicked && !b.clicked);
    }

    #[test]
    fn a_quick_click_between_two_frames_still_clicks() {
        let (mut state, mut input) = laid_out();
        input.primary_button(true, Vec2::new(25.0, 5.0));
        input.primary_button(false, Vec2::new(25.0, 5.0));
        let (a, b) = frame(&mut state, &mut input);
        assert!(!a.pressed && b.pressed && b.clicked);
        assert_eq!(state.active(), None);
    }

    #[test]
    fn presses_on_empty_space_hold_nothing() {
        let (mut state, mut input) = laid_out();
        input.primary_button(true, Vec2::new(15.0, 5.0));
        frame(&mut state, &mut input);
        assert_eq!(state.active(), None);
        // Dragging over a widget with the button down does not press it.
        input.pointer_moved(Vec2::new(5.0, 5.0));
        let (a, _) = frame(&mut state, &mut input);
        assert!(a.hovered && !a.pressed && !a.held);
    }

    #[test]
    fn a_vanished_widget_lets_go_of_the_pointer() {
        let (mut state, mut input) = laid_out();
        input.primary_button(true, Vec2::new(5.0, 5.0));
        frame(&mut state, &mut input);
        assert_eq!(state.active(), Some(A));
        // A frame without widget A.
        let styles = crate::test_styles();
        let mut scene = Scene::new();
        drop(Ui::new(&mut scene, &styles, &input, &mut state));
        assert_eq!(state.active(), None);
    }

    /// Runs `draw` twice: once to lay out, once with `input`.
    fn interact_twice(
        state: &mut UiState,
        input: &mut Input,
        mut draw: impl FnMut(&mut Ui<'_>) -> Vec<Response>,
    ) -> Vec<Response> {
        let styles = crate::test_styles();
        let mut scene = Scene::new();
        let pending = *input;
        let mut idle = pending.settled();
        idle.end_frame();
        drop(draw(&mut Ui::new(&mut scene, &styles, &idle, state)));
        scene.clear();
        let responses = draw(&mut Ui::new(&mut scene, &styles, input, state));
        input.end_frame();
        responses
    }

    #[test]
    fn the_component_drawn_last_is_on_top() {
        let (mut state, mut input) = (UiState::new(), Input::new());
        input.primary_button(true, Vec2::new(5.0, 5.0));
        let responses = interact_twice(&mut state, &mut input, |ui| {
            vec![
                ui.interact(A, rect_a()),
                ui.interact(B, rect(0.0, 0.0, 8.0, 8.0)),
            ]
        });
        assert!(!responses[0].hovered && !responses[0].pressed);
        assert!(responses[1].hovered && responses[1].pressed);
    }

    #[test]
    fn floating_layers_are_above_whatever_the_order() {
        let (mut state, mut input) = (UiState::new(), Input::new());
        input.primary_button(true, Vec2::new(5.0, 5.0));
        let responses = interact_twice(&mut state, &mut input, |ui| {
            let menu = ui.on_layer(Layer::FLOATING, |ui| ui.interact(A, rect_a()));
            vec![menu, ui.interact(B, rect_a())]
        });
        assert!(responses[0].pressed && !responses[1].pressed);
    }

    #[test]
    fn a_blocking_panel_shields_what_lies_under_it() {
        let (mut state, mut input) = (UiState::new(), Input::new());
        input.primary_button(true, Vec2::new(5.0, 5.0));
        let responses = interact_twice(&mut state, &mut input, |ui| {
            let under = ui.interact(A, rect_a());
            ui.on_layer(Layer::FLOATING, |ui| ui.block(rect(0.0, 0.0, 50.0, 50.0)));
            vec![under]
        });
        assert!(!responses[0].hovered && !responses[0].pressed);
        assert_eq!(state.active(), None);
    }

    #[test]
    fn clipped_components_receive_nothing_outside_the_clip() {
        let (mut state, mut input) = (UiState::new(), Input::new());
        input.primary_button(true, Vec2::new(5.0, 15.0));
        let responses = interact_twice(&mut state, &mut input, |ui| {
            ui.clipped(rect(0.0, 0.0, 100.0, 10.0), |ui| {
                // A row scrolled half out of view.
                vec![ui.interact(A, rect(0.0, 5.0, 10.0, 20.0))]
            })
        });
        assert!(!responses[0].pressed);
    }

    #[test]
    fn previews_draw_in_their_styles_and_never_take_the_pointer() {
        let (mut state, mut input) = (UiState::new(), Input::new());
        state.set_scale_factor(1.5);
        let mut preview_state = UiState::new();
        let other = crate::test_styles();
        input.pointer_moved(Vec2::new(5.0, 5.0));
        let mut counts = (0, 0);
        let responses = interact_twice(&mut state, &mut input, |ui| {
            let below = ui.interact(A, rect_a());
            let before = ui.scene().rect_count();
            // Over A, a preview whose button would take the pointer if it were live.
            let inner = ui.preview(&other, &mut preview_state, |ui| {
                assert_eq!(ui.state.scale_factor(), 1.5);
                crate::Button::new(B).label("Preview").show(ui, rect_a())
            });
            counts = (before, ui.scene().rect_count());
            vec![below, inner]
        });
        // A stays under the pointer: the preview reacts to nothing and covers nothing.
        assert!(responses[0].hovered);
        assert!(!responses[1].hovered);
        // It drew on the same scene.
        assert!(counts.1 > counts.0);
    }

    #[test]
    fn zones_give_the_context_chain_and_cursor_under_the_pointer() {
        let (mut state, mut input) = (UiState::new(), Input::new());
        input.pointer_moved(Vec2::new(5.0, 5.0));
        interact_twice(&mut state, &mut input, |ui| {
            ui.zone(rect(0.0, 0.0, 100.0, 100.0), Context::new("app"), |ui| {
                ui.zone_with_cursor(
                    rect(0.0, 0.0, 50.0, 50.0),
                    Context::new("area"),
                    CursorShape::Crosshair,
                    |ui| {
                        vec![ui.interact_with_cursor(
                            B,
                            rect(30.0, 30.0, 10.0, 10.0),
                            CursorShape::ResizeHorizontal,
                        )]
                    },
                )
            })
        });
        let mut chain = Vec::new();
        state.contexts_at(Vec2::new(5.0, 5.0), &mut chain);
        assert_eq!(chain, [Context::new("area"), Context::new("app")]);
        state.contexts_at(Vec2::new(35.0, 35.0), &mut chain);
        assert_eq!(chain, [Context::new("area"), Context::new("app")]);
        state.contexts_at(Vec2::new(75.0, 75.0), &mut chain);
        assert_eq!(chain, [Context::new("app")]);
        assert_eq!(state.cursor(), CursorShape::Crosshair);
    }

    #[test]
    fn a_cursor_over_a_canvas_shows_under_nothing_drawn_after_it() {
        let (mut state, mut input) = (UiState::new(), Input::new());
        let mut draw = |ui: &mut Ui<'_>| {
            ui.zone(rect(0.0, 0.0, 100.0, 100.0), Context::new("canvas"), |ui| {
                ui.cursor_over(rect(0.0, 0.0, 100.0, 100.0), CursorShape::Crosshair);
                vec![ui.interact(B, rect(30.0, 30.0, 10.0, 10.0))]
            })
        };
        input.pointer_moved(Vec2::new(5.0, 5.0));
        interact_twice(&mut state, &mut input, &mut draw);
        assert_eq!(state.cursor(), CursorShape::Crosshair);
        let mut chain = Vec::new();
        state.contexts_at(Vec2::new(5.0, 5.0), &mut chain);
        assert_eq!(chain, [Context::new("canvas")]);
        // Over a button drawn after it: the button's cursor, which the button gets.
        input.pointer_moved(Vec2::new(35.0, 35.0));
        let responses = interact_twice(&mut state, &mut input, &mut draw);
        assert_eq!(state.cursor(), CursorShape::Default);
        assert!(responses[0].hovered);
    }

    #[test]
    fn a_held_widget_keeps_its_cursor_wherever_the_pointer_goes() {
        let (mut state, mut input) = (UiState::new(), Input::new());
        input.primary_button(true, Vec2::new(5.0, 5.0));
        let mut draw = |ui: &mut Ui<'_>| {
            vec![ui.interact_with_cursor(A, rect_a(), CursorShape::ResizeVertical)]
        };
        interact_twice(&mut state, &mut input, &mut draw);
        assert_eq!(state.active(), Some(A));
        input.pointer_moved(Vec2::new(80.0, 80.0));
        interact_twice(&mut state, &mut input, &mut draw);
        assert_eq!(state.cursor(), CursorShape::ResizeVertical);
    }

    #[test]
    fn merged_responses_combine_parts() {
        let body = Response {
            held: true,
            drag_delta: Vec2::new(3.0, 0.0),
            ..Response::default()
        };
        let step = Response {
            hovered: true,
            changed: true,
            ..Response::default()
        };
        let merged = body.merge(step);
        assert!(merged.held && merged.hovered && merged.changed);
        assert_eq!(merged.drag_delta, Vec2::new(3.0, 0.0));
    }

    #[test]
    fn frames_ask_for_pointer_locks_and_text_input_while_they_need_them() {
        let styles = crate::test_styles();
        let (mut scene, mut state, input) = (Scene::new(), UiState::new(), Input::new());
        let area = Rect::from_origin_size(Vec2::new(4.0, 4.0), Vec2::new(80.0, 20.0));
        {
            let mut ui = Ui::new(&mut scene, &styles, &input, &mut state);
            ui.lock_pointer(Vec2::new(10.0, 12.0));
            ui.text_input(area);
        }
        assert_eq!(state.pointer_lock(), Some(Vec2::new(10.0, 12.0)));
        assert_eq!(state.text_input_area(), Some(area));
        // A frame that does not ask releases them.
        drop(Ui::new(&mut scene, &styles, &input, &mut state));
        assert_eq!(
            (state.pointer_lock(), state.text_input_area()),
            (None, None)
        );
    }
}
