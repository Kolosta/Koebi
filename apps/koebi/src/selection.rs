//! The selection drawn in every viewport (ADR 0032): the contour of each selected object, the
//! active one wider and lighter. A group has none, nor an instance of one: what it draws are
//! its members, its bounds mark it.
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
use koebi_doc::{Document, NodeId, Selection, ops, transforms};
use koebi_geom::{Contours, Point, Rect, StrokeStyle, Vector};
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
    /// none of them as it is. `document` tells the instances of groups.
    pub(crate) fn pages(
        &mut self,
        pages: &[Arc<Program>],
        document: &Document,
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
                let program = overlaid(page, document, selection, style)
                    .map_or_else(|| Arc::clone(page), Arc::new);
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
        .reduce(Rect::union)
}

/// What `pages` draw for `object`, in the world: its own draws (an instance's), those of the
/// objects that lie under it ([`transforms::ancestors`]), and those of the objects it holds
/// ([`transforms::holders`]: a group's members, those whose Parent another node drives among
/// them, which its layer draws too). Each as it shows, and as its geometry: a stroke's line
/// rather than its outline.
fn drawn<'a>(
    document: &'a Document,
    pages: &'a [Arc<Program>],
    object: NodeId,
) -> impl Iterator<Item = (&'a Contours, &'a Contours)> + 'a {
    let graph = document.graph();
    pages
        .iter()
        .flat_map(|page| page.steps())
        .filter_map(move |step| {
            let (drawn, shown, geometry) = match step {
                Step::Draw(draw) => (
                    draw.object?,
                    &*draw.outline,
                    draw.line.as_deref().unwrap_or(&draw.outline),
                ),
                Step::ViewStroke(stroke) => (stroke.object?, &*stroke.geometry, &*stroke.geometry),
                _ => return None,
            };
            let held = drawn == object
                || transforms::ancestors(graph, drawn).any(|up| up == object)
                || transforms::holders(graph, drawn).any(|up| up == object);
            held.then_some((shown, geometry))
        })
}

/// The world bounds of what `pages` draw for `object` ([`drawn`]), as it shows.
fn drawn_bounds(document: &Document, pages: &[Arc<Program>], object: NodeId) -> Option<Rect> {
    drawn(document, pages, object)
        .map(|(shown, _)| shown.bounds())
        .reduce(Rect::union)
}

/// `object`'s dimensions: the size of the geometry `pages` draw for it
/// ([`drawn`], without its strokes' widths) along its own axes, at its scale in the world.
/// `None` when it draws nothing, or when a scale of zero leaves it no axes.
pub(crate) fn dimensions(
    document: &Document,
    pages: &[Arc<Program>],
    object: NodeId,
) -> Option<Vector> {
    let world = transforms::world(document.graph(), object);
    // Into the object's own axes, before any scale: the tight bounds of its curves there.
    let to_own = world.inverse()?;
    let bounds = drawn(document, pages, object)
        .flat_map(|(_, geometry)| geometry.contours())
        .flat_map(koebi_geom::Contour::segments)
        .map(|segment| segment.transformed(to_own).bounds())
        .reduce(Rect::union)?;
    // The scale of its axes in the world.
    let scale = |axis: Vector| world.apply_vector(axis).length();
    Some(Vector::new(
        bounds.width() * scale(Vector::new(1.0, 0.0)),
        bounds.height() * scale(Vector::new(0.0, 1.0)),
    ))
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
fn overlaid(
    program: &Program,
    document: &Document,
    selection: &Selection,
    style: SelectionStyle,
) -> Option<Program> {
    let shows_group = |object: NodeId| {
        ops::source_of(document, object).is_some_and(|source| {
            let source = document.graph().node(source);
            source.is_some_and(|source| source.kind().id() == group_object::KIND.id)
        })
    };
    let contour = |object: NodeId| {
        (!shows_group(object))
            .then(|| contour(program, object))
            .flatten()
    };
    if !(selection.objects().iter()).any(|&object| contour(object).is_some()) {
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
        let Some(geometry) = contour(object) else {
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
    use koebi_doc::ops::Shape;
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
        let (pages, document) = (core::slice::from_ref(program), Document::new());
        let pages = overlay.pages(pages, &document, selection, revision, style);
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

    /// Review of #378: a member whose Parent another node drives lies under no object, yet its
    /// group's layer draws it: the group's bounds hold it.
    #[test]
    fn a_group_s_bounds_hold_a_member_another_node_places() {
        use koebi_doc::kinds::{path_object, transform};
        use koebi_doc::{SocketRef, Value};
        let (mut document, page) = ops::new_document().unwrap();
        let square = Shape::Rectangle(Vector::new(10.0, 10.0));
        let kept = ops::add_shape(&mut document, page.stack, square.clone()).unwrap();
        let placed = ops::add_shape(&mut document, page.stack, square).unwrap();
        let group = ops::group(&mut document, &[kept, placed]).unwrap();
        let value = document.add_node(transform::KIND).unwrap();
        let far = Value::Vector(Vector::new(500.0, 0.0));
        ops::set_property(&mut document, value, transform::LOCATION.index(), far).unwrap();
        document
            .link(
                SocketRef::new(value, transform::TRANSFORM.index()),
                SocketRef::new(placed, path_object::PARENT.index()),
            )
            .unwrap();
        assert_eq!(transforms::ancestors(document.graph(), placed).count(), 0);
        let mut evaluator = Evaluator::new();
        let pages = evaluator.programs(&document).to_vec();
        let bounds = drawn_bounds(&document, &pages, group).expect("drawn");
        assert_eq!(Some(bounds), evaluator.bounds(&document, group));
        assert!(bounds.max.x >= 495.0, "{bounds:?}");
    }

    #[test]
    fn dimensions_are_the_size_along_the_objects_axes_times_its_scale() {
        let (mut document, page) = ops::new_document().unwrap();
        let square = Shape::Rectangle(Vector::new(40.0, 30.0));
        let object = ops::add_shape(&mut document, page.stack, square.clone()).unwrap();
        let mut evaluator = Evaluator::new();
        let size = |document: &Document, evaluator: &mut Evaluator, object| {
            let pages = evaluator.programs(document).to_vec();
            dimensions(document, &pages, object).expect("dimensions")
        };
        let near = |got: Vector, want: Vector| (got - want).length() < 1e-6;
        let got = size(&document, &mut evaluator, object);
        assert!(near(got, Vector::new(40.0, 30.0)), "{got:?}");
        // Turned and stretched: along its own axes, not the page's.
        let turned = koebi_geom::Transform {
            location: Vector::new(100.0, 80.0),
            rotation: 30_f64.to_radians(),
            scale: Vector::new(2.0, -1.0),
        };
        ops::set_transform(&mut document, object, turned).unwrap();
        let got = size(&document, &mut evaluator, object);
        assert!(near(got, Vector::new(80.0, 30.0)), "{got:?}");
        // A group measures what its members draw, along its own axes.
        let other = ops::add_shape(&mut document, page.stack, square).unwrap();
        ops::set_location(&mut document, other, Vector::new(200.0, 80.0)).unwrap();
        let reset = koebi_geom::Transform {
            location: Vector::new(100.0, 80.0),
            ..koebi_geom::Transform::IDENTITY
        };
        ops::set_transform(&mut document, object, reset).unwrap();
        let group = ops::group(&mut document, &[object, other]).unwrap();
        let got = size(&document, &mut evaluator, group);
        assert!(near(got, Vector::new(140.0, 30.0)), "{got:?}");
    }

    #[test]
    fn dimensions_leave_strokes_widths_out_and_take_the_world_scale() {
        let (mut document, page) = ops::new_document().unwrap();
        let square = Shape::Rectangle(Vector::new(40.0, 30.0));
        let object = ops::add_shape(&mut document, page.stack, square.clone()).unwrap();
        let stroke = koebi_doc::session::DefaultStroke {
            color: LinearRgba::new(0.0, 0.0, 0.0, 1.0),
            width: 4.0,
        };
        ops::set_stroke(&mut document, object, Some(stroke)).unwrap();
        let mut evaluator = Evaluator::new();
        let size = |document: &Document, evaluator: &mut Evaluator, object| {
            let pages = evaluator.programs(document).to_vec();
            dimensions(document, &pages, object).expect("dimensions")
        };
        let near = |got: Vector, want: Vector| (got - want).length() < 1e-6;
        // The stroke's width is not the object's size.
        let got = size(&document, &mut evaluator, object);
        assert!(near(got, Vector::new(40.0, 30.0)), "{got:?}");
        // Under a parent twice as large, it is twice as large in the world.
        let parent = ops::add_shape(&mut document, page.stack, square).unwrap();
        ops::parent(&mut document, object, parent).unwrap();
        let doubled = koebi_geom::Transform {
            scale: Vector::new(2.0, 2.0),
            ..koebi_geom::Transform::IDENTITY
        };
        ops::set_transform(&mut document, parent, doubled).unwrap();
        let got = size(&document, &mut evaluator, object);
        assert!(near(got, Vector::new(80.0, 60.0)), "{got:?}");
    }

    /// Review of #517: the contour of the lowest member alone, for the whole group.
    #[test]
    fn an_instance_of_a_group_shows_its_bounds_and_no_member_s_contour() {
        let (mut document, page) = ops::new_document().unwrap();
        let square = Shape::Rectangle(Vector::new(10.0, 10.0));
        let add = |document: &mut Document, x: f64| {
            let object = ops::add_shape(document, page.stack, square.clone()).unwrap();
            ops::set_location(document, object, Vector::new(x, 0.0)).unwrap();
            object
        };
        let [low, high, alone] = [0.0, 30.0, 60.0].map(|x| add(&mut document, x));
        let group = ops::group(&mut document, &[low, high]).unwrap();
        let far = Vector::new(100.0, 0.0);
        let [of_group, of_path] = [group, alone]
            .map(|object| ops::duplicate_linked(&mut document, &[object], far).unwrap()[0].copy);
        let program = Arc::clone(&Evaluator::new().programs(&document)[0]);
        for (object, contours) in [(of_group, 0), (of_path, 1)] {
            let mut selection = Selection::default();
            selection.select(object);
            document.select(selection.clone(), "Select");
            let mut overlay = SelectionOverlay::default();
            let pages = core::slice::from_ref(&program);
            let shown = Arc::clone(&overlay.pages(pages, &document, &selection, 1, style())[0]);
            assert_eq!(strokes(&shown).len(), contours);
            let marks = SelectionMarks::default().of(&document, pages).to_vec();
            let bounds = marks[0].bounds.expect("an instance's bounds");
            let width = if object == of_group { 40.0 } else { 10.0 };
            assert!((bounds.width() - width).abs() < 1e-9, "{bounds:?}");
        }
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
