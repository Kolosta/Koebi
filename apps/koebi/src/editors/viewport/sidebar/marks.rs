//! The Marks tab of a Viewport's sidebar, in Line Mark mode: the selected marks' place, side
//! and dashes, and their objects' shapes and placements, in controls that edit them.
//!
//! - **The values shown** are the first selected mark's (the selection sorts marks by stroke,
//!   then by their place among the stroke's marks); with several selected, a sentence above
//!   tells how many an edit changes.
//! - **An edit** sets its value on every selected mark ([`ops::update_marks`]): one undo step,
//!   a drag of a field one gesture ([`fields`](super::fields)). An object's controls edit the
//!   object at the same place in each mark that has one. A choice already shown brings the
//!   other marks to it.
//! - **Units**: the position is a share of the subpath's length, in percent. An object's sizes
//!   and shift along the line are shares of the stroke's width in percent, or lengths in the
//!   rulers' unit, as the object counts them; the mark's distance from the line counts as its
//!   first object does. A value goes only to the objects (the marks, for the distance) that
//!   count as the one shown: a number of percents is no length. The Units row counts a mark's
//!   distance and all its objects' one way or the other, the drawing staying as it was
//!   ([`ops::count_marks_in`]); a mark without objects counts no way. The dash or the gap a
//!   mark centers is a length, and so is the pitch of the repeats after it; letting go of the
//!   pattern's, or of the repeats', each mark keeps the length it had.
//! - **Rows follow the stroke**: what a mark makes of the repeats shows where the first
//!   selected one's stroke has some.
//! - **Panels**: the mark's, then one per object, each folding, and the menu adding an object
//!   ([`objects`]); the tab scrolls when they overflow it.
//! - **While another gesture runs** (a slide of the marks, a curve the pen draws), the fields
//!   are dimmed, and the other controls wait for any gesture, a drag of a field included.

mod object;
mod objects;

use koebi_core::expr::{PERCENT, Unit};
use koebi_core::{Rect, Vec2};
use koebi_doc::marks::{
    MarkPhase, MarkShape, MarkSide, RepeatPhase, StrokeMark, StrokeRepeat, StrokeSettings,
};
use koebi_doc::session::{MarkRef, Owner};
use koebi_doc::{Document, Session, ops};
use koebi_i18n::{fill_into, n_, nc_, tr, trc, trn};
use koebi_ui::{
    Button, ButtonGroup, Checkbox, CollapsiblePanel, CollapsiblePanelState, Dropdown, GroupCell,
    MenuItem, MenuState, NumberField, NumberFieldResponse, PropertyGroup, ScrollAxes, ScrollState,
    Ui, WidgetId,
};

use self::objects::ListView;
use super::super::Shown;
use super::super::rulers::Scale;
use crate::editors::fields::Edits;

/// The undo step of a change of the marks' position.
const SLIDE: &str = n_!("Slide Marks");

/// The undo step of every other change.
const CHANGE: &str = n_!("Change Marks");

/// The context of the sides' names.
const SIDE: &str = "mark side";

/// The sides a mark's objects sit on, as its dropdown lists them.
const SIDES: [(MarkSide, &str); 5] = [
    (MarkSide::Center, nc_!("mark side", "Center")),
    (MarkSide::Left, nc_!("mark side", "Left")),
    (MarkSide::Right, nc_!("mark side", "Right")),
    (MarkSide::Inside, nc_!("mark side", "Inside")),
    (MarkSide::Outside, nc_!("mark side", "Outside")),
];

/// The context of the phases' names.
const PHASE: &str = "mark phase";

/// What a mark makes of the dashes, as its buttons read.
const PHASES: [(MarkPhase, &str); 3] = [
    (MarkPhase::Neutral, nc_!("mark phase", "Neutral")),
    (MarkPhase::Dash, nc_!("mark phase", "Dash")),
    (MarkPhase::Gap, nc_!("mark phase", "Gap")),
];

/// The context of the repeats' phases' names.
const REPEAT: &str = "repeat phase";

/// What a mark makes of its stroke's repeats, as its buttons read.
const REPEATS: [(RepeatPhase, &str); 3] = [
    (RepeatPhase::Neutral, nc_!("repeat phase", "Neutral")),
    (RepeatPhase::Group, nc_!("repeat phase", "Group")),
    (RepeatPhase::Between, nc_!("repeat phase", "Between")),
];

/// The height a panel lays its content out in: the content measures what it uses.
const UNBOUNDED: f32 = 1.0e6;

/// What the Marks tab remembers between frames.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Marks {
    /// The selected marks, copied on each frame: the edits take them while they change the
    /// session.
    selected: Vec<MarkRef>,
    /// The sentence telling how many marks an edit changes.
    note: String,
    scroll: ScrollState,
    /// The height of the content on the last frame.
    height: f32,
    /// The mark's panel.
    mark: CollapsiblePanelState,
    /// The menu of the mark's side.
    side: MenuState,
    /// Its objects' panels.
    objects: ListView,
}

impl Default for Marks {
    fn default() -> Self {
        Self {
            selected: Vec::new(),
            note: String::new(),
            scroll: ScrollState::new(),
            height: 0.0,
            mark: CollapsiblePanelState::new(true),
            side: MenuState::new(),
            objects: ListView::default(),
        }
    }
}

impl Marks {
    /// Shows the tab in `rect`, editing the selected marks of `shown`'s session through `edits`;
    /// lengths count in the rulers' unit at this zoom, `scale`.
    pub(super) fn show(
        &mut self,
        ui: &mut Ui<'_>,
        id: WidgetId,
        rect: Rect,
        scale: Scale,
        shown: &mut Shown<'_>,
        edits: &mut Edits,
    ) {
        let Self {
            selected,
            note,
            scroll,
            height,
            mark,
            side,
            objects,
        } = self;
        selected.clear();
        selected.extend_from_slice(shown.session.selection().marks());
        let document = shown.session.document();
        let seen = first(document, selected).and_then(|mark| seen(document, mark));
        let Some(seen) = seen else {
            let style = ui.styles();
            let (font, color) = (style.text.label.clone(), style.text.secondary);
            ui.paragraph(tr("No mark selected"), rect, &font, color);
            *height = 0.0;
            return;
        };
        let count = held_count(document, selected);
        if count > 1 {
            let text = trn(
                "{count} mark selected: an edit changes it.",
                "{count} marks selected: an edit changes them all.",
                count as u64,
            );
            fill_into(note, text, &[("count", &count)]);
        }
        let owner = super::owner(shown.editor);
        let mut editing = Editing {
            enabled: shown.session.may_edit(owner),
            idle: shown.session.owner().is_none(),
            session: shown.session,
            edits,
            owner,
            selected,
            window: shown.window,
            length: Measure::length(scale),
        };
        let margin = ui.styles().property_group.group_gap;
        let content = Vec2::new(rect.width(), *height);
        let used = ui.scroll_area(
            id.with(0),
            rect,
            scroll,
            content,
            ScrollAxes::Vertical,
            |ui, area| {
                let top = area.origin.y;
                let (left, right) = (area.origin.x, area.viewport.max.x);
                let mut y = top;
                if count > 1 {
                    let style = ui.styles();
                    let (font, color) = (style.text.label.clone(), style.text.secondary);
                    let at =
                        Rect::from_min_max(Vec2::new(left, y), Vec2::new(right, y + UNBOUNDED));
                    y += ui.paragraph(note.as_str(), at, &font, color) + margin;
                }
                let gap = ui.styles().collapsible_panel.gap;
                let at = Rect::from_min_max(Vec2::new(left, y), Vec2::new(right, y + UNBOUNDED));
                let panel = CollapsiblePanel::new(id.with(1), mark, tr("Mark"));
                y += panel
                    .show(ui, at, |ui, rect| {
                        editing.mark(ui, id.with(2), rect, seen, side)
                    })
                    .height
                    + gap;
                editing.objects(ui, id, (left, right, y), objects) - top
            },
        );
        if (used - *height).abs() > 0.01 {
            // The scroll area took the last frame's height: the next frame scrolls the new one.
            ui.request_redraw_at(ui.input().time());
        }
        *height = used;
    }
}

/// What the tab shows of `mark`, if the document still holds it.
fn seen(document: &Document, mark: MarkRef) -> Option<Seen> {
    let width = ops::stroke_width(document, mark.stroke).unwrap_or(0.0);
    held(document, mark).map(|held| Seen::of(held, width))
}

/// Mark `mark`, if the document still holds it, and its stroke's settings.
fn held(document: &Document, mark: MarkRef) -> Option<(&StrokeSettings, &StrokeMark)> {
    let settings = ops::stroke_settings(document, mark.stroke)?;
    let held = settings.marks.get(usize::try_from(mark.index).ok()?)?;
    Some((settings, held))
}

/// How many of `marks`, sorted, the document still holds: one look at each stroke.
fn held_count(document: &Document, marks: &[MarkRef]) -> usize {
    marks
        .chunk_by(|a, b| a.stroke == b.stroke)
        .map(|group| {
            let held = group
                .first()
                .and_then(|mark| ops::stroke_settings(document, mark.stroke))
                .map_or(0, |settings| settings.marks.len());
            group
                .iter()
                .filter(|mark| usize::try_from(mark.index).is_ok_and(|index| index < held))
                .count()
        })
        .sum()
}

/// The first of `marks` the document still holds.
fn first(document: &Document, marks: &[MarkRef]) -> Option<MarkRef> {
    marks
        .iter()
        .copied()
        .find(|&mark| held(document, mark).is_some())
}

/// What the tab shows of the first selected mark.
#[derive(Clone, Copy, Debug)]
struct Seen {
    at: f64,
    phase: MarkPhase,
    /// The length of the dash or the gap it centers, its own.
    anchor: Option<f64>,
    /// The stroke's pattern's first dash and first gap: the lengths an anchor takes without
    /// its own.
    pattern: [f64; 2],
    repeat: RepeatPhase,
    /// The pitch of the repeats after it, its own.
    repeat_pitch: Option<f64>,
    /// The pitch they take without; `None` when its stroke draws no repeats.
    run_pitch: Option<f64>,
    side: MarkSide,
    offset: f64,
    /// Whether its first object counts in shares of the stroke's width, as its offset shows.
    percent: bool,
    /// How many objects it has.
    objects: usize,
    /// Whether a gap of its own reads its distance: it opens wider, on the line too.
    gap: bool,
}

impl Seen {
    /// What the tab shows of `mark`, on a stroke of `settings`, `width` wide.
    fn of((settings, mark): (&StrokeSettings, &StrokeMark), width: f64) -> Self {
        let pattern = &settings.dashes.pattern;
        let dash = pattern.first().copied().unwrap_or(0.0);
        // An odd pattern repeats: its first gap is its first dash's length again.
        let gap = pattern.get(1).copied().unwrap_or(dash);
        Self {
            at: mark.at,
            phase: mark.phase,
            anchor: mark.anchor_size,
            pattern: [dash, gap],
            repeat: mark.repeat,
            repeat_pitch: mark.repeat_pitch,
            run_pitch: settings
                .repeats
                .iter()
                .find(|repeat| repeat.enabled)
                .map(|repeat| run_pitch(repeat, width)),
            side: mark.side,
            offset: mark.offset,
            percent: mark.in_percent(),
            objects: mark.objects.len(),
            gap: mark
                .objects
                .iter()
                .any(|object| object.shape == MarkShape::Gap && object.side.is_none()),
        }
    }

    /// The length of the dash or the gap it centers, its own or the pattern's.
    fn anchor_length(self) -> f64 {
        self.anchor.unwrap_or(match self.phase {
            MarkPhase::Gap => self.pattern[1],
            MarkPhase::Neutral | MarkPhase::Dash => self.pattern[0],
        })
    }

    /// The pitch of the repeats after it, its own or theirs; `None` without either.
    fn pitch(self) -> Option<f64> {
        self.repeat_pitch.or(self.run_pitch)
    }
}

/// The pitch of `repeat` on a stroke of `width`, without measuring its line: a new repeat's
/// when it counts its groups.
fn run_pitch(repeat: &StrokeRepeat, width: f64) -> f64 {
    repeat
        .pitch(width)
        .or_else(|| StrokeRepeat::default().pitch(width))
        .unwrap_or(0.0)
}

/// How a quantity reads in its field: its unit, how many document units or percents one of it
/// is, its decimals.
#[derive(Clone, Copy, Debug)]
struct Measure {
    unit: &'static Unit,
    per: f64,
    decimals: usize,
}

impl Measure {
    /// Shares of a whole, in percent.
    const PERCENT: Self = Self {
        unit: &PERCENT,
        per: 1.0,
        decimals: 2,
    };

    /// Lengths in the rulers' unit at `scale`.
    fn length(scale: Scale) -> Self {
        let lengths = scale.lengths();
        Self {
            unit: lengths.unit,
            per: lengths.per_unit,
            decimals: lengths.decimals,
        }
    }
}

/// The controls of one frame of the tab: what they edit and whether they may.
struct Editing<'s> {
    session: &'s mut Session,
    edits: &'s mut Edits,
    owner: Owner,
    selected: &'s [MarkRef],
    /// The fields edit: no other gesture runs.
    enabled: bool,
    /// The other controls edit: no gesture runs at all.
    idle: bool,
    /// Where menus open.
    window: Rect,
    /// How lengths read.
    length: Measure,
}

impl Editing<'_> {
    /// The mark's rows in `rect`: its position, side and distance, what it makes of the dashes
    /// and of the repeats, then its units; the height they take.
    fn mark(
        &mut self,
        ui: &mut Ui<'_>,
        id: WidgetId,
        rect: Rect,
        seen: Seen,
        side: &mut MenuState,
    ) -> f32 {
        let mut rows = rows(ui, rect);
        let at = rows.row(ui, tr("Position"));
        self.number(
            ui,
            (id.with(0), at, SLIDE),
            (seen.at * 100.0, Measure::PERCENT, Some((0.0, 100.0))),
            |mark, value| mark.at = value * 0.01,
        );
        let at = rows.row(ui, tr("Side"));
        if let Some(value) = self.side(ui, (id.with(1), at), side, (seen.side, true)) {
            self.once(|mark| mark.side = value);
        }
        let at = rows.row(ui, tr("Distance"));
        let measure = if seen.percent {
            Measure::PERCENT
        } else {
            self.length
        };
        // Across the line, objects sit on it: no distance, but for a gap, which opens wider.
        let applies = seen.side != MarkSide::Center || seen.gap;
        let percent = seen.percent;
        self.number_if(
            ui,
            (id.with(2), at, CHANGE),
            (seen.offset, measure, None),
            applies,
            |mark, value| {
                if mark.in_percent() == percent {
                    mark.offset = value;
                }
            },
        );
        self.dashes(ui, id, &mut rows, seen);
        self.repeats(ui, id, &mut rows, seen);
        rows.start_group();
        // Its distance and its objects' sizes: shares of the stroke's width, or lengths.
        let at = rows.row(ui, tr("Units"));
        let units = [(true, tr("% of Width")), (false, self.length.unit.symbol)];
        // Without objects, a mark counts no way.
        let counts = seen.objects > 0;
        if let Some(percent) =
            self.choices_of(ui, (id.with(6), at), units, seen.percent, |_| counts)
        {
            let selected = self.selected;
            Edits::once(self.session, CHANGE, |document| {
                ops::count_marks_in(document, selected, percent)
            });
        }
        rows.height()
    }

    /// The rows of what the mark makes of the dashes: nothing, or a dash or a gap centered on
    /// it, of the pattern's length or its own.
    fn dashes(&mut self, ui: &mut Ui<'_>, id: WidgetId, rows: &mut PropertyGroup<'_>, seen: Seen) {
        rows.start_group();
        let at = rows.row(ui, tr("Phase"));
        if let Some(value) =
            self.choices(ui, (id.with(3), at), &PHASES, (seen.phase, PHASE), |_| true)
        {
            self.once(|mark| mark.phase = value);
        }
        // The length of the dash or the gap it centers: the pattern's, or its own.
        let centers = seen.phase != MarkPhase::Neutral;
        let mut pattern = seen.anchor.is_none();
        Checkbox::new(id.with(4), &mut pattern)
            .label(tr("Pattern's Length"))
            .enabled(self.idle && centers)
            .show(ui, rows.unlabeled_row());
        if pattern != seen.anchor.is_none() {
            self.own_lengths(
                pattern,
                |seen| Some(seen.anchor_length()),
                |mark, length| mark.anchor_size = length,
            );
        }
        let at = rows.row(ui, tr("Length"));
        self.number_if(
            ui,
            (id.with(5), at, CHANGE),
            (
                seen.anchor_length(),
                self.length,
                Some((0.0, f64::INFINITY)),
            ),
            centers && seen.anchor.is_some(),
            |mark, value| mark.anchor_size = Some(value),
        );
    }

    /// The rows of what the mark makes of its stroke's repeats, when it has some: nothing, or a
    /// group or the space between two centered on it, then the repeats' pitch after it or its
    /// own.
    fn repeats(&mut self, ui: &mut Ui<'_>, id: WidgetId, rows: &mut PropertyGroup<'_>, seen: Seen) {
        if seen.run_pitch.is_none() {
            return;
        }
        rows.start_group();
        let at = rows.row(ui, tr("Repeats"));
        let shown = (seen.repeat, REPEAT);
        if let Some(value) = self.choices(ui, (id.with(7), at), &REPEATS, shown, |_| true) {
            self.once(|mark| mark.repeat = value);
        }
        let pins = seen.repeat != RepeatPhase::Neutral;
        let mut shared = seen.repeat_pitch.is_none();
        Checkbox::new(id.with(8), &mut shared)
            .label(tr("Repeats' Pitch"))
            .enabled(self.idle && pins)
            .show(ui, rows.unlabeled_row());
        if shared != seen.repeat_pitch.is_none() {
            self.own_lengths(shared, Seen::pitch, |mark, pitch| mark.repeat_pitch = pitch);
        }
        let at = rows.row(ui, tr("Pitch"));
        self.number_if(
            ui,
            (id.with(9), at, CHANGE),
            (
                seen.pitch().unwrap_or(0.0),
                self.length,
                Some((0.0, f64::INFINITY)),
            ),
            pins && seen.repeat_pitch.is_some(),
            |mark, value| mark.repeat_pitch = Some(value),
        );
    }

    /// The dropdown of a side in `rect`, its menu kept in `menu`, showing `value` and enabled
    /// when `editable` and no gesture runs: the side chosen.
    fn side(
        &self,
        ui: &mut Ui<'_>,
        (id, rect): (WidgetId, Rect),
        menu: &mut MenuState,
        (value, editable): (MarkSide, bool),
    ) -> Option<MarkSide> {
        let items =
            SIDES.map(|(side, label)| MenuItem::action(trc(SIDE, label)).selected(side == value));
        let current = SIDES
            .iter()
            .find(|choice| choice.0 == value)
            .map_or("", |choice| trc(SIDE, choice.1));
        let choice = Dropdown::new(id, menu, &items)
            .label(current)
            .enabled(self.idle && editable)
            .show(ui, rect, self.window)?;
        SIDES.get(choice.index()).map(|choice| choice.0)
    }

    /// A row of buttons in `rect`, one per choice of `table` named in `context`, the one
    /// holding `value` selected and those `allowed` enabled: the choice clicked, the selected
    /// one too (it brings the other marks to it).
    fn choices<T: Copy + PartialEq, const N: usize>(
        &self,
        ui: &mut Ui<'_>,
        place: (WidgetId, Rect),
        table: &[(T, &'static str); N],
        (value, context): (T, &str),
        allowed: impl Fn(T) -> bool,
    ) -> Option<T> {
        let labels = table.map(|(choice, label)| (choice, trc(context, label)));
        self.choices_of(ui, place, labels, value, allowed)
    }

    /// [`Editing::choices`] of labels already translated.
    fn choices_of<T: Copy + PartialEq, const N: usize>(
        &self,
        ui: &mut Ui<'_>,
        (id, rect): (WidgetId, Rect),
        table: [(T, &str); N],
        value: T,
        allowed: impl Fn(T) -> bool,
    ) -> Option<T> {
        let mut index = 0_u64;
        let mut cells = table.map(|(choice, label)| {
            let cell = Button::new(id.with(index))
                .label(label)
                .selected(choice == value)
                .enabled(self.idle && allowed(choice));
            index += 1;
            GroupCell::new(cell)
        });
        // Each button as wide as its label asks, the room left shared evenly.
        let clicked = ButtonGroup::horizontal()
            .show(ui, rect, &mut cells)
            .clicked?;
        table.get(clicked).map(|choice| choice.0)
    }

    /// A field of the marks, `(key, rect, step)`, showing `(value, measure, range)`: `set`
    /// sets the value edited, stored, on each selected mark.
    fn number(
        &mut self,
        ui: &mut Ui<'_>,
        place: (WidgetId, Rect, &str),
        shown: (f64, Measure, Option<(f64, f64)>),
        set: impl Fn(&mut StrokeMark, f64),
    ) {
        self.number_if(ui, place, shown, true, set);
    }

    /// [`Editing::number`], dimmed unless `applies`.
    fn number_if(
        &mut self,
        ui: &mut Ui<'_>,
        (key, rect, step): (WidgetId, Rect, &str),
        (value, measure, range): (f64, Measure, Option<(f64, f64)>),
        applies: bool,
        set: impl Fn(&mut StrokeMark, f64),
    ) {
        let mut edited = value / measure.per;
        let field = NumberField::new(key, &mut edited)
            .unit(measure.unit)
            .decimals(measure.decimals)
            .enabled(self.enabled && applies);
        let field = match range {
            Some((min, max)) if max.is_finite() => {
                field.range(min / measure.per, max / measure.per)
            }
            Some((min, _)) => field.min(min / measure.per),
            None => field,
        };
        let response = field.show(ui, rect);
        let stored = edited * measure.per;
        self.answer(key, step, response, |mark| set(mark, stored));
    }

    /// Answers field `key`'s `response`: `set` changes each selected mark, as a drag's gesture
    /// or as one step named `step`.
    fn answer(
        &mut self,
        key: WidgetId,
        step: &str,
        response: NumberFieldResponse,
        set: impl Fn(&mut StrokeMark),
    ) {
        let selected = self.selected;
        self.edits
            .answer(self.session, self.owner, key, step, response, |document| {
                ops::update_marks(document, selected, |_, mark| set(mark))
            });
    }

    /// Changes each selected mark with `set`, as one step.
    fn once(&mut self, set: impl Fn(&mut StrokeMark)) {
        let selected = self.selected;
        Edits::once(self.session, CHANGE, |document| {
            ops::update_marks(document, selected, |_, mark| set(mark))
        });
    }

    /// Changes each selected mark with `set`, given the width of its stroke, as one step.
    fn once_on_widths(&mut self, set: impl Fn(&mut StrokeMark, f64)) {
        let selected = self.selected;
        Edits::once(self.session, CHANGE, |document| {
            ops::update_marks_on_widths(document, selected, set)
        });
    }

    /// Lets each selected mark take a length from its stroke (`shared`), or keeps the one it
    /// shows (`shown`), if any, as its own, which `set` sets: one step.
    fn own_lengths(
        &mut self,
        shared: bool,
        shown: impl Fn(Seen) -> Option<f64>,
        set: impl Fn(&mut StrokeMark, Option<f64>),
    ) {
        let selected = self.selected;
        Edits::once(self.session, CHANGE, |document| {
            // Each mark's, from its own stroke. Allocated on the frame of the click alone.
            let lengths: Vec<Option<f64>> = selected
                .iter()
                .map(|&mark| seen(document, mark).and_then(&shown))
                .collect();
            ops::update_marks(document, selected, |mark, settings| {
                let own = selected
                    .binary_search(&mark)
                    .ok()
                    .and_then(|place| lengths.get(place).copied().flatten());
                set(settings, own.filter(|_| !shared));
            })
        });
    }
}

/// The rows of a property group in `rect`, inset by the panels' padding.
fn rows<'a>(ui: &Ui<'a>, rect: Rect) -> PropertyGroup<'a> {
    let padding = ui.styles().panel.padding;
    let inset = Rect::from_min_max(
        Vec2::new(rect.min.x + padding, rect.min.y),
        Vec2::new((rect.max.x - padding).max(rect.min.x + padding), rect.max.y),
    );
    PropertyGroup::new(ui, inset)
}
