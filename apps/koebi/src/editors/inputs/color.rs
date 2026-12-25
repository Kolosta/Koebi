//! The field of a color input ([`super`]): its color in a color field whose picker offers the
//! document's swatches, named, and a last tile adding the color as a new one.
//!
//! - **Following a swatch**, picked in the palette or just added, the input shows the swatch's
//!   color, which its field edits: every input following it changes with it. The palette marks
//!   the swatch followed, whatever the color; a square button at the row's end, after the gap of
//!   the row's columns, unlinks the input, which keeps the color as its own.
//! - **Otherwise** the field edits the input's own color, and the palette marks no swatch:
//!   picking one follows it. Another node driving the input dims the field.

use koebi_core::{Color, LinearRgba, Rect, Vec2};
use koebi_doc::{NodeId, SwatchId, Swatches, ops};
use koebi_i18n::{fill, n_, tr};
use koebi_ui::{Button, ColorField, ColorFieldState, ColorPalette, PaletteChoice, Ui, WidgetId};

use super::Shown;
use crate::editors::fields::Edits;
use crate::editors::placement::Editing;

/// The undo step unlinking an input from its swatch.
const UNLINK: &str = n_!("Unlink From Swatch");

/// The document's swatches as a palette shows them, read again only when they change.
#[derive(Clone, Debug, Default)]
pub(super) struct Palette {
    ids: Vec<SwatchId>,
    /// Their colors as the document holds them, which tell a change.
    linear: Vec<LinearRgba>,
    /// The same, as the palette shows them.
    colors: Vec<Color>,
    names: Vec<String>,
}

impl Palette {
    /// Reads `swatches` again when they changed since the last frame.
    fn sync(&mut self, swatches: &Swatches) {
        let is_same = self.ids.len() == swatches.len()
            && swatches
                .iter()
                .zip(&self.ids)
                .zip(&self.linear)
                .zip(&self.names)
                .all(|(((swatch, &id), &color), name)| {
                    swatch.id == id && swatch.color == color && swatch.name == *name
                });
        if is_same {
            return;
        }
        self.ids.clear();
        self.ids.extend(swatches.iter().map(|swatch| swatch.id));
        self.linear.clear();
        self.linear
            .extend(swatches.iter().map(|swatch| swatch.color));
        self.colors.clear();
        self.colors
            .extend(swatches.iter().map(|swatch| swatch.color.to_srgb()));
        self.names.truncate(swatches.len());
        for (index, swatch) in swatches.iter().enumerate() {
            match self.names.get_mut(index) {
                Some(name) => name.clone_from(&swatch.name),
                None => self.names.push(swatch.name.clone()),
            }
        }
    }

    /// The place of swatch `id` in the palette.
    fn position(&self, id: SwatchId) -> Option<usize> {
        self.ids.iter().position(|&each| each == id)
    }
}

/// What a color field keeps or reads: the color it shows, the swatch it follows, its picker's
/// state and the palette.
pub(super) type Kept<'a> = (
    LinearRgba,
    Option<SwatchId>,
    &'a mut ColorFieldState,
    &'a mut Palette,
);

/// The name a swatch added from a field takes: `Swatch N`, translated.
fn swatch_name(number: usize) -> String {
    fill(tr("Swatch {number}"), &[("number", &number)])
}

/// The field of color input `shown`, which shows `color`, in `at`: its picker in `state`, opening
/// inside `window` and offering the document's swatches (kept in `palette`); following swatch
/// `followed`, the button unlinking it at the row's end.
pub(super) fn field(
    ui: &mut Ui<'_>,
    (at, window): (Rect, Rect),
    editing: &mut Editing<'_>,
    shown: Shown<'_>,
    (color, followed, state, palette): Kept<'_>,
) {
    let (key, node, input) = (shown.key, shown.node, shown.field.input);
    palette.sync(editing.session.document().swatches());
    let enabled = editing.session.may_edit(editing.owner) && !shown.is_driven;
    let (field_at, unlink_at) = match followed {
        Some(_) => split(ui, at),
        None => (at, None),
    };
    let mut picked = color.to_srgb();
    let offered = ColorPalette::new(&palette.colors)
        .names(&palette.names)
        .followed(followed.and_then(|id| palette.position(id)))
        .adding(enabled);
    let response = ColorField::new(key, &mut picked, state)
        .palette(offered)
        .enabled(enabled)
        .show(ui, field_at, window);
    let answer = (response, state.is_open());
    // The color unchanged, exactly as the document holds it.
    let value = if response.changed {
        picked.to_linear()
    } else {
        color
    };
    let ids = &palette.ids;
    editing.edits.answer_picker(
        editing.session,
        editing.owner,
        (key, shown.field.label),
        answer,
        |document| match response.palette {
            // The palette laid out this frame, its index is one of them.
            Some(PaletteChoice::Picked(index)) => ids
                .get(index)
                .map_or(Ok(()), |&id| ops::follow_swatch(document, node, input, id)),
            Some(PaletteChoice::Added) => {
                let name = ops::new_swatch_name(document, swatch_name);
                let id = ops::add_swatch(document, &name, value)?;
                ops::follow_swatch(document, node, input, id)
            }
            None => ops::set_color(document, node, input, value),
        },
    );
    if let Some(unlink_at) = unlink_at {
        unlink(ui, unlink_at, editing, (key, node, input));
    }
}

/// `at` cut in two: the field, and a square at its end, the gap of the row's columns between.
fn split(ui: &Ui<'_>, at: Rect) -> (Rect, Option<Rect>) {
    let side = at.height();
    let gap = ui.styles().property_group.column_gap;
    let square = Rect::from_min_max(Vec2::new(at.max.x - side, at.min.y), at.max);
    let end = (square.min.x - gap).max(at.min.x);
    let field = Rect::from_min_max(at.min, Vec2::new(end, at.max.y));
    (field, Some(square))
}

/// The button in `at` unlinking color input `input` of `node` (the field `key`'s) from its
/// swatch, keeping its color.
fn unlink(
    ui: &mut Ui<'_>,
    at: Rect,
    editing: &mut Editing<'_>,
    (key, node, input): (WidgetId, NodeId, usize),
) {
    let id = key.with(10);
    let is_idle = editing.session.owner().is_none();
    let clicked = Button::new(id)
        .icon(koebi_icons::actions::LINK_OFF)
        .enabled(is_idle)
        .show(ui, at)
        .clicked;
    ui.tooltip(id, tr("Unlink from the swatch, keeping its color"), at);
    if clicked {
        Edits::once(editing.session, UNLINK, |document| {
            ops::free_color(document, node, input)
        });
    }
}
