//! The panels of the selected marks' objects in the Marks tab, one per object of the first
//! selected mark, titled by its shape, then the menu adding an object.
//!
//! - **Rows follow the shape and composition** ([`Sizes`]): a circle's radius, a rectangle's
//!   half length and half width; no turn for a circle nor for a gap; no composition nor bend
//!   for a gap, which cuts the line open, but the caps of its two ends. Only a rectangle
//!   follows the line: another shape set to follow it shows rigid, as it draws. A blended
//!   object has a color, the stroke's or its own, whose picker's changes are one gesture; one
//!   blended or cut, and a gap, an opacity.
//! - **A side of its own**: an object sits on its mark's side, or on its own at its own
//!   distance, given as it read the mark's ([`StrokeMark::set_own_side`]); choosing a side or
//!   a distance gives the objects without one a side of their own.
//! - **The cross** of a panel's header removes the object from every selected mark that has
//!   one, once every panel is drawn: the tab measures the frame it showed, and stays scrolled
//!   where it was. The menu below the panels adds an object of the shape chosen to each,
//!   counted as its mark counts ([`ops::add_mark_objects`]). One step each.

use koebi_core::expr::DEGREE;
use koebi_core::{LinearRgba, Rect, Vec2};
use koebi_doc::instanced::StampMode;
use koebi_doc::marks::{GapCap, MarkBend, MarkObject, MarkShape, MarkSide, StrokeMark};
use koebi_doc::ops;
use koebi_doc::value::BlendMode;
use koebi_i18n::{n_, nc_, tr, trc};
use koebi_icons::IconId;
use koebi_ui::{
    Button, Checkbox, CollapsiblePanel, CollapsiblePanelState, ColorField, ColorFieldState,
    Dropdown, MenuItem, MenuState, Ui, WidgetId,
};

use super::{CHANGE, Editing, Measure, UNBOUNDED, first, rows};
use crate::editors::viewport::sidebar::fields::Edits;

/// The undo step of an object added to the marks.
const ADD: &str = n_!("Add Mark Object");

/// The undo step of an object removed from the marks.
const REMOVE: &str = n_!("Remove Mark Object");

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

/// The context of the caps' names.
const CAP: &str = "gap cap";

/// The ends of a gap's opening, as their buttons read.
const CAPS: [(GapCap, &str); 3] = [
    (GapCap::Butt, nc_!("gap cap", "Butt")),
    (GapCap::Round, nc_!("gap cap", "Round")),
    (GapCap::Square, nc_!("gap cap", "Square")),
];

/// Where a blended object draws, as its buttons read: in front of the stroke, behind it.
const PLACES: [(bool, &str); 2] = [(true, n_!("In Front")), (false, n_!("Behind"))];

/// An object's panel and menus.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct ObjectView {
    panel: CollapsiblePanelState,
    menus: ObjectMenus,
}

impl Default for ObjectView {
    fn default() -> Self {
        Self {
            panel: CollapsiblePanelState::new(true),
            menus: ObjectMenus::default(),
        }
    }
}

/// The menus of an object's panel.
#[derive(Clone, Debug, Default, PartialEq)]
struct ObjectMenus {
    shape: MenuState,
    blend: MenuState,
    /// Its color's picker.
    color: ColorFieldState,
    /// Its own side's.
    side: MenuState,
}

/// What an object's panel shows.
#[derive(Clone, Copy, Debug)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "a copy of an object's independent switches, each shown by its own control"
)]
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
    /// The side it sits on and its distance from the line: its own, or its mark's.
    side: (MarkSide, f64),
    /// Whether it has a side of its own.
    own_side: bool,
    stroke_color: bool,
    color: LinearRgba,
    opacity: f64,
    caps: [GapCap; 2],
}

impl SeenObject {
    /// What the panel shows of `object`, held by `mark`.
    fn of(mark: &StrokeMark, object: &MarkObject) -> Self {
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
            side: object.side.unwrap_or((mark.side, mark.offset)),
            own_side: object.side.is_some(),
            stroke_color: object.stroke_color,
            color: object.color,
            opacity: object.opacity,
            caps: object.gap_caps,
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

impl Editing<'_> {
    /// The panels of the first selected mark's objects between `left` and `right` from `y`,
    /// kept in `views`, each with its cross; then the menu adding an object, kept in `add`.
    /// Where they end.
    pub(super) fn objects(
        &mut self,
        ui: &mut Ui<'_>,
        id: WidgetId,
        (left, right, mut y): (f32, f32, f32),
        views: &mut Vec<ObjectView>,
        add: &mut MenuState,
    ) -> f32 {
        let gap = ui.styles().collapsible_panel.gap;
        // The cross of an object's header: a square slot.
        let slot = ui.styles().property_group.decorator_width;
        let mut removed = None;
        for (index, view) in views.iter_mut().enumerate() {
            let Some(object) = self.object_seen(index) else {
                break;
            };
            let ObjectView { panel, menus } = view;
            let (_, label, icon) = shape_choice(object.shape);
            let at = Rect::from_min_max(Vec2::new(left, y), Vec2::new(right, y + UNBOUNDED));
            let key = id.with(100 + index as u64);
            let shown = CollapsiblePanel::new(key, panel, tr(label))
                .icon(icon)
                .trailing(slot)
                .show(ui, at, |ui, rect| {
                    self.object(ui, key.with(0), rect, (index, object), menus)
                });
            y += shown.height + gap;
            let crossed = shown
                .trailing
                .is_some_and(|cross| self.cross(ui, key.with(1), cross));
            if crossed {
                removed = Some(index);
            }
        }
        let row = ui.styles().property_group.row_height;
        let at = Rect::from_min_max(Vec2::new(left, y), Vec2::new(right, y + row));
        self.add_object(ui, id.with(3), at, add);
        // Every panel drawn: the next frame shows the objects after it moved up.
        if let Some(index) = removed {
            self.remove_object(index, views);
        }
        y + row
    }

    /// What the panel of the first selected mark's object `index` shows, if it has one.
    fn object_seen(&self, index: usize) -> Option<SeenObject> {
        let (_, mark) = first(self.session.document(), self.selected)?;
        mark.objects
            .get(index)
            .map(|object| SeenObject::of(mark, object))
    }

    /// The rows of object `index` in `rect`: its shape and composition, then its sizes and
    /// placement; the height they take.
    fn object(
        &mut self,
        ui: &mut Ui<'_>,
        id: WidgetId,
        rect: Rect,
        (index, seen): (usize, SeenObject),
        menus: &mut ObjectMenus,
    ) -> f32 {
        let mut rows = rows(ui, rect);
        let at = rows.row(ui, tr("Shape"));
        let items = SHAPES.map(|(value, label, icon)| {
            MenuItem::action(tr(label))
                .icon(icon)
                .selected(value == seen.shape)
        });
        let (_, label, icon) = shape_choice(seen.shape);
        if let Some(choice) = Dropdown::new(id.with(0), &mut menus.shape, &items)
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
                if let Some(choice) = Dropdown::new(id.with(2), &mut menus.blend, &items)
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
                let mut stroke_color = seen.stroke_color;
                Checkbox::new(id.with(9), &mut stroke_color)
                    .label(tr("Stroke's Color"))
                    .enabled(self.idle)
                    .show(ui, rows.unlabeled_row());
                if stroke_color != seen.stroke_color {
                    self.once_object(index, |object| object.stroke_color = stroke_color);
                }
                let at = rows.row(ui, tr("Color"));
                self.color(ui, (id.with(10), at), (index, seen), &mut menus.color);
            }
        }
        // How much a blended object shows, how deep a cut or a gap goes; fused, it is stroke.
        if gap || seen.mode != StampMode::Fusion {
            let at = rows.row(ui, tr("Opacity"));
            self.number_object(
                ui,
                (id.with(11), at, (index, None)),
                (seen.opacity * 100.0, Measure::PERCENT, Some((0.0, 100.0))),
                |object, value| object.opacity = value * 0.01,
            );
        }
        if gap {
            let ends = [(n_!("Start Cap"), 15), (n_!("End Cap"), 16)];
            for (end, (label, key)) in ends.into_iter().enumerate() {
                let at = rows.row(ui, tr(label));
                let shown = (seen.caps[end], CAP);
                if let Some(value) = self.choices(ui, (id.with(key), at), &CAPS, shown, |_| true) {
                    self.once_object(index, |object| object.gap_caps[end] = value);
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
        rows.start_group();
        let mut own = seen.own_side;
        Checkbox::new(id.with(12), &mut own)
            .label(tr("Own Side"))
            .enabled(self.idle)
            .show(ui, rows.unlabeled_row());
        if own != seen.own_side {
            self.once(|mark| mark.set_own_side(index, own));
        }
        let (side, offset) = seen.side;
        let at = rows.row(ui, tr("Side"));
        let shown = (side, seen.own_side);
        if let Some(value) = self.side(ui, (id.with(13), at), &mut menus.side, shown) {
            self.once(|mark| {
                if let Some((side, _)) = mark.own_side_mut(index) {
                    *side = value;
                }
            });
        }
        let at = rows.row(ui, tr("Distance"));
        // Across the line, it sits on it: no distance, but for a gap, which opens wider.
        let applies = seen.own_side && (side != MarkSide::Center || gap);
        let percent = seen.percent;
        self.number_if(
            ui,
            (id.with(14), at, CHANGE),
            (offset, measure, None),
            applies,
            |mark, value| {
                // The objects counting as the one shown, given a side of their own if need be.
                if mark
                    .objects
                    .get(index)
                    .is_some_and(|object| object.percent == percent)
                    && let Some((_, offset)) = mark.own_side_mut(index)
                {
                    *offset = value;
                }
            },
        );
        rows.height()
    }

    /// The color field of object `index` in `rect`, its picker kept in `state`: the picker's
    /// changes, one gesture, give the objects at `index` of the selected marks its color, each
    /// keeping its alpha.
    fn color(
        &mut self,
        ui: &mut Ui<'_>,
        (id, rect): (WidgetId, Rect),
        (index, seen): (usize, SeenObject),
        state: &mut ColorFieldState,
    ) {
        let mut color = seen.color.to_srgb();
        let response = ColorField::new(id, &mut color, state)
            .opacity(false)
            .enabled(self.enabled && !seen.stroke_color)
            .show(ui, rect, self.window);
        let picked = color.to_linear();
        let selected = self.selected;
        let answer = (response, state.is_open());
        self.edits
            .answer_picker(self.session, self.owner, (id, CHANGE), answer, |document| {
                ops::update_marks(document, selected, |_, mark| {
                    if let Some(object) = mark.objects.get_mut(index) {
                        object.color = LinearRgba {
                            a: object.color.a,
                            ..picked
                        };
                    }
                })
            });
    }

    /// The cross removing an object, in `rect` of a panel's header: whether it was clicked.
    fn cross(&self, ui: &mut Ui<'_>, id: WidgetId, rect: Rect) -> bool {
        let clicked = Button::new(id)
            .icon(koebi_icons::interface::CLOSE)
            .enabled(self.idle)
            .show(ui, rect)
            .clicked;
        ui.tooltip(id, tr("Remove Object"), rect);
        clicked
    }

    /// Removes object `index` from each selected mark that has one, as one step; its panel's
    /// state in `views` goes with it, so that the objects after it keep theirs.
    fn remove_object(&mut self, index: usize, views: &mut Vec<ObjectView>) {
        let selected = self.selected;
        let removed = Edits::once(self.session, REMOVE, |document| {
            ops::remove_mark_objects(document, selected, index)
        });
        if removed.is_some_and(|count| count > 0) && index < views.len() {
            views.remove(index);
        }
    }

    /// The menu adding an object of the shape chosen after the objects of each selected mark,
    /// in `rect`, kept in `menu`: one step.
    fn add_object(&mut self, ui: &mut Ui<'_>, id: WidgetId, rect: Rect, menu: &mut MenuState) {
        let items = SHAPES.map(|(_, label, icon)| MenuItem::action(tr(label)).icon(icon));
        if let Some(choice) = Dropdown::new(id, menu, &items)
            .leading_icon(koebi_icons::interface::PLUS)
            .label(tr("Add Object"))
            .enabled(self.idle)
            .show(ui, rect, self.window)
            && let Some(&(shape, ..)) = SHAPES.get(choice.index())
        {
            let selected = self.selected;
            Edits::once(self.session, ADD, |document| {
                ops::add_mark_objects(document, selected, shape)
            });
        }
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

    /// Changes object `index` of each selected mark that has one with `set`, as one step.
    fn once_object(&mut self, index: usize, set: impl Fn(&mut MarkObject)) {
        self.once(|mark| {
            if let Some(object) = mark.objects.get_mut(index) {
                set(object);
            }
        });
    }
}
