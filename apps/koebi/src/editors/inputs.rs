//! The fields of a node's inputs, as a panel lays them out ([`Field`]): what a Properties
//! editor shows of a paint, and a Fill or Stroke editor of the paints at one place across the
//! selection ([`Target`]). Each field shows its input as the graph decides it
//! ([`koebi_doc::transforms::input_value`]): an input a valid link drives
//! ([`koebi_doc::transforms::is_driven`]) shows the link's value, dimmed with its label, and is
//! not edited; a row below says where the value comes from and unlinks it ([`link`]). A link
//! from what only evaluation computes (a math node, a node group's output) has no value here:
//! the field then shows the input's own, dimmed.
//!
//! - **By type and quantity:** a color in a color field and its picker; a number in a number
//!   field, a length in the document's unit, an angle in degrees, a share on a bar from 0 to 1;
//!   a whole number; a vector in two fields; a transform in its location, rotation and scale
//!   (a skew it holds kept); a switch in a checkbox across the panel; a choice in a dropdown of
//!   its names ([`super::choices`]). Across the selection, a value the paints differ in shows
//!   mixed, and a change goes to every paint ([`target`]).
//! - **Undo:** a drag, or the picker's changes, is one gesture kept as one step; a typed value,
//!   a switch or a choice, one step. The step is named as the field.
//! - **What shows:** a field may show only while other inputs hold given choices
//!   ([`Field::when`], [`Field::unless`]); the rows below close up. Across the selection, the
//!   lead's choices decide; a length is not edited while the paints differ in the choice its
//!   unit follows ([`Field::pixels_when`]): one number would mean two lengths. Its lengths may count the
//!   view's pixels while another input holds a choice ([`Field::pixels_when`]). A field reads
//!   the choices of the fields above it, as they settled this frame. A transform may show only
//!   while it is set ([`Field::when_set`]). The labels' column fits
//!   the widest label of the layout, shown or not, so that it stays put as fields show.
//! - **Menus and pickers** are kept by the field's place in the layout, for one node: another
//!   node's start closed, and a picker left open for the last one keeps its changes.
//! - While another editor's gesture runs, the fields wait for it, and the other controls for
//!   any gesture.

use koebi_core::Rect;
use koebi_core::expr::PIXEL;
use koebi_doc::{Document, KindRef, NodeId, NodeKind, SocketRef, SocketType, Value};
use koebi_geom::Vector;
use koebi_i18n::{tr, trc};
use koebi_ui::{Checkbox, ColorFieldState, MenuState, NumberField, PropertyGroup, Ui, WidgetId};

use super::fields::Edits;
use super::lengths::Lengths;
use super::placement::Editing;

mod color;
pub(crate) mod link;
mod scalar;
mod target;
mod transform;

pub(crate) use scalar::{as_quantity, notation, per_shown};
pub(crate) use target::{Across, Target};
pub(crate) use transform::PARTS as TRANSFORM_PARTS;

/// The most fields a panel lays out.
pub(crate) const MAX_FIELDS: usize = 24;

/// The most color fields a panel lays out.
pub(crate) const MAX_COLORS: usize = 2;

/// A condition on another input of the node: it holds the choice `variant`, or any other.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct When {
    input: usize,
    variant: u32,
    is_held: bool,
}

/// The field of one of a node's inputs in a panel.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Field {
    input: usize,
    label: &'static str,
    context: Option<&'static str>,
    when: [Option<When>; 2],
    pixels: Option<When>,
    is_group_start: bool,
    is_set_only: bool,
    min: Option<f64>,
}

impl Field {
    /// The field of input `input`, labeled `label` (a message to translate, the name of its
    /// undo steps too).
    pub(crate) const fn new(input: usize, label: &'static str) -> Self {
        Self {
            input,
            label,
            context: None,
            when: [None, None],
            pixels: None,
            is_group_start: false,
            is_set_only: false,
            min: None,
        }
    }

    /// The same, its label translated in `context`: the context of the message marking it,
    /// for a word another message shares ("Join", a verb elsewhere).
    pub(crate) const fn context(mut self, context: &'static str) -> Self {
        self.context = Some(context);
        self
    }

    /// The same, starting a group of rows: a gap above it.
    pub(crate) const fn group(mut self) -> Self {
        self.is_group_start = true;
        self
    }

    /// The same, shown only while input `input` holds the choice `variant` (two conditions at
    /// most, which both hold).
    pub(crate) const fn when(self, input: usize, variant: u32) -> Self {
        self.condition(When {
            input,
            variant,
            is_held: true,
        })
    }

    /// The same, a transform's, shown only while its input is set: a link drives it, or it holds
    /// another value than a new node's. Its label heads its rows, and a drag that passes by that
    /// value keeps them.
    pub(crate) const fn when_set(mut self) -> Self {
        self.is_set_only = true;
        self
    }

    /// The same, shown only while input `input` holds another choice than `variant`.
    pub(crate) const fn unless(self, input: usize, variant: u32) -> Self {
        self.condition(When {
            input,
            variant,
            is_held: false,
        })
    }

    const fn condition(mut self, when: When) -> Self {
        assert!(
            self.when[1].is_none(),
            "a field shows for two conditions at most"
        );
        if self.when[0].is_none() {
            self.when[0] = Some(when);
        } else {
            self.when[1] = Some(when);
        }
        self
    }

    /// Its label, translated.
    fn text(&self) -> &'static str {
        match self.context {
            Some(context) => trc(context, self.label),
            None => tr(self.label),
        }
    }

    /// The same, its lengths counting the view's pixels while input `input` holds the choice
    /// `variant`, document units otherwise.
    pub(crate) const fn pixels_when(mut self, input: usize, variant: u32) -> Self {
        self.pixels = Some(When {
            input,
            variant,
            is_held: true,
        });
        self
    }

    /// The input it edits.
    #[cfg(test)]
    pub(crate) const fn input(&self) -> usize {
        self.input
    }

    /// The inputs whose choices it reads: what it shows for, what its lengths count in.
    #[cfg(test)]
    pub(crate) fn reads(&self) -> impl Iterator<Item = usize> + '_ {
        (self.when.iter().chain([&self.pixels]))
            .flatten()
            .map(|when| when.input)
    }

    /// The same, its number never under `min` (in the input's own units: document units,
    /// radians).
    pub(crate) const fn min(mut self, min: f64) -> Self {
        self.min = Some(min);
        self
    }
}

/// What a panel of fields keeps between frames, for the node it shows: each field's menu, by
/// its place in the layout, each color field's picker, by its place among the layout's color
/// fields, shown or not, and the parts a transform field showed last; and for every node, the
/// swatches its pickers offer.
#[derive(Clone, Debug)]
pub(crate) struct States {
    node: Option<NodeId>,
    menus: [MenuState; MAX_FIELDS],
    colors: [ColorFieldState; MAX_COLORS],
    transform: transform::Kept,
    palette: color::Palette,
}

impl Default for States {
    fn default() -> Self {
        Self {
            node: None,
            menus: core::array::from_fn(|_| MenuState::new()),
            colors: core::array::from_fn(|_| ColorFieldState::new()),
            transform: None,
            palette: color::Palette::default(),
        }
    }
}

impl States {
    /// The states of `node`'s fields: all closed when they were another node's.
    fn of(&mut self, node: NodeId) -> &mut Self {
        if self.node != Some(node) {
            let palette = core::mem::take(&mut self.palette);
            *self = Self {
                node: Some(node),
                palette,
                ..Self::default()
            };
        }
        self
    }
}

/// Where a panel's fields go and how they count lengths.
pub(crate) struct Place<'a, 'g> {
    /// The fields' ids are under it, each by its input's index.
    pub(crate) id: WidgetId,
    /// The panel's rows.
    pub(crate) rows: &'a mut PropertyGroup<'g>,
    /// The window, which menus and pickers open inside.
    pub(crate) window: Rect,
    /// How lengths read.
    pub(crate) lengths: Lengths,
}

/// The value input `input` of `node` shows, as the graph decides it.
fn read(editing: &Editing<'_>, node: NodeId, input: usize) -> Option<Value> {
    let document = editing.session.document();
    Target::Node(node)
        .read(document, input)
        .map(|shared| shared.value)
}

/// Whether condition `when` holds for `node`.
fn holds(editing: &Editing<'_>, node: NodeId, when: When) -> bool {
    let held = match read(editing, node, when.input) {
        Some(Value::Enum(_, variant)) => Some(variant),
        _ => None,
    };
    (held == Some(when.variant)) == when.is_held
}

/// Whether `field` shows for `node`: its conditions hold.
fn shows(editing: &Editing<'_>, node: NodeId, field: &Field) -> bool {
    field
        .when
        .iter()
        .flatten()
        .all(|&when| holds(editing, node, when))
}

/// Whether input `input` of `node` is set: a link drives it, or it holds another value than a
/// new node of its kind.
fn is_set(document: &Document, node: NodeId, input: usize) -> bool {
    let graph = document.graph();
    let Some(found) = graph.node(node) else {
        return false;
    };
    let initial = match found.kind() {
        KindRef::Static(kind) => kind.inputs.get(input).map(|decl| decl.initial.value()),
        _ => None,
    };
    !graph.links_into(SocketRef::new(node, input)).is_empty()
        || found.input(input) != initial.as_ref()
}

/// How `field`'s lengths read for `node`: in the view's pixels while its condition holds, as
/// `lengths` reads otherwise.
fn lengths_of(editing: &Editing<'_>, node: NodeId, field: &Field, lengths: Lengths) -> Lengths {
    match field.pixels {
        Some(when) if holds(editing, node, when) => Lengths {
            unit: &PIXEL,
            per_unit: 1.0,
            decimals: 1,
        },
        _ => lengths,
    }
}

/// The width of the widest label of `fields`, fields of a node of kind `kind`, in the labels'
/// column, whether it shows or not. A switch's label is across the panel.
pub(crate) fn widest_label(ui: &mut Ui<'_>, kind: &NodeKind, fields: &[Field]) -> f32 {
    fields
        .iter()
        .filter_map(|field| {
            let decl = kind.inputs.get(field.input)?;
            match decl.ty {
                SocketType::Bool => None,
                SocketType::Vector => {
                    Some(PropertyGroup::label_width(ui, &[field.text(), " ", "X"]))
                }
                SocketType::Transform => {
                    let heading = PropertyGroup::label_width(ui, &[field.text()]);
                    Some(
                        transform::PARTS
                            .iter()
                            .map(|&(label, _)| {
                                PropertyGroup::label_width(ui, &[tr(label), " ", "X"])
                            })
                            .fold(heading, f32::max),
                    )
                }
                _ => Some(PropertyGroup::label_width(ui, &[field.text()])),
            }
        })
        .fold(0.0, f32::max)
}

/// Shows the fields `fields` of `target`'s node, a node of a static kind, in `place`'s rows,
/// editing its nodes through `editing`, their menus and pickers kept in `states`. The fields
/// show for the choices the node shown holds.
pub(crate) fn show(
    ui: &mut Ui<'_>,
    place: Place<'_, '_>,
    editing: &mut Editing<'_>,
    states: &mut States,
    (target, fields): (Target<'_>, &[Field]),
) {
    let Place {
        id,
        rows,
        window,
        lengths: document_lengths,
    } = place;
    let node = target.node();
    let kind = match editing
        .session
        .document()
        .graph()
        .node(node)
        .map(koebi_doc::Node::kind)
    {
        Some(KindRef::Static(kind)) => *kind,
        _ => return,
    };
    let states = states.of(node);
    *rows = rows.fit_label(widest_label(ui, kind, fields));
    let mut colors = 0;
    for (slot, field) in fields.iter().enumerate().take(MAX_FIELDS) {
        let Some(decl) = kind.inputs.get(field.input) else {
            continue;
        };
        // A picker by its place among the layout's color fields, shown or not.
        let color_slot = matches!(decl.ty, SocketType::Color).then(|| {
            colors += 1;
            colors - 1
        });
        if !shows(editing, node, field) {
            continue;
        }
        if field.is_set_only && !is_set(editing.session.document(), node, field.input) {
            // A drag of its parts passing by a new node's value keeps it under the pointer.
            let was_shown = states.transform.is_some_and(|(at, _)| at == slot);
            if !(was_shown && editing.session.owner() == Some(editing.owner)) {
                states.transform = None;
                continue;
            }
        }
        if field.is_group_start {
            rows.start_group();
        }
        let Some(shared) = target.read(editing.session.document(), field.input) else {
            continue;
        };
        // A swatch the colors follow drives them, which their field edits.
        let is_driven = shared.is_driven;
        // Lengths the paints count in different units take no one number.
        let is_unit_mixed = field.pixels.is_some_and(|when| {
            let document = editing.session.document();
            (target.read(document, when.input)).is_some_and(|units| units.is_mixed)
        });
        let is_fixed = is_driven || is_unit_mixed;
        // A field not edited is dimmed with its label.
        rows.set_enabled(!is_fixed);
        let lengths = lengths_of(editing, node, field, document_lengths);
        let key = id.with(field.input as u64);
        let shown = Shown {
            key,
            target,
            field,
            is_fixed,
            is_mixed: shared.is_mixed,
        };
        let picker = color_slot.and_then(|slot| states.colors.get_mut(slot));
        match (decl.ty, shared.value, picker) {
            (SocketType::Color, Value::Color(color), Some(state)) => {
                let at = rows.row(ui, field.text());
                let kept = (color, shared.followed, state, &mut states.palette);
                color::field(ui, (at, window), editing, shown, kept);
            }
            (SocketType::Float, Value::Float(number), _) => {
                let at = rows.row(ui, field.text());
                scalar::number_field(ui, (at, decl.quantity, lengths), editing, shown, number);
            }
            (SocketType::Int, Value::Int(number), _) => {
                let at = rows.row(ui, field.text());
                whole_field(ui, at, editing, shown, number);
            }
            (SocketType::Vector, Value::Vector(vector), _) => {
                let rects = rows.vector(ui, field.text(), ["X", "Y"]);
                for (axis, rect) in rects.into_iter().enumerate() {
                    let part = move |value: &Value| match value {
                        Value::Vector(vector) if axis == 0 => Some(vector.x),
                        Value::Vector(vector) => Some(vector.y),
                        _ => None,
                    };
                    let document = editing.session.document();
                    let shown = Shown {
                        key: key.with(axis as u64),
                        is_mixed: target.is_part_mixed(document, field.input, part),
                        ..shown
                    };
                    let component = if axis == 0 { vector.x } else { vector.y };
                    // Each node's other part kept.
                    let rebuilt = move |number: f64, current: &Value| match current {
                        Value::Vector(vector) if axis == 0 => {
                            Some(Value::Vector(Vector::new(number, vector.y)))
                        }
                        Value::Vector(vector) => Some(Value::Vector(Vector::new(vector.x, number))),
                        _ => None,
                    };
                    let measured = (rect, decl.quantity, lengths);
                    scalar::number_part(ui, measured, editing, shown, (component, rebuilt));
                }
            }
            (SocketType::Transform, Value::Transform(affine), _) => {
                if field.is_set_only {
                    // Its parts' names may be those of the fields above: its own heads them.
                    rows.row(ui, field.text());
                }
                let kept = (slot, &mut states.transform);
                transform::fields(ui, (rows, lengths), editing, shown, (affine, kept));
            }
            (SocketType::Bool, Value::Bool(on), _) => {
                let mut checked = on;
                let idle = editing.session.owner().is_none();
                let changed = Checkbox::new(key, &mut checked)
                    .label(field.text())
                    .mixed(shown.is_mixed)
                    .enabled(idle && !is_fixed)
                    .show(ui, rows.wide_row())
                    .changed;
                if changed {
                    Edits::once(editing.session, field.label, |document| {
                        target.set(document, field.input, Value::Bool(checked))
                    });
                }
            }
            (SocketType::Enum(enumeration), Value::Enum(_, variant), _) => {
                let at = rows.row(ui, field.text());
                let menu = &mut states.menus[slot];
                let at = (key, at, window);
                let chosen =
                    scalar::dropdown(ui, at, editing, menu, (enumeration, variant, &shown));
                if let Some(chosen) = chosen
                    && (chosen != variant || shown.is_mixed)
                {
                    Edits::once(editing.session, field.label, |document| {
                        let value = Value::Enum(enumeration, chosen);
                        target.set(document, field.input, value)
                    });
                }
            }
            // What only links carry, a value of another type, a color past the pickers: no
            // field.
            _ => {}
        }
        if is_driven {
            rows.set_enabled(true);
            let input = (key, SocketRef::new(node, field.input));
            let unlink = |document: &mut Document| target.unlink(document, field.input);
            link::source_row_with(ui, rows, editing, input, unlink);
        }
    }
    rows.set_enabled(true);
}

/// The field of a whole number input in `at`, holding `number`, never under its field's least.
fn whole_field(
    ui: &mut Ui<'_>,
    at: Rect,
    editing: &mut Editing<'_>,
    shown: Shown<'_>,
    number: i64,
) {
    let mut value = number;
    let enabled = editing.session.may_edit(editing.owner) && !shown.is_fixed;
    let mut built = NumberField::new(shown.key, &mut value)
        .enabled(enabled)
        .mixed(shown.is_mixed);
    if let Some(min) = shown.field.min {
        // A whole minimum, as its field counts.
        #[allow(clippy::cast_possible_truncation, reason = "a small whole bound")]
        let min = min as i64;
        built = built.min(min);
    }
    let response = built.show(ui, at);
    let (target, input) = (shown.target, shown.field.input);
    editing.edits.answer(
        editing.session,
        editing.owner,
        shown.key,
        shown.field.label,
        response,
        |document| target.set(document, input, Value::Int(value)),
    );
}

/// What a field edits: its id, its target and field, whether it is not edited (a link drives
/// it, or its nodes count its lengths in different units) and whether its nodes differ in it.
#[derive(Clone, Copy, Debug)]
struct Shown<'f> {
    key: WidgetId,
    target: Target<'f>,
    field: &'f Field,
    is_fixed: bool,
    is_mixed: bool,
}

#[cfg(test)]
mod tests {
    use koebi_doc::kinds::{fill, float, path_object};
    use koebi_doc::ops::Shape;
    use koebi_doc::session::Owner;
    use koebi_doc::{Session, SocketRef, Value, ops};

    use super::*;

    #[test]
    fn a_field_reads_a_valid_link_s_value_and_its_own_through_an_invalid_one() {
        let (mut document, page) = ops::new_document().unwrap();
        let rectangle = Shape::Rectangle(Vector::new(10.0, 10.0));
        let square = ops::add_shape(&mut document, page.stack, rectangle).unwrap();
        let ellipse = Shape::Ellipse(Vector::new(2.0, 2.0));
        let other = ops::add_shape(&mut document, page.stack, ellipse).unwrap();
        let driven = ops::paints(&document, square).next().unwrap();
        let ignored = ops::add_fill(&mut document, square).unwrap();
        let number = document.add_node(float::KIND).unwrap();
        ops::set_property(&mut document, number, 0, Value::Float(0.5)).unwrap();
        let opacity = |paint| SocketRef::new(paint, fill::OPACITY.index());
        document
            .link(SocketRef::new(number, 0), opacity(driven))
            .unwrap();
        // A layer into a number does not convert.
        let layer = SocketRef::new(other, path_object::LOCAL_LAYER.index());
        document.link(layer, opacity(ignored)).unwrap();
        let mut session = Session::new(document);
        let mut edits = Edits::default();
        let editing = Editing {
            session: &mut session,
            owner: Owner(1),
            edits: &mut edits,
        };
        let input = fill::OPACITY.index();
        // What the field shows, and whether it is dimmed and left as it is.
        let shown = |paint| {
            let shared = Target::Node(paint).read(editing.session.document(), input);
            shared.map(|shared| (shared.value, shared.is_driven))
        };
        assert_eq!(shown(driven), Some((Value::Float(0.5), true)));
        assert_eq!(shown(ignored), Some((Value::Float(1.0), false)));
    }
}
