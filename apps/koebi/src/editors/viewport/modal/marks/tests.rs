use super::*;

/// An object turned and sized, with one object at the start of its gap and two at its end.
fn object() -> MarkObject {
    let end = MarkObject {
        size: 50.0,
        width: 20.0,
        rotation: 0.25,
        ..MarkObject::default()
    };
    MarkObject {
        size: 200.0,
        width: 80.0,
        rotation: 0.5,
        gap_objects: [vec![end.clone()], vec![end.clone(), end]],
        ..MarkObject::default()
    }
}

#[test]
fn turns_add_to_what_the_objects_were_the_mirrored_ones_the_other_way() {
    let was = object();
    let mut turned = was.clone();
    // The object itself and its first end show mirrored; the two at the gap's end do not.
    let mirrored = [true, true, false, false];
    transformed(&mut turned, &was, Change::Rotate(1.0), &mut mirrored.iter());
    transformed(
        &mut turned,
        &was,
        Change::Rotate(0.25),
        &mut mirrored.iter(),
    );
    // From what it was, not from the last frame's.
    assert!((turned.rotation - 0.25).abs() < 1e-12);
    let ends: Vec<f64> = turned
        .gap_objects
        .iter()
        .flatten()
        .map(|end| end.rotation)
        .collect();
    assert_eq!(ends, [0.0, 0.5, 0.5]);
    assert_eq!((turned.size, turned.width), (was.size, was.width));
    // Without flags, nothing shows mirrored.
    transformed(&mut turned, &was, Change::Rotate(0.25), &mut [].iter());
    assert!((turned.rotation - 0.75).abs() < 1e-12);
}

#[test]
fn scales_multiply_the_length_by_x_and_the_width_by_y() {
    let was = object();
    let mut scaled = was.clone();
    let mirrored = [true, false, true, false];
    transformed(
        &mut scaled,
        &was,
        Change::Scale(Vector::new(2.0, 0.5)),
        &mut mirrored.iter(),
    );
    assert_eq!((scaled.size, scaled.width), (400.0, 40.0));
    let ends: Vec<(f64, f64)> = scaled
        .gap_objects
        .iter()
        .flatten()
        .map(|end| (end.size, end.width))
        .collect();
    assert_eq!(ends, [(100.0, 10.0); 3]);
    assert_eq!(scaled.rotation, was.rotation);
    // A move is not theirs: nothing changes.
    let mut moved = was.clone();
    transformed(
        &mut moved,
        &was,
        Change::Move(Vector::new(5.0, 5.0)),
        &mut mirrored.iter(),
    );
    assert_eq!(moved, was);
}
