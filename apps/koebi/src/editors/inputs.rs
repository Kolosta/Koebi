//! The fields of a node's inputs, as a panel lays them out ([`Field`]): what a Properties
//! editor shows of a paint. Each field shows its input as the graph decides it
//! ([`transforms::input_value`]): an input a valid link drives ([`transforms::is_driven`])
//! shows the link's value, dimmed with its label, and is not edited; a row below says where
//! the value comes from and unlinks it ([`link`]). A link from what only evaluation computes (a
//! math node, a node group's output) has no value here: the field then shows the input's own,
//! dimmed.
//!
//! - **By type and quantity:** a color in a color field and its picker; a number in a number
//!   field, a length in the document's unit, an angle in degrees, a share on a bar from 0 to 1;
//!   a whole number; a vector in two fields; a transform in its location, rotation and scale
//!   (a skew it holds kept); a switch in a checkbox across the panel; a choice in a dropdown of
//!   its names ([`super::choices`]).
//! - **Undo:** a drag, or the picker's changes, is one gesture kept as one step; a typed value,
//!   a switch or a choice, one step. The step is named as the field.
//! - **What shows:** a field may show only while other inputs hold given choices
//!   ([`Field::when`], [`Field::unless`]); the rows below close up. Its lengths may count the
//!   view's pixels while another input holds a choice ([`Field::pixels_when`]). A field reads
//!   the choices of the fields above it, as they settled this frame. The labels' column fits
//!   the widest label of the layout, shown or not, so that it stays put as fields show.
//! - **Menus and pickers** are kept by the field's place in the layout, for one node: another
//!   node's start closed, and a picker left open for the last one keeps its changes.
//! - While another editor's gesture runs, the fields wait for it, and the other controls for
//!   any gesture.

use koebi_core::Rect;
use koebi_core::expr::{DEGREE, PIXEL};
use koebi_doc::{
    EnumKind, KindRef, NodeId, NodeKind, Quantity, SocketRef, SocketType, Value, ops, transforms,
};
use koebi_geom::Vector;
use koebi_i18n::{tr, trc};
use koebi_ui::{
    BarMapping, Checkbox, ColorFieldState, Dropdown, MenuItem, MenuState, NumberField,
    PropertyGroup, Ui, WidgetId,
};

use super::choices;
use super::fields::Edits;
use super::lengths::Lengths;
use super::placement::Editing;

mod color;
pub(crate) mod link;
mod transform;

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

/// The value of input `input` of `node`, as the graph decides it, and whether a valid link
/// drives it.
fn read(editing: &Editing<'_>, node: NodeId, input: usize) -> (Option<Value>, bool) {
    let graph = editing.session.document().graph();
    let socket = SocketRef::new(node, input);
    let is_driven = transforms::is_driven(graph, socket);
    let value = transforms::input_value(graph, socket).or_else(|| {
        // A link from what only evaluation computes: the input's own value.
        graph
            .node(node)
            .and_then(|current| current.input(input))
            .cloned()
    });
    (value, is_driven)
}

/// Whether condition `when` holds for `node`.
fn holds(editing: &Editing<'_>, node: NodeId, when: When) -> bool {
    let held = match read(editing, node, when.input).0 {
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
                SocketType::Transform => Some(
                    transform::PARTS
                        .iter()
                        .map(|&(label, _)| PropertyGroup::label_width(ui, &[tr(label), " ", "X"]))
                        .fold(0.0, f32::max),
                ),
                _ => Some(PropertyGroup::label_width(ui, &[field.text()])),
            }
        })
        .fold(0.0, f32::max)
}

/// Shows the fields `fields` of `node`, a node of a static kind, in `place`'s rows, editing it
/// through `editing`, their menus and pickers kept in `states`.
pub(crate) fn show(
    ui: &mut Ui<'_>,
    place: Place<'_, '_>,
    editing: &mut Editing<'_>,
    states: &mut States,
    (node, fields): (NodeId, &[Field]),
) {
    let Place {
        id,
        rows,
        window,
        lengths: document_lengths,
    } = place;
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
        if field.is_group_start {
            rows.start_group();
        }
        let (value, mut is_driven) = read(editing, node, field.input);
        // A swatch it follows drives it, which its field edits.
        let followed = color_slot
            .and_then(|_| ops::followed_swatch(editing.session.document(), node, field.input));
        is_driven &= followed.is_none();
        // A driven input's label is dimmed with its field.
        rows.set_enabled(!is_driven);
        let lengths = lengths_of(editing, node, field, document_lengths);
        let key = id.with(field.input as u64);
        let shown = Shown {
            key,
            node,
            field,
            is_driven,
        };
        let picker = color_slot.and_then(|slot| states.colors.get_mut(slot));
        match (decl.ty, value, picker) {
            (SocketType::Color, Some(Value::Color(color)), Some(state)) => {
                let at = rows.row(ui, field.text());
                let kept = (color, followed, state, &mut states.palette);
                color::field(ui, (at, window), editing, shown, kept);
            }
            (SocketType::Float, Some(Value::Float(number)), _) => {
                let at = rows.row(ui, field.text());
                number_field(ui, (at, decl.quantity, lengths), editing, shown, number);
            }
            (SocketType::Int, Some(Value::Int(number)), _) => {
                let at = rows.row(ui, field.text());
                let mut value = number;
                let enabled = editing.session.may_edit(editing.owner) && !is_driven;
                let mut built = NumberField::new(key, &mut value).enabled(enabled);
                if let Some(min) = field.min {
                    // A whole minimum, as its field counts.
                    #[allow(clippy::cast_possible_truncation, reason = "a small whole bound")]
                    let min = min as i64;
                    built = built.min(min);
                }
                let response = built.show(ui, at);
                editing.edits.answer(
                    editing.session,
                    editing.owner,
                    key,
                    field.label,
                    response,
                    |document| ops::set_property(document, node, field.input, Value::Int(value)),
                );
            }
            (SocketType::Vector, Some(Value::Vector(vector)), _) => {
                let rects = rows.vector(ui, field.text(), ["X", "Y"]);
                for (axis, rect) in rects.into_iter().enumerate() {
                    let component = if axis == 0 { vector.x } else { vector.y };
                    let shown = Shown {
                        key: key.with(axis as u64),
                        ..shown
                    };
                    let rebuilt = move |value: f64| {
                        if axis == 0 {
                            Vector::new(value, vector.y)
                        } else {
                            Vector::new(vector.x, value)
                        }
                    };
                    number_part(
                        ui,
                        (rect, decl.quantity, lengths),
                        editing,
                        shown,
                        (component, |value| Value::Vector(rebuilt(value))),
                    );
                }
            }
            (SocketType::Transform, Some(Value::Transform(affine)), _) => {
                let kept = (slot, &mut states.transform);
                transform::fields(ui, (rows, lengths), editing, shown, (affine, kept));
            }
            (SocketType::Bool, Some(Value::Bool(on)), _) => {
                let mut checked = on;
                let idle = editing.session.owner().is_none();
                Checkbox::new(key, &mut checked)
                    .label(field.text())
                    .enabled(idle && !is_driven)
                    .show(ui, rows.wide_row());
                if checked != on {
                    Edits::once(editing.session, field.label, |document| {
                        ops::set_property(document, node, field.input, Value::Bool(checked))
                    });
                }
            }
            (SocketType::Enum(enumeration), Some(Value::Enum(_, variant)), _) => {
                let at = rows.row(ui, field.text());
                let menu = &mut states.menus[slot];
                let chosen = dropdown(
                    ui,
                    (key, at, window),
                    editing,
                    menu,
                    (enumeration, variant, is_driven),
                );
                if let Some(chosen) = chosen
                    && chosen != variant
                {
                    Edits::once(editing.session, field.label, |document| {
                        ops::set_property(
                            document,
                            node,
                            field.input,
                            Value::Enum(enumeration, chosen),
                        )
                    });
                }
            }
            // What only links carry, a value of another type, a color past the pickers: no
            // field.
            _ => {}
        }
        if is_driven {
            rows.set_enabled(true);
            link::source_row(ui, rows, editing, (key, SocketRef::new(node, field.input)));
        }
    }
    rows.set_enabled(true);
}

/// What a number field edits: its id, its node and field, and whether a link drives it.
#[derive(Clone, Copy, Debug)]
struct Shown<'f> {
    key: WidgetId,
    node: NodeId,
    field: &'f Field,
    is_driven: bool,
}

/// The number field of a number input in `rect`, holding `number` (in the input's own units),
/// shown as its `quantity` reads.
fn number_field(
    ui: &mut Ui<'_>,
    measured: (Rect, Quantity, Lengths),
    editing: &mut Editing<'_>,
    shown: Shown<'_>,
    number: f64,
) {
    number_part(ui, measured, editing, shown, (number, Value::Float));
}

/// The number field of `number` (in the input's own units) in `rect`, shown as `quantity`
/// reads; `value` makes the input's value from the number set.
fn number_part(
    ui: &mut Ui<'_>,
    (rect, quantity, lengths): (Rect, Quantity, Lengths),
    editing: &mut Editing<'_>,
    shown: Shown<'_>,
    (number, value): (f64, impl FnOnce(f64) -> Value),
) {
    // How many of the input's units one of the field's is.
    let per = match quantity {
        Quantity::Length => lengths.per_unit,
        Quantity::Angle => 1.0_f64.to_radians(),
        _ => 1.0,
    };
    let mut shown_value = number / per;
    let enabled = editing.session.may_edit(editing.owner) && !shown.is_driven;
    let built = NumberField::new(shown.key, &mut shown_value).enabled(enabled);
    let built = match quantity {
        Quantity::Length => built.unit(lengths.unit).decimals(lengths.decimals),
        Quantity::Angle => built.unit(&DEGREE).decimals(2),
        Quantity::Percent => built.range(0.0, 1.0).bar(BarMapping::Linear).decimals(3),
        Quantity::Scalar => built.decimals(3),
    };
    let built = match shown.field.min {
        Some(min) => built.min(min / per),
        None => built,
    };
    let response = built.show(ui, rect);
    let set = value(shown_value * per);
    let (node, input) = (shown.node, shown.field.input);
    editing.edits.answer(
        editing.session,
        editing.owner,
        shown.key,
        shown.field.label,
        response,
        |document| ops::set_property(document, node, input, set),
    );
}

/// The dropdown of an input holding the choice `variant` of `enumeration` in `rect`, its menu
/// kept in `menu`: the choice made, if any.
fn dropdown(
    ui: &mut Ui<'_>,
    (key, rect, window): (WidgetId, Rect, Rect),
    editing: &Editing<'_>,
    menu: &mut MenuState,
    (enumeration, variant, is_driven): (EnumKind, u32, bool),
) -> Option<u32> {
    let (context, listed) = choices::of(enumeration);
    let items: [MenuItem<'_>; choices::MAX] = core::array::from_fn(|at| {
        listed
            .get(at)
            .map_or(MenuItem::action(""), |&(index, name)| {
                MenuItem::action(trc(context, name)).selected(index == variant)
            })
    });
    let label = listed
        .iter()
        .find(|(index, _)| *index == variant)
        .map_or("", |(_, name)| trc(context, name));
    let idle = editing.session.owner().is_none();
    let choice = Dropdown::new(key, menu, &items[..listed.len().min(choices::MAX)])
        .label(label)
        .enabled(idle && !is_driven)
        .show(ui, rect, window)?;
    listed.get(choice.index()).map(|(index, _)| *index)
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
        assert_eq!(
            read(&editing, driven, input),
            (Some(Value::Float(0.5)), true)
        );
        assert_eq!(
            read(&editing, ignored, input),
            (Some(Value::Float(1.0)), false)
        );
    }
}
