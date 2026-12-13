use koebi_doc::marks::{MarkPhase, MarkSide, StrokeMark};
use koebi_doc::ops::Shape;
use koebi_doc::session::{DefaultStroke, MarkRef, NewMark, Owner};
use koebi_doc::{Document, NodeId, Session};
use koebi_geom::Vector;

use super::*;
use crate::operations::{APPLICATION, find, run};

/// A session over two stroked squares, the first with three dash ticks and the second with one,
/// the first and last ticks of the first and the second's selected; their strokes.
fn session() -> (Session, [NodeId; 2]) {
    let (mut document, page) = ops::new_document().unwrap();
    let stroke = Some(DefaultStroke {
        color: koebi_core::LinearRgba::new(0.0, 0.0, 0.0, 1.0),
        width: 2.0,
    });
    let mut strokes = [NodeId(0); 2];
    for (at, ticks) in strokes.iter_mut().zip([3, 1]) {
        let square = ops::add_shape(
            &mut document,
            page.stack,
            Shape::Rectangle(Vector::new(20.0, 20.0)),
        )
        .unwrap();
        ops::set_stroke(&mut document, square, stroke).unwrap();
        *at = ops::mark_strokes(&document, square).last().unwrap();
        for tick in 0..ticks {
            ops::add_mark(&mut document, *at, NewMark::tick(0, f64::from(tick) * 0.25)).unwrap();
        }
    }
    let [a, b] = strokes;
    let mut selection = document.selection().clone();
    for (stroke, index) in [(a, 0), (a, 2), (b, 0)] {
        selection.select_mark(MarkRef { stroke, index });
    }
    document.select(selection, "Select");
    document.reset_history();
    (Session::new(document), strokes)
}

fn marks(document: &Document, stroke: NodeId) -> Vec<StrokeMark> {
    ops::stroke_settings(document, stroke)
        .unwrap()
        .marks
        .clone()
}

#[test]
fn the_selected_marks_change_side_and_phase_across_strokes_one_step_each() {
    let (mut session, [a, b]) = session();
    // Outside Line Mark mode, none runs.
    assert_eq!(run(CYCLE_SIDE.id, &mut session), None);
    session.set_mode(Mode::LineMark).unwrap();
    assert_eq!(run(CYCLE_SIDE.id, &mut session), Some(Outcome::Done(None)));
    let sides = |session: &Session, stroke| {
        marks(session.document(), stroke)
            .iter()
            .map(|mark| mark.side)
            .collect::<Vec<_>>()
    };
    assert_eq!(
        sides(&session, a),
        [MarkSide::Left, MarkSide::Center, MarkSide::Left]
    );
    assert_eq!(sides(&session, b), [MarkSide::Left]);
    assert_eq!(run(CYCLE_SIDE.id, &mut session), Some(Outcome::Done(None)));
    assert_eq!(sides(&session, b), [MarkSide::Right]);
    // Ticks center dashes: the next phase centers gaps, then nothing.
    assert_eq!(run(CYCLE_PHASE.id, &mut session), Some(Outcome::Done(None)));
    let phases = marks(session.document(), a)
        .iter()
        .map(|mark| mark.phase)
        .collect::<Vec<_>>();
    assert_eq!(phases, [MarkPhase::Gap, MarkPhase::Dash, MarkPhase::Gap]);
    // Each was one step.
    assert_eq!(session.undo(), Ok(true));
    assert_eq!(marks(session.document(), a)[0].phase, MarkPhase::Dash);
    assert_eq!(session.undo(), Ok(true));
    assert_eq!(sides(&session, b), [MarkSide::Left]);
    // A gesture in progress holds them.
    session.begin(Owner(5), "Gesture").unwrap();
    assert!(!find(CYCLE_PHASE.id).unwrap().poll(&session));
    assert!(session.cancel(Owner(5)));
}

#[test]
fn deleting_the_selected_marks_keeps_the_others_and_their_selection_one_step() {
    let (mut session, [a, b]) = session();
    session.set_mode(Mode::LineMark).unwrap();
    let before = marks(session.document(), a);
    assert_eq!(run(DELETE.id, &mut session), Some(Outcome::Done(None)));
    assert_eq!(marks(session.document(), a), [before[1].clone()]);
    assert_eq!(marks(session.document(), b), []);
    assert_eq!(session.selection().marks(), []);
    // Nothing selected, it does not run.
    assert_eq!(run(DELETE.id, &mut session), None);
    // Undone, the marks and their selection come back.
    assert_eq!(session.undo(), Ok(true));
    assert_eq!(marks(session.document(), a), before);
    assert_eq!(session.selection().marks().len(), 3);
    // A selection holding a mark deleted elsewhere since: it is passed over.
    let mut selection = session.selection().clone();
    selection.select_mark(MarkRef {
        stroke: a,
        index: 9,
    });
    session.select(APPLICATION, selection).unwrap();
    assert_eq!(run(DELETE.id, &mut session), Some(Outcome::Done(None)));
    assert_eq!(marks(session.document(), a).len(), 1);
}
