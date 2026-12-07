//! The selection drawn in every viewport (ADR 0032): the contour of each selected object, the
//! active one wider and lighter, as Blender and Carto show them.
//!
//! The contours are strokes whose widths count the view's pixels, drawn by the canvas over the
//! document's program: the program the viewports show is the document's with these strokes
//! merged on top ([`SelectionOverlay::program`]). They reuse the geometry the document's steps
//! already hold, so the canvas reuses what it prepared for them, and they carry no object, so
//! picking never finds them. The program is made again only when the document's program, the
//! selection or the style changes.

use std::sync::Arc;

use koebi_core::LinearRgba;
use koebi_design::DesignSystem;
use koebi_doc::eval::{MergeInput, Program, Step, StepId, ViewStroke};
use koebi_doc::value::BlendMode;
use koebi_doc::{NodeId, Selection};
use koebi_geom::{Contours, StrokeStyle};
use koebi_tokens::component;

/// How selected objects' contours look.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct SelectionStyle {
    /// The active object's contour.
    pub(crate) active: LinearRgba,
    /// The other selected objects' contours.
    pub(crate) selected: LinearRgba,
    /// The width of the active contour, in pixels.
    pub(crate) active_width: f64,
    /// The width of the others, in pixels.
    pub(crate) width: f64,
}

impl SelectionStyle {
    /// Reads the style from the design's tokens.
    pub(crate) fn resolve(design: &DesignSystem) -> Self {
        Self {
            active: design.get(component::VIEWPORT_SELECTION_ACTIVE).to_linear(),
            selected: design
                .get(component::VIEWPORT_SELECTION_SELECTED)
                .to_linear(),
            active_width: f64::from(design.get(component::VIEWPORT_SELECTION_ACTIVE_WIDTH)),
            width: f64::from(design.get(component::VIEWPORT_SELECTION_WIDTH)),
        }
    }
}

/// The document's program with the selection's contours, kept until something it shows
/// changes.
#[derive(Debug, Default)]
pub(crate) struct SelectionOverlay {
    /// The program's revision, the selection's revision and the style it was made for.
    made_for: Option<(u64, u64, SelectionStyle)>,
    /// What it made.
    program: Option<Arc<Program>>,
}

impl SelectionOverlay {
    /// The program the viewports show: `program` with the contours of `selection` (whose
    /// revision is `revision`) on top, in `style`; `program` itself when nothing is selected.
    pub(crate) fn program(
        &mut self,
        program: &Arc<Program>,
        selection: &Selection,
        revision: u64,
        style: SelectionStyle,
    ) -> Arc<Program> {
        if selection.objects().is_empty() {
            return Arc::clone(program);
        }
        let key = (program.revision(), revision, style);
        if self.made_for != Some(key) || self.program.is_none() {
            self.program = Some(Arc::new(overlaid(program, selection, style)));
            self.made_for = Some(key);
        }
        Arc::clone(self.program.as_ref().expect("just made"))
    }
}

/// The geometry `object` is drawn with in `program`: the outline of its first fill, or the line
/// of its first stroke.
fn contour(program: &Program, object: NodeId) -> Option<Arc<Contours>> {
    program.steps().iter().find_map(|step| match step {
        Step::Draw(draw) if draw.object == Some(object) => Some(Arc::clone(&draw.outline)),
        Step::ViewStroke(stroke) if stroke.object == Some(object) => {
            Some(Arc::clone(&stroke.geometry))
        }
        _ => None,
    })
}

/// `program` with the contours of `selection` merged over its root.
fn overlaid(program: &Program, selection: &Selection, style: SelectionStyle) -> Program {
    let mut steps = program.steps().to_vec();
    let mut layers = Vec::with_capacity(selection.objects().len() + 1);
    if let Some(root) = program.root() {
        layers.push(normal(root));
    }
    let stroke = |width: f64| {
        Arc::new(StrokeStyle {
            width,
            ..StrokeStyle::default()
        })
    };
    let (thin, wide) = (stroke(style.width), stroke(style.active_width));
    // The active object's contour last: above the others.
    let active = selection.active();
    let order = selection
        .objects()
        .iter()
        .filter(|&&object| Some(object) != active)
        .chain(active.as_ref());
    for &object in order {
        let Some(geometry) = contour(program, object) else {
            continue;
        };
        let is_active = Some(object) == active;
        steps.push(Step::ViewStroke(ViewStroke {
            object: None,
            geometry,
            style: Arc::clone(if is_active { &wide } else { &thin }),
            color: if is_active {
                style.active
            } else {
                style.selected
            },
            opacity: 1.0,
        }));
        layers.push(normal(StepId(steps.len() - 1)));
    }
    let root = if layers.is_empty() {
        None
    } else {
        steps.push(Step::Merge(layers));
        Some(StepId(steps.len() - 1))
    };
    Program::new(
        program.page(),
        program.size(),
        program.background(),
        steps,
        root,
    )
}

/// `step` composited as it is.
const fn normal(step: StepId) -> MergeInput {
    MergeInput {
        step,
        blend: BlendMode::Normal,
        opacity: 1.0,
    }
}

#[cfg(test)]
mod tests {
    use koebi_doc::eval::Evaluator;
    use koebi_doc::ops::{self, Shape};
    use koebi_geom::Vector;

    use super::*;

    fn style() -> SelectionStyle {
        SelectionStyle {
            active: LinearRgba::new(1.0, 0.5, 0.0, 1.0),
            selected: LinearRgba::new(0.9, 0.2, 0.0, 1.0),
            active_width: 2.0,
            width: 1.5,
        }
    }

    /// The program of a page holding two rectangles, and the rectangles.
    fn program() -> (Arc<Program>, NodeId, NodeId) {
        let (mut document, page) = ops::new_document().unwrap();
        let a = ops::add_shape(
            &mut document,
            page.stack,
            Shape::Rectangle(Vector::new(10.0, 10.0)),
        )
        .unwrap();
        let b = ops::add_shape(
            &mut document,
            page.stack,
            Shape::Rectangle(Vector::new(20.0, 5.0)),
        )
        .unwrap();
        let mut evaluator = Evaluator::new();
        let program = Arc::clone(&evaluator.programs(&document)[0]);
        (program, a, b)
    }

    fn strokes(program: &Program) -> Vec<&ViewStroke> {
        program
            .steps()
            .iter()
            .filter_map(|step| match step {
                Step::ViewStroke(stroke) if stroke.object.is_none() => Some(stroke),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn nothing_selected_shows_the_document_as_it_is() {
        let (program, _, _) = program();
        let mut overlay = SelectionOverlay::default();
        let shown = overlay.program(&program, &Selection::default(), 0, style());
        assert!(Arc::ptr_eq(&shown, &program));
    }

    #[test]
    fn selected_objects_get_their_contour_the_active_one_last_and_wider() {
        let (program, a, b) = program();
        let mut selection = Selection::default();
        selection.select(b);
        selection.select(a);
        let mut overlay = SelectionOverlay::default();
        let shown = overlay.program(&program, &selection, 1, style());
        let contours = strokes(&shown);
        assert_eq!(contours.len(), 2);
        // b first, thin and darker; a, active, on top.
        assert_eq!(contours[0].style.width, 1.5);
        assert_eq!(contours[0].color, style().selected);
        assert_eq!(contours[1].style.width, 2.0);
        assert_eq!(contours[1].color, style().active);
        // The contour is the geometry the document's step holds: the same, not a copy.
        let fill = program
            .steps()
            .iter()
            .find_map(|step| match step {
                Step::Draw(draw) if draw.object == Some(a) => Some(&draw.outline),
                _ => None,
            })
            .unwrap();
        assert!(Arc::ptr_eq(&contours[1].geometry, fill));
        // The root draws the document, then the contours.
        let Some(Step::Merge(layers)) = shown.root().map(|root| &shown.steps()[root.0]) else {
            panic!("a merge on top");
        };
        assert_eq!(layers[0].step, program.root().unwrap());
        assert_eq!(layers.len(), 3);
    }

    #[test]
    fn the_overlay_is_made_again_only_when_something_it_shows_changes() {
        let (program, a, b) = program();
        let mut selection = Selection::default();
        selection.select(a);
        let mut overlay = SelectionOverlay::default();
        let first = overlay.program(&program, &selection, 1, style());
        let again = overlay.program(&program, &selection, 1, style());
        assert!(Arc::ptr_eq(&first, &again));
        selection.select(b);
        let other = overlay.program(&program, &selection, 2, style());
        assert!(!Arc::ptr_eq(&first, &other));
        let restyled = overlay.program(
            &program,
            &selection,
            2,
            SelectionStyle {
                width: 3.0,
                ..style()
            },
        );
        assert!(!Arc::ptr_eq(&other, &restyled));
    }

    #[test]
    fn objects_the_page_does_not_draw_have_no_contour() {
        let (program, a, _) = program();
        let mut selection = Selection::default();
        selection.select(NodeId(u64::MAX));
        selection.select(a);
        let mut overlay = SelectionOverlay::default();
        assert_eq!(
            strokes(&overlay.program(&program, &selection, 1, style())).len(),
            1
        );
    }
}
