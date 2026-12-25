//! The panel of the paint chosen in a rail ([`super::rail`]), titled by its kind and laid out
//! for it ([`crate::editors::inputs`]): of the active object's paint in a Properties editor, of
//! the paints at its place across the selection in a Fill or Stroke editor.
//!
//! - **Fill:** its color and opacity, its fill rule and its blend mode onto the paints below.
//! - **Pattern Fill:** its lattice (spacing, phase, rotation), its motif's rotation and scale,
//!   where it is cut and what it is pinned to, its opacity and blend mode. Picking its motif
//!   comes with the object pickers (#380, part 6).
//! - **Instanced Fill:** its color; a grid's lattice or a scatter's density; the shapes'
//!   jitter, seed and rotation; where it is cut, what it is pinned to, opacity and blend mode.
//! - **Stroke:** its color and opacity, its width and what it counts in (its lengths read in
//!   the view's pixels when it counts them), its alignment, caps and joins, each detail showing
//!   for the choice it applies to, and its blend mode.

use koebi_core::Rect;
use koebi_doc::kinds::{fill, instanced_fill, pattern_fill, stroke};
use koebi_doc::{Document, NodeId};
use koebi_i18n::{n_, nc_, tr};
use koebi_ui::{CollapsiblePanel, CollapsiblePanelState, Ui, WidgetId};

use crate::editors::inputs::{self, Field};
use crate::editors::lengths::Lengths;
use crate::editors::panels::{Stack, group};
use crate::editors::placement::Editing;

/// An instanced fill's layout on a grid: what a grid's fields show for.
const GRID: u32 = 0;
/// An instanced fill's layout scattered: what a scatter's fields show for.
const SCATTER: u32 = 1;
/// A scatter by count: its count shows, its distances do not.
const BY_COUNT: u32 = 1;
/// A centered stroke: no offset.
const CENTER: u32 = 0;
/// Butt caps: their tilt shows.
const BUTT: u32 = 0;
/// Tapered caps: their length shows.
const TAPER: u32 = 3;
/// Mitered joins: their limit shows.
const MITER: u32 = 0;
/// A stroke's lengths in the view's pixels.
const VIEW_PIXELS: u32 = 1;

/// A fill's fields.
const FILL: [Field; 4] = [
    Field::new(fill::COLOR.index(), n_!("Color")),
    Field::new(fill::OPACITY.index(), n_!("Opacity")),
    Field::new(fill::RULE.index(), n_!("Fill Rule")).group(),
    Field::new(fill::BLEND.index(), n_!("Blend Mode")),
];

/// A pattern fill's fields.
const PATTERN: [Field; 9] = [
    Field::new(pattern_fill::SPACING.index(), n_!("Spacing")),
    Field::new(pattern_fill::PHASE.index(), n_!("Phase")),
    Field::new(pattern_fill::ROTATION.index(), n_!("Rotation")),
    Field::new(pattern_fill::MOTIF_ROTATION.index(), n_!("Motif Rotation")).group(),
    Field::new(pattern_fill::SCALE.index(), n_!("Motif Scale")).min(0.0),
    Field::new(pattern_fill::CLIP.index(), n_!("Clip")).group(),
    Field::new(pattern_fill::ANCHOR.index(), n_!("Anchor")),
    Field::new(pattern_fill::OPACITY.index(), n_!("Opacity")).group(),
    Field::new(pattern_fill::BLEND.index(), n_!("Blend Mode")),
];

/// An instanced fill's fields.
const INSTANCED: [Field; 18] = {
    use instanced_fill as i;
    let (layout, scatter) = (i::LAYOUT.index(), i::SCATTER.index());
    [
        Field::new(i::COLOR.index(), n_!("Color")),
        Field::new(layout, n_!("Layout")).group(),
        Field::new(i::TRIANGULAR.index(), n_!("Triangular")).when(layout, GRID),
        Field::new(i::SPACING.index(), n_!("Spacing")).when(layout, GRID),
        Field::new(i::ANGLES.index(), n_!("Axis Angles")).when(layout, GRID),
        Field::new(i::POSITION_JITTER.index(), n_!("Position Jitter"))
            .when(layout, GRID)
            .min(0.0),
        Field::new(scatter, n_!("Scatter")).when(layout, SCATTER),
        Field::new(i::COUNT.index(), n_!("Count"))
            .when(layout, SCATTER)
            .when(scatter, BY_COUNT)
            .min(0.0),
        Field::new(i::MIN_DISTANCE.index(), n_!("Min Distance"))
            .when(layout, SCATTER)
            .unless(scatter, BY_COUNT)
            .min(0.0),
        Field::new(i::MAX_DISTANCE.index(), n_!("Max Distance"))
            .when(layout, SCATTER)
            .unless(scatter, BY_COUNT)
            .min(0.0),
        Field::new(i::AVOID_COLLISIONS.index(), n_!("Avoid Collisions")).when(layout, SCATTER),
        Field::new(i::ROTATION_JITTER.index(), n_!("Rotation Jitter"))
            .group()
            .min(0.0),
        Field::new(i::SEED.index(), n_!("Seed")),
        Field::new(i::ROTATION.index(), n_!("Rotation")),
        Field::new(i::CLIP.index(), n_!("Clip")).group(),
        Field::new(i::ANCHOR.index(), n_!("Anchor")),
        Field::new(i::OPACITY.index(), n_!("Opacity")).group(),
        Field::new(i::BLEND.index(), n_!("Blend Mode")),
    ]
};

/// A stroke's fields.
const STROKE: [Field; 12] = {
    use stroke as s;
    let (align, cap, join) = (s::ALIGN.index(), s::CAP.index(), s::JOIN.index());
    let units = s::UNITS.index();
    [
        Field::new(s::COLOR.index(), n_!("Color")),
        Field::new(s::OPACITY.index(), n_!("Opacity")),
        // What its lengths count first: they read in it this frame.
        Field::new(units, n_!("Units")).group(),
        Field::new(s::WIDTH.index(), n_!("Width"))
            .min(0.0)
            .pixels_when(units, VIEW_PIXELS),
        Field::new(align, n_!("Align")).group(),
        Field::new(s::OFFSET.index(), n_!("Offset")).unless(align, CENTER),
        Field::new(cap, n_!("Cap")).group(),
        Field::new(s::CAP_TILT.index(), n_!("Cap Tilt")).when(cap, BUTT),
        Field::new(s::TAPER.index(), n_!("Taper Length"))
            .when(cap, TAPER)
            .min(0.0)
            .pixels_when(units, VIEW_PIXELS),
        Field::new(join, nc_!("stroke", "Join"))
            .context("stroke")
            .group(),
        Field::new(s::MITER_LIMIT.index(), n_!("Miter Limit"))
            .when(join, MITER)
            .min(1.0),
        Field::new(s::BLEND.index(), n_!("Blend Mode")).group(),
    ]
};

// Every layout fits a panel's states.
const _: () = assert!(
    FILL.len() <= inputs::MAX_FIELDS
        && PATTERN.len() <= inputs::MAX_FIELDS
        && INSTANCED.len() <= inputs::MAX_FIELDS
        && STROKE.len() <= inputs::MAX_FIELDS
);

/// Shows the panel of the paint `target` shows down `stack`, under `id`, editing its paints
/// through `editing`: its fold and its fields' menus and pickers are in `kept`. A node that is
/// no paint has none.
pub(crate) fn panel(
    ui: &mut Ui<'_>,
    (id, window): (WidgetId, Rect),
    stack: &mut Stack,
    editing: &mut Editing<'_>,
    (state, states): (&mut CollapsiblePanelState, &mut inputs::States),
    target: inputs::Target<'_>,
) {
    let Some((title, fields)) = of(editing.session.document(), target.node()) else {
        return;
    };
    stack.panel(
        ui,
        CollapsiblePanel::new(id, state, tr(title)),
        |ui, rect| {
            let mut rows = group(ui, rect);
            let place = inputs::Place {
                id,
                rows: &mut rows,
                window,
                lengths: Lengths::of_document(editing.session.document()),
            };
            inputs::show(ui, place, editing, states, (target, fields));
            rows.height()
        },
    );
}

/// The title of paint `paint`'s panel, to translate, and its fields; `None` for a node that is
/// no paint.
fn of(document: &Document, paint: NodeId) -> Option<(&'static str, &'static [Field])> {
    let id = document.graph().node(paint)?.kind().id();
    [
        (fill::KIND.id, n_!("Fill"), &FILL[..]),
        (pattern_fill::KIND.id, n_!("Pattern Fill"), &PATTERN[..]),
        (
            instanced_fill::KIND.id,
            n_!("Instanced Fill"),
            &INSTANCED[..],
        ),
        (stroke::KIND.id, n_!("Stroke"), &STROKE[..]),
    ]
    .into_iter()
    .find_map(|(kind, title, fields)| (kind == id).then_some((title, fields)))
}

#[cfg(test)]
mod tests {
    use koebi_doc::kinds::{fill, instanced_fill, pattern_fill, stroke};
    use koebi_doc::{
        InstancedLayout, ScatterMode, SocketEnum, SocketType, StrokeAlign, StrokeCap, StrokeJoin,
        StrokeUnits,
    };

    use super::*;

    #[test]
    fn the_choices_fields_show_for_are_those_of_their_inputs() {
        assert_eq!(InstancedLayout::Grid.index(), GRID);
        assert_eq!(InstancedLayout::Scatter.index(), SCATTER);
        assert_eq!(ScatterMode::Count.index(), BY_COUNT);
        assert_eq!(StrokeAlign::Center.index(), CENTER);
        assert_eq!(StrokeCap::Butt.index(), BUTT);
        assert_eq!(StrokeCap::Taper.index(), TAPER);
        assert_eq!(StrokeJoin::Miter.index(), MITER);
        assert_eq!(StrokeUnits::Viewport.index(), VIEW_PIXELS);
    }

    #[test]
    fn a_field_reads_the_choices_of_fields_above_it_and_the_pickers_suffice() {
        for (kind, fields) in [
            (fill::KIND, &FILL[..]),
            (pattern_fill::KIND, &PATTERN[..]),
            (instanced_fill::KIND, &INSTANCED[..]),
            (stroke::KIND, &STROKE[..]),
        ] {
            // Settled before it draws: the choices it reads are drawn above it.
            for (at, field) in fields.iter().enumerate() {
                for read in field.reads() {
                    let above = fields[..at].iter().any(|other| other.input() == read);
                    assert!(above, "{}: field {at} reads input {read} below it", kind.id);
                }
            }
            let colors = (fields.iter())
                .filter(|field| matches!(kind.inputs[field.input()].ty, SocketType::Color))
                .count();
            assert!(colors <= inputs::MAX_COLORS, "{}", kind.id);
        }
    }

    #[test]
    fn every_input_with_a_value_of_its_own_has_a_field_once() {
        // The motif comes by link, picked with the object pickers.
        for (kind, fields, by_link) in [
            (fill::KIND, &FILL[..], &[][..]),
            (
                pattern_fill::KIND,
                &PATTERN[..],
                &[pattern_fill::MOTIF.index()][..],
            ),
            (instanced_fill::KIND, &INSTANCED[..], &[][..]),
            (stroke::KIND, &STROKE[..], &[][..]),
        ] {
            let mut inputs: Vec<usize> = fields.iter().map(Field::input).collect();
            inputs.sort_unstable();
            let wanted: Vec<usize> = (kind.inputs.iter())
                .filter(|decl| !by_link.contains(&decl.index))
                .filter(|decl| {
                    matches!(
                        decl.ty,
                        SocketType::Bool
                            | SocketType::Int
                            | SocketType::Float
                            | SocketType::Vector
                            | SocketType::Color
                            | SocketType::Enum(_)
                    )
                })
                .map(|decl| decl.index)
                .collect();
            assert_eq!(inputs, wanted, "{}", kind.id);
        }
    }
}
