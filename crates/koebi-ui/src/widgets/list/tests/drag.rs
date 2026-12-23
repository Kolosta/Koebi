//! Tests of dragging rows: where the pointer drops them, what the delegate allows, the drop,
//! Escape, a dragged selection and scrolling against an edge.

use super::*;

/// Where rows dragged in `state` would go for the pointer at `at` in the content, as a copy of
/// `rules` decides.
fn target(state: &ListState, options: &ListOptions, rules: &Rules, at: Vec2) -> Option<DropPlace> {
    let metrics = Metrics {
        row_height: ROW,
        indent: 16.0,
        start: 0.0,
        preview: 16.0,
    };
    state
        .drop_target(&items(), options, &mut rules.clone(), at, metrics)
        .map(|(place, _)| place)
}

/// A tree laid out with every row shown, dragging `dragged`.
fn dragging(dragged: u64) -> ListState {
    let mut state = ListState::new();
    lay_out(&mut state, &items(), true, Duration::ZERO);
    state.collect_dragged(&items(), true, dragged, false);
    state
}

#[test]
fn the_pointer_picks_before_into_or_after_a_row() {
    let (state, rules) = (dragging(7), Rules::default());
    let tree = ListOptions::TREE;
    // Camera spans 20 to 40: its top quarter, middle half and bottom quarter.
    let at = |y: f32| target(&state, &tree, &rules, Vec2::new(100.0, y));
    assert_eq!(at(22.0), Some(DropPlace::Before(2)));
    assert_eq!(at(30.0), Some(DropPlace::Into(2)));
    assert_eq!(at(37.0), Some(DropPlace::After(2)));
    // Above the first row, and below the last.
    assert_eq!(at(-5.0), Some(DropPlace::Before(1)));
    let state = dragging(2);
    let at = |y: f32| target(&state, &tree, &rules, Vec2::new(100.0, y));
    assert_eq!(at(500.0), Some(DropPlace::After(7)));
}

#[test]
fn over_a_preview_rows_go_onto_it_when_the_delegate_takes_them() {
    let items: Vec<ListItem<'static>> = items()
        .into_iter()
        .map(|item| match item.id {
            2 => item.with_preview(koebi_icons::interface::CHEVRON_RIGHT),
            _ => item,
        })
        .collect();
    let mut state = ListState::new();
    lay_out(&mut state, &items, true, Duration::ZERO);
    state.collect_dragged(&items, true, 7, false);
    let metrics = Metrics {
        row_height: ROW,
        indent: 16.0,
        start: 0.0,
        preview: 16.0,
    };
    let at = |rules: &Rules, x: f32, y: f32| {
        state
            .drop_target(
                &items,
                &ListOptions::TREE,
                &mut rules.clone(),
                Vec2::new(x, y),
                metrics,
            )
            .map(|(place, _)| place)
    };
    let mut rules = Rules {
        onto: vec![2, 3],
        ..Rules::default()
    };
    // Camera, one level deep, spans 20 to 40: its preview 32 to 48 after its arrow's slot, in
    // the middle half of the row.
    assert_eq!(at(&rules, 40.0, 26.0), Some(DropPlace::OnPreview(2)));
    assert_eq!(at(&rules, 33.0, 34.0), Some(DropPlace::OnPreview(2)));
    // Its edges stay between rows; beside it, the row's own places.
    assert_eq!(at(&rules, 40.0, 22.0), Some(DropPlace::Before(2)));
    assert_eq!(at(&rules, 40.0, 38.0), Some(DropPlace::After(2)));
    assert_eq!(at(&rules, 60.0, 30.0), Some(DropPlace::Into(2)));
    // Lights shows no preview: nothing to go onto.
    assert_eq!(at(&rules, 40.0, 50.0), Some(DropPlace::Into(3)));
    // A delegate that refuses the preview leaves the row's places.
    rules.onto.clear();
    assert_eq!(at(&rules, 40.0, 30.0), Some(DropPlace::Into(2)));
}

#[test]
fn a_drop_onto_a_preview_fills_its_well_and_reports_it() {
    let mut harness = Harness::new(ListOptions::TREE);
    harness.items[1] = harness.items[1].with_preview(koebi_icons::interface::CHEVRON_RIGHT);
    harness.rules.onto = vec![2];
    let style = harness.styles.list;
    let drop_target = style.drop_target.premultiplied();
    let filled = |harness: &Harness| {
        harness
            .scene
            .rect_fills()
            .filter(|fill| {
                fill.iter()
                    .zip(drop_target)
                    .all(|(a, b)| (a - b).abs() < 1e-6)
            })
            .count()
    };
    // Notes dragged over Camera's preview, past its arrow's slot.
    let onto = Vec2::new(style.padding + 2.0 * style.indent + 2.0, 30.0);
    harness.drag_to(Harness::row(6), onto);
    harness.frame();
    assert_eq!(filled(&harness), 1, "the well's fill");
    harness.input.primary_button(false, onto);
    let response = harness.frame();
    assert_eq!(response.dropped, Some(DropPlace::OnPreview(2)));
    // Once dropped, nothing stands out.
    harness.frame();
    assert_eq!(filled(&harness), 0);
}

#[test]
fn below_an_unfolded_parent_rows_go_first_inside() {
    let (mut state, rules) = (dragging(7), Rules::default());
    let tree = ListOptions::TREE;
    let below_lights = Vec2::new(100.0, 57.0);
    assert_eq!(
        target(&state, &tree, &rules, below_lights),
        Some(DropPlace::Before(4))
    );
    state.set_folded(3, true);
    lay_out(&mut state, &items(), true, Duration::ZERO);
    assert_eq!(
        target(&state, &tree, &rules, below_lights),
        Some(DropPlace::After(3))
    );
}

#[test]
fn below_the_last_child_the_indentation_picks_the_level() {
    let (state, rules) = (dragging(7), Rules::default());
    let tree = ListOptions::TREE;
    // Below Fill (depth 2, the last child of Lights) and above Cube (depth 1).
    let below_fill = |x: f32| target(&state, &tree, &rules, Vec2::new(x, 97.0));
    assert_eq!(below_fill(40.0), Some(DropPlace::After(5)));
    assert_eq!(below_fill(20.0), Some(DropPlace::After(3)));
    assert_eq!(below_fill(5.0), Some(DropPlace::After(3)));
    // Below Cube, the last child of Scene, above the top-level Notes.
    let below_cube = |x: f32| target(&state, &tree, &rules, Vec2::new(x, 117.0));
    assert_eq!(below_cube(20.0), Some(DropPlace::After(6)));
    assert_eq!(below_cube(5.0), Some(DropPlace::After(1)));
}

#[test]
fn rows_never_go_inside_themselves() {
    let rules = Rules::default();
    // Lights and Notes, selected, travel as a pill: their rows stay where they lie.
    let mut state = ListState::new();
    lay_out(&mut state, &items(), true, Duration::ZERO);
    state.set_selected(3, true);
    state.set_selected(7, true);
    state.collect_dragged(&items(), true, 3, true);
    assert_eq!(state.dragged(), [3, 7]);
    let tree = ListOptions::TREE;
    let at = |x: f32, y: f32| target(&state, &tree, &rules, Vec2::new(x, y));
    // Lights itself, its child Sun, and below its last child: nowhere.
    assert_eq!(at(100.0, 50.0), None);
    assert_eq!(at(100.0, 70.0), None);
    assert_eq!(at(5.0, 97.0), None);
    // Elsewhere, anywhere.
    assert_eq!(at(100.0, 30.0), Some(DropPlace::Into(2)));
    assert_eq!(at(100.0, 102.0), Some(DropPlace::Before(6)));
    // Lights alone slides: its place counts as gone at once, Cube resting where it lay.
    let state = dragging(3);
    let at = |x: f32, y: f32| target(&state, &tree, &rules, Vec2::new(x, y));
    assert_eq!(at(100.0, 50.0), Some(DropPlace::Into(6)));
}

#[test]
fn the_delegate_decides_where_rows_may_go() {
    let state = dragging(7);
    let rules = Rules {
        containers: vec![1],
        ..Rules::default()
    };
    let tree = ListOptions::TREE;
    let at = |y: f32| target(&state, &tree, &rules, Vec2::new(100.0, y));
    // Camera takes no children: its halves are before and after it.
    assert_eq!(at(26.0), Some(DropPlace::Before(2)));
    assert_eq!(at(30.0), Some(DropPlace::After(2)));
    assert_eq!(at(10.0), Some(DropPlace::Into(1)));
    // A flat list never drops into rows.
    let flat = ListOptions {
        drag: true,
        ..ListOptions::LIST
    };
    assert_eq!(
        target(&state, &flat, &Rules::default(), Vec2::new(100.0, 30.0)),
        Some(DropPlace::After(2))
    );
}

#[test]
fn dragging_a_row_drops_it_where_the_preview_shows() {
    let mut harness = Harness::new(ListOptions::TREE);
    // Lights rests where Camera's place closes: the pointer points at it there at once.
    let into_lights = Vec2::new(170.0, 30.0);
    harness.drag_to(Harness::row(1), into_lights);
    assert!(harness.list.is_dragging());
    assert_eq!(harness.state.cursor(), CursorShape::Move);
    // Dragging an unselected row moves it alone and leaves the selection as it is.
    assert_eq!(harness.selected(), Vec::<u64>::new());
    // The drag holds the pointer as an operation.
    let mut chain = Vec::new();
    harness.state.chain_at(None, &mut chain);
    assert_eq!(chain, [crate::OPERATION]);
    harness.input.primary_button(false, into_lights);
    let response = harness.frame();
    assert_eq!(response.dropped, Some(DropPlace::Into(3)));
    assert_eq!(harness.list.dragged(), [2]);
    // A drop is no click: the selection stays.
    assert!(!response.selection_changed);
    assert!(!harness.list.is_dragging());
    assert_eq!(harness.list.drag, None);
}

#[test]
fn escape_cancels_a_drag_and_the_release_moves_nothing() {
    let mut harness = Harness::new(ListOptions::TREE);
    let into_lights = Vec2::new(150.0, 50.0);
    harness.drag_to(Harness::row(1), into_lights);
    harness.input.trigger(&crate::OPERATION_CANCEL);
    harness.frame();
    assert!(!harness.list.is_dragging());
    harness.input.primary_button(false, into_lights);
    let response = harness.frame();
    assert_eq!(response.dropped, None);
    // The release ended a drag: it is no click.
    assert_eq!(harness.selected(), Vec::<u64>::new());
}

#[test]
fn dragging_a_selection_carries_its_topmost_rows() {
    let mut harness = Harness::new(ListOptions::TREE);
    harness.click(Harness::row(1));
    harness.input.set_modifiers(primary());
    harness.click(Harness::row(2));
    harness.click(Harness::row(3));
    harness.input.set_modifiers(Modifiers::NONE);
    assert_eq!(harness.selected(), [2, 3, 4]);
    let into_notes = Vec2::new(150.0, 130.0);
    harness.drag_to(Harness::row(2), into_notes);
    // Sun moves with Lights: it is not dragged on its own.
    assert_eq!(harness.list.dragged(), [2, 3]);
    harness.input.primary_button(false, into_notes);
    assert_eq!(harness.frame().dropped, Some(DropPlace::Into(7)));
    assert_eq!(harness.selected(), [2, 3, 4]);
}

#[test]
fn dragging_against_the_bottom_edge_scrolls() {
    let mut harness = Harness::with_height(ListOptions::TREE, 100.0);
    let edge = Vec2::new(150.0, 99.0);
    harness.drag_to(Harness::row(1), edge);
    assert_eq!(harness.list.scroll().offset().y, 0.0);
    harness.input.set_time(Duration::from_millis(100));
    harness.frame();
    // 0.95 of the speed at the edge, for a tenth of a second.
    let expected = 0.95 * AUTO_SCROLL_ROWS_PER_SECOND * ROW * 0.1;
    assert!((harness.list.scroll().offset().y - expected).abs() < 0.01);
    assert!(harness.state.redraw_at().is_some());
    harness.input.set_time(Duration::from_secs(2));
    harness.frame();
    // As far as the rows go: the dragged row's place closed, and the room it lands in opens.
    let end = harness.list.height - 100.0;
    assert!(end > 0.0);
    assert_eq!(harness.list.scroll().offset().y, end);
}
