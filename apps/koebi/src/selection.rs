//! The selection drawn in every viewport (ADR 0032): the contour of each selected object, the
//! active one wider and lighter, as Blender and Carto show them.
//!
//! Beside the contours, the viewports mark each selected object's origin, a dashed line from it
//! to its parent's, and the bounds of selected groups and instances ([`SelectionMarks`]),
//! worked out again only when the document or the selection changes.
//!
//! The contours are strokes whose widths count the view's pixels, drawn by the canvas over each
//! page's program: the programs the viewports show are the pages' with these strokes merged on
//! top ([`SelectionOverlay::pages`]), outside the mask of a page that clips its content. They
//! reuse the geometry the document's steps already hold, so the canvas reuses what it prepared
//! for them, and they carry no object, so picking never finds them. A page's program is made
//! again only when the page's program, the selection or the style changes.

use std::sync::Arc;

use koebi_core::LinearRgba;
use koebi_design::DesignSystem;
use koebi_doc::eval::{MergeInput, Program, Step, StepId, ViewStroke};
use koebi_doc::kinds::{group_object, instance_object};
use koebi_doc::value::BlendMode;
use koebi_doc::{Document, NodeId, Selection, transforms};
use koebi_geom::{Contours, Point, Rect, StrokeStyle};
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

/// The pages' programs with the selection's contours, each kept until something it shows
/// changes. Its storage stays: a steady frame allocates nothing.
#[derive(Debug, Default)]
pub(crate) struct SelectionOverlay {
    /// What it made for each page shown: the page program's revision, the selection's revision
    /// and the style, and the program.
    made: Vec<((u64, u64, SelectionStyle), Arc<Program>)>,
    /// The programs the viewports show, page after page.
    shown: Vec<Arc<Program>>,
}

impl SelectionOverlay {
    /// The programs the viewports show: each of `pages` with the contours of the objects of
    /// `selection` (whose revision is `revision`) it draws on top, in `style`; a page that draws
    /// none of them as it is.
    pub(crate) fn pages(
        &mut self,
        pages: &[Arc<Program>],
        selection: &Selection,
        revision: u64,
        style: SelectionStyle,
    ) -> &[Arc<Program>] {
        let Self { made, shown } = self;
        shown.clear();
        for page in pages {
            if selection.objects().is_empty() {
                shown.push(Arc::clone(page));
                continue;
            }
            let key = (page.revision(), revision, style);
            let kept = made.iter().find(|(made_for, _)| *made_for == key);
            let program = if let Some((_, program)) = kept {
                Arc::clone(program)
            } else {
                let program =
                    overlaid(page, selection, style).map_or_else(|| Arc::clone(page), Arc::new);
                made.push((key, Arc::clone(&program)));
                program
            };
            shown.push(program);
        }
        // What no page shows any more goes.
        made.retain(|(_, program)| shown.iter().any(|kept| Arc::ptr_eq(kept, program)));
        shown
    }
}

/// A selected object's marks.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Mark {
    /// Its origin, in the world.
    pub(crate) origin: Point,
    /// Whether it is the active object.
    pub(crate) active: bool,
    /// Its parent's origin, where a dashed line goes.
    pub(crate) parent: Option<Point>,
    /// Its bounds in the world, for a group or an instance.
    pub(crate) bounds: Option<Rect>,
}

/// What the viewports mark for the selection beside the contours, kept until the document
/// changes.
#[derive(Debug, Default)]
pub(crate) struct SelectionMarks {
    /// The document's revision they were made for.
    made_for: Option<u64>,
    marks: Vec<Mark>,
}

impl SelectionMarks {
    /// The marks of `document`'s selection, drawn by `pages`.
    pub(crate) fn of(&mut self, document: &Document, pages: &[Arc<Program>]) -> &[Mark] {
        if self.made_for != Some(document.revision()) {
            self.made_for = Some(document.revision());
            self.marks.clear();
            let graph = document.graph();
            let selection = document.selection();
            for &object in selection.objects() {
                if graph.node(object).is_none() {
                    continue;
                }
                let origin = transforms::world(graph, object) * Point::ORIGIN;
                let parent = transforms::parent(graph, object)
                    .map(|parent| transforms::world(graph, parent) * Point::ORIGIN);
                let kind = graph.node(object).map(|node| node.kind().id());
                let container =
                    kind == Some(group_object::KIND.id) || kind == Some(instance_object::KIND.id);
                let bounds = container
                    .then(|| drawn_bounds(document, pages, object))
                    .flatten();
                self.marks.push(Mark {
                    origin,
                    active: selection.active() == Some(object),
                    parent,
                    bounds,
                });
            }
        }
        &self.marks
    }
}

/// The world bounds of what `pages` draw for the objects of `document`'s selection.
pub(crate) fn selected_bounds(document: &Document, pages: &[Arc<Program>]) -> Option<Rect> {
    document
        .selection()
        .objects()
        .iter()
        .filter_map(|&object| drawn_bounds(document, pages, object))
        .reduce(|a, b| {
            Rect::new(
                Point::new(a.min.x.min(b.min.x), a.min.y.min(b.min.y)),
                Point::new(a.max.x.max(b.max.x), a.max.y.max(b.max.y)),
            )
        })
}

/// The world bounds of what `pages` draw for `object`: its own draws (an instance's), and
/// those of the objects it holds (a group's members).
fn drawn_bounds(document: &Document, pages: &[Arc<Program>], object: NodeId) -> Option<Rect> {
    let graph = document.graph();
    let mut union: Option<Rect> = None;
    for step in pages.iter().flat_map(|page| page.steps()) {
        let (drawn, bounds) = match step {
            Step::Draw(draw) => (draw.object, draw.outline.bounds()),
            Step::ViewStroke(stroke) => (stroke.object, stroke.geometry.bounds()),
            _ => continue,
        };
        let Some(drawn) = drawn else {
            continue;
        };
        let held = drawn == object || transforms::ancestors(graph, drawn).any(|up| up == object);
        if held {
            union = Some(union.map_or(bounds, |union| {
                Rect::new(
                    Point::new(union.min.x.min(bounds.min.x), union.min.y.min(bounds.min.y)),
                    Point::new(union.max.x.max(bounds.max.x), union.max.y.max(bounds.max.y)),
                )
            }));
        }
    }
    union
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

/// `program` with the contours of the objects of `selection` it draws merged over its root;
/// `None` when it draws none of them.
fn overlaid(program: &Program, selection: &Selection, style: SelectionStyle) -> Option<Program> {
    let drawn = |object: &NodeId| contour(program, *object).is_some();
    if !selection.objects().iter().any(drawn) {
        return None;
    }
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
    Some(
        Program::new(
            program.page(),
            program.size(),
            program.background(),
            steps,
            root,
        )
        .placed(program.position(), program.clip().is_some()),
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

    /// The page `program` as `overlay` shows it.
    fn shown(
        overlay: &mut SelectionOverlay,
        program: &Arc<Program>,
        selection: &Selection,
        revision: u64,
        style: SelectionStyle,
    ) -> Arc<Program> {
        let pages = overlay.pages(core::slice::from_ref(program), selection, revision, style);
        Arc::clone(&pages[0])
    }

    #[test]
    fn nothing_selected_shows_the_document_as_it_is() {
        let (program, _, _) = program();
        let mut overlay = SelectionOverlay::default();
        let shown = shown(&mut overlay, &program, &Selection::default(), 0, style());
        assert!(Arc::ptr_eq(&shown, &program));
    }

    #[test]
    fn selected_objects_get_their_contour_the_active_one_last_and_wider() {
        let (program, a, b) = program();
        let mut selection = Selection::default();
        selection.select(b);
        selection.select(a);
        let mut overlay = SelectionOverlay::default();
        let shown = shown(&mut overlay, &program, &selection, 1, style());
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
        let first = shown(&mut overlay, &program, &selection, 1, style());
        let again = shown(&mut overlay, &program, &selection, 1, style());
        assert!(Arc::ptr_eq(&first, &again));
        selection.select(b);
        let other = shown(&mut overlay, &program, &selection, 2, style());
        assert!(!Arc::ptr_eq(&first, &other));
        let restyled = shown(
            &mut overlay,
            &program,
            &selection,
            2,
            SelectionStyle {
                width: 3.0,
                ..style()
            },
        );
        assert!(!Arc::ptr_eq(&other, &restyled));
        // Only what the page shows is kept.
        assert_eq!(overlay.made.len(), 1);
    }

    #[test]
    fn marks_show_origins_parents_and_the_bounds_of_groups() {
        let (mut document, page) = ops::new_document().unwrap();
        let square = Shape::Rectangle(Vector::new(10.0, 10.0));
        let parent = ops::add_shape(&mut document, page.stack, square.clone()).unwrap();
        let child = ops::add_shape(&mut document, page.stack, square.clone()).unwrap();
        let member = ops::add_shape(&mut document, page.stack, square).unwrap();
        ops::set_location(&mut document, parent, Vector::new(50.0, 40.0)).unwrap();
        ops::set_location(&mut document, child, Vector::new(80.0, 60.0)).unwrap();
        ops::set_location(&mut document, member, Vector::new(150.0, 100.0)).unwrap();
        ops::parent(&mut document, child, parent).unwrap();
        let group = ops::group(&mut document, &[member]).unwrap();
        let mut selection = Selection::default();
        selection.select(child);
        selection.select(group);
        document.select(selection, "Select");
        let mut evaluator = Evaluator::new();
        let program = Arc::clone(&evaluator.programs(&document)[0]);
        let mut marks = SelectionMarks::default();
        let made = marks
            .of(&document, core::slice::from_ref(&program))
            .to_vec();
        assert_eq!(made.len(), 2);
        // The child: at its place, a line to its parent, no bounds.
        assert!((made[0].origin - Point::new(80.0, 60.0)).length() < 1e-9);
        assert!((made[0].parent.unwrap() - Point::new(50.0, 40.0)).length() < 1e-9);
        assert!(made[0].bounds.is_none() && !made[0].active);
        // The group, active, bounds around its member's square.
        assert!(made[1].active);
        let bounds = made[1].bounds.expect("a group's bounds");
        assert!(
            bounds.min.x <= 145.0 + 1e-9 && bounds.max.x >= 155.0 - 1e-9,
            "{bounds:?}"
        );
        // Made again only when the document changes.
        let revision = document.revision();
        marks.of(&document, core::slice::from_ref(&program));
        assert_eq!(marks.made_for, Some(revision));
    }

    #[test]
    fn objects_the_page_does_not_draw_have_no_contour() {
        let (program, a, _) = program();
        let mut selection = Selection::default();
        selection.select(NodeId(u64::MAX));
        selection.select(a);
        let mut overlay = SelectionOverlay::default();
        assert_eq!(
            strokes(&shown(&mut overlay, &program, &selection, 1, style())).len(),
            1
        );
        // A page that draws none of the selected objects is shown as it is.
        let mut elsewhere = Selection::default();
        elsewhere.select(NodeId(u64::MAX));
        let shown = shown(&mut overlay, &program, &elsewhere, 2, style());
        assert!(Arc::ptr_eq(&shown, &program));
    }
}
