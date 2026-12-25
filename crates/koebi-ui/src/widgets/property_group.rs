//! Property groups: labeled inputs in two columns, as in Blender's properties, and a third for
//! decorators.
//!
//! A [`PropertyGroup`] lays rows out from the top of an area: each row's label is
//! right-aligned in the first column (`property-group.label.width-ratio` of the width, 35 % by
//! default, widened to fit the widest of its measured labels with
//! [`PropertyGroup::fit_label`], up to `property-group.label.max-width-ratio`) and its input
//! fills the second. Rows of a sub-group follow each other closely
//! (`property-group.row.gap`); sub-groups are apart (`property-group.gap.size`). A vector's
//! label goes with its first component only: "Location X", then "Y" and "Z"
//! ([`PropertyGroup::vector`]). The group draws labels; the caller shows the inputs in the
//! rectangles it gets. A label too long for its column is cut part by part, so that a vector's
//! axis letter stays. A decorated group ([`PropertyGroup::decorated`]) keeps a third column
//! after the inputs for what goes with a row or a sub-group, a padlock
//! ([`PropertyGroup::decorator`]).

use koebi_core::{Color, Rect, Vec2};
use koebi_design::kind;
use koebi_design::{Resolve, Snapshot};
use koebi_tokens::component;

use crate::style::Prop;
use crate::text::Align;
use crate::ui::Ui;

/// The layout of property groups, from the `component.property-group.*` tokens.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PropertyGroupStyle {
    /// Share of the width the labels take.
    pub label_ratio: f32,
    /// The most of the width the labels take when they widen to fit.
    pub label_ratio_max: f32,
    /// Height of a row.
    pub row_height: f32,
    /// Gap between two rows of a sub-group.
    pub row_gap: f32,
    /// Gap between two sub-groups.
    pub group_gap: f32,
    /// Gap between a label and its input, and between an input and its decorator.
    pub column_gap: f32,
    /// Width of the column of decorators.
    pub decorator_width: f32,
    /// Label color.
    pub label: Color,
    /// Label color of disabled rows.
    pub label_disabled: Color,
}

impl PropertyGroupStyle {
    /// Reads the style from `tokens`.
    pub fn resolve(tokens: &impl Resolve) -> Self {
        use component as c;
        Self {
            label_ratio: tokens.get(c::PROPERTY_GROUP_LABEL_WIDTH_RATIO),
            label_ratio_max: tokens.get(c::PROPERTY_GROUP_LABEL_MAX_WIDTH_RATIO),
            row_height: tokens.get(c::PROPERTY_GROUP_ROW_HEIGHT_DEFAULT),
            row_gap: tokens.get(c::PROPERTY_GROUP_ROW_GAP_DEFAULT),
            group_gap: tokens.get(c::PROPERTY_GROUP_GAP_SIZE_DEFAULT),
            column_gap: tokens.get(c::PROPERTY_GROUP_COLUMN_GAP_DEFAULT),
            decorator_width: tokens.get(c::PROPERTY_GROUP_DECORATOR_WIDTH_DEFAULT),
            label: tokens.get(c::PROPERTY_GROUP_LABEL_COLOR_DEFAULT),
            label_disabled: tokens.get(c::PROPERTY_GROUP_LABEL_COLOR_DISABLED),
        }
    }
}

/// Lays labeled inputs out in two columns, one row at a time, from the top of an area, with a
/// column of decorators after them once decorated. Keep it for one frame: make one per area and
/// frame.
#[derive(Clone, Copy, Debug)]
pub struct PropertyGroup<'a> {
    /// The tokens values given at the call resolve against.
    tokens: &'a Snapshot,
    area: Rect,
    /// Where the next row starts.
    y: f32,
    /// A row was placed: the next one comes after a gap.
    placed: bool,
    /// The next row starts a sub-group: after the larger gap.
    new_group: bool,
    enabled: bool,
    label_ratio: f32,
    label_ratio_max: f32,
    row_height: f32,
    row_gap: f32,
    group_gap: f32,
    column_gap: f32,
    /// The width of the decorators' column, and the gap before it: none until
    /// [`PropertyGroup::decorated`].
    decorators: f32,
    decorator_width: f32,
}

impl<'a> PropertyGroup<'a> {
    /// A group laying rows out from the top of `area`, measured by the tokens.
    pub fn new(ui: &Ui<'a>, area: Rect) -> Self {
        let styles = ui.styles();
        let style = &styles.property_group;
        Self {
            tokens: &styles.tokens,
            area,
            y: area.min.y,
            placed: false,
            new_group: false,
            enabled: true,
            label_ratio: style.label_ratio,
            label_ratio_max: style.label_ratio_max,
            row_height: style.row_height,
            row_gap: style.row_gap,
            group_gap: style.group_gap,
            column_gap: style.column_gap,
            decorators: 0.0,
            decorator_width: style.decorator_width,
        }
    }

    /// Resolves `prop` against the tokens.
    fn resolve<K: kind::Kind>(&self, prop: impl Into<Prop<K>>) -> K::Value {
        prop.into().resolve(self.tokens)
    }

    /// The width of the label made of `parts`, written one after the other in the labels'
    /// font: what [`Self::fit_label`] makes room for. A vector's first row is labeled with its
    /// label, a space and its first component's.
    pub fn label_width(ui: &mut Ui<'_>, parts: &[&str]) -> f32 {
        let font = &ui.styles().text.body;
        parts.iter().map(|part| ui.text_width(part, font)).sum()
    }

    /// Widens the labels' column, never narrowing it, so that a label `width` wide
    /// ([`Self::label_width`]) fits whole: give it the widest of the labels the group shows,
    /// measured in the language shown. The column takes at most
    /// `property-group.label.max-width-ratio` of the width, past which a label is cut.
    #[must_use]
    pub fn fit_label(mut self, width: f32) -> Self {
        let total = self.area.width();
        if total > 0.0 {
            let needed = (width.max(0.0) + self.column_gap).ceil() / total;
            self.label_ratio = self.label_ratio.max(needed.min(self.label_ratio_max));
        }
        self
    }

    /// Gives the labels `ratio` of the width (0 to 1) in place of the token's share.
    #[must_use]
    pub fn label_ratio(mut self, ratio: impl Into<Prop<kind::Number>>) -> Self {
        let ratio = self.resolve(ratio);
        self.label_ratio = if ratio.is_nan() {
            0.0
        } else {
            ratio.clamp(0.0, 1.0)
        };
        self
    }

    /// Makes rows `height` high.
    #[must_use]
    pub fn row_height(mut self, height: impl Into<Prop<kind::Dimension>>) -> Self {
        self.row_height = self.resolve(height).max(0.0);
        self
    }

    /// The gaps between rows of a sub-group, and between sub-groups.
    #[must_use]
    pub fn gaps(
        mut self,
        row: impl Into<Prop<kind::Dimension>>,
        group: impl Into<Prop<kind::Dimension>>,
    ) -> Self {
        self.row_gap = self.resolve(row).max(0.0);
        self.group_gap = self.resolve(group).max(0.0);
        self
    }

    /// Keeps a column after the inputs, `property-group.decorator.width` wide and one column
    /// gap away, for the decorators of rows and sub-groups ([`PropertyGroup::decorator`]).
    #[must_use]
    pub fn decorated(mut self) -> Self {
        self.decorators = self.decorator_width + self.column_gap;
        self
    }

    /// The decorator of the rows whose inputs span `rows` (one input, or the union of a
    /// vector's): a decorator wide and a row high, in the decorators' column, centered on them.
    /// Only a decorated group keeps that column free.
    pub fn decorator(&self, rows: Rect) -> Rect {
        debug_assert!(
            self.decorators > 0.0,
            "a decorator in a group not decorated"
        );
        let x = self.area.max.x - self.decorator_width;
        let y = (rows.center().y - self.row_height * 0.5).round();
        Rect::from_origin_size(
            Vec2::new(x, y),
            Vec2::new(self.decorator_width, self.row_height),
        )
    }

    /// Shows the labels of the rows that follow as available or not, like the inputs beside
    /// them.
    pub fn set_enabled(&mut self, enabled: bool) {
        self.enabled = enabled;
    }

    /// Starts a sub-group: the next row comes after the larger gap.
    pub fn start_group(&mut self) {
        self.new_group = true;
    }

    /// The height used so far, from the top of the area to the bottom of the last row.
    pub fn height(&self) -> f32 {
        self.y - self.area.min.y
    }

    /// The height of `rows` rows of this group's height in `groups` sub-groups: what to
    /// reserve. A vector is a sub-group of its own, and so is what follows it.
    pub fn measure(&self, rows: usize, groups: usize) -> f32 {
        let count = |count: usize| f32::from(u16::try_from(count).unwrap_or(u16::MAX));
        let groups = groups.clamp(usize::from(rows > 0), rows.max(1));
        count(rows) * self.row_height
            + count(rows - groups.min(rows)) * self.row_gap
            + count(groups.saturating_sub(1)) * self.group_gap
    }

    /// The band of the next row, `height` high, across both columns.
    fn band(&mut self, height: f32) -> Rect {
        if self.placed {
            self.y += if self.new_group {
                self.group_gap
            } else {
                self.row_gap
            };
        }
        self.placed = true;
        self.new_group = false;
        let band = Rect::from_min_max(
            Vec2::new(self.area.min.x, self.y),
            Vec2::new(self.area.max.x, self.y + height),
        );
        self.y += height;
        band
    }

    /// The x where the input column starts, and where the label column ends.
    fn columns(&self) -> (f32, f32) {
        let width = self.area.width().max(0.0);
        let labels = (width * self.label_ratio).round();
        let label_end = self.area.min.x + (labels - self.column_gap).max(0.0);
        let input_start = (self.area.min.x + labels).min(self.area.max.x);
        (label_end, input_start)
    }

    /// The rectangle of the input of `band`, before the decorators' column.
    fn input(&self, band: Rect) -> Rect {
        let (_, start) = self.columns();
        let end = (band.max.x - self.decorators).max(start);
        Rect::from_min_max(Vec2::new(start, band.min.y), Vec2::new(end, band.max.y))
    }

    /// Draws the label made of `parts` (written one after the other) right-aligned at the end
    /// of the label column of `band`.
    fn label(&self, ui: &mut Ui<'_>, band: Rect, parts: &[&str]) {
        let (end, _) = self.columns();
        let style = &ui.styles().property_group;
        let font = &ui.styles().text.body;
        let color = if self.enabled {
            style.label
        } else {
            style.label_disabled
        };
        let column = Rect::from_min_max(band.min, Vec2::new(end.max(band.min.x), band.max.y));
        let mut right = column.max.x;
        // From the last part to the first, each right-aligned before the next.
        for part in parts.iter().rev() {
            let room =
                Rect::from_min_max(column.min, Vec2::new(right.max(column.min.x), column.max.y));
            let width = ui.label(part, room, font, color, Align::End);
            right -= width;
        }
    }

    /// A row labeled `label`: draws the label, returns the rectangle of its input.
    pub fn row(&mut self, ui: &mut Ui<'_>, label: &str) -> Rect {
        self.row_with_height(ui, label, self.row_height)
    }

    /// A row labeled `label` whose input is `height` high (a list, a preview).
    pub fn row_with_height(&mut self, ui: &mut Ui<'_>, label: &str, height: f32) -> Rect {
        let band = self.band(height.max(0.0));
        let first_line = Rect::from_min_max(
            band.min,
            Vec2::new(band.max.x, band.min.y + self.row_height.min(band.height())),
        );
        self.label(ui, first_line, &[label]);
        self.input(band)
    }

    /// A row without label: the input column only (a checkbox, whose label follows its box).
    pub fn unlabeled_row(&mut self) -> Rect {
        let band = self.band(self.row_height);
        self.input(band)
    }

    /// A row across both columns (a button, a message), and the decorators' column of a
    /// decorated group.
    pub fn wide_row(&mut self) -> Rect {
        self.band(self.row_height)
    }

    /// A row across both columns, the decorators' column of a decorated group left free: a line
    /// about the input above, ending where inputs end.
    pub fn spanning_row(&mut self) -> Rect {
        let band = self.band(self.row_height);
        Rect::from_min_max(band.min, Vec2::new(self.input(band).max.x, band.max.y))
    }

    /// A block across both columns `height` high (a list of rows), and the decorators' column
    /// of a decorated group.
    pub fn wide_block(&mut self, height: f32) -> Rect {
        self.band(height.max(0.0))
    }

    /// The rows of a vector, a sub-group of its own: `label` goes with the first component
    /// only ("Location X", then "Y" and "Z"). Returns the inputs' rectangles.
    pub fn vector<const N: usize>(
        &mut self,
        ui: &mut Ui<'_>,
        label: &str,
        components: [&str; N],
    ) -> [Rect; N] {
        if self.placed {
            self.start_group();
        }
        let mut rects = [Rect::ZERO; N];
        for (index, (rect, component)) in rects.iter_mut().zip(components).enumerate() {
            let band = self.band(self.row_height);
            if index == 0 {
                self.label(ui, band, &[label, " ", component]);
            } else {
                self.label(ui, band, &[component]);
            }
            *rect = self.input(band);
        }
        self.start_group();
        rects
    }
}

#[cfg(test)]
mod tests {
    use koebi_render::Scene;
    use koebi_text::Fonts;

    use super::*;
    use crate::{Input, UiState};

    fn area() -> Rect {
        Rect::from_origin_size(Vec2::new(10.0, 20.0), Vec2::new(300.0, 400.0))
    }

    /// Runs `lay_out` in a frame, returning what it returns and the scene.
    fn frame<R>(lay_out: impl FnOnce(&mut Ui<'_>) -> R) -> (R, Scene) {
        let styles = crate::test_styles();
        let (mut scene, mut state, input) = (Scene::new(), UiState::new(), Input::new());
        state.set_fonts(Fonts::with_embedded());
        let result = {
            let mut ui = Ui::new(&mut scene, &styles, &input, &mut state);
            lay_out(&mut ui)
        };
        (result, scene)
    }

    #[test]
    fn inputs_fill_the_column_after_the_labels_share() {
        let style = crate::test_styles().property_group;
        let ((first, second), scene) = frame(|ui| {
            let mut group = PropertyGroup::new(ui, area());
            (group.row(ui, "Name"), group.row(ui, "Size"))
        });
        let labels = (300.0 * style.label_ratio).round();
        assert_eq!(first.min, Vec2::new(10.0 + labels, 20.0));
        assert_eq!(first.max, Vec2::new(310.0, 20.0 + style.row_height));
        // Rows of a sub-group follow each other closely.
        assert_eq!(second.min.y, first.max.y + style.row_gap);
        // "Name" and "Size".
        assert_eq!(scene.glyph_count(), 8);
    }

    #[test]
    fn sub_groups_are_apart_and_vectors_label_their_first_component() {
        let style = crate::test_styles().property_group;
        let ((name, location, after, height), scene) = frame(|ui| {
            let mut group = PropertyGroup::new(ui, area());
            let name = group.row(ui, "Name");
            let location = group.vector(ui, "Location", ["X", "Y", "Z"]);
            let after = group.row(ui, "Mode");
            (name, location, after, group.height())
        });
        assert_eq!(location[0].min.y, name.max.y + style.group_gap);
        assert_eq!(location[1].min.y, location[0].max.y + style.row_gap);
        assert_eq!(after.min.y, location[2].max.y + style.group_gap);
        // "Name", "Location X" (three parts, its space drawing nothing), "Y", "Z", "Mode".
        assert_eq!(scene.glyph_count(), 4 + 8 + 1 + 1 + 1 + 4);
        assert_eq!(height, after.max.y - area().min.y);
        frame(|ui| {
            let group = PropertyGroup::new(ui, area());
            assert_eq!(group.measure(5, 3), height);
            assert_eq!(group.measure(0, 0), 0.0);
        });
    }

    #[test]
    fn labels_end_one_gap_before_their_input() {
        let style = crate::test_styles().property_group;
        let ((label_end, input_start), _) = frame(|ui| PropertyGroup::new(ui, area()).columns());
        let labels = (300.0 * style.label_ratio).round();
        assert_eq!(input_start, 10.0 + labels);
        assert_eq!(label_end, 10.0 + labels - style.column_gap);
    }

    #[test]
    fn a_decorated_group_keeps_a_column_after_its_inputs_for_decorators_centered_on_rows() {
        let style = crate::test_styles().property_group;
        let ((name, [x, y], plain, one, two), _) = frame(|ui| {
            let mut group = PropertyGroup::new(ui, area()).decorated();
            let name = group.row(ui, "Name");
            let [x, y] = group.vector(ui, "Location", ["X", "Y"]);
            let decorators = (group.decorator(name), group.decorator(x.union(&y)));
            let plain = PropertyGroup::new(ui, area()).row(ui, "Name");
            (name, [x, y], plain, decorators.0, decorators.1)
        });
        // The inputs end one gap before the column, which ends the area.
        let column = 310.0 - style.decorator_width;
        assert_eq!(name.max.x, column - style.column_gap);
        assert_eq!(y.max.x, name.max.x);
        assert_eq!(plain.max.x, 310.0);
        // A row's decorator lies beside it; a vector's, across the middle of its rows.
        assert_eq!(one.min, Vec2::new(column, name.min.y));
        assert_eq!(
            one.size(),
            Vec2::new(style.decorator_width, style.row_height)
        );
        assert_eq!(two.center().y, f32::midpoint(x.min.y, y.max.y));
        assert_eq!(two.max.x, 310.0);
    }

    #[test]
    fn the_labels_column_widens_to_fit_a_measured_label_up_to_its_bound() {
        let style = crate::test_styles().property_group;
        let ((kept, fitted, bounded, measured), _) = frame(|ui| {
            let kept = PropertyGroup::new(ui, area()).fit_label(1.0).row(ui, "A");
            let fitted = PropertyGroup::new(ui, area()).fit_label(130.0).row(ui, "B");
            let bounded = PropertyGroup::new(ui, area())
                .fit_label(1000.0)
                .row(ui, "C");
            let measured = (
                PropertyGroup::label_width(ui, &["Location", " ", "X"]),
                PropertyGroup::label_width(ui, &["Location"])
                    + PropertyGroup::label_width(ui, &[" ", "X"]),
            );
            (kept, fitted, bounded, measured)
        });
        // A short label keeps the token's share.
        assert_eq!(kept.min.x, 10.0 + (300.0 * style.label_ratio).round());
        // A longer one widens the column to its width and the gap after it.
        assert_eq!(fitted.min.x, 10.0 + (130.0 + style.column_gap).ceil());
        // Never past the bound.
        assert_eq!(
            bounded.min.x,
            10.0 + (300.0 * style.label_ratio_max).round()
        );
        // A label's parts measure one after the other.
        assert!(measured.0 > 0.0);
        assert!((measured.0 - measured.1).abs() < 1e-3);
    }

    #[test]
    fn wide_spanning_unlabeled_and_tall_rows_take_their_columns_and_height() {
        let style = crate::test_styles().property_group;
        let (rects, _) = frame(|ui| {
            let mut group = PropertyGroup::new(ui, area());
            let wide = group.wide_row();
            let bare = group.unlabeled_row();
            group.set_enabled(false);
            let tall = group.row_with_height(ui, "List", 100.0);
            (wide, bare, tall)
        });
        let (wide, bare, tall) = rects;
        assert_eq!((wide.min.x, wide.max.x), (10.0, 310.0));
        assert_eq!(bare.min.x, 10.0 + (300.0 * style.label_ratio).round());
        assert_eq!(tall.height(), 100.0);
        // Across both columns, the decorators' left free where a decorated group has them.
        let (spans, _) = frame(|ui| {
            let plain = PropertyGroup::new(ui, area()).spanning_row();
            let mut decorated = PropertyGroup::new(ui, area()).decorated();
            let input = decorated.row(ui, "Location");
            (plain, decorated.spanning_row(), input)
        });
        let (plain, decorated, input) = spans;
        assert_eq!((plain.min.x, plain.max.x), (10.0, 310.0));
        assert_eq!((decorated.min.x, decorated.max.x), (10.0, input.max.x));
        assert!(input.max.x < 310.0);
        let ratio = frame(|ui| {
            let mut group = PropertyGroup::new(ui, area()).label_ratio(0.5);
            group.row(ui, "Half")
        })
        .0;
        assert_eq!(ratio.min.x, 160.0);
        // Rows and gaps sized at the call.
        let (rows, _) = frame(|ui| {
            let mut group = PropertyGroup::new(ui, area())
                .row_height(30.0)
                .gaps(5.0, 20.0);
            let first = group.row(ui, "A");
            let second = group.row(ui, "B");
            group.start_group();
            // The group measures with its own metrics.
            assert_eq!(group.measure(3, 2), 30.0 * 3.0 + 5.0 + 20.0);
            (first, second, group.row(ui, "C"))
        });
        assert_eq!(rows.0.height(), 30.0);
        assert_eq!(rows.1.min.y, rows.0.max.y + 5.0);
        assert_eq!(rows.2.min.y, rows.1.max.y + 20.0);
    }
}
