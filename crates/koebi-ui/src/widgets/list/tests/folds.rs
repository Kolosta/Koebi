//! Tests of folds that open and close: rows sliding in and out, folds inside folds, and the
//! curve of their token.

use super::*;

#[test]
fn opening_folds_slide_their_rows_in() {
    let mut state = ListState::new();
    let items = items();
    state.set_folded(3, true);
    lay_out(&mut state, &items, true, Duration::ZERO);
    state.fold_animated(3, false);
    // The animation starts with the first layout after the change.
    let start = Duration::from_secs(1);
    assert!(lay_out(&mut state, &items, true, start));
    assert_eq!(ids(&state), [1, 2, 3, 6, 7]);
    assert!(lay_out(
        &mut state,
        &items,
        true,
        start + style().expand / 2
    ));
    assert_eq!(ids(&state), [1, 2, 3, 4, 5, 6, 7]);
    // Half the time, as far as the expand curve says: the children show down to that line,
    // cut there.
    let openness = style().expand_curve.ease(0.5);
    assert!(openness > 0.5, "the default curve eases out");
    let line = 60.0 + 2.0 * ROW * openness;
    let sun = row_of(&state, 4);
    assert_eq!(sun.top, 60.0);
    assert!((sun.clip - line).abs() < 0.01, "{sun:?}");
    assert!((row_of(&state, 6).top - line).abs() < 0.01);
    assert!(!sun.leaving);
    assert!((row_of(&state, 3).openness - openness).abs() < 0.01);
    // Done: back to the plain layout, and no more frames needed.
    assert!(!lay_out(&mut state, &items, true, start + style().expand));
    assert_eq!(tops(&state), [0.0, 20.0, 40.0, 60.0, 80.0, 100.0, 120.0]);
    assert!(state.rows.iter().all(|row| row.clip == f32::INFINITY));
}

#[test]
fn closing_folds_keep_their_rows_until_they_are_gone() {
    let mut state = ListState::new();
    let items = items();
    lay_out(&mut state, &items, true, Duration::ZERO);
    state.fold_animated(3, true);
    let start = Duration::from_secs(1);
    lay_out(&mut state, &items, true, start);
    // From the start, the closing rows no longer count as visible.
    let visible: Vec<u64> = state.visible().map(|row| row.id).collect();
    assert_eq!(visible, [1, 2, 3, 6, 7]);
    assert_eq!(row_of(&state, 3).hidden, 2);
    lay_out(&mut state, &items, true, start + style().collapse / 2);
    let line = 60.0 + 2.0 * ROW * (1.0 - style().collapse_curve.ease(0.5));
    let fill = row_of(&state, 5);
    assert!(fill.leaving);
    assert!((fill.clip - line).abs() < 0.01);
    assert!((row_of(&state, 6).top - line).abs() < 0.01);
    lay_out(&mut state, &items, true, start + style().collapse);
    assert_eq!(ids(&state), [1, 2, 3, 6, 7]);
}

#[test]
fn folds_inside_animating_folds_are_cut_by_both() {
    let mut state = ListState::new();
    let items = items();
    state.set_folded(3, true);
    lay_out(&mut state, &items, true, Duration::ZERO);
    // Lights opens while its parent closes.
    state.fold_animated(3, false);
    state.fold_animated(1, true);
    let start = Duration::from_secs(1);
    lay_out(&mut state, &items, true, start);
    lay_out(&mut state, &items, true, start + Duration::from_millis(50));
    let openness = |id: u64| {
        state
            .folds
            .iter()
            .find(|fold| fold.id == id)
            .unwrap()
            .current
    };
    let (scene, lights) = (openness(1), openness(3));
    assert!(scene > 0.0 && scene < 1.0 && lights > 0.0 && lights < 1.0);
    // Lights' rows end where Lights' fold has come to, inside Scene's fold, which ends
    // after its rows (Cube included) at the share it has come to.
    let lights_bottom = 60.0 + 2.0 * ROW * lights;
    let scene_bottom = 20.0 + (lights_bottom + ROW - 20.0) * scene;
    let sun = row_of(&state, 4);
    assert!((sun.clip - lights_bottom.min(scene_bottom)).abs() < 0.01);
    assert!(sun.leaving);
    assert!((row_of(&state, 7).top - scene_bottom).abs() < 0.01);
}

#[test]
fn folds_open_along_the_curve_of_their_token() {
    let mut design =
        koebi_design::DesignSystem::new(&koebi_tokens::KOEBI).expect("Koebi's schema is valid");
    design
        .set_value(
            koebi_design::Scope::Global,
            component::LIST_ROW_EXPAND_CURVE,
            Curve::LINEAR,
        )
        .expect("a valid curve");
    let style = ListStyle::resolve(&design);
    let mut state = ListState::new();
    let items = items();
    state.set_folded(3, true);
    state.lay_out(&items, true, ROW, Duration::ZERO, &style);
    state.fold_animated(3, false);
    let start = Duration::from_secs(1);
    state.lay_out(&items, true, ROW, start, &style);
    state.lay_out(&items, true, ROW, start + style.expand / 4, &style);
    // Linear: a quarter of the time, a quarter of the way.
    assert!((row_of(&state, 3).openness - 0.25).abs() < 1e-3);
}

/// What saves the folds compares their revision alone: it moves with every change of them and
/// only then.
#[test]
fn the_fold_revision_moves_with_the_folds_alone() {
    let mut state = ListState::new();
    let items = items();
    let start = state.fold_revision();
    state.set_folded(3, false);
    assert_eq!(state.fold_revision(), start, "nothing changed");
    state.set_folded(3, true);
    let folded = state.fold_revision();
    assert_ne!(folded, start);
    assert_eq!(state.folded().collect::<Vec<_>>(), [3]);
    state.set_folded(3, true);
    assert_eq!(state.fold_revision(), folded, "already folded");
    // Selecting and keeping every row leave it.
    state.retain(|_| true);
    assert_eq!(state.fold_revision(), folded);
    // An animated fold and a folded row forgotten move it.
    state.fold_subtree(&items, 0, true);
    let animated = state.fold_revision();
    assert_ne!(animated, folded);
    state.retain(|id| id != 1);
    assert_ne!(state.fold_revision(), animated);
    assert!(!state.is_folded(1));
}
