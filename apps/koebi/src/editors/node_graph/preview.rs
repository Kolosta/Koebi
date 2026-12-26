//! What a node shows of a socket in the Node Graph (ADR 0037, [`Row::Preview`]): a Preview node
//! what enters it, a node showing its live preview what its first output of a picture gives.
//!
//! - **Pictures** show in a square, over a checkerboard where they are transparent, drawn at
//!   the size the square has on screen: its side in physical pixels to the next power of two,
//!   so that zooming draws them again only when the side doubles or halves. Until the window
//!   draws a picture, the one at the last size shows, or the checkerboard alone.
//! - **Values** show on the sunken background as the fields show them: a length in the
//!   document's unit, an angle in degrees, a vector's parts on two lines, a transform's
//!   location, rotation and scale on three, a choice by its name, a color as a swatch. Nothing
//!   shows as a dash. Too small to read, a value's background shows alone.
//! - **Asked for while drawn** ([`Previews::inspect`]): what a socket gives shows from the
//!   frame after it is first asked for, read in the scope of the uses of node groups the editor
//!   entered.
//!
//! [`Row::Preview`]: super::rows::Row::Preview

use core::fmt::Write as _;

use koebi_core::{Color, Extent, Rect, Vec2};
use koebi_doc::eval::Inspected;
use koebi_doc::{Node, NodeId, Quantity, Value};
use koebi_i18n::{nc_, tr, trc};
use koebi_render::{Corners, ImagePrimitive, RectPrimitive};
use koebi_ui::{Align, FontStyle, Ui, ValueText, checkerboard};

use super::fields;
use super::rows::{Lines, Look};
use super::style::Style;
use crate::canvas::previews::{MAX_CELL, Previews, Showing};
use crate::editors::choices;
use crate::editors::inputs::{TRANSFORM_PARTS, notation, per_shown};
use crate::editors::lengths::Lengths;

/// The smallest picture asked for, in physical pixels: a smaller square shows it shrunk.
const MIN_SIDE: u32 = 16;

/// The size a value is asked for at: its cell draws no picture.
const VALUE: Extent = Extent::new(1, 1);

/// The labels of a vector's parts, in order, as its fields name them.
const PARTS: [&str; 2] = ["X", "Y"];

/// Nothing, as a value shows it: a dash, as a field of values that differ.
const NOTHING: &str = "\u{2013}";

/// The context of the names of a boolean's values.
const BOOLEAN: &str = "boolean";

/// A boolean that holds, as a value shows it, to translate.
const TRUE: &str = nc_!("boolean", "True");
/// A boolean that does not.
const FALSE: &str = nc_!("boolean", "False");

/// What the nodes' previews are asked from: the window's previews, and the uses of node groups
/// the editor entered, outermost first.
pub(super) struct Inspecting<'a> {
    pub(super) previews: &'a mut Previews,
    pub(super) uses: &'a [NodeId],
}

/// Draws in `rect`, the row inside the node's padding, what `socket` of `node` gives, as `look`
/// says: a value in `detail` (the labels' font, how lengths read) when text can be read.
pub(super) fn draw(
    ui: &mut Ui<'_>,
    (node, socket, look): (&Node, Inspected, Look),
    rect: Rect,
    style: &Style,
    inspecting: &mut Inspecting<'_>,
    detail: Option<(&FontStyle, Lengths)>,
) {
    let preview = &style.preview;
    let asked = (inspecting.uses, node.id(), socket);
    let text = style.text_of(node);
    match look {
        Look::Picture => {
            let side = rect.width().min(rect.height());
            let extent = extent_of(ui, side);
            match inspecting.previews.inspect(asked, extent, preview.fill) {
                Showing::Picture(picture) => {
                    checker(ui, rect, style);
                    // The picture's corners rounded as the checkerboard's when it spans it.
                    let corner = if rect.width() - side < 0.5 {
                        preview.radius
                    } else {
                        0.0
                    };
                    let square = Rect::from_center_size(rect.center(), Vec2::splat(side));
                    ui.scene().push_image(&ImagePrimitive {
                        uv: picture.uv,
                        corner_radii: Corners::all(corner),
                        ..ImagePrimitive::new(picture.image, square)
                    });
                }
                Showing::Blank | Showing::Pending => checker(ui, rect, style),
                Showing::Nothing => {
                    background(ui, rect, style);
                    if let Some((font, _)) = detail {
                        ui.label(NOTHING, rect, font, style.text_muted, Align::Center);
                    }
                }
                // A value where a picture was awaited, as a link just changed: on a line.
                Showing::Value(value) => {
                    background(ui, rect, style);
                    if let Some((font, lengths)) = detail {
                        let read = (Quantity::Scalar, lengths);
                        draw_value(ui, Some(&value), rect, style, (font, text), read);
                    }
                }
            }
        }
        Look::Value { quantity, .. } => {
            background(ui, rect, style);
            // Too small to read: its background alone, nothing asked for.
            let Some((font, lengths)) = detail else {
                return;
            };
            let value = match inspecting.previews.inspect(asked, VALUE, preview.fill) {
                Showing::Value(value) => Some(value),
                Showing::Nothing => None,
                // Not known yet, or a picture where a value was awaited, as a link just
                // changed: its background alone.
                Showing::Picture(_) | Showing::Blank | Showing::Pending => return,
            };
            draw_value(
                ui,
                value.as_ref(),
                rect,
                style,
                (font, text),
                (quantity, lengths),
            );
        }
    }
}

/// The room what a node shows of a socket as `look` says asks for inside the node's padding,
/// lengths read as `lengths`: a picture's square, as wide as which a value is too, wider for the
/// lines of a vector and a transform with their labels and numbers as wide as a field of
/// theirs expects at widest.
pub(super) fn width(ui: &mut Ui<'_>, look: Look, lengths: Lengths, style: &Style) -> f32 {
    let square = style.preview.size;
    let Look::Value { quantity, lines } = look else {
        return square;
    };
    let number = |quantity| shown_number(fields::widest(quantity), quantity, lengths);
    let pair = |quantity| {
        let mut text = ValueText::new();
        let number = number(quantity);
        // Two numbers and their units fit the text.
        let _ = write!(text, "{}, {}", number.as_str(), number.as_str());
        text
    };
    let font = &ui.styles().text.label;
    let mut line = |label: &str, text: ValueText| {
        let label = ui.text_width(label, font);
        let text = ui.text_width(text.as_str(), font);
        label + style.label_gap + text + 2.0 * style.preview.padding
    };
    let widest = match lines {
        Lines::One => 0.0,
        Lines::Vector => PARTS
            .into_iter()
            .map(|label| line(label, number(quantity)))
            .fold(0.0, f32::max),
        Lines::Transform => {
            let [
                (location, of_location),
                (rotation, of_rotation),
                (scale, of_scale),
            ] = TRANSFORM_PARTS;
            [
                line(tr(location), pair(of_location)),
                line(tr(rotation), number(of_rotation)),
                line(tr(scale), pair(of_scale)),
            ]
            .into_iter()
            .fold(0.0, f32::max)
        }
    };
    square.max(widest)
}

/// The size of the picture of a square `side` long in the space in force: its side in
/// physical pixels, to the next power of two, from [`MIN_SIDE`] to the largest cell.
fn extent_of(ui: &Ui<'_>, side: f32) -> Extent {
    let physical = (side * ui.scale() * ui.scale_factor()).ceil().max(0.0);
    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "a square on screen, in physical pixels, held to the cells' sizes"
    )]
    let side = (physical as u32)
        .clamp(MIN_SIDE, MAX_CELL)
        .next_power_of_two()
        .min(MAX_CELL);
    Extent::new(side, side)
}

/// The checkerboard behind a picture, over `rect`.
fn checker(ui: &mut Ui<'_>, rect: Rect, style: &Style) {
    let preview = &style.preview;
    let scene = ui.scene();
    checkerboard(
        scene,
        rect,
        preview.radius,
        preview.checker,
        preview.checker_size,
    );
}

/// The sunken background behind a value, over `rect`.
fn background(ui: &mut Ui<'_>, rect: Rect, style: &Style) {
    let preview = &style.preview;
    let back = RectPrimitive::new(rect, preview.background).with_corner_radius(preview.radius);
    ui.scene().push_rect(&back);
}

/// Draws `value`, or a dash for none, in `rect`, in `text` (a font and a color), its numbers
/// read as `quantity` with lengths as `lengths` say.
fn draw_value(
    ui: &mut Ui<'_>,
    value: Option<&Value>,
    rect: Rect,
    style: &Style,
    (font, color): (&FontStyle, Color),
    read: (Quantity, Lengths),
) {
    let inset = style.preview.padding;
    let line = |index: usize| {
        #[allow(clippy::cast_precision_loss, reason = "three lines at most")]
        let top = rect.min.y + index as f32 * (style.row_height + style.row_gap);
        Rect::from_min_max(
            Vec2::new(rect.min.x + inset, top),
            Vec2::new(rect.max.x - inset, top + style.row_height),
        )
    };
    let value = match value {
        Some(Value::Geometry(_) | Value::None) | None => {
            ui.label(NOTHING, line(0), font, style.text_muted, Align::Center);
            return;
        }
        Some(&Value::Color(color)) => {
            let color = color.to_srgb();
            let swatch = Rect::from_min_max(rect.min, Vec2::new(rect.max.x, line(0).max.y));
            if color.a < 1.0 {
                checker(ui, swatch, style);
            }
            let fill = RectPrimitive::new(swatch, color).with_corner_radius(style.preview.radius);
            ui.scene().push_rect(&fill);
            return;
        }
        Some(value) => value,
    };
    for (index, shown) in lines_of(value, read).iter().enumerate() {
        let Some(Line { label, text }) = shown else {
            continue;
        };
        let at = line(index);
        if label.is_empty() {
            ui.label(text.as_str(), at, font, color, Align::Center);
        } else {
            // The text right of its label, past the label gap: cut rather than over it.
            let used = ui.label(label, at, font, color, Align::Start);
            let start = (at.min.x + used + style.label_gap).min(at.max.x);
            let rest = Rect::from_min_max(Vec2::new(start, at.min.y), at.max);
            ui.label(text.as_str(), rest, font, color, Align::End);
        }
    }
}

/// A line of a value as a node shows it: a label at its start, empty for none, and its text,
/// at its end after a label, in its middle alone.
#[derive(Clone, Copy, Debug)]
struct Line<'a> {
    label: &'a str,
    text: Said<'a>,
}

/// What a line says: a text of the value or of the interface, or a number written in place.
#[derive(Clone, Copy, Debug)]
enum Said<'a> {
    Borrowed(&'a str),
    Written(ValueText),
}

impl Said<'_> {
    fn as_str(&self) -> &str {
        match self {
            Self::Borrowed(text) => text,
            Self::Written(text) => text.as_str(),
        }
    }
}

/// The lines `value` shows on, its numbers read as `quantity` with lengths as `lengths` say: a
/// vector's parts on two, a transform's location, rotation and scale on three, a boolean, a
/// whole number, a number, a text or a choice on one; a color, which shows as a swatch, and
/// what gives nothing on none.
fn lines_of(value: &Value, (quantity, lengths): (Quantity, Lengths)) -> [Option<Line<'_>>; 3] {
    let number =
        |value: f64, quantity: Quantity| Said::Written(shown_number(value, quantity, lengths));
    let alone = |text| [Some(Line { label: "", text }), None, None];
    match value {
        &Value::Vector(vector) => {
            let [x, y] = PARTS;
            [
                Some(Line {
                    label: x,
                    text: number(vector.x, quantity),
                }),
                Some(Line {
                    label: y,
                    text: number(vector.y, quantity),
                }),
                None,
            ]
        }
        &Value::Transform(affine) => {
            let parts = affine.decompose().transform;
            let pair = |[x, y]: [f64; 2], quantity| {
                let mut text = ValueText::new();
                let (x, y) = (
                    shown_number(x, quantity, lengths),
                    shown_number(y, quantity, lengths),
                );
                // Two numbers and their units fit the text.
                let _ = write!(text, "{}, {}", x.as_str(), y.as_str());
                Said::Written(text)
            };
            let [
                (location, of_location),
                (rotation, of_rotation),
                (scale, of_scale),
            ] = TRANSFORM_PARTS;
            [
                Some(Line {
                    label: tr(location),
                    text: pair([parts.location.x, parts.location.y], of_location),
                }),
                Some(Line {
                    label: tr(rotation),
                    text: number(parts.rotation, of_rotation),
                }),
                Some(Line {
                    label: tr(scale),
                    text: pair([parts.scale.x, parts.scale.y], of_scale),
                }),
            ]
        }
        &Value::Bool(is_true) => alone(Said::Borrowed(trc(
            BOOLEAN,
            if is_true { TRUE } else { FALSE },
        ))),
        &Value::Int(whole) => {
            let mut text = ValueText::new();
            // A whole number fits the text.
            let _ = write!(text, "{whole}");
            alone(Said::Written(text))
        }
        &Value::Float(float) => alone(number(float, quantity)),
        Value::Text(text) => alone(Said::Borrowed(&text.0)),
        &Value::Enum(kind, variant) => alone(Said::Borrowed(choices::name(kind, variant))),
        Value::Color(_) | Value::Geometry(_) | Value::None => [None; 3],
    }
}

/// `value`, in an input's own units, as a field of `quantity` shows it: a length in the unit of
/// `lengths`, an angle in degrees.
fn shown_number(value: f64, quantity: Quantity, lengths: Lengths) -> ValueText {
    let (decimals, unit) = notation(quantity, lengths);
    ValueText::shown(value / per_shown(quantity, lengths), decimals, unit)
}

#[cfg(test)]
mod tests {
    use koebi_doc::UnitSystem;

    use super::*;

    #[test]
    fn numbers_show_as_their_fields_do() {
        let lengths = Lengths::system(UnitSystem::Metric);
        let shown = |value, quantity| shown_number(value, quantity, lengths);
        assert_eq!(shown(12.5, Quantity::Length).as_str(), "12.50 mm");
        assert_eq!(
            shown(core::f64::consts::FRAC_PI_2, Quantity::Angle).as_str(),
            "90.00\u{b0}"
        );
        assert_eq!(shown(0.25, Quantity::Percent).as_str(), "0.250");
        assert_eq!(shown(-3.0, Quantity::Scalar).as_str(), "-3.000");
        let inches = Lengths::system(UnitSystem::Imperial);
        assert_eq!(
            shown_number(25.4, Quantity::Length, inches).as_str(),
            "1.000 in"
        );
    }

    /// What the lines of `value` say, read as `quantity` in millimetres: each label and text.
    fn said(value: &Value, quantity: Quantity) -> Vec<(String, String)> {
        let lengths = Lengths::system(UnitSystem::Metric);
        (lines_of(value, (quantity, lengths)).iter().flatten())
            .map(|line| (line.label.to_owned(), line.text.as_str().to_owned()))
            .collect()
    }

    /// `label` and `text` as [`said`] gives them.
    fn line(label: &str, text: &str) -> (String, String) {
        (label.to_owned(), text.to_owned())
    }

    #[test]
    fn values_show_on_the_lines_their_type_takes_as_fields_read_them() {
        use koebi_doc::{EnumKind, Text};
        use koebi_geom::{Affine, Vector};

        let vector = Value::Vector(Vector::new(12.5, -3.0));
        assert_eq!(
            said(&vector, Quantity::Length),
            [line("X", "12.50 mm"), line("Y", "-3.00 mm")]
        );
        // A transform's location in the document's unit, its rotation in degrees.
        let affine = Affine::translate(Vector::new(10.0, 5.0))
            * Affine::rotate(core::f64::consts::FRAC_PI_2)
            * Affine::scale(2.0, 0.5);
        assert_eq!(
            said(&Value::Transform(affine), Quantity::Scalar),
            [
                line("Location", "10.00 mm, 5.00 mm"),
                line("Rotation", "90.00\u{b0}"),
                line("Scale", "2.000, 0.500"),
            ]
        );
        assert_eq!(
            said(&Value::Float(0.5), Quantity::Angle),
            [line("", "28.65\u{b0}")]
        );
        assert_eq!(said(&Value::Int(-42), Quantity::Scalar), [line("", "-42")]);
        assert_eq!(
            said(&Value::Bool(true), Quantity::Scalar),
            [line("", "True")]
        );
        assert_eq!(
            said(&Value::Bool(false), Quantity::Scalar),
            [line("", "False")]
        );
        let text = Value::Text(Text("Title".into()));
        assert_eq!(said(&text, Quantity::Scalar), [line("", "Title")]);
        let choice = Value::Enum(EnumKind::FillRule, 1);
        assert_eq!(said(&choice, Quantity::Scalar), [line("", "Even-Odd")]);
        // A color shows as a swatch, nothing as a dash: no lines of text.
        let color = Value::Color(koebi_core::LinearRgba::new(1.0, 0.0, 0.0, 1.0));
        assert_eq!(said(&color, Quantity::Scalar), []);
        assert_eq!(said(&Value::None, Quantity::Scalar), []);
    }

    #[test]
    fn values_are_said_in_the_language_of_the_interface() {
        let french = (koebi_i18n::languages().iter())
            .find(|language| language.code() == "fr")
            .expect("French");
        koebi_i18n::with_language(french, || {
            assert_eq!(
                said(&Value::Bool(true), Quantity::Scalar),
                [line("", "Vrai")]
            );
            let affine = koebi_geom::Affine::IDENTITY;
            let labels: Vec<_> = (said(&Value::Transform(affine), Quantity::Scalar).into_iter())
                .map(|(label, _)| label)
                .collect();
            assert_eq!(labels, ["Position", "Rotation", "\u{c9}chelle"]);
        });
    }

    #[test]
    fn pictures_are_asked_for_at_their_size_on_screen_to_a_power_of_two() {
        use koebi_core::Space;
        use koebi_render::Scene;
        use koebi_ui::{Input, Styles, UiState};

        let design =
            koebi_design::DesignSystem::new(&koebi_tokens::KOEBI).expect("Koebi's schema is valid");
        let styles = Styles::resolve(&design);
        let (input, mut scene, mut state) = (Input::new(), Scene::new(), UiState::new());
        let mut ui = Ui::new(&mut scene, &styles, &input, &mut state);
        let at = |ui: &mut Ui<'_>, zoom: f32| {
            ui.space(Space::new(zoom, Vec2::ZERO), |ui| extent_of(ui, 120.0))
        };
        assert_eq!(at(&mut ui, 1.0), Extent::new(128, 128));
        assert_eq!(at(&mut ui, 1.1), Extent::new(256, 256));
        assert_eq!(at(&mut ui, 0.25), Extent::new(32, 32));
        // Held to the cells' sizes: not below the smallest, nor past the largest.
        assert_eq!(at(&mut ui, 0.01), Extent::new(MIN_SIDE, MIN_SIDE));
        assert_eq!(at(&mut ui, 40.0), Extent::new(MAX_CELL, MAX_CELL));
        assert_eq!(at(&mut ui, 0.0), Extent::new(MIN_SIDE, MIN_SIDE));
    }
}
