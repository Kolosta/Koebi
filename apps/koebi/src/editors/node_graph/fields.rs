//! The fields of the inputs no link enters, as the Node Graph's nodes show them: each input's
//! own value in the field of its type, edited as the Properties editor edits it
//! ([`super::super::inputs`]).
//!
//! - **By type:** a number in a number field, its label inside, read as its quantity (a length
//!   in the document's unit, an angle in degrees, a share on a bar from 0 to 1); a whole number;
//!   a switch in a checkbox beside its label; a color in a color field and a choice in a dropdown,
//!   each right of its label; a vector in two number fields, X and Y, on the lines below its
//!   label. Other types (geometry, paints, layers, coverage, transforms, text) have no field in a
//!   node: their sockets take links.
//! - **Widths** do not follow the values, so that a node keeps its width as they change: a number
//!   field takes room for the widest value its quantity expects ([`widest`]), a dropdown for its
//!   widest choice. The fields right of their labels line up in one column in their node, past
//!   the widest of those labels ([`Width::Beside`]).
//! - **Editing** ([`super::super::fields::Edits`]): a drag of a number field is one gesture of
//!   the fields' own owner ([`super::fields_owner`]), kept as one undo step that Escape or a
//!   right click puts back; a color picker's changes are one too, kept as it closes, given up by
//!   bringing back the color it opened with (a graph's picker has no palette); a typed value, a
//!   step, a notch of the wheel with Ctrl, a switch or a choice is one step of its own, named as
//!   the input. Drawing the nodes reads the document only: what the fields answered is applied
//!   once they are drawn ([`States::apply`]). While another gesture runs, the fields wait for
//!   it, switches and choices for the fields' own too; the editor's move holds the pointer, so
//!   nothing reaches them and they need not dim for it. The numbers take no bounds yet, where
//!   the Properties editor's fields keep some: the inputs' declarations are to carry them.
//! - **Menus and pickers**: one is open at a time, a press outside it closing it and reaching
//!   nothing else; the field that opened it keeps the editor's state, the others show closed. One
//!   whose field is no longer drawn closes, and so does every one when another document shows.

use koebi_core::{Color, Rect, Vec2};
use koebi_doc::session::Owner;
use koebi_doc::{
    Document, EnumKind, Graph, GroupId, KindRef, Node, NodeId, Quantity, Session, SocketType,
    Value, ops,
};
use koebi_geom::Vector;
use koebi_i18n::{n_, trc};
use koebi_ui::{
    Align, Checkbox, ColorField, ColorFieldResponse, ColorFieldState, Dropdown, MenuState,
    NumberField, NumberFieldResponse, Ui, WidgetId,
};

use super::style::Style;
use crate::editors::fields::Edits;
use crate::editors::inputs::{as_quantity, per_shown};
use crate::editors::lengths::Lengths;
use crate::editors::{choices, node_names};

/// The name of a step setting an input whose kind names none (a node group's).
const SET_INPUT: &str = n_!("Set Input");

/// The field an input with no link shows its value in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Field {
    /// A number in a number field, its label inside, read as `quantity`.
    Number(Quantity),
    /// A whole number in a number field, its label inside.
    Whole,
    /// A switch in a checkbox beside its label.
    Switch,
    /// A color in a color field, right of its label.
    Color,
    /// A choice of `EnumKind` in a dropdown, right of its label.
    Choice(EnumKind),
    /// A vector in two number fields, X and Y, read as `quantity`, on the lines below its label.
    Vector(Quantity),
}

impl Field {
    /// The field of an input of type `ty`, taking several links or not, read as `quantity`;
    /// `None` for a type a node shows no field of.
    pub(super) const fn of(ty: SocketType, is_multi: bool, quantity: Quantity) -> Option<Self> {
        if is_multi {
            return None;
        }
        match ty {
            SocketType::Float => Some(Self::Number(quantity)),
            SocketType::Int => Some(Self::Whole),
            SocketType::Bool => Some(Self::Switch),
            SocketType::Color => Some(Self::Color),
            SocketType::Enum(kind) => Some(Self::Choice(kind)),
            SocketType::Vector => Some(Self::Vector(quantity)),
            SocketType::Transform
            | SocketType::Geometry
            | SocketType::Paint
            | SocketType::Layer
            | SocketType::Coverage
            | SocketType::Text
            | SocketType::Any => None,
        }
    }

    /// How many lines its row takes: a vector's label, then its two parts.
    pub(super) const fn lines(self) -> usize {
        match self {
            Self::Vector(_) => 3,
            _ => 1,
        }
    }
}

/// What the fields keep between frames, and what they answered this frame.
#[derive(Clone, Debug, Default)]
pub(super) struct States {
    /// The dropdowns' menu.
    menu: Shared<MenuState>,
    /// The color fields' picker.
    color: Shared<ColorFieldState>,
    /// Whether number fields and colors may edit this frame: no gesture runs but the fields' own
    /// or the editor's move.
    is_editable: bool,
    /// Whether switches and choices may edit this frame: no gesture runs but the editor's move.
    is_idle: bool,
    /// What the fields answered this frame, applied once the nodes are drawn.
    answers: Vec<Answer>,
    /// The name of the step an answer is applied as, written again for each.
    step: String,
    /// The editor's gesture of a field: a number field dragged, a picker's changes.
    edits: Edits,
}

/// A menu or a picker the fields share, open for one of them at a time.
#[derive(Clone, Debug, Default)]
struct Shared<S> {
    /// Its state: open for field `of`, or closed, which the other fields show with.
    state: S,
    /// The field it is open for.
    of: Option<WidgetId>,
    /// Whether that field was drawn this frame.
    is_drawn: bool,
}

/// The state of a menu or a picker, open or closed.
trait Opens: Default {
    /// Whether it is open.
    fn is_open(&self) -> bool;
}

impl Opens for MenuState {
    fn is_open(&self) -> bool {
        Self::is_open(self)
    }
}

impl Opens for ColorFieldState {
    fn is_open(&self) -> bool {
        Self::is_open(self)
    }
}

impl<S: Opens> Shared<S> {
    /// Whether field `id` shows with the state: it is open for it, or for none.
    fn is_its(&self, id: WidgetId) -> bool {
        !self.state.is_open() || self.of == Some(id)
    }

    /// The field it is open for, if any.
    #[cfg(test)]
    fn open(&self) -> Option<WidgetId> {
        self.of.filter(|_| self.state.is_open())
    }

    /// Notes that field `id` was shown with the state this frame, which it left open or not.
    fn shown(&mut self, id: WidgetId) -> bool {
        let is_open = self.state.is_open();
        if is_open {
            self.of = Some(id);
            self.is_drawn = true;
        }
        is_open
    }

    /// Closes it when it is open for a field not drawn this frame.
    fn settle(&mut self) {
        if !core::mem::take(&mut self.is_drawn) && self.state.is_open() {
            *self = Self::default();
        }
    }
}

/// What a field of input `input` of `node` answered this frame.
#[derive(Clone, Debug)]
struct Answer {
    /// The field, holding a gesture or not.
    field: WidgetId,
    node: NodeId,
    input: usize,
    answered: Answered,
}

/// How a field answered, with the input's value it holds.
#[derive(Clone, Debug)]
enum Answered {
    /// A number field: a drag's gesture, or a step of its own.
    Number(Value, NumberFieldResponse),
    /// A color field: the picker's gesture.
    Color {
        value: Value,
        response: ColorFieldResponse,
        /// Whether its picker is open.
        is_open: bool,
    },
    /// A switch or a choice: a step of its own.
    Once(Value),
}

impl States {
    /// Starts a frame of the fields, `owner` their gestures' owner and `mover` the editor's
    /// moves', in `session`: what may be edited, and a gesture ended elsewhere forgotten.
    pub(super) fn begin(&mut self, session: &Session, (owner, mover): (Owner, Owner)) {
        let holder = session.owner();
        self.is_idle = holder.is_none_or(|holder| holder == mover);
        self.is_editable = self.is_idle || holder == Some(owner);
        self.answers.clear();
        self.edits.begin_frame(session, owner);
    }

    /// Applies to `session`, as `owner`, what the fields answered while the nodes of the graph
    /// at `graph` were drawn; a gesture whose field did not answer ends kept, and a menu or a
    /// picker whose field was not drawn closes.
    pub(super) fn apply(&mut self, session: &mut Session, owner: Owner, graph: &[GroupId]) {
        for answer in self.answers.drain(..) {
            let Answer {
                field,
                node,
                input,
                answered,
            } = answer;
            match session.document().graph_at(graph) {
                Some(shown) => step_of(shown, (node, input), &mut self.step),
                None => self.step.clear(),
            }
            let step = self.step.as_str();
            let set = |value| {
                move |document: &mut Document| {
                    ops::set_property_in(document, graph, node, input, value)
                }
            };
            match answered {
                Answered::Number(value, response) => {
                    self.edits
                        .answer(session, owner, field, step, response, set(value));
                }
                Answered::Color {
                    value,
                    response,
                    is_open,
                } => {
                    self.edits.answer_picker(
                        session,
                        owner,
                        (field, step),
                        (response, is_open),
                        set(value),
                    );
                }
                Answered::Once(value) => {
                    Edits::once(session, step, set(value));
                }
            }
        }
        self.edits.end_frame(session, owner);
        self.menu.settle();
        self.color.settle();
    }

    /// Whether a field may own the input: its menu or its picker is open, or it holds a
    /// gesture.
    pub(super) fn is_holding(&self) -> bool {
        self.menu.state.is_open() || self.color.state.is_open() || self.edits.is_holding()
    }

    /// Forgets what was open or held: another document took the last one's place in the
    /// session, which ended what ran in it.
    pub(super) fn stop(&mut self) {
        self.menu = Shared::default();
        self.color = Shared::default();
        self.edits = Edits::default();
    }

    /// The field whose menu or picker is open, if any.
    #[cfg(test)]
    pub(super) fn open(&self) -> Option<WidgetId> {
        self.menu.open().or(self.color.open())
    }

    /// Records what field `field` of input `input` of `node` answered.
    fn answer(&mut self, field: WidgetId, (node, input): (NodeId, usize), answered: Answered) {
        self.answers.push(Answer {
            field,
            node,
            input,
            answered,
        });
    }
}

/// Writes into `step` the name of the steps setting input `input` of `node` of `graph`: the
/// input's own, translated as the nodes' names are.
fn step_of(graph: &Graph, (node, input): (NodeId, usize), step: &mut String) {
    let decl = graph.node(node).and_then(|node| match node.kind() {
        KindRef::Static(kind) => kind.inputs.get(input),
        _ => None,
    });
    if let Some(decl) = decl {
        node_names::input_step(decl.name, step);
    } else {
        step.clear();
        step.push_str(SET_INPUT);
    }
}

/// The widest value a number field of `quantity` expects, as it shows it (in the document's
/// unit, in degrees): what its room is measured with.
pub(super) const fn widest(quantity: Quantity) -> f64 {
    match quantity {
        Quantity::Length => -1000.0,
        Quantity::Angle => -360.0,
        Quantity::Percent => 1.0,
        Quantity::Scalar => -100.0,
    }
}

/// The labels of a vector's parts, in order.
const PARTS: [&str; 2] = ["X", "Y"];

/// The whole number a whole number field expects at widest.
const WHOLE_SAMPLE: f64 = -1000.0;

/// The room a row asks for inside a node's padding.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Width {
    /// The whole row's width.
    Row(f32),
    /// A label, then the label gap, then a field right of it: the node lines such fields up in
    /// one column, past the widest of their labels.
    Beside {
        /// The label's width.
        label: f32,
        /// The field's width.
        field: f32,
    },
}

/// The room the row of `field` asks for, its label `label`, inside a node's padding.
pub(super) fn width(
    ui: &mut Ui<'_>,
    field: Field,
    label: &str,
    lengths: Lengths,
    style: &Style,
) -> Width {
    let font = &ui.styles().text.label;
    let id = WidgetId::new("node-field-measure");
    let whole = match field {
        Field::Number(quantity) => {
            let mut shown = 0.0;
            as_quantity(
                NumberField::new(id, &mut shown).label(label),
                quantity,
                lengths,
            )
            .width_for(ui, widest(quantity))
        }
        Field::Whole => {
            let mut shown = 0_i64;
            NumberField::new(id, &mut shown)
                .label(label)
                .width_for(ui, WHOLE_SAMPLE)
        }
        Field::Switch => {
            let mut checked = false;
            Checkbox::new(id, &mut checked).label(label).size(ui).x
        }
        Field::Color => {
            return Width::Beside {
                label: ui.text_width(label, font),
                field: style.field_min_width,
            };
        }
        Field::Choice(kind) => {
            let (context, listed) = choices::of(kind);
            // Headings show in the open menu alone.
            let widest = (listed.iter())
                .filter(|&&(index, _)| index != choices::HEADING)
                .map(|&(_, name)| Dropdown::measure(ui, trc(context, name)).x)
                .fold(style.field_min_width, f32::max);
            return Width::Beside {
                label: ui.text_width(label, font),
                field: widest,
            };
        }
        Field::Vector(quantity) => {
            let mut widest_part = ui.text_width(label, font);
            for part in PARTS {
                let mut shown = 0.0;
                let field = NumberField::new(id, &mut shown).label(part);
                let width = as_quantity(field, quantity, lengths).width_for(ui, widest(quantity));
                widest_part = widest_part.max(width);
            }
            widest_part
        }
    };
    Width::Row(whole)
}

/// Draws the field of input `input` of `node`, `label` its label, in `rect` (its row inside the
/// node's padding, its lines [`Style::row_height`] high and a row gap apart), its menu or picker
/// kept inside `bounds` (in the window), its id `id`; lengths read as `lengths`. A field right
/// of its label starts `column` plus the label gap past the row's left, `column` being the
/// node's widest label of such fields. What it answers goes to `states`, applied once the nodes
/// are drawn.
pub(super) fn draw(
    ui: &mut Ui<'_>,
    id: WidgetId,
    (node, input, field): (&Node, usize, Field),
    (label, column): (&str, f32),
    (rect, bounds): (Rect, Rect),
    style: &Style,
    (lengths, states): (Lengths, &mut States),
) {
    let line = |at: usize| {
        #[allow(clippy::cast_precision_loss, reason = "three lines at most")]
        let top = rect.min.y + at as f32 * (style.row_height + style.row_gap);
        Rect::from_min_max(
            Vec2::new(rect.min.x, top),
            Vec2::new(rect.max.x, top + style.row_height),
        )
    };
    let font = &ui.styles().text.label;
    let at = (node.id(), input);
    match (field, node.input(input)) {
        (Field::Number(quantity), Some(&Value::Float(stored))) => {
            let per = per_shown(quantity, lengths);
            let mut shown = stored / per;
            let field = NumberField::new(id, &mut shown).label(label);
            let response = as_quantity(field, quantity, lengths)
                .enabled(states.is_editable)
                .show(ui, line(0));
            number(states, id, at, Value::Float(shown * per), response);
        }
        (Field::Whole, Some(&Value::Int(whole))) => {
            let mut shown = whole;
            let response = NumberField::new(id, &mut shown)
                .label(label)
                .enabled(states.is_editable)
                .show(ui, line(0));
            number(states, id, at, Value::Int(shown), response);
        }
        (Field::Switch, Some(&Value::Bool(on))) => {
            let mut checked = on;
            let is_changed = Checkbox::new(id, &mut checked)
                .label(label)
                .enabled(states.is_idle)
                .show(ui, line(0))
                .changed;
            if is_changed {
                states.answer(id, at, Answered::Once(Value::Bool(checked)));
            }
        }
        (Field::Color, Some(&Value::Color(linear))) => {
            let (text, place) = beside(line(0), column, style);
            ui.label(label, text, font, style.text_of(node), Align::Start);
            color(ui, id, (at, linear.to_srgb()), (place, bounds), states);
        }
        (Field::Choice(kind), Some(&Value::Enum(_, variant))) => {
            let (text, place) = beside(line(0), column, style);
            ui.label(label, text, font, style.text_of(node), Align::Start);
            if let Some(chosen) = choice(ui, id, (kind, variant), (place, bounds), states) {
                states.answer(id, at, Answered::Once(Value::Enum(kind, chosen)));
            }
        }
        (Field::Vector(quantity), Some(&Value::Vector(vector))) => {
            ui.label(label, line(0), font, style.text_of(node), Align::Start);
            let per = per_shown(quantity, lengths);
            for (part, (name, stored)) in PARTS.into_iter().zip([vector.x, vector.y]).enumerate() {
                let id = id.with(part as u64);
                let mut shown = stored / per;
                let field = NumberField::new(id, &mut shown).label(name);
                let response = as_quantity(field, quantity, lengths)
                    .enabled(states.is_editable)
                    .show(ui, line(part + 1));
                // The other part as it is.
                let set = shown * per;
                let value = if part == 0 {
                    Vector::new(set, vector.y)
                } else {
                    Vector::new(vector.x, set)
                };
                number(states, id, at, Value::Vector(value), response);
            }
        }
        // A value of another type than its socket's (a node of a newer version): no field.
        _ => {}
    }
}

/// Records what number field `id` of input `at` answered, holding `value`: whatever a drag's
/// gesture or a step of its own needs.
fn number(
    states: &mut States,
    id: WidgetId,
    at: (NodeId, usize),
    value: Value,
    response: NumberFieldResponse,
) {
    if response.changed || response.dragging || response.ended.is_some() {
        states.answer(id, at, Answered::Number(value, response));
    }
}

/// Shows color field `id` of input `at` holding `shown` in `place`, its picker inside `bounds`,
/// and records what it answered.
fn color(
    ui: &mut Ui<'_>,
    id: WidgetId,
    (at, shown): ((NodeId, usize), Color),
    (place, bounds): (Rect, Rect),
    states: &mut States,
) {
    // The open picker is its field's; the others show closed, and cannot open meanwhile: a
    // press outside the picker reaches nothing else.
    let is_its = states.color.is_its(id);
    let mut spare = None;
    let state = if is_its {
        &mut states.color.state
    } else {
        spare.insert(ColorFieldState::new())
    };
    let mut picked = shown;
    let response = ColorField::new(id, &mut picked, state)
        .enabled(states.is_editable)
        .show(ui, place, bounds);
    let is_open = is_its && states.color.shown(id);
    if is_open || response.changed || response.restored {
        let value = Value::Color(picked.to_linear());
        let answered = Answered::Color {
            value,
            response,
            is_open,
        };
        states.answer(id, at, answered);
    }
}

/// Shows dropdown `id` of a choice of `kind`, `variant` chosen, in `place`, its menu inside
/// `bounds`: the variant chosen, if any.
fn choice(
    ui: &mut Ui<'_>,
    id: WidgetId,
    (kind, variant): (EnumKind, u32),
    (place, bounds): (Rect, Rect),
    states: &mut States,
) -> Option<u32> {
    let choices = choices::Menu::of(kind, variant, false);
    // The open menu is its dropdown's; the others show closed, and cannot open meanwhile: a
    // press outside the menu reaches nothing else.
    let is_its = states.menu.is_its(id);
    let mut spare = None;
    let menu = if is_its {
        &mut states.menu.state
    } else {
        spare.insert(MenuState::default())
    };
    let chosen = Dropdown::new(id, menu, choices.items())
        .label(choices.label)
        .enabled(states.is_idle)
        .show(ui, place, bounds);
    if is_its {
        states.menu.shown(id);
    }
    chosen
        .and_then(|chosen| choices.variant(chosen.index()))
        .filter(|&chosen| chosen != variant)
}

/// Where a label and the field right of it lie in `line`: the label `column` wide, the node's
/// widest of them, the field in the rest after the label gap, at least as wide as fields beside
/// labels are.
fn beside(line: Rect, column: f32, style: &Style) -> (Rect, Rect) {
    let start = (line.min.x + column + style.label_gap)
        .min(line.max.x - style.field_min_width)
        .max(line.min.x);
    (
        Rect::from_min_max(line.min, Vec2::new(start - style.label_gap, line.max.y)),
        Rect::from_min_max(Vec2::new(start, line.min.y), line.max),
    )
}

#[cfg(test)]
mod tests {
    use koebi_core::expr::MILLIMETER;
    use koebi_doc::EnumKind;

    use super::*;

    #[test]
    fn types_with_a_value_have_a_field_and_vectors_take_three_lines() {
        let field = |ty| Field::of(ty, false, Quantity::Scalar);
        assert_eq!(
            field(SocketType::Float),
            Some(Field::Number(Quantity::Scalar))
        );
        assert_eq!(field(SocketType::Bool), Some(Field::Switch));
        assert_eq!(field(SocketType::Geometry), None);
        assert_eq!(field(SocketType::Transform), None);
        assert_eq!(Field::of(SocketType::Float, true, Quantity::Scalar), None);
        assert_eq!(field(SocketType::Vector).map(Field::lines), Some(3));
        assert_eq!(field(SocketType::Color).map(Field::lines), Some(1));
        assert_eq!(
            field(SocketType::Enum(EnumKind::BlendMode)),
            Some(Field::Choice(EnumKind::BlendMode))
        );
        assert_eq!(field(SocketType::Int), Some(Field::Whole));
    }

    #[test]
    fn fields_show_numbers_in_their_quantitys_units() {
        let lengths = Lengths::of(&MILLIMETER);
        let shown_number = |stored, quantity| stored / per_shown(quantity, lengths);
        let half_turn = shown_number(core::f64::consts::PI, Quantity::Angle);
        assert!((half_turn - 180.0).abs() < 1e-9);
        assert!((shown_number(2.5, Quantity::Length) - 2.5).abs() < 1e-9);
        assert!((shown_number(0.25, Quantity::Percent) - 0.25).abs() < 1e-9);
    }
}
