//! [`Dialog`]: a question the application asks before going on, such as saving changes before
//! closing a document.
//!
//! A dialog shows over a scrim that dims the window and takes every press: nothing behind it
//! reacts while it shows. It holds a title, a message wrapped to its width, and buttons in a row
//! at its end, the default one in the accent tone. Enter chooses the default button and Escape
//! the cancelling one ([`DIALOG_CONFIRM`], [`DIALOG_CANCEL`]), wherever the pointer is.

use koebi_core::input::Key;
use koebi_core::{Color, Rect, Vec2};
use koebi_design::Resolve;
use koebi_i18n::n_;
use koebi_input::{ActionDef, ActionGroup, ActionKind, Context, Hint, Shortcut};
use koebi_render::RectPrimitive;
use koebi_tokens::component;

use super::button::Button;
use crate::id::WidgetId;
use crate::routing::Layer;
use crate::ui::Ui;
use crate::widgets::Tone;

/// A dialog showing: its keys apply wherever the pointer is.
pub const DIALOG: Context = Context::new("dialog");

/// Chooses the dialog's default answer.
pub static DIALOG_CONFIRM: ActionDef = ActionDef {
    id: "dialog.confirm",
    label: n_!("Confirm"),
    description: n_!("Chooses the dialog's default answer."),
    context: DIALOG,
    defaults: &[Shortcut::key(Key::Enter), Shortcut::key(Key::KeypadEnter)],
    repeats: false,
    when: None,
    hint: Some(Hint::new(ActionKind::Confirm, 9)),
};

/// Closes the dialog with its cancelling answer.
pub static DIALOG_CANCEL: ActionDef = ActionDef {
    id: "dialog.cancel",
    label: n_!("Cancel"),
    description: n_!("Closes the dialog with its cancelling answer."),
    context: DIALOG,
    defaults: &[Shortcut::key(Key::Escape)],
    repeats: false,
    when: None,
    hint: Some(Hint::new(ActionKind::Confirm, 8)),
};

/// The dialogs' actions, for the keymap.
pub static DIALOG_ACTIONS: ActionGroup = ActionGroup {
    name: n_!("Dialogs"),
    actions: &[&DIALOG_CONFIRM, &DIALOG_CANCEL],
};

/// The most buttons a dialog shows: more are left out.
pub const MAX_BUTTONS: usize = 4;

/// Colors and metrics of dialogs, from the `component.dialog.*` tokens.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DialogStyle {
    /// The scrim over the window.
    pub scrim: Color,
    /// Background.
    pub background: Color,
    /// Border color.
    pub border_color: Color,
    /// Border width.
    pub border_width: f32,
    /// Corner radius.
    pub corner_radius: f32,
    /// Space between the edges and the content.
    pub padding: f32,
    /// Space between the title, the message and the buttons, and between buttons.
    pub gap: f32,
    /// Width, at most the window's less its margins.
    pub width: f32,
    /// Title color.
    pub title: Color,
    /// Message color.
    pub message: Color,
}

impl DialogStyle {
    /// Reads the style from `tokens`.
    pub fn resolve(tokens: &impl Resolve) -> Self {
        use component as c;
        Self {
            scrim: tokens.get(c::DIALOG_SCRIM_COLOR_DEFAULT),
            background: tokens.get(c::DIALOG_BACKGROUND_COLOR_DEFAULT),
            border_color: tokens.get(c::DIALOG_BORDER_COLOR_DEFAULT),
            border_width: tokens.get(c::DIALOG_BORDER_WIDTH_DEFAULT),
            corner_radius: tokens.get(c::DIALOG_CORNER_RADIUS_DEFAULT),
            padding: tokens.get(c::DIALOG_PADDING_DEFAULT),
            gap: tokens.get(c::DIALOG_GAP_DEFAULT),
            width: tokens.get(c::DIALOG_WIDTH_DEFAULT),
            title: tokens.get(c::DIALOG_TITLE_COLOR_DEFAULT),
            message: tokens.get(c::DIALOG_MESSAGE_COLOR_DEFAULT),
        }
    }
}

/// A modal dialog: a title, a message and buttons, over a scrim.
#[derive(Clone, Copy, Debug)]
pub struct Dialog<'a> {
    id: WidgetId,
    title: &'a str,
    message: &'a str,
    buttons: &'a [&'a str],
    default: usize,
    cancel: Option<usize>,
}

impl<'a> Dialog<'a> {
    /// A dialog identified by `id`, titled `title`, saying `message`, without buttons yet.
    pub fn new(id: WidgetId, title: &'a str, message: &'a str) -> Self {
        Self {
            id,
            title,
            message,
            buttons: &[],
            default: 0,
            cancel: None,
        }
    }

    /// Its buttons, from the left, [`MAX_BUTTONS`] at most; the answer is the index of the one
    /// chosen.
    #[must_use]
    pub fn buttons(mut self, buttons: &'a [&'a str]) -> Self {
        self.buttons = buttons;
        self
    }

    /// The button Enter chooses, in the accent tone.
    #[must_use]
    pub fn default_button(mut self, index: usize) -> Self {
        self.default = index;
        self
    }

    /// The button Escape chooses.
    #[must_use]
    pub fn cancel_button(mut self, index: usize) -> Self {
        self.cancel = Some(index);
        self
    }

    /// Shows the dialog centered in `window` (the window, in its logical pixels) and returns
    /// the button chosen this frame, if any. Show it every frame until it is answered.
    pub fn show(self, ui: &mut Ui<'_>, window: Rect) -> Option<usize> {
        ui.grab(DIALOG);
        let mut chosen = None;
        if ui.triggered(&DIALOG_CONFIRM) && self.default < self.buttons.len() {
            ui.consume(&DIALOG_CONFIRM);
            chosen = Some(self.default);
        } else if ui.triggered(&DIALOG_CANCEL)
            && let Some(cancel) = self.cancel
        {
            ui.consume(&DIALOG_CANCEL);
            chosen = Some(cancel);
        }
        let style = ui.styles().dialog;
        let (title_font, body_font) = {
            let text = &ui.styles().text;
            (text.label.clone(), text.body.clone())
        };
        let clicked = ui.on_layer(Layer::MODAL, |ui| {
            // The scrim takes every press, so that nothing behind reacts.
            ui.interact(self.id.with(0), window);
            ui.scene()
                .push_rect(&RectPrimitive::new(window, style.scrim));
            let margin = style.padding;
            let width = style.width.min(window.width() - 2.0 * margin).max(0.0);
            let inner = (width - 2.0 * style.padding).max(0.0);
            let title_height = ui.line_height(&title_font);
            let message_height = ui.paragraph_height(self.message, inner, &body_font);
            let count = self.buttons.len().min(MAX_BUTTONS);
            let mut sizes = [Vec2::ZERO; MAX_BUTTONS];
            for (index, size) in sizes.iter_mut().enumerate().take(count) {
                *size = self.button(index).size(ui);
            }
            let sizes = &sizes[..count];
            let row = sizes.iter().map(|size| size.y).fold(0.0, f32::max);
            let height =
                2.0 * style.padding + title_height + style.gap + message_height + style.gap + row;
            let panel = Rect::from_center_size(window.center(), Vec2::new(width, height));
            ui.scene().push_rect(
                &RectPrimitive::new(panel, style.background)
                    .with_corner_radius(style.corner_radius)
                    .with_border(style.border_width, style.border_color),
            );
            // The panel takes the presses on it too, below its buttons.
            ui.interact(self.id.with(1), panel);
            let mut y = panel.min.y + style.padding;
            let left = panel.min.x + style.padding;
            let title = Rect::from_min_max(
                Vec2::new(left, y),
                Vec2::new(panel.max.x - style.padding, y + title_height),
            );
            ui.label(
                self.title,
                title,
                &title_font,
                style.title,
                crate::Align::Start,
            );
            y += title_height + style.gap;
            let message = Rect::from_min_max(
                Vec2::new(left, y),
                Vec2::new(panel.max.x - style.padding, y + message_height),
            );
            ui.paragraph(self.message, message, &body_font, style.message);
            // The buttons at the end of the last row, in their order.
            let total = sizes.iter().map(|size| size.x).sum::<f32>()
                + style.gap * sizes.len().saturating_sub(1) as f32;
            let mut x = panel.max.x - style.padding - total;
            let top = panel.max.y - style.padding - row;
            let mut clicked = None;
            for (index, size) in sizes.iter().enumerate() {
                let rect = Rect::from_origin_size(Vec2::new(x, top), Vec2::new(size.x, row));
                if self.button(index).show(ui, rect).clicked {
                    clicked = Some(index);
                }
                x += size.x + style.gap;
            }
            clicked
        });
        chosen.or(clicked)
    }

    /// Button `index`, the default one in the accent tone.
    fn button(&self, index: usize) -> Button<'a> {
        let tone = if index == self.default {
            Tone::ACCENT
        } else {
            Tone::DEFAULT
        };
        Button::new(self.id.with(10 + index as u64))
            .label(self.buttons[index])
            .tone(tone)
    }
}

#[cfg(test)]
mod tests {
    use koebi_design::DesignSystem;
    use koebi_render::Scene;
    use koebi_text::Fonts;

    use super::*;
    use crate::input::{Input, PointerButton};
    use crate::style::Styles;
    use crate::ui::UiState;

    const ID: WidgetId = WidgetId::new("test-dialog");
    const BUTTONS: [&str; 3] = ["Don't save", "Cancel", "Save"];

    fn window() -> Rect {
        Rect::from_origin_size(Vec2::ZERO, Vec2::new(480.0, 320.0))
    }

    /// A window with a button over all of it, and the dialog above.
    struct Harness {
        styles: Styles,
        state: UiState,
        input: Input,
        scene: Scene,
    }

    impl Harness {
        fn new() -> Self {
            let design = DesignSystem::new(&koebi_tokens::KOEBI).expect("Koebi's schema is valid");
            let mut state = UiState::new();
            state.set_fonts(Fonts::with_embedded());
            Self {
                styles: Styles::resolve(&design),
                state,
                input: Input::new(),
                scene: Scene::new(),
            }
        }

        /// A frame: whether the button behind was clicked, and the dialog's answer.
        fn frame(&mut self) -> (bool, Option<usize>) {
            self.scene.clear();
            let answer = {
                let mut ui = Ui::new(&mut self.scene, &self.styles, &self.input, &mut self.state);
                let behind = Button::new(WidgetId::new("behind"))
                    .label("Behind")
                    .show(&mut ui, window())
                    .clicked;
                let answer = Dialog::new(ID, "Save changes?", "The document has changes.")
                    .buttons(&BUTTONS)
                    .default_button(2)
                    .cancel_button(1)
                    .show(&mut ui, window());
                (behind, answer)
            };
            self.input.end_frame();
            answer
        }

        fn click(&mut self, at: Vec2) -> (bool, Option<usize>) {
            self.input.pointer_moved(at);
            self.frame();
            self.input.button(PointerButton::Primary, true, at);
            let pressed = self.frame();
            self.input.button(PointerButton::Primary, false, at);
            let released = self.frame();
            (pressed.0 || released.0, pressed.1.or(released.1))
        }

        /// A point over the widget `id`, found by the pointer over the lower right of the
        /// window, where the buttons are.
        fn over(&mut self, id: WidgetId) -> Vec2 {
            // The lower right quarter of the 480 × 320 window.
            for y in (160_u16..320).step_by(3) {
                for x in (240_u16..480).step_by(3) {
                    let at = Vec2::new(f32::from(x), f32::from(y));
                    self.input.pointer_moved(at);
                    self.frame();
                    if self.state.hovered() == Some(id) {
                        return at;
                    }
                }
            }
            panic!("no point over {id:?}");
        }
    }

    #[test]
    fn keys_choose_the_default_and_the_cancelling_answers() {
        let mut harness = Harness::new();
        harness.frame();
        harness.input.trigger(&DIALOG_CONFIRM);
        assert_eq!(harness.frame().1, Some(2));
        harness.input.trigger(&DIALOG_CANCEL);
        assert_eq!(harness.frame().1, Some(1));
        assert_eq!(harness.frame().1, None);
    }

    #[test]
    fn a_click_chooses_a_button_and_nothing_behind_reacts() {
        let mut harness = Harness::new();
        let save = harness.over(ID.with(12));
        assert_eq!(harness.click(save), (false, Some(2)));
        let first = harness.over(ID.with(10));
        assert!(first.x < save.x);
        assert_eq!(harness.click(first), (false, Some(0)));
        // On the scrim, away from the dialog: neither the dialog nor the button behind.
        assert_eq!(harness.click(Vec2::new(4.0, 4.0)), (false, None));
    }

    #[test]
    fn a_dialog_showing_allocates_nothing() {
        let mut harness = Harness::new();
        harness.input.pointer_moved(Vec2::new(10.0, 10.0));
        for _ in 0..5 {
            harness.frame();
        }
        let (count, _) = koebi_testkit::allocations(|| harness.frame());
        assert_eq!(count, 0);
    }
}
