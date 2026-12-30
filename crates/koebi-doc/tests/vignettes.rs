//! Vignettes ([`Previewer::vignette`]): what one paint paints on a swatch of its own, as the
//! Properties editor's rails show it; normal over nothing, its opacity kept; shown muted; kept
//! while the paint gives the same value.
//!
//! [`Previewer::vignette`]: koebi_doc::eval::Previewer::vignette

use koebi_core::LinearRgba;
use koebi_doc::eval::{Draw, Evaluator, MergeInput, Program, Step};
use koebi_doc::kinds::{fill, instanced_fill, pattern_fill, stroke};
use koebi_doc::ops::{self, Shape};
use koebi_doc::value::{BlendMode, SocketValue, StrokeUnits};
use koebi_doc::{Document, Edit, NodeId, SocketRef, Value};
use koebi_geom::Vector;

fn set(doc: &mut Document, node: NodeId, index: usize, value: Value) {
    doc.apply(Edit::SetInput { node, index, value })
        .expect("a value of its type");
}

/// A square of 20 on a page, with the fill it comes with: the document, the square, its fill,
/// and the page's stack.
fn square() -> (Document, NodeId, NodeId, NodeId) {
    let (mut doc, page) = ops::new_document().expect("a new document");
    let square = ops::add_shape(
        &mut doc,
        page.stack,
        Shape::Rectangle(Vector::new(20.0, 20.0)),
    )
    .expect("a square");
    let fill = ops::paints(&doc, square)
        .next()
        .expect("a shape comes with a fill");
    (doc, square, fill, page.stack)
}

fn vignette(evaluator: &mut Evaluator, doc: &Document, paint: NodeId) -> Option<Program> {
    evaluator
        .previewer(doc)
        .vignette(paint)
        .map(|program| (*program).clone())
}

fn draws(program: &Program) -> Vec<&Draw> {
    program
        .steps()
        .iter()
        .filter_map(|step| match step {
            Step::Draw(draw) => Some(draw),
            _ => None,
        })
        .collect()
}

/// The inputs of the merge a vignette's paint is composited by.
fn merged(program: &Program) -> &[MergeInput] {
    program
        .steps()
        .iter()
        .find_map(|step| match step {
            Step::Merge(inputs) => Some(inputs.as_slice()),
            _ => None,
        })
        .expect("a vignette merges its paint")
}

#[test]
fn a_fill_s_vignette_is_its_color_on_a_square_of_its_own() {
    let (mut doc, _, paint, _) = square();
    let red = LinearRgba::new(0.8, 0.1, 0.1, 1.0);
    set(&mut doc, paint, fill::COLOR.index(), Value::Color(red));
    set(&mut doc, paint, fill::OPACITY.index(), Value::Float(0.5));
    let mut evaluator = Evaluator::new();
    let program = vignette(&mut evaluator, &doc, paint).expect("a fill's vignette");
    assert_eq!(program.page(), paint);
    assert_eq!(program.size(), Vector::new(24.0, 24.0));
    assert_eq!(program.background(), LinearRgba::new(0.0, 0.0, 0.0, 0.0));
    let draws = draws(&program);
    assert_eq!(draws.len(), 1);
    assert_eq!(draws[0].color, red);
    assert_eq!(draws[0].opacity, 0.5);
    assert_eq!(draws[0].object, Some(paint));
}

#[test]
fn a_blend_mode_composites_normally_over_nothing_and_the_opacity_stays() {
    let (mut doc, square, paint, _) = square();
    set(
        &mut doc,
        paint,
        fill::BLEND.index(),
        BlendMode::Multiply.into_value(),
    );
    let instanced = ops::add_instanced_fill(&mut doc, square).expect("an instanced fill");
    set(
        &mut doc,
        instanced,
        instanced_fill::BLEND.index(),
        BlendMode::Screen.into_value(),
    );
    set(
        &mut doc,
        instanced,
        instanced_fill::OPACITY.index(),
        Value::Float(0.25),
    );
    let mut evaluator = Evaluator::new();
    // Fully opaque, normal: the fill's draw alone.
    let program = vignette(&mut evaluator, &doc, paint).expect("a vignette");
    assert!(
        program
            .steps()
            .iter()
            .all(|step| matches!(step, Step::Draw(_)))
    );
    // Less: merged at its opacity, normally.
    let program = vignette(&mut evaluator, &doc, instanced).expect("a vignette");
    let inputs = merged(&program);
    assert_eq!(inputs.len(), 1);
    assert_eq!(inputs[0].blend, BlendMode::Normal);
    assert_eq!(inputs[0].opacity, 0.25);
}

#[test]
fn an_instanced_fill_s_vignette_shows_one_or_four_cells_of_its_grid() {
    let (mut doc, square, _, _) = square();
    let paint = ops::add_instanced_fill(&mut doc, square).expect("an instanced fill");
    let mut evaluator = Evaluator::new();
    // Circles of radius 2 on a lattice of 24 at first: small, the cell around one.
    let program = vignette(&mut evaluator, &doc, paint).expect("a vignette");
    assert_eq!(program.size(), Vector::new(24.0, 24.0));
    assert_eq!(program.position(), Vector::new(-12.0, -12.0));
    // As wide as their spacing: four cells.
    let spacing = Value::Vector(Vector::new(3.0, 4.0));
    set(&mut doc, paint, instanced_fill::SPACING.index(), spacing);
    let program = vignette(&mut evaluator, &doc, paint).expect("a vignette");
    assert_eq!(program.size(), Vector::new(8.0, 8.0));
    assert_eq!(program.position(), Vector::new(-2.0, -2.0));
}

#[test]
fn a_pattern_s_vignette_shows_one_or_four_cells_and_nothing_without_a_motif() {
    let (mut doc, square, _, stack) = square();
    let motif =
        ops::add_shape(&mut doc, stack, Shape::Rectangle(Vector::new(2.0, 2.0))).expect("a motif");
    let paint = ops::add_pattern_fill(&mut doc, square, motif).expect("a pattern fill");
    // A motif 2 wide, 8 apart: the cell around one.
    let spacing = Value::Vector(Vector::new(8.0, 4.0));
    set(&mut doc, paint, pattern_fill::SPACING.index(), spacing);
    let mut evaluator = Evaluator::new();
    let program = vignette(&mut evaluator, &doc, paint).expect("a pattern's vignette");
    assert_eq!(program.size(), Vector::new(8.0, 8.0));
    // Scaled up to 4 wide: four cells.
    set(
        &mut doc,
        paint,
        pattern_fill::SCALE.index(),
        Value::Float(2.0),
    );
    let program = vignette(&mut evaluator, &doc, paint).expect("a pattern's vignette");
    assert_eq!(program.size(), Vector::new(16.0, 16.0));
    assert!(
        program
            .steps()
            .iter()
            .any(|step| matches!(step, Step::Pattern { .. }))
    );
    // Masked, the motif shows whole still in the pattern: so in its swatch.
    let small = Shape::Rectangle(Vector::new(1.0, 1.0));
    let mask = ops::add_shape(&mut doc, stack, small).expect("a square");
    ops::use_as_mask(&mut doc, &[mask], motif).expect("masked");
    let program = vignette(&mut evaluator, &doc, paint).expect("a pattern's vignette");
    assert_eq!(program.size(), Vector::new(16.0, 16.0));
    let link = doc
        .graph()
        .links_into(SocketRef::new(paint, pattern_fill::MOTIF.index()))[0];
    doc.apply(Edit::Unlink(link)).expect("a link");
    assert!(vignette(&mut evaluator, &doc, paint).is_none());
}

#[test]
fn a_stroke_s_vignette_runs_a_few_of_its_widths_whatever_its_units() {
    let (mut doc, square, _, _) = square();
    let paint = ops::add_stroke(&mut doc, square).expect("a stroke");
    set(&mut doc, paint, stroke::WIDTH.index(), Value::Float(10.0));
    let mut evaluator = Evaluator::new();
    let program = vignette(&mut evaluator, &doc, paint).expect("a vignette");
    // An S curve across a square of six widths, outlined: its bounds take the stroke's.
    let size = program.size();
    assert!(size.x >= 60.0 && size.x <= 70.0, "{size:?}");
    assert!(size.y >= 60.0 && size.y <= 70.0, "{size:?}");
    // As thick in its cell however wide: half as wide, half as long.
    set(&mut doc, paint, stroke::WIDTH.index(), Value::Float(5.0));
    let thinner = vignette(&mut evaluator, &doc, paint).expect("a vignette");
    assert!((thinner.size().x * 2.0 - size.x).abs() < 1e-9);
    set(&mut doc, paint, stroke::WIDTH.index(), Value::Float(10.0));
    let outlined = draws(&program);
    assert_eq!(outlined.len(), 1);
    assert!(outlined[0].line.is_some(), "a stroke's draw keeps its line");
    // In pixels, outlined at once, as wide in the swatch as in document units.
    set(
        &mut doc,
        paint,
        stroke::UNITS.index(),
        StrokeUnits::Viewport.into_value(),
    );
    let in_pixels = vignette(&mut evaluator, &doc, paint).expect("a vignette");
    assert!(
        in_pixels
            .steps()
            .iter()
            .all(|step| !matches!(step, Step::ViewStroke(_)))
    );
    assert_eq!(in_pixels.size(), size);
    assert_eq!(draws(&in_pixels)[0].outline, outlined[0].outline);
}

#[test]
fn a_muted_paint_s_vignette_shows_what_it_would_paint() {
    let (mut doc, square, paint, _) = square();
    let mut evaluator = Evaluator::new();
    let shown = vignette(&mut evaluator, &doc, paint).expect("a vignette");
    ops::set_muted(&mut doc, paint, true).expect("a fill mutes");
    let muted = vignette(&mut evaluator, &doc, paint).expect("a muted paint's vignette");
    assert_eq!(muted.steps(), shown.steps());
    // While the square draws it no more.
    let preview = evaluator.preview(&doc, square);
    assert!(preview.is_none_or(|program| draws(&program).is_empty()));
}

#[test]
fn what_is_no_paint_has_no_vignette() {
    let (doc, square, _, _) = square();
    let mut evaluator = Evaluator::new();
    assert!(evaluator.preview(&doc, square).is_some());
    assert!(vignette(&mut evaluator, &doc, square).is_none());
    assert!(vignette(&mut evaluator, &doc, NodeId(u64::MAX)).is_none());
}

#[test]
fn a_vignette_is_kept_while_its_paint_gives_the_same_value() {
    let (mut doc, square, paint, stack) = square();
    let other = ops::add_shape(&mut doc, stack, Shape::Rectangle(Vector::new(4.0, 4.0)))
        .expect("another square");
    let mut evaluator = Evaluator::new();
    let revision = |evaluator: &mut Evaluator, doc: &Document| {
        evaluator
            .previewer(doc)
            .vignette(paint)
            .expect("a vignette")
            .revision()
    };
    let first = revision(&mut evaluator, &doc);
    assert_eq!(revision(&mut evaluator, &doc), first);
    // Another object moved: the paint gives the same value.
    ops::set_location(&mut doc, other, Vector::new(50.0, 0.0)).expect("a location");
    assert_eq!(revision(&mut evaluator, &doc), first);
    // Muted then unmuted, or moved among the square's paints: the same drawing.
    ops::set_muted(&mut doc, paint, true).expect("a fill mutes");
    ops::set_muted(&mut doc, paint, false).expect("a fill unmutes");
    let top = ops::add_fill(&mut doc, square).expect("a fill");
    ops::order_paints(&mut doc, square, &[top, paint]).expect("an order");
    assert_eq!(revision(&mut evaluator, &doc), first);
    // Recolored: a new one.
    let blue = Value::Color(LinearRgba::new(0.1, 0.1, 0.8, 1.0));
    set(&mut doc, paint, fill::COLOR.index(), blue);
    assert_ne!(revision(&mut evaluator, &doc), first);
}

#[test]
fn a_vignette_follows_its_pattern_s_motif_and_a_muted_paint_s_inputs() {
    let (mut doc, square, paint, stack) = square();
    let motif =
        ops::add_shape(&mut doc, stack, Shape::Rectangle(Vector::new(2.0, 2.0))).expect("a motif");
    let pattern = ops::add_pattern_fill(&mut doc, square, motif).expect("a pattern fill");
    let mut evaluator = Evaluator::new();
    let first = vignette(&mut evaluator, &doc, pattern).expect("a vignette");
    // The motif recolored, through the link into the pattern: its vignette with it.
    let blue = LinearRgba::new(0.1, 0.1, 0.8, 1.0);
    let motif_fill = ops::paints(&doc, motif).next().expect("a fill");
    set(
        &mut doc,
        motif_fill,
        fill::COLOR.index(),
        Value::Color(blue),
    );
    let recolored = vignette(&mut evaluator, &doc, pattern).expect("a vignette");
    assert_ne!(recolored.revision(), first.revision());
    assert!(draws(&recolored).iter().any(|draw| draw.color == blue));
    // A muted fill edited: its vignette shows the new color.
    ops::set_muted(&mut doc, paint, true).expect("a fill mutes");
    let muted = vignette(&mut evaluator, &doc, paint).expect("a vignette");
    let green = LinearRgba::new(0.1, 0.8, 0.1, 1.0);
    set(&mut doc, paint, fill::COLOR.index(), Value::Color(green));
    let edited = vignette(&mut evaluator, &doc, paint).expect("a vignette");
    assert_ne!(edited.revision(), muted.revision());
    assert_eq!(draws(&edited)[0].color, green);
}
