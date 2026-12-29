//! The fields of the inputs no link enters, as the Node Graph's nodes show them: each input's
//! own value in the field of its type, edited as the Properties editor edits it
//! ([`super::super::inputs`]).
//!
//! - **By type:** a number in a number field, its label inside, read as its quantity (a length
//!   in the document's unit, an angle in degrees, a share on a bar from 0 to 1); a whole number;
//!   a switch in a checkbox beside its label; a color in a color field, a choice in a dropdown
//!   and a text in a text field ([`text`]), each right of its label; a vector in two number
//!   fields, X and Y, on the lines below its label; an object in the object field
//!   ([`crate::editors::object_field`]), right of its label: the object in a dropdown of those that
//!   may stand there, its eyedropper, its select button and a cross clearing it. Inside a node group an
//!   object input shows none: it refers to nothing, the group taking an object through its
//!   interface (ADR 0042). Other types (geometry, paints, layers, coverage, transforms) have no
//!   field in a node: their sockets take links.
//! - **Widths** do not follow the values, so that a node keeps its width as they change: a number
//!   field takes room for the widest value its quantity expects ([`widest`]), a dropdown for its
//!   widest choice, an object field for its narrowest dropdown and its buttons. The fields right
//!   of their labels line up in one column in their node, past the widest of those labels
//!   ([`Width::Beside`]).
//! - **Editing** ([`super::super::fields::Edits`]): a drag of a number field is one gesture of the
//!   fields' own owner ([`super::fields_owner`]), kept as one undo step that Escape or a right
//!   click puts back; a color picker's changes are one too, kept as it closes, given up by bringing
//!   back the color it opened with (a graph's picker has no palette); a typed value, a step, a
//!   notch of the wheel with Ctrl, a switch or a choice is one step of its own, named as the input,
//!   and so is a text once its edit ends, an object chosen, picked or cleared ([`object`]), and
//!   the object selected by its field's button. Drawing the nodes reads the document only: what the
//!   fields answered is applied once they are drawn ([`States::apply`]). While another gesture
//!   runs, the fields wait for it, switches, choices and text fields for the fields' own too; the
//!   editor's move holds the pointer, so nothing reaches them and they need not dim for it. The
//!   numbers take no bounds yet, where the Properties editor's fields keep some: the inputs'
//!   declarations are to carry them.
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
use koebi_i18n::n_;
use koebi_ui::{
    Align, Checkbox, ColorField, ColorFieldResponse, ColorFieldState, Dropdown, MenuItem,
    MenuState, NumberField, NumberFieldResponse, Ui, WidgetId,
};

use super::style::Style;
use crate::editors::fields::Edits;
use crate::editors::inputs::{as_quantity, per_shown};
use crate::editors::lengths::Lengths;
use crate::editors::object_field::{self, Listed};
use crate::editors::{choices, node_names};

mod measure;
mod object;
mod shared;
mod text;

pub(super) use measure::{Width, widest, width};
pub(super) use object::Objects;
use shared::Shared;
use text::Texts;

/// The name of a step setting an input whose kind names none (a node group's).
const SET_INPUT: &str = n_!("Set Input");

/// The field an input with no link shows its value in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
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
    /// A text in a text field, right of its label.
    Text,
    /// An object in an object field, right of its label.
    Object,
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
            SocketType::Text => Some(Self::Text),
            SocketType::Object => Some(Self::Object),
            SocketType::Transform
            | SocketType::Geometry
            | SocketType::Paint
            | SocketType::Layer
            | SocketType::Coverage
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
    /// Whether switches, choices and text fields may edit this frame: no gesture runs but the
    /// editor's move.
    is_idle: bool,
    /// What the fields answered this frame, applied once the nodes are drawn.
    answers: Vec<Answer>,
    /// The type a node's Type row chose this frame ([`super::data_type`]), applied likewise.
    retyped: Option<(NodeId, SocketType)>,
    /// The name of the step an answer is applied as, written again for each.
    step: String,
    /// The editor's gesture of a field: a number field dragged, a picker's changes.
    edits: Edits,
    /// The text fields' edit.
    texts: Texts,
    /// The objects that may stand in the object field whose menu is open.
    listed: Listed,
    /// The object an object field's button selects this frame, applied likewise.
    selected: Option<NodeId>,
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
    /// An object field: the object it refers to now, a step of its own.
    Refer(Option<NodeId>),
}

impl States {
    /// Starts a frame of the fields, `owner` their gestures' owner and `mover` the editor's
    /// moves', in `session`: what may be edited, and a gesture ended elsewhere forgotten.
    pub(super) fn begin(&mut self, session: &Session, (owner, mover): (Owner, Owner)) {
        let holder = session.owner();
        self.is_idle = holder.is_none_or(|holder| holder == mover);
        self.is_editable = self.is_idle || holder == Some(owner);
        self.answers.clear();
        self.retyped = None;
        self.selected = None;
        self.edits.begin_frame(session, owner);
        self.texts.begin();
    }

    /// Applies to `session`, as `owner`, what the fields answered while the nodes of the graph
    /// at `graph` were drawn; a gesture whose field did not answer ends kept, and a menu or a
    /// picker whose field was not drawn closes.
    pub(super) fn apply(&mut self, session: &mut Session, owner: Owner, graph: &[GroupId]) {
        // A text edited in a field no longer drawn, kept on the node still there.
        if let Some((field, (node, input), value)) = self.texts.settle()
            && (session.document().graph_at(graph)).is_some_and(|shown| shown.node(node).is_some())
        {
            self.answer(field, (node, input), Answered::Once(value));
        }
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
                Answered::Refer(object) => {
                    Edits::once(session, step, |document| {
                        ops::refer(document, graph, node, input, object)
                    });
                }
            }
        }
        if let Some(object) = self.selected.take() {
            object_field::select(session, owner, object);
        }
        if let Some((node, ty)) = self.retyped.take() {
            node_names::input_step(node_names::TYPE, &mut self.step);
            Edits::once(session, &self.step, |document| {
                ops::set_data_type(document, graph, node, ty)
            });
        }
        self.edits.end_frame(session, owner);
        self.menu.settle();
        self.color.settle();
    }

    /// Whether number fields and colors may edit this frame, and whether the other fields may:
    /// what the fields show besides their values.
    pub(super) fn editability(&self) -> (bool, bool) {
        (self.is_editable, self.is_idle)
    }

    /// Whether a field may own the input: its menu or its picker is open, or it holds a
    /// gesture.
    pub(super) fn is_holding(&self) -> bool {
        self.menu.state.is_open() || self.color.state.is_open() || self.edits.is_holding()
    }

    /// Whether a field may own the input however small it is drawn: it holds it
    /// ([`States::is_holding`]) or edits its text, which goes on from the keyboard.
    pub(super) fn may_own_input(&self) -> bool {
        self.is_holding() || self.texts.is_active()
    }

    /// Forgets what was open or held: another document took the last one's place in the
    /// session, which ended what ran in it.
    pub(super) fn stop(&mut self) {
        self.menu = Shared::default();
        self.color = Shared::default();
        self.edits = Edits::default();
        self.texts = Texts::default();
        self.listed = Listed::default();
    }

    /// The field whose menu or picker is open, if any.
    #[cfg(test)]
    pub(super) fn open(&self) -> Option<WidgetId> {
        self.menu.open().or(self.color.open())
    }

    /// The objects the open object field's menu lists this frame.
    #[cfg(test)]
    pub(super) fn found(&self) -> Vec<NodeId> {
        self.listed.found()
    }

    /// Records that the Type row of `node` chose type `ty`.
    pub(super) fn retype(&mut self, node: NodeId, ty: SocketType) {
        self.retyped = Some((node, ty));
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

/// The labels of a vector's parts, in order.
const PARTS: [&str; 2] = ["X", "Y"];

/// Draws the field of input `input` of `node`, `label` its label, in `rect` (its row inside the
/// node's padding, its lines [`Style::row_height`] high and a row gap apart), its menu or picker
/// kept inside `bounds` (in the window), its id `id`; lengths read as `lengths`, objects listed
/// and picked through `objects`. A field right of its label starts `column` plus the label gap
/// past the row's left, `column` being the node's widest label of such fields. What it answers
/// goes to `states`, applied once the nodes are drawn.
pub(super) fn draw(
    ui: &mut Ui<'_>,
    id: WidgetId,
    (node, input, field): (&Node, usize, Field),
    (label, column): (&str, f32),
    (rect, bounds): (Rect, Rect),
    style: &Style,
    (lengths, states, objects): (Lengths, &mut States, Objects<'_>),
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
        (Field::Text, Some(stored @ (Value::Text(_) | Value::None))) => {
            let (text, place) = beside(line(0), column, style);
            ui.label(label, text, font, style.text_of(node), Align::Start);
            // An input of text may hold none: a group's, made empty.
            let stored = match stored {
                Value::Text(stored) => &*stored.0,
                _ => "",
            };
            text::text(ui, id, (at, stored), place, states);
        }
        (Field::Object, Some(Value::Object(_))) => {
            let (text, place) = beside(line(0), column, style);
            ui.label(label, text, font, style.text_of(node), Align::Start);
            object::field(ui, id, at, (place, bounds), (states, objects));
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
    let shown = (choices.items(), choices.label);
    dropdown(ui, id, shown, (place, bounds), states)
        .and_then(|chosen| choices.variant(chosen))
        .filter(|&chosen| chosen != variant)
}

/// Shows dropdown `id` of `items`, `label` the name of the one chosen, in `place`, its menu
/// inside `bounds`: the index of the item chosen, if any.
pub(super) fn dropdown(
    ui: &mut Ui<'_>,
    id: WidgetId,
    (items, label): (&[MenuItem<'_>], &str),
    (place, bounds): (Rect, Rect),
    states: &mut States,
) -> Option<usize> {
    // The open menu is its dropdown's; the others show closed, and cannot open meanwhile: a
    // press outside the menu reaches nothing else.
    let is_its = states.menu.is_its(id);
    let mut spare = None;
    let menu = if is_its {
        &mut states.menu.state
    } else {
        spare.insert(MenuState::default())
    };
    let chosen = Dropdown::new(id, menu, items)
        .label(label)
        .enabled(states.is_idle)
        .show(ui, place, bounds);
    if is_its {
        states.menu.shown(id);
    }
    chosen.map(|chosen| chosen.index())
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
        assert_eq!(field(SocketType::Object), Some(Field::Object));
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
