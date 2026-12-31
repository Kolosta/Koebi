use koebi_doc::ops::Shape;
use koebi_doc::{Selection, transforms};
use koebi_geom::Vector;

use super::*;
use crate::operations::{APPLICATION, run};

#[test]
fn what_objects_are_painted_with_becomes_the_selection_in_one_step_the_others_said() {
    let (mut document, page) = ops::new_document().unwrap();
    let [a, b, bare] = [20.0, 60.0, 90.0].map(|x| {
        let shape = Shape::Rectangle(Vector::new(10.0, 10.0));
        let square = ops::add_shape(&mut document, page.stack, shape).unwrap();
        ops::set_location(&mut document, square, Vector::new(x, 20.0)).unwrap();
        square
    });
    for object in [a, b] {
        ops::add_stroke(&mut document, object).unwrap();
    }
    document.reset_history();
    let mut session = Session::new(document);
    for operation in OPERATIONS {
        assert!(!operation.poll(&session), "{}", operation.action().id);
    }
    // The first selected is active: so is what is made of it.
    let mut selection = Selection::default();
    selection.extend([a, b, bare]);
    selection.set_active(Some(a));
    session.select(APPLICATION, selection).unwrap();
    for operation in OPERATIONS {
        assert!(operation.poll(&session), "{}", operation.action().id);
    }
    let steps = session.document().undo_labels().count();
    let said = "1 object was left as it was: it has no stroke with an outline. A stroke measured \
        in the view's pixels has none.";
    assert_eq!(
        run(OUTLINE_TO_OBJECT.id, &mut session),
        Some(Outcome::Done(Some(said.to_owned())))
    );
    assert_eq!(session.document().undo_labels().count(), steps + 1);
    let last = session.document().undo_labels().last();
    assert_eq!(last, Some("Outline to Object"));
    let made = session.selection().objects().to_vec();
    assert_eq!(made.len(), 2);
    assert!([a, b, bare].iter().all(|object| !made.contains(object)));
    let place = |object| {
        let world = transforms::world(session.document().graph(), object);
        world * koebi_geom::Point::ORIGIN
    };
    assert_eq!(place(session.selection().active().unwrap()), place(a));
    // None of those has a stroke: nothing changes, and it is said.
    let steps = session.document().undo_labels().count();
    let said = "2 objects were left as they were: they have no stroke with an outline. A stroke \
        measured in the view's pixels has none.";
    assert_eq!(
        run(OUTLINE_TO_OBJECT.id, &mut session),
        Some(Outcome::Refused(said.to_owned()))
    );
    assert_eq!(session.document().undo_labels().count(), steps);
    assert_eq!(session.selection().objects(), made);
    // Their fills, though.
    assert_eq!(
        run(FILL_TO_OBJECT.id, &mut session),
        Some(Outcome::Done(None))
    );
}
