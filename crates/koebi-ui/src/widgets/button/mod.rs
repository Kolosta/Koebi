//! Buttons: push buttons, toggle buttons and button groups.
//!
//! A [`Button`] is built, configured and shown:
//!
//! ```
//! # use koebi_core::{Rect, Vec2};
//! # use koebi_render::Scene;
//! # use koebi_ui::{Button, Input, Tone, Ui, UiState, WidgetId};
//! # let styles = koebi_ui::Styles::resolve(&koebi_design::DesignSystem::new(&koebi_tokens::KOEBI)?);
//! # let (mut scene, mut state, input) = (Scene::new(), UiState::new(), Input::new());
//! # let mut ui = Ui::new(&mut scene, &styles, &input, &mut state);
//! let rect = Rect::from_origin_size(Vec2::ZERO, Vec2::new(80.0, 20.0));
//! let response = Button::new(WidgetId::new("save"))
//!     .label("Save")
//!     .leading_icon(koebi_icons::interface::CHECK)
//!     .tone(Tone::ACCENT)
//!     .show(&mut ui, rect);
//! if response.clicked {
//!     // Save.
//! }
//! # Ok::<(), koebi_design::Error>(())
//! ```
//!
//! - **Look**: a [`Tone`] (variant and optional color family) picks the colors of every state;
//!   every property can be overridden with a token or a value ([`Prop`]).
//! - **Content**: leading icon, label or icon, status dot, trailing icon ([`Content`]).
//! - **Size**: [`Button::size`] measures the button: one interface unit high, as wide as its
//!   content within its minimum and maximum widths, unless its width is fixed.
//! - **Behaviour**: the action fires on press by default ([`Activation`]); a button can
//!   repeat while held, toggle a value ([`Button::toggle`]), or open a menu beside it
//!   ([`Button::menu`]).

mod group;
mod look;
mod style;

#[cfg(test)]
mod tests;

pub use group::{ButtonGroup, GroupCell, GroupResponse, Track};
pub(crate) use group::{MAX_TRACKS, size_tracks};
pub use style::ButtonStyle;

pub(crate) use look::Look;

use koebi_core::{Color, Rect, Vec2};
use koebi_design::kind;
use koebi_render::RectPrimitive;

use crate::id::WidgetId;
use crate::style::{CornerRadii, Prop};
use crate::text::Align;
use crate::ui::{Response, Ui};
use crate::widgets::menu::MenuState;
use crate::widgets::parts::{Content, ContentColors, ControlState, Placement, Tone};
use koebi_icons::IconId;

/// When a button's action fires.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Activation {
    /// As soon as the button is pressed (the default).
    #[default]
    Press,
    /// When the pointer is released over the button after pressing it: moving away before
    /// releasing cancels. For a button that also starts a drag.
    Release,
    /// On the second press of a double click: within the double-click time of the first
    /// press, and near the same place ([`Response::double_clicked`]).
    DoublePress,
}

/// Color overrides of a call: per part (background, border, content, icons) and per state.
type ColorOverrides = [[Option<Prop<kind::Color>>; ControlState::ALL.len()]; 4];

const BACKGROUND: usize = 0;
const BORDER: usize = 1;
const CONTENT: usize = 2;
const ICON: usize = 3;

/// A button, configured then shown with [`Button::show`]. Every option has a default: no
/// content, the default tone, enabled, firing on press, as wide as its content.
///
/// A toggle button of the default tone ([`Button::toggle`]) takes the look of toggles
/// (`component.toggle.*`): its own colors, corner radius and border width. A button opening
/// a menu ([`Button::menu`]) is active while the menu is open.
#[derive(Debug)]
pub struct Button<'a> {
    id: WidgetId,
    content: Content<'a>,
    tone: Tone,
    enabled: bool,
    selected: bool,
    toggle: Option<&'a mut bool>,
    activation: Activation,
    repeat: bool,
    width: Option<Prop<kind::Dimension>>,
    min_width: Option<Prop<kind::Dimension>>,
    max_width: Option<Prop<kind::Dimension>>,
    height: Option<Prop<kind::Dimension>>,
    padding: Option<Prop<kind::Dimension>>,
    border_width: Option<Prop<kind::Dimension>>,
    radii: Option<CornerRadii>,
    colors: ColorOverrides,
    menu: Option<(&'a mut MenuState, Placement)>,
    /// The look a component built on the button asks for (a dropdown's).
    look: Option<Look>,
    /// The state it shows whatever the pointer does, without reacting: a preview.
    forced: Option<ControlState>,
}

impl<'a> Button<'a> {
    /// A button identified by `id`, without content yet.
    pub fn new(id: WidgetId) -> Self {
        Self {
            id,
            content: Content::default(),
            tone: Tone::DEFAULT,
            enabled: true,
            selected: false,
            forced: None,
            toggle: None,
            activation: Activation::Press,
            repeat: false,
            width: None,
            min_width: None,
            max_width: None,
            height: None,
            padding: None,
            border_width: None,
            radii: None,
            colors: ColorOverrides::default(),
            menu: None,
            look: None,
        }
    }

    /// Shows `label`.
    #[must_use]
    pub fn label(mut self, label: &'a str) -> Self {
        self.content.label = Some(label);
        self
    }

    /// Shows `label`, or no label.
    #[must_use]
    pub(crate) fn label_or_none(mut self, label: Option<&'a str>) -> Self {
        self.content.label = label;
        self
    }

    /// Shows `icon` in place of the label, or after it.
    #[must_use]
    pub fn icon(mut self, icon: IconId) -> Self {
        self.content.icon = Some(icon);
        self
    }

    /// Shows `icon` before everything.
    #[must_use]
    pub fn leading_icon(mut self, icon: IconId) -> Self {
        self.content.leading = Some(icon);
        self
    }

    /// Shows `icon` after everything.
    #[must_use]
    pub fn trailing_icon(mut self, icon: IconId) -> Self {
        self.content.trailing = Some(icon);
        self
    }

    /// Places the trailing icon at the end of the button (`true`), or right after the rest of
    /// the content (`false`, the default).
    #[must_use]
    pub fn trailing_at_end(mut self, at_end: bool) -> Self {
        self.content.trailing_at_end = at_end;
        self
    }

    /// Shows a status dot of `color` after the label.
    #[must_use]
    pub fn status_dot(mut self, color: Color) -> Self {
        self.content.dot = Some(color);
        self
    }

    /// Replaces the whole content.
    #[must_use]
    pub fn content(mut self, content: Content<'a>) -> Self {
        self.content = content;
        self
    }

    /// Places the content at the start, center (the default) or end of the button.
    #[must_use]
    pub fn align(mut self, align: Align) -> Self {
        self.content.align = align;
        self
    }

    /// Colors the button by `tone`.
    #[must_use]
    pub fn tone(mut self, tone: Tone) -> Self {
        self.tone = tone;
        self
    }

    /// Makes the button available or not: a disabled button shows dimmed and ignores the
    /// pointer.
    #[must_use]
    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    /// Shows the button in `state` whatever the pointer does, reacting to nothing and leaving
    /// the pointer to what lies below: a picture of one state, as documentation shows.
    #[must_use]
    pub fn forced(mut self, state: ControlState) -> Self {
        self.forced = Some(state);
        self
    }

    /// Shows the button selected (switched on, the current choice).
    #[must_use]
    pub fn selected(mut self, selected: bool) -> Self {
        self.selected = selected;
        self
    }

    /// A toggle button: each activation flips `value`, and the button shows selected while
    /// it is `true`.
    #[must_use]
    pub fn toggle(mut self, value: &'a mut bool) -> Self {
        self.toggle = Some(value);
        self
    }

    /// When the action fires.
    #[must_use]
    pub fn activation(mut self, activation: Activation) -> Self {
        self.activation = activation;
        self
    }

    /// Fires on press, then repeats while held under the pointer, after the repeat delay of
    /// the input settings (step buttons); repeats pause while the pointer is off the button.
    #[must_use]
    pub fn repeat(mut self, repeat: bool) -> Self {
        self.repeat = repeat;
        self
    }

    /// A fixed width for [`Button::size`], in place of the width of the content.
    #[must_use]
    pub fn width(mut self, width: impl Into<Prop<kind::Dimension>>) -> Self {
        self.width = Some(width.into());
        self
    }

    /// The smallest width a fitting button measures.
    #[must_use]
    pub fn min_width(mut self, width: impl Into<Prop<kind::Dimension>>) -> Self {
        self.min_width = Some(width.into());
        self
    }

    /// The largest width a fitting button measures; its label is cut beyond.
    #[must_use]
    pub fn max_width(mut self, width: impl Into<Prop<kind::Dimension>>) -> Self {
        self.max_width = Some(width.into());
        self
    }

    /// The height [`Button::size`] measures.
    #[must_use]
    pub fn height(mut self, height: impl Into<Prop<kind::Dimension>>) -> Self {
        self.height = Some(height.into());
        self
    }

    /// The space between the sides and the content.
    #[must_use]
    pub fn padding(mut self, padding: impl Into<Prop<kind::Dimension>>) -> Self {
        self.padding = Some(padding.into());
        self
    }

    /// The same radius for every corner. The last of this and [`Button::corner_radii`]
    /// applies.
    #[must_use]
    pub fn corner_radius(mut self, radius: impl Into<Prop<kind::Dimension>>) -> Self {
        self.radii = Some(CornerRadii::all(radius));
        self
    }

    /// A radius per corner, as tokens or values (`Corners` converts). The last of this and
    /// [`Button::corner_radius`] applies.
    #[must_use]
    pub fn corner_radii(mut self, radii: impl Into<CornerRadii>) -> Self {
        self.radii = Some(radii.into());
        self
    }

    /// The border width.
    #[must_use]
    pub fn border_width(mut self, width: impl Into<Prop<kind::Dimension>>) -> Self {
        self.border_width = Some(width.into());
        self
    }

    /// The background in `state`.
    #[must_use]
    pub fn background(mut self, state: ControlState, color: impl Into<Prop<kind::Color>>) -> Self {
        self.colors[BACKGROUND][state.index()] = Some(color.into());
        self
    }

    /// The border color in `state`.
    #[must_use]
    pub fn border_color(
        mut self,
        state: ControlState,
        color: impl Into<Prop<kind::Color>>,
    ) -> Self {
        self.colors[BORDER][state.index()] = Some(color.into());
        self
    }

    /// The color of the content (label and icons) in `state`.
    #[must_use]
    pub fn content_color(
        mut self,
        state: ControlState,
        color: impl Into<Prop<kind::Color>>,
    ) -> Self {
        self.colors[CONTENT][state.index()] = Some(color.into());
        self
    }

    /// The color of the icons in `state`, over [`Button::content_color`].
    #[must_use]
    pub fn icon_color(mut self, state: ControlState, color: impl Into<Prop<kind::Color>>) -> Self {
        self.colors[ICON][state.index()] = Some(color.into());
        self
    }

    /// A menu button: its action opens the menu of `state` beside it, as `placement` says
    /// (another activation closes it, and so does a press anywhere while it is open). The
    /// button is active while its menu is open, its menu follows it when the layout
    /// moves, and the corners where the menu meets it are square. Show the menu with
    /// [`Ui::menu`] after the button; a menu button does not toggle a value.
    #[must_use]
    pub fn menu(mut self, state: &'a mut MenuState, placement: Placement) -> Self {
        self.menu = Some((state, placement));
        self
    }

    /// Draws the button with the dropdowns' tokens, its chevron turning with its menu: a menu
    /// button fused in a [`ButtonGroup`](crate::ButtonGroup) beside other buttons looks like
    /// the dropdowns around it.
    #[must_use]
    pub fn dropdown_look(mut self) -> Self {
        self.look = Some(Look::Dropdown);
        self
    }

    /// The same menu button, its menu opening as `placement` says.
    #[must_use]
    pub(crate) fn menu_placement_to(mut self, placement: Placement) -> Self {
        if let Some((_, current)) = self.menu.as_mut() {
            *current = placement;
        }
        self
    }

    /// The state of the button's menu, if it opens one.
    pub(crate) fn menu_state(&self) -> Option<&MenuState> {
        self.menu.as_ref().map(|(state, _)| &**state)
    }

    /// The identifier of the button.
    pub fn id(&self) -> WidgetId {
        self.id
    }

    /// Resolves a dimension given at the call, or takes the style's.
    fn dimension(ui: &Ui<'_>, prop: Option<&Prop<kind::Dimension>>, fallback: f32) -> f32 {
        prop.map_or(fallback, |prop| prop.resolve(&ui.styles().tokens))
    }

    /// The size the button asks for: one interface unit high (or its height), never lower than
    /// its content; as wide as its content, paddings and side borders within its minimum and
    /// maximum widths, or its fixed width.
    pub fn size(&self, ui: &mut Ui<'_>) -> Vec2 {
        let border = self.border(ui);
        self.measure(ui, border)
    }

    /// [`Button::size`] with side borders of `border` (groups draw their own).
    pub(crate) fn measure(&self, ui: &mut Ui<'_>, border: f32) -> Vec2 {
        let defaults = self.defaults(ui);
        let metrics = self.metrics(ui);
        let height = Self::dimension(ui, self.height.as_ref(), defaults.height)
            .max(self.content.height(ui, &metrics) + 2.0 * defaults.padding_vertical)
            .ceil();
        let width = if let Some(width) = &self.width {
            width.resolve(&ui.styles().tokens)
        } else {
            let content = self.content.width(ui, &metrics);
            // A button showing an icon alone is square.
            let natural = if self.content.is_icon_only() {
                height.max(content + 2.0 * border)
            } else {
                let padding = Self::dimension(ui, self.padding.as_ref(), defaults.padding);
                content + 2.0 * (padding + border)
            };
            let min = Self::dimension(ui, self.min_width.as_ref(), defaults.min_width);
            let fitted = natural.ceil().max(min);
            self.max_width
                .as_ref()
                .map_or(fitted, |max| fitted.min(max.resolve(&ui.styles().tokens)))
        };
        Vec2::new(width, height)
    }

    /// Shows the button in `rect` and returns what happened: `clicked` when its action fired
    /// (per its [`Activation`], or a repeat), `changed` when it toggled its value.
    pub fn show(self, ui: &mut Ui<'_>, rect: Rect) -> Response {
        self.show_with_menu(ui, rect).0
    }

    /// [`Button::show`], handing back the state of the button's menu.
    pub(crate) fn show_with_menu(
        mut self,
        ui: &mut Ui<'_>,
        rect: Rect,
    ) -> (Response, Option<&'a mut MenuState>) {
        if let Some(state) = self.forced {
            self.draw(ui, rect, state);
            return (Response::default(), self.menu.take().map(|(menu, _)| menu));
        }
        // A disabled button still keeps the pointer from what lies under it.
        let raw = ui.interact(self.id, rect);
        let response = self.react(ui, raw, rect);
        let state = self.state_of(&response);
        self.draw(ui, rect, state);
        (response, self.menu.take().map(|(menu, _)| menu))
    }

    /// What the button in `rect` does with the pointer events of `response`: nothing when
    /// disabled or waiting (its menu closes); otherwise its action fires per its activation (or
    /// repeats), and opens or closes its menu, or flips its value. Returns the response with
    /// `clicked` meaning "fired".
    pub(crate) fn react(
        &mut self,
        ui: &mut Ui<'_>,
        mut response: Response,
        rect: Rect,
    ) -> Response {
        if !self.enabled || ui.is_waiting() {
            if let Some((menu, _)) = self.menu.as_mut() {
                menu.close();
            }
            return Response::default();
        }
        let fired = if self.repeat {
            response.pressed || ui.repeats(&response)
        } else {
            match self.activation {
                Activation::Release => response.clicked,
                Activation::Press => response.pressed,
                Activation::DoublePress => response.double_clicked,
            }
        };
        response.clicked = fired;
        if let Some((menu, placement)) = self.menu.as_mut() {
            if fired && menu.is_open() {
                menu.close();
            } else if fired {
                menu.open_for(rect, *placement);
            } else {
                menu.follow(rect);
            }
        } else if fired && let Some(value) = self.toggle.as_deref_mut() {
            *value = !*value;
            response.changed = true;
        }
        response
    }

    /// Draws the button in `rect` in `state`, without interaction: what [`Button::show`] and
    /// groups draw.
    pub(crate) fn draw(&self, ui: &mut Ui<'_>, rect: Rect, state: ControlState) {
        let colors = self.colors(ui);
        let radii = self.junction(rect, self.radii(ui));
        let border = self.border(ui);
        ui.scene().push_rect(
            &RectPrimitive::new(rect, colors.background.get(state))
                .with_corner_radii(radii)
                .with_border(border, colors.border.get(state)),
        );
        let ink = ContentColors {
            label: colors.content.get(state),
            icon: colors.icon.get(state),
        };
        self.draw_content(ui, rect, (border, border), ink);
    }

    /// Draws the content in `color` inside `rect`, centered vertically, clear of the side
    /// borders (`sides`: the left and right widths) and within the paddings; content that does
    /// not fit is clipped to `rect`.
    ///
    /// A label too long gives up its end first; icons that do not fit within the paddings take
    /// them, as much on each side, so that an icon stays centered in a button narrower than
    /// its paddings and the icon.
    pub(crate) fn draw_content(
        &self,
        ui: &mut Ui<'_>,
        rect: Rect,
        sides: (f32, f32),
        colors: ContentColors,
    ) {
        let content = self.shown_content();
        let metrics = self.metrics(ui);
        // The paddings give way before the label is cut, then before an icon would be.
        let padding = fitted_padding(
            Self::dimension(ui, self.padding.as_ref(), self.defaults(ui).padding),
            rect.width() - sides.0 - sides.1,
            content.width(ui, &metrics),
        );
        let left = rect.min.x + sides.0 + padding;
        let inner = Rect::from_min_max(
            Vec2::new(left, rect.min.y),
            Vec2::new((rect.max.x - sides.1 - padding).max(left), rect.max.y),
        );
        content.draw(ui, inner, rect, colors, &metrics);
    }

    /// Whether the button shows selected: switched on or chosen.
    pub(crate) fn is_selected(&self) -> bool {
        self.toggle.as_deref().copied().unwrap_or(self.selected)
    }

    /// Whether the button is active: its menu open.
    pub(crate) fn is_active(&self) -> bool {
        self.menu_state().is_some_and(MenuState::is_open)
    }

    /// The state the button shows after `response`: selected or not, active while its menu
    /// is open.
    pub(crate) fn state_of(&self, response: &Response) -> ControlState {
        if let Some(state) = self.forced {
            return state;
        }
        ControlState::of(response, self.is_selected(), self.enabled).activated(self.is_active())
    }
}

/// The padding on each side of content whose parts that cannot shrink are `fixed` wide, in
/// `room`: `padding`, or what is left on each side once they fit, as much on both.
fn fitted_padding(padding: f32, room: f32, fixed: f32) -> f32 {
    padding.min(((room - fixed) * 0.5).max(0.0))
}
