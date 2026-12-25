//! How a number field looks: its box in the colors of its state, the bar of a bounded field,
//! its label, its value and unit (a dash when mixed), and on hover its step buttons.

use core::fmt::Write as _;

use crate::icon::icon_bounds;
use koebi_core::{Color, Rect, Vec2};
use koebi_render::{Corners, RectPrimitive};

use super::format::ValueText;
use super::{BACKGROUND, BORDER, FILL, NumberField, Numeric};
use crate::text::Align;
use crate::ui::{Response, Ui};
use crate::widgets::parts::{ControlState, MIXED};
use crate::widgets::snap;

impl<N: Numeric> NumberField<'_, N> {
    /// The color of `part` in `state`: the call's, or the style's.
    fn color(&self, ui: &Ui<'_>, part: usize, state: ControlState) -> Color {
        let style = &ui.styles().number_field;
        let fallback = match part {
            BACKGROUND => style.background,
            BORDER => style.border,
            _ => style.fill,
        }
        .get(state);
        Self::prop(ui, self.colors[part][state.index()].as_ref(), fallback)
    }

    /// Draws the field in `rect` in `state`: the box, the bar, the text (clear of the step
    /// buttons when the field `has_steps`), and the step buttons `steps` when they show.
    #[allow(clippy::too_many_arguments, reason = "the parts of one field")]
    pub(super) fn draw(
        &self,
        ui: &mut Ui<'_>,
        rect: Rect,
        body: Rect,
        state: ControlState,
        has_steps: bool,
        steps: Option<[Rect; 2]>,
        step_responses: &[Response; 2],
    ) {
        let style = &ui.styles().number_field;
        let radii = self
            .radii
            .as_ref()
            .map_or(Corners::all(style.corner_radius), |radii| {
                radii.resolve(&ui.styles().tokens)
            });
        let border_width = Self::prop(ui, self.border_width.as_ref(), style.border_width);
        let (background, border) = (
            self.color(ui, BACKGROUND, state),
            self.color(ui, BORDER, state),
        );
        let rect = snap(rect, ui.pixel_grid());
        ui.scene().push_rect(
            &RectPrimitive::new(rect, background)
                .with_corner_radii(radii)
                .with_border(border_width, border),
        );
        ui.clipped(rect, |ui| {
            self.draw_bar(ui, rect, radii, border_width, state);
            if let Some(areas) = steps {
                self.draw_steps(ui, areas, step_responses, radii, border_width);
            }
            self.draw_text(ui, rect, body, has_steps, state);
        });
    }

    /// The bar of a bounded field, inside the border, filled to where the value lies.
    fn draw_bar(
        &self,
        ui: &mut Ui<'_>,
        rect: Rect,
        radii: Corners,
        border_width: f32,
        state: ControlState,
    ) {
        // Values that differ fill no bar.
        let Some(mapping) = self.shown_bar().filter(|_| !self.is_mixed) else {
            return;
        };
        #[allow(
            clippy::cast_possible_truncation,
            reason = "a fraction from 0 to 1 fits f32"
        )]
        let fraction = mapping.fraction(self.value.to_f64(), self.min, self.max) as f32;
        if fraction <= 0.0 {
            return;
        }
        let inner = rect.inset(border_width);
        let fraction = fraction.min(1.0);
        let fill = if self.vertical {
            let top = inner.max.y - inner.height() * fraction;
            Rect::from_min_max(Vec2::new(inner.min.x, top), inner.max)
        } else {
            let right = inner.min.x + inner.width() * fraction;
            Rect::from_min_max(inner.min, Vec2::new(right, inner.max.y))
        };
        // A plain rectangle cut by the field's inner shape: near either end, the fill follows
        // the rounded corners instead of passing them.
        let inset = |radius: f32| (radius - border_width).max(0.0);
        let shape = Corners {
            top_left: inset(radii.top_left),
            top_right: inset(radii.top_right),
            bottom_left: inset(radii.bottom_left),
            bottom_right: inset(radii.bottom_right),
        };
        let color = self.color(ui, FILL, state);
        ui.clipped_rounded(inner, shape, |ui| {
            ui.scene().push_rect(&RectPrimitive::new(fill, color));
        });
    }

    /// The step buttons: a chevron each, the hovered one on a translucent background inside the
    /// border, rounded like the end of the field it lies at.
    fn draw_steps(
        &self,
        ui: &mut Ui<'_>,
        areas: [Rect; 2],
        responses: &[Response; 2],
        radii: Corners,
        border_width: f32,
    ) {
        let style = &ui.styles().number_field;
        let inset = |radius: f32| (radius - border_width).max(0.0);
        let ends = if self.vertical {
            [
                Corners {
                    bottom_left: inset(radii.bottom_left),
                    bottom_right: inset(radii.bottom_right),
                    ..Corners::ZERO
                },
                Corners {
                    top_left: inset(radii.top_left),
                    top_right: inset(radii.top_right),
                    ..Corners::ZERO
                },
            ]
        } else {
            [
                Corners {
                    top_left: inset(radii.top_left),
                    bottom_left: inset(radii.bottom_left),
                    ..Corners::ZERO
                },
                Corners {
                    top_right: inset(radii.top_right),
                    bottom_right: inset(radii.bottom_right),
                    ..Corners::ZERO
                },
            ]
        };
        let icons = if self.vertical {
            [
                koebi_icons::interface::CHEVRON_DOWN,
                koebi_icons::interface::CHEVRON_UP,
            ]
        } else {
            [
                koebi_icons::interface::CHEVRON_LEFT,
                koebi_icons::interface::CHEVRON_RIGHT,
            ]
        };
        for (((area, icon), response), end) in areas.into_iter().zip(icons).zip(responses).zip(ends)
        {
            let hovered = response.hovered || response.held;
            if hovered {
                ui.scene().push_rect(
                    &RectPrimitive::new(area.inset(border_width), style.step_background)
                        .with_corner_radii(end),
                );
            }
            let color = if hovered {
                style.step_hovered
            } else {
                style.step
            };
            ui.icon(icon_bounds(area, style.step_icon_size), icon, color);
        }
    }

    /// The label at the start and the value at the end, or the value centred; the unit after
    /// the value in its own color.
    fn draw_text(&self, ui: &mut Ui<'_>, rect: Rect, body: Rect, steps: bool, state: ControlState) {
        let style = &ui.styles().number_field;
        let font = &ui.styles().text.body;
        // The text keeps clear of the step buttons, shown or not, so that it does not move.
        let area = if self.vertical || !steps { rect } else { body };
        let area = Rect::from_min_max(
            Vec2::new(area.min.x + style.padding, area.min.y),
            Vec2::new(
                (area.max.x - style.padding).max(area.min.x + style.padding),
                area.max.y,
            ),
        );
        let disabled = state.is_disabled();
        let text_color = if disabled {
            style.text_disabled
        } else {
            style.text
        };
        let unit_color = if disabled {
            style.text_disabled
        } else {
            style.unit
        };
        // Values that differ show a dash, without a unit.
        let (number, unit) = if self.is_mixed {
            let mut dash = ValueText::new();
            // A dash fits the buffer.
            let _ = dash.write_str(MIXED);
            (dash, ValueText::new())
        } else {
            (
                ValueText::shown(self.value.to_f64(), self.decimals_shown(), None),
                ValueText::unit(self.unit),
            )
        };
        let (number, unit) = (number.as_str(), unit.as_str());
        let number_width = ui.text_width(number, font);
        let unit_width = ui.text_width(unit, font);
        let total = number_width + unit_width;
        // A narrow vertical field shows no value rather than a cut one.
        if self.vertical && total > area.width() {
            return;
        }
        let start = match self.label.filter(|_| !self.vertical) {
            Some(label) => {
                let label_color = if disabled {
                    style.text_disabled
                } else {
                    style.label
                };
                let room = Rect::from_min_max(
                    area.min,
                    Vec2::new(
                        (area.max.x - total - style.padding).max(area.min.x),
                        area.max.y,
                    ),
                );
                ui.label(label, room, font, label_color, Align::Start);
                area.max.x - total
            }
            None => area.min.x + (area.width() - total) * 0.5,
        };
        let start = start.max(area.min.x);
        let number_rect = Rect::from_min_max(
            Vec2::new(start, area.min.y),
            Vec2::new((start + number_width).min(area.max.x), area.max.y),
        );
        ui.label(number, number_rect, font, text_color, Align::Start);
        if !unit.is_empty() {
            let unit_rect = Rect::from_min_max(
                Vec2::new(number_rect.max.x, area.min.y),
                Vec2::new(area.max.x, area.max.y),
            );
            ui.label(unit, unit_rect, font, unit_color, Align::Start);
        }
    }
}
