//! The header's fill and stroke chips: what new objects are painted with, or the active path
//! object's paints.
//!
//! - **Shown:** the active path object's top fill (a square of its color) and top stroke (a
//!   ring of its color), else the session's default style; a chip that paints nothing is
//!   crossed by a red diagonal (`viewport.chip.none`), its color kept for when it paints again.
//! - **Picked:** a click opens a picker below the chip, with the opacity, *No fill* or *No
//!   stroke*, and the stroke's width. Each change becomes the style of new objects and applies
//!   to the selected path objects ([`koebi_doc::ops::set_fill`], [`koebi_doc::ops::set_stroke`]):
//!   one undo step from the first change to the picker's closing.

use koebi_core::{Color, Rect, Vec2};
use koebi_doc::NodeId;
use koebi_doc::Session;
use koebi_doc::ops;
use koebi_doc::session::{DefaultStroke, DefaultStyle, Owner};
use koebi_i18n::{n_, tr};
use koebi_render::{LinePrimitive, RectPrimitive};
use koebi_ui::{Checkbox, ColorPicker, ColorPickerState, MenuState, NumberField, Ui, WidgetId};

use crate::editors::lengths::Lengths;

/// The widest stroke the chip sets, in document units.
const MOST_WIDTH: f64 = 1000.0;

/// What a chip paints with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Paint {
    Fill,
    Stroke,
}

impl Paint {
    /// The name of the undo step of its changes.
    const fn step(self) -> &'static str {
        match self {
            Self::Fill => n_!("Set fill"),
            Self::Stroke => n_!("Set stroke"),
        }
    }

    /// What its chip's tooltip says.
    const fn name(self) -> &'static str {
        match self {
            Self::Fill => n_!("Fill"),
            Self::Stroke => n_!("Stroke"),
        }
    }

    /// The option that paints nothing.
    const fn none(self) -> &'static str {
        match self {
            Self::Fill => n_!("No fill"),
            Self::Stroke => n_!("No stroke"),
        }
    }
}

/// How chips look.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct ChipStyle {
    /// The stroke chip's ring.
    pub(super) ring: f32,
    /// The diagonal across a chip that paints nothing.
    pub(super) none: Color,
}

/// A chip: what it paints with, and its picker while open.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Chip {
    paint: Paint,
    menu: MenuState,
    picker: ColorPickerState,
    /// The color the picker edits, kept while the chip paints nothing.
    color: Color,
    /// Whether it paints nothing.
    none: bool,
    /// The stroke's width, in document units.
    width: f64,
    /// A change to the selection runs, from the first change to the picker's closing.
    editing: bool,
}

impl Chip {
    pub(super) fn new(paint: Paint) -> Self {
        Self {
            paint,
            menu: MenuState::new(),
            picker: ColorPickerState::new(),
            color: Color::WHITE,
            none: false,
            width: 1.0,
            editing: false,
        }
    }

    /// What `style` paints with: its color and width, if it paints.
    fn of(paint: Paint, style: &DefaultStyle) -> Option<(Color, Option<f64>)> {
        match paint {
            Paint::Fill => style.fill.map(|color| (Color::from(color), None)),
            Paint::Stroke => style
                .stroke
                .map(|stroke| (Color::from(stroke.color), Some(stroke.width))),
        }
    }

    /// Takes what `style` paints with: its color, whether it paints, its width. When it paints
    /// nothing, the color and width are `fallback`'s, the style new objects take, if it paints.
    fn take(&mut self, style: &DefaultStyle, fallback: &DefaultStyle) {
        let painted = Self::of(self.paint, style);
        self.none = painted.is_none();
        if let Some((color, width)) = painted.or_else(|| Self::of(self.paint, fallback)) {
            self.color = color;
            if let Some(width) = width {
                self.width = width;
            }
        }
    }

    /// What it paints with: the fill's color, or the stroke.
    fn value(&self) -> (Option<koebi_core::LinearRgba>, Option<DefaultStroke>) {
        let color = (!self.none).then(|| self.color.to_linear());
        let stroke = color.map(|color| DefaultStroke {
            color,
            width: self.width,
        });
        (color, stroke)
    }
}

/// The style the chips show: the active path object's, else the one new objects take.
fn shown_style(session: &Session) -> DefaultStyle {
    session
        .selection()
        .active()
        .and_then(|active| ops::style_of(session.document(), active))
        .unwrap_or(session.context().style)
}

/// Shows `chip` at `rect` and its picker while open, below it inside `window`; applies its
/// changes, as `owner`. Returns the picker's content while open.
#[allow(
    clippy::too_many_arguments,
    reason = "a chip, where it lies, and what it edits"
)]
pub(super) fn show(
    ui: &mut Ui<'_>,
    id: WidgetId,
    chip: &mut Chip,
    rect: Rect,
    window: Rect,
    session: &mut Session,
    owner: Owner,
    style: ChipStyle,
) -> Option<Rect> {
    let response = ui.interact(id, rect);
    if response.clicked {
        if chip.menu.is_open() {
            chip.menu.close();
        } else {
            chip.take(&shown_style(session), &session.context().style);
            chip.picker.opened_with(chip.color);
            chip.menu.open_below(rect);
        }
    }
    if chip.menu.is_open() {
        chip.menu.follow(rect);
    } else {
        // Closed, it shows what the session holds now.
        chip.take(&shown_style(session), &session.context().style);
    }
    draw(
        ui,
        chip,
        rect,
        response.hovered || chip.menu.is_open(),
        style,
    );
    ui.tooltip(id, tr(chip.paint.name()), rect);
    let paint = chip.paint;
    let (row, gap) = (
        ui.styles().button.height,
        ui.styles().property_group.row_gap,
    );
    let Chip {
        menu,
        picker,
        color,
        none,
        width,
        ..
    } = chip;
    let picker_size = ColorPicker::new(id.with(1), picker, color).size(ui);
    // The width counts as the document is set up.
    let lengths = Lengths::of_document(session.document());
    let rows = match paint {
        Paint::Fill => 1.0,
        Paint::Stroke => 2.0,
    };
    let size = Vec2::new(picker_size.x, picker_size.y + rows * (row + gap));
    let mut content = None;
    let changed = ui
        .popup(id.with(2), menu, size, window, |ui, inside| {
            content = Some(inside);
            let area = Rect::from_origin_size(inside.min, picker_size);
            let mut changed = ColorPicker::new(id.with(1), picker, color)
                .show(ui, area)
                .changed;
            if changed {
                // A color chosen paints.
                *none = false;
            }
            let mut y = area.max.y + gap;
            let mut line = || {
                let line = Rect::from_min_max(
                    Vec2::new(inside.min.x, y),
                    Vec2::new(inside.max.x, y + row),
                );
                y += row + gap;
                line
            };
            if paint == Paint::Stroke {
                let at = line();
                let mut shown = lengths.shown(*width);
                let field = NumberField::new(id.with(3), &mut shown)
                    .range(0.0, lengths.shown(MOST_WIDTH))
                    .label(tr("Width"));
                if lengths.field(field).show(ui, at).changed {
                    *width = lengths.stored(shown);
                    changed = true;
                }
            }
            let at = line();
            changed |= Checkbox::new(id.with(4), none)
                .label(tr(paint.none()))
                .show(ui, at)
                .changed;
            changed
        })
        .unwrap_or(false);
    if changed {
        apply(session, owner, chip);
    }
    if chip.editing && !chip.menu.is_open() {
        // The picker closed: its changes are one step.
        session.commit(owner);
        chip.editing = false;
    }
    content.filter(|_| chip.menu.is_open())
}

/// Draws `chip` in `rect`: the color, a ring of it for a stroke, the diagonal when it paints
/// nothing.
fn draw(ui: &mut Ui<'_>, chip: &Chip, rect: Rect, lit: bool, style: ChipStyle) {
    let field = ui.styles().color_field;
    let outline = if lit {
        field.outline_hovered
    } else {
        field.outline
    };
    let radius = field.corner_radius;
    let scene = ui.scene();
    if !chip.none {
        let painted = match chip.paint {
            Paint::Fill => RectPrimitive::new(rect, chip.color),
            Paint::Stroke => {
                RectPrimitive::new(rect, Color::TRANSPARENT).with_border(style.ring, chip.color)
            }
        };
        scene.push_rect(&painted.with_corner_radius(radius));
    }
    scene.push_rect(
        &RectPrimitive::new(rect, Color::TRANSPARENT)
            .with_corner_radius(radius)
            .with_border(field.outline_width, outline),
    );
    if chip.none {
        ui.clipped(rect, |ui| {
            ui.scene().push_line(&LinePrimitive::new(
                Vec2::new(rect.min.x, rect.max.y),
                Vec2::new(rect.max.x, rect.min.y),
                style.ring * 0.5,
                style.none,
            ));
        });
    }
}

/// Applies what `chip` paints with: to the style of new objects, and to the selected path
/// objects within a gesture of `owner` that the picker's closing commits.
fn apply(session: &mut Session, owner: Owner, chip: &mut Chip) {
    let (fill, stroke) = chip.value();
    let style = &mut session.context_mut().style;
    match chip.paint {
        Paint::Fill => style.fill = fill,
        Paint::Stroke => style.stroke = stroke,
    }
    let document = session.document();
    let objects: Vec<NodeId> = session
        .selection()
        .objects()
        .iter()
        .copied()
        .filter(|object| ops::style_of(document, *object).is_some())
        .collect();
    if objects.is_empty() {
        return;
    }
    if !chip.editing {
        // Busy with another editor's gesture: only new objects take the style.
        if session.begin(owner, chip.paint.step()).is_err() {
            return;
        }
        chip.editing = true;
    }
    let Some(document) = session.gesture(owner) else {
        return;
    };
    for object in objects {
        let result = match chip.paint {
            Paint::Fill => ops::set_fill(document, object, fill),
            Paint::Stroke => ops::set_stroke(document, object, stroke),
        };
        if let Err(error) = result {
            koebi_core::warn!("the header's chip could not paint object {object:?}: {error:?}");
        }
    }
}
