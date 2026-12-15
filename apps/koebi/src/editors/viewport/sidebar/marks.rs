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
//!   count as the one shown: a number of percents is no length. The dash or the gap a mark
//!   centers is a length; letting go of the pattern's, each mark keeps the length it had.
//! - **An object's rows follow its shape** ([`Sizes`]): a circle's radius, a rectangle's half
//!   length and half width; no turn for a circle nor for a gap; no composition nor bend for a
//!   gap, which cuts the line open. Only a rectangle follows the line: another shape set to
//!   follow it shows rigid, as it draws, and follows it again as a rectangle.
//! - **Panels**: the mark's, then one per object titled by its shape, each folding; the tab
//!   scrolls when they overflow it.
//! - **While another gesture runs** (a slide of the marks, a curve the pen draws), the fields
//!   are dimmed, and the other controls wait for any gesture, a drag of a field included.

use koebi_core::expr::{DEGREE, PERCENT, Unit};
use koebi_core::{Rect, Vec2};
use koebi_doc::instanced::StampMode;
use koebi_doc::marks::{
    MarkBend, MarkObject, MarkPhase, MarkShape, MarkSide, StrokeMark, StrokeSettings,
};
use koebi_doc::session::{MarkRef, Owner};
use koebi_doc::value::BlendMode;
use koebi_doc::{Document, Session, ops};
use koebi_i18n::{fill_into, n_, nc_, tr, trc, trn};
use koebi_icons::IconId;
use koebi_ui::{
    Button, ButtonGroup, Checkbox, CollapsiblePanel, CollapsiblePanelState, Dropdown, GroupCell,
    MenuItem, MenuState, NumberField, NumberFieldResponse, PropertyGroup, ScrollAxes, ScrollState,
    Ui, WidgetId,
};

use super::super::Shown;
use super::super::rulers::Scale;
use super::fields::Edits;

/// The undo step of a change of the marks' position.
const SLIDE: &str = n_!("Slide Marks");

/// The undo step of every other change.
const CHANGE: &str = n_!("Change Marks");

/// The shapes an object takes, as its dropdown lists them.
const SHAPES: [(MarkShape, &str, IconId); 7] = [
    (
        MarkShape::Circle,
        n_!("Circle"),
        koebi_icons::marks::SHAPE_CIRCLE,
    ),
    (
        MarkShape::Rectangle,
        n_!("Rectangle"),
        koebi_icons::marks::SHAPE_RECTANGLE,
    ),
    (
        MarkShape::Diamond,
        n_!("Diamond"),
        koebi_icons::marks::SHAPE_DIAMOND,
    ),
    (
        MarkShape::Triangle,
        n_!("Triangle"),
        koebi_icons::marks::SHAPE_TRIANGLE,
    ),
    (
        MarkShape::HalfCircle,
        n_!("Half Circle"),
        koebi_icons::marks::SHAPE_HALF_CIRCLE,
    ),
    (MarkShape::Line, n_!("Line"), koebi_icons::marks::SHAPE_LINE),
    (MarkShape::Gap, n_!("Gap"), koebi_icons::marks::SHAPE_GAP),
];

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

/// The context of the composition modes' names.
const MODE: &str = "stamp mode";

/// How an object composites with the stroke, as its buttons read.
const MODES: [(StampMode, &str); 3] = [
    (StampMode::Fusion, nc_!("stamp mode", "Fusion")),
    (StampMode::Blend, nc_!("stamp mode", "Blend")),
    (StampMode::Subtract, nc_!("stamp mode", "Subtract")),
];

/// The context of the bends' names.
const BEND: &str = "mark bend";

/// How an object bends with the line, as its buttons read.
const BENDS: [(MarkBend, &str); 3] = [
    (MarkBend::Hard, nc_!("mark bend", "Hard")),
    (MarkBend::Chord, nc_!("mark bend", "Chord")),
    (MarkBend::Follow, nc_!("mark bend", "Follow")),
];

/// The context of the blend modes' names.
const BLEND: &str = "blend mode";

/// The blend modes of a blended object, as its dropdown lists them.
const BLENDS: [(BlendMode, &str); 17] = [
    (BlendMode::Normal, nc_!("blend mode", "Normal")),
    (BlendMode::Multiply, nc_!("blend mode", "Multiply")),
    (BlendMode::Screen, nc_!("blend mode", "Screen")),
    (BlendMode::Overlay, nc_!("blend mode", "Overlay")),
    (BlendMode::Darken, nc_!("blend mode", "Darken")),
    (BlendMode::Lighten, nc_!("blend mode", "Lighten")),
    (BlendMode::ColorDodge, nc_!("blend mode", "Color Dodge")),
    (BlendMode::ColorBurn, nc_!("blend mode", "Color Burn")),
    (BlendMode::HardLight, nc_!("blend mode", "Hard Light")),
    (BlendMode::SoftLight, nc_!("blend mode", "Soft Light")),
    (BlendMode::Difference, nc_!("blend mode", "Difference")),
    (BlendMode::Exclusion, nc_!("blend mode", "Exclusion")),
    (BlendMode::Hue, nc_!("blend mode", "Hue")),
    (BlendMode::Saturation, nc_!("blend mode", "Saturation")),
    (BlendMode::Color, nc_!("blend mode", "Color")),
    (BlendMode::Luminosity, nc_!("blend mode", "Luminosity")),
    (BlendMode::Erase, nc_!("blend mode", "Erase")),
];

/// Where a blended object draws, as its buttons read: in front of the stroke, behind it.
const PLACES: [(bool, &str); 2] = [(true, n_!("In Front")), (false, n_!("Behind"))];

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
    /// Each object's panel and menus, by place.
    objects: Vec<ObjectView>,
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
            objects: Vec::new(),
        }
    }
}

/// An object's panel and menus.
#[derive(Clone, Debug, PartialEq)]
struct ObjectView {
    panel: CollapsiblePanelState,
    shape: MenuState,
    blend: MenuState,
}

impl Default for ObjectView {
    fn default() -> Self {
        Self {
            panel: CollapsiblePanelState::new(true),
            shape: MenuState::new(),
            blend: MenuState::new(),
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
        let Some(seen) = first(document, selected).map(Seen::of) else {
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
        if objects.len() < seen.objects {
            objects.resize_with(seen.objects, ObjectView::default);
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
                for (index, view) in objects.iter_mut().enumerate().take(seen.objects) {
                    let Some(object) = editing.object_seen(index) else {
                        break;
                    };
                    let ObjectView {
                        panel,
                        shape,
                        blend,
                    } = view;
                    let (_, label, icon) = shape_choice(object.shape);
                    let at =
                        Rect::from_min_max(Vec2::new(left, y), Vec2::new(right, y + UNBOUNDED));
                    let key = id.with(100 + index as u64);
                    let menus = (shape, blend);
                    y += CollapsiblePanel::new(key, panel, tr(label))
                        .icon(icon)
                        .show(ui, at, |ui, rect| {
                            editing.object(ui, key.with(0), rect, (index, object), menus)
                        })
                        .height
                        + gap;
                }
                y - gap - top
            },
        );
        if (used - *height).abs() > 0.01 {
            // The scroll area took the last frame's height: the next frame scrolls the new one.
            ui.request_redraw_at(ui.input().time());
        }
        *height = used;
    }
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

/// Whether `mark`'s distance from the line counts in shares of the stroke's width: as its
/// first object counts, in percent without one.
fn in_percent(mark: &StrokeMark) -> bool {
    mark.objects.first().is_none_or(|object| object.percent)
}

/// The first of `marks` the document still holds, and its stroke's settings.
fn first<'d>(
    document: &'d Document,
    marks: &[MarkRef],
) -> Option<(&'d StrokeSettings, &'d StrokeMark)> {
    marks.iter().find_map(|&mark| held(document, mark))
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
    side: MarkSide,
    offset: f64,
    /// Whether its first object counts in shares of the stroke's width, as its offset does.
    percent: bool,
    /// How many objects it has.
    objects: usize,
}

impl Seen {
    /// What the tab shows of `mark`, on a stroke of `settings`.
    fn of((settings, mark): (&StrokeSettings, &StrokeMark)) -> Self {
        let pattern = &settings.dashes.pattern;
        let dash = pattern.first().copied().unwrap_or(0.0);
        // An odd pattern repeats: its first gap is its first dash's length again.
        let gap = pattern.get(1).copied().unwrap_or(dash);
        Self {
            at: mark.at,
            phase: mark.phase,
            anchor: mark.anchor_size,
            pattern: [dash, gap],
            side: mark.side,
            offset: mark.offset,
            percent: in_percent(mark),
            objects: mark.objects.len(),
        }
    }

    /// The length of the dash or the gap it centers, its own or the pattern's.
    fn anchor_length(self) -> f64 {
        self.anchor.unwrap_or(match self.phase {
            MarkPhase::Gap => self.pattern[1],
            MarkPhase::Neutral | MarkPhase::Dash => self.pattern[0],
        })
    }
}

/// What an object's panel shows.
#[derive(Clone, Copy, Debug)]
struct SeenObject {
    shape: MarkShape,
    mode: StampMode,
    bend: MarkBend,
    blend: BlendMode,
    front: bool,
    size: f64,
    width: f64,
    percent: bool,
    rotation: f64,
    along: f64,
}

impl SeenObject {
    fn of(object: &MarkObject) -> Self {
        Self {
            shape: object.shape,
            mode: object.mode,
            bend: object.bend,
            blend: object.blend,
            front: object.front,
            size: object.size,
            width: object.width,
            percent: object.percent,
            rotation: object.rotation,
            along: object.along,
        }
    }
}

/// The rows of an object's sizes, as its shape reads them: the label of its size, and of its
/// width when it reads one.
#[derive(Clone, Copy, Debug)]
struct Sizes {
    size: &'static str,
    width: Option<&'static str>,
}

impl Sizes {
    const fn of(shape: MarkShape) -> Self {
        let (size, width) = match shape {
            MarkShape::Circle | MarkShape::HalfCircle => (n_!("Radius"), None),
            MarkShape::Rectangle | MarkShape::Diamond => {
                (n_!("Half Length"), Some(n_!("Half Width")))
            }
            MarkShape::Triangle => (n_!("Half Base"), Some(n_!("Height"))),
            MarkShape::Line => (n_!("Length"), Some(n_!("Half Thickness"))),
            MarkShape::Gap => (n_!("Length"), None),
        };
        Self { size, width }
    }
}

/// The choice of [`SHAPES`] holding `shape`.
fn shape_choice(shape: MarkShape) -> (MarkShape, &'static str, IconId) {
    SHAPES
        .into_iter()
        .find(|choice| choice.0 == shape)
        .unwrap_or(SHAPES[0])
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
        Self {
            unit: scale.unit,
            per: scale.per_unit,
            decimals: scale.field_decimals(),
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
    /// The mark's rows in `rect`: its position, side and distance, then the dashes; the height
    /// they take.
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
        let items = SIDES
            .map(|(value, label)| MenuItem::action(trc(SIDE, label)).selected(value == seen.side));
        let current = SIDES
            .iter()
            .find(|choice| choice.0 == seen.side)
            .map_or("", |choice| trc(SIDE, choice.1));
        if let Some(choice) = Dropdown::new(id.with(1), side, &items)
            .label(current)
            .enabled(self.idle)
            .show(ui, at, self.window)
            && let Some(&(value, _)) = SIDES.get(choice.index())
        {
            self.once(|mark| mark.side = value);
        }
        let at = rows.row(ui, tr("Distance"));
        let measure = if seen.percent {
            Measure::PERCENT
        } else {
            self.length
        };
        // Across the line, objects sit on it: no distance.
        let across = seen.side == MarkSide::Center;
        let percent = seen.percent;
        self.number_if(
            ui,
            (id.with(2), at, CHANGE),
            (seen.offset, measure, None),
            !across,
            |mark, value| {
                if in_percent(mark) == percent {
                    mark.offset = value;
                }
            },
        );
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
            self.pattern_lengths(pattern);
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
        rows.height()
    }

    /// What the panel of the first selected mark's object `index` shows, if it has one.
    fn object_seen(&self, index: usize) -> Option<SeenObject> {
        first(self.session.document(), self.selected)?
            .1
            .objects
            .get(index)
            .map(SeenObject::of)
    }

    /// The rows of object `index` in `rect`: its shape and composition, then its sizes and
    /// placement; the height they take.
    fn object(
        &mut self,
        ui: &mut Ui<'_>,
        id: WidgetId,
        rect: Rect,
        (index, seen): (usize, SeenObject),
        (shape, blend): (&mut MenuState, &mut MenuState),
    ) -> f32 {
        let mut rows = rows(ui, rect);
        let at = rows.row(ui, tr("Shape"));
        let items = SHAPES.map(|(value, label, icon)| {
            MenuItem::action(tr(label))
                .icon(icon)
                .selected(value == seen.shape)
        });
        let (_, label, icon) = shape_choice(seen.shape);
        if let Some(choice) = Dropdown::new(id.with(0), shape, &items)
            .leading_icon(icon)
            .label(tr(label))
            .enabled(self.idle)
            .show(ui, at, self.window)
            && let Some(&(value, ..)) = SHAPES.get(choice.index())
        {
            self.once_object(index, |object| object.shape = value);
        }
        // A gap cuts the line open: it composites with nothing.
        let gap = seen.shape == MarkShape::Gap;
        if !gap {
            let at = rows.row(ui, tr("Mode"));
            if let Some(value) =
                self.choices(ui, (id.with(1), at), &MODES, (seen.mode, MODE), |_| true)
            {
                self.once_object(index, |object| object.mode = value);
            }
            if seen.mode == StampMode::Blend {
                let at = rows.row(ui, tr("Blend Mode"));
                let items = BLENDS.map(|(value, label)| {
                    MenuItem::action(trc(BLEND, label)).selected(value == seen.blend)
                });
                let current = BLENDS
                    .iter()
                    .find(|choice| choice.0 == seen.blend)
                    .map_or("", |choice| trc(BLEND, choice.1));
                if let Some(choice) = Dropdown::new(id.with(2), blend, &items)
                    .label(current)
                    .enabled(self.idle)
                    .show(ui, at, self.window)
                    && let Some(&(value, _)) = BLENDS.get(choice.index())
                {
                    self.once_object(index, |object| object.blend = value);
                }
                let at = rows.row(ui, tr("Draws"));
                if let Some(value) =
                    self.choices(ui, (id.with(3), at), &PLACES, (seen.front, ""), |_| true)
                {
                    self.once_object(index, |object| object.front = value);
                }
            }
        }
        rows.start_group();
        let measure = if seen.percent {
            Measure::PERCENT
        } else {
            self.length
        };
        let sizes = Sizes::of(seen.shape);
        let positive = Some((0.0, f64::INFINITY));
        let at = rows.row(ui, tr(sizes.size));
        let counted = (index, Some(seen.percent));
        self.number_object(
            ui,
            (id.with(4), at, counted),
            (seen.size, measure, positive),
            |object, value| object.size = value,
        );
        if let Some(width) = sizes.width {
            let at = rows.row(ui, tr(width));
            self.number_object(
                ui,
                (id.with(5), at, counted),
                (seen.width, measure, positive),
                |object, value| object.width = value,
            );
        }
        // A circle's turn shows nothing, nor a gap's.
        if !matches!(seen.shape, MarkShape::Circle | MarkShape::Gap) {
            let at = rows.row(ui, tr("Rotation"));
            let degrees = Measure {
                unit: &DEGREE,
                per: 1.0,
                decimals: 2,
            };
            self.number_object(
                ui,
                (id.with(6), at, (index, None)),
                (seen.rotation.to_degrees(), degrees, None),
                |object, value| object.rotation = value.to_radians(),
            );
        }
        let at = rows.row(ui, tr("Along"));
        self.number_object(
            ui,
            (id.with(7), at, counted),
            (seen.along, measure, None),
            |object, value| object.along = value,
        );
        if !gap {
            let at = rows.row(ui, tr("Bend"));
            // Only a rectangle follows the line: another shape set to draws rigid.
            let follows = seen.shape == MarkShape::Rectangle;
            let applies = |bend| bend != MarkBend::Follow || follows;
            let drawn = if applies(seen.bend) {
                seen.bend
            } else {
                MarkBend::Hard
            };
            if let Some(value) = self.choices(ui, (id.with(8), at), &BENDS, (drawn, BEND), applies)
            {
                self.once_object(index, |object| object.bend = value);
            }
        }
        rows.height()
    }

    /// A row of buttons in `rect`, one per choice of `table` named in `context`, the one
    /// holding `value` selected and those `allowed` enabled: the choice clicked, the selected
    /// one too (it brings the other marks to it).
    fn choices<T: Copy + PartialEq, const N: usize>(
        &self,
        ui: &mut Ui<'_>,
        (id, rect): (WidgetId, Rect),
        table: &[(T, &'static str); N],
        (value, context): (T, &str),
        allowed: impl Fn(T) -> bool,
    ) -> Option<T> {
        let mut index = 0_u64;
        let mut cells = table.map(|(choice, label)| {
            let cell = Button::new(id.with(index))
                .label(trc(context, label))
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

    /// A field of object `index`, `(key, rect, (index, percent))`, as [`Editing::number`]: a
    /// value counted in percent or not (`percent`) goes only to the objects that count so.
    fn number_object(
        &mut self,
        ui: &mut Ui<'_>,
        (key, rect, (index, percent)): (WidgetId, Rect, (usize, Option<bool>)),
        shown: (f64, Measure, Option<(f64, f64)>),
        set: impl Fn(&mut MarkObject, f64),
    ) {
        self.number(ui, (key, rect, CHANGE), shown, |mark, value| {
            if let Some(object) = mark.objects.get_mut(index)
                && percent.is_none_or(|percent| object.percent == percent)
            {
                set(object, value);
            }
        });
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

    /// Lets each selected mark take the length of the dash or the gap it centers from its
    /// stroke's pattern (`pattern`), or keeps the length it has as its own: one step.
    fn pattern_lengths(&mut self, pattern: bool) {
        let selected = self.selected;
        Edits::once(self.session, CHANGE, |document| {
            // Each mark's own stroke and phase: the length it shows now. Allocated on the
            // frame of the click alone.
            let lengths: Vec<Option<f64>> = selected
                .iter()
                .map(|&mark| held(document, mark).map(|held| Seen::of(held).anchor_length()))
                .collect();
            ops::update_marks(document, selected, |mark, settings| {
                settings.anchor_size = if pattern {
                    None
                } else {
                    selected
                        .binary_search(&mark)
                        .ok()
                        .and_then(|place| lengths.get(place).copied().flatten())
                };
            })
        });
    }

    /// Changes object `index` of each selected mark that has one with `set`, as one step.
    fn once_object(&mut self, index: usize, set: impl Fn(&mut MarkObject)) {
        self.once(|mark| {
            if let Some(object) = mark.objects.get_mut(index) {
                set(object);
            }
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
