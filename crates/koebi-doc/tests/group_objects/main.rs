//! Groups as objects (ADR 0028): what a group clips, beside its own stack; its layer in its own
//! space, shown by instances, Along Paths and patterns; what refers to an instance of one; and
//! what becomes of all that when the group is ungrouped or its origin moves.

use koebi_doc::eval::{Evaluator, Program, Step, StepCoverage, StepId};
use koebi_doc::ops::{self, Shape};
use koebi_doc::{Collections, Document, Graph, NodeId, transforms};
use koebi_geom::{Affine, Point, Rect, Vector};

mod clipping;
#[path = "../common/mod.rs"]
mod common;
mod elsewhere;
mod single;

/// How far linked copies are put.
const SHIFT: Vector = Vector::new(100.0, 0.0);

/// A document of one page: a group of two squares, the lower one 10 wide at the origin and the
/// upper one 4 wide at (3, 0), and above it two squares more.
struct Scene {
    doc: Document,
    stack: NodeId,
    group: NodeId,
    /// Its members, bottom first.
    members: [NodeId; 2],
    /// The two others, bottom first: 6 wide at (4, 0), 8 wide at (-4, 0).
    others: [NodeId; 2],
}

fn scene() -> Scene {
    let (mut doc, page) = ops::new_document().expect("a document");
    let [low, high, first, second] =
        [(0.0, 10.0), (3.0, 4.0), (4.0, 6.0), (-4.0, 8.0)].map(|(x, side)| {
            let shape = Shape::Rectangle(Vector::new(side, side));
            let object = ops::add_shape(&mut doc, page.stack, shape).expect("a square");
            ops::set_location(&mut doc, object, Vector::new(x, 0.0)).expect("placed");
            object
        });
    let group = ops::group(&mut doc, &[low, high]).expect("a group");
    Scene {
        doc,
        stack: page.stack,
        group,
        members: [low, high],
        others: [first, second],
    }
}

/// What a document holds, to compare after undoing.
fn content(doc: &Document) -> (Graph, Collections) {
    let (graph, collections, ..) = doc.content();
    (graph.clone(), collections.clone())
}

/// What the first page draws, as a tree: an object's name for what it draws, `[…]` for a merge,
/// `mask(content | coverage)` for a mask, `outline` for an outline's coverage.
fn shown(doc: &Document, names: &[(NodeId, &str)]) -> String {
    let program = Evaluator::new().programs(doc)[0].clone();
    program
        .root()
        .map_or_else(String::new, |root| tree(&program, root, names))
}

fn tree(program: &Program, id: StepId, names: &[(NodeId, &str)]) -> String {
    let again = |id: StepId| tree(program, id, names);
    match &program.steps()[id.0] {
        Step::Draw(draw) => names
            .iter()
            .find(|(named, _)| Some(*named) == draw.object)
            .map_or("?", |(_, name)| name)
            .to_owned(),
        Step::Merge(inputs) => {
            let inner: Vec<String> = inputs.iter().map(|input| again(input.step)).collect();
            format!("[{}]", inner.join(", "))
        }
        Step::Mask {
            content, coverage, ..
        } => match coverage {
            StepCoverage::Outline { .. } => format!("mask({} | outline)", again(*content)),
            StepCoverage::Layer(layer) => {
                format!("mask({} | {})", again(*content), again(*layer))
            }
        },
        other => format!("{other:?}"),
    }
}

/// The bounds of what each draw of the first page's program covers, bottom first, with the
/// object picking it finds.
fn draws(doc: &Document) -> Vec<(Option<NodeId>, Rect)> {
    let program = Evaluator::new().programs(doc)[0].clone();
    (program.steps().iter())
        .filter_map(|step| match step {
            Step::Draw(draw) => Some((draw.object, draw.outline.bounds())),
            _ => None,
        })
        .collect()
}

/// The bounds of the draws of `object`.
fn drawn_by(doc: &Document, object: NodeId) -> Vec<Rect> {
    (draws(doc).into_iter())
        .filter(|&(of, _)| of == Some(object))
        .map(|(_, bounds)| bounds)
        .collect()
}

/// The square `side` wide centered at `x` on the horizontal axis, moved by `shift`.
fn square(x: f64, side: f64, shift: Vector) -> Rect {
    let half = Vector::new(side / 2.0, side / 2.0);
    let center = Point::new(x, 0.0) + shift;
    Rect::new(center - half, center + half)
}

fn assert_near(found: &[Rect], expected: &[Rect]) {
    let near = |a: Rect, b: Rect| a.min.distance(b.min) < 1e-9 && a.max.distance(b.max) < 1e-9;
    assert!(
        found.len() == expected.len() && found.iter().zip(expected).all(|(&a, &b)| near(a, b)),
        "{found:?} instead of {expected:?}"
    );
}

fn world(doc: &Document, object: NodeId) -> Affine {
    transforms::world(doc.graph(), object)
}

fn linked(doc: &mut Document, object: NodeId) -> NodeId {
    ops::duplicate_linked(doc, &[object], SHIFT).expect("a linked copy")[0].copy
}
