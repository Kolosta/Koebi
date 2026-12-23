//! Tests of a single row sliding along the pointer, carrying its rows folded, the rows making
//! room where it lands, the delegate naming another place or landing, rows that do not drag,
//! and the pill carrying several rows.

use super::super::layout::Preview;
use super::*;

/// The tops of the rows that show, but the one sliding.
fn shown_tops(harness: &Harness) -> Vec<(u64, f32)> {
    harness
        .list
        .rows
        .iter()
        .filter(|row| !row.lifted || row.clip > row.top)
        .map(|row| (row.id, row.top))
        .collect()
}

/// Whether the last frame drew a rectangle filled with `color`.
fn filled(harness: &Harness, color: Color) -> bool {
    let wanted = color.premultiplied();
    harness
        .scene
        .rect_fills()
        .any(|fill| fill.iter().zip(wanted).all(|(a, b)| (a - b).abs() < 1e-6))
}

#[test]
fn a_single_row_slides_its_place_closing_and_the_rows_open_where_it_lands() {
    let mut harness = Harness::new(ListOptions::TREE);
    // Camera, pressed and dragged over Cube: a gap opens before Notes.
    let over_cube = Vec2::new(150.0, 110.0);
    harness.drag_to(Harness::row(1), over_cube);
    assert!(harness.list.is_dragging());
    assert_eq!(harness.list.dragged(), [2]);
    // The sliding row is drawn on the drag's background, and the frames go on until the rows
    // have made room.
    assert!(filled(&harness, harness.styles.list.drag_background));
    assert!(harness.state.redraw_at().is_some());
    // Its place closes: Notes comes under the pointer, and the room moves below it.
    harness.settle();
    harness.settle();
    // Cube lies at 80 and Notes under the pointer, into which Camera goes, with room below it.
    assert_eq!(
        shown_tops(&harness),
        [
            (1, 0.0),
            (3, 20.0),
            (4, 40.0),
            (5, 60.0),
            (6, 80.0),
            (7, 100.0)
        ]
    );
    assert_eq!(harness.list.height, 7.0 * ROW);
    assert_eq!(harness.list.drag_depth, Some(1));
    // The room made, a drag held still draws no more frames (#360).
    harness.frame();
    assert_eq!(harness.state.redraw_at(), None);
    harness.input.primary_button(false, over_cube);
    assert_eq!(harness.frame().dropped, Some(DropPlace::Into(7)));
    // The drag over, nothing makes room any more.
    assert_eq!(harness.list.lift, None);
    assert_eq!(harness.list.gaps, []);
}

#[test]
fn a_sliding_row_carries_its_rows_folded_as_the_delegate_counts_them() {
    let mut harness = Harness::new(ListOptions::TREE);
    harness.state.set_fonts(Fonts::with_embedded());
    // Lights, carrying Sun and Fill, over Notes.
    harness.drag_to(Harness::row(2), Vec2::new(150.0, 130.0));
    harness.settle();
    assert_eq!(harness.list.dragged(), [3]);
    let counted = (harness.scene.icon_count(), harness.scene.glyph_count());
    harness.rules.summary.add(koebi_icons::shapes::RECTANGLE, 2);
    harness.frame();
    // "2" in both: after a shape's icon instead of alone.
    assert_eq!(harness.scene.icon_count(), counted.0 + 1);
    assert_eq!(harness.scene.glyph_count(), counted.1);
}

#[test]
fn the_delegate_names_the_place_a_row_stands_for_and_highlights_it() {
    let mut harness = Harness::new(ListOptions::TREE);
    // Sun and Fill stand for Lights.
    harness.rules.members = vec![(4, 3), (5, 3)];
    harness.drag_to(Harness::row(6), Harness::row(3));
    let drag = harness.list.drag.expect("a drag");
    // Lights' row is highlighted, a step above a hovered row.
    assert_eq!(
        drag.target,
        Some((DropPlace::Into(3), Some(Preview::Into { top: 40.0 })))
    );
    assert!(filled(&harness, harness.styles.list.drop_target));
}

#[test]
fn a_row_staying_where_it_was_keeps_its_place_and_lands_where_the_delegate_says() {
    let mut harness = Harness::new(ListOptions::TREE);
    // Dropped anywhere, Notes shows again before Sun, and stays where it is as well.
    harness.rules.landing = Some(Landing {
        at: Some(DropPlace::Before(4)),
        leaves: false,
    });
    harness.drag_to(Harness::row(6), Harness::row(1));
    harness.settle();
    assert_eq!(
        shown_tops(&harness),
        [
            (1, 0.0),
            (2, 20.0),
            (3, 40.0),
            (4, 80.0),
            (5, 100.0),
            (6, 120.0),
            (7, 140.0)
        ]
    );
    assert_eq!(harness.list.drag_depth, Some(2));
}

#[test]
fn a_row_with_nowhere_to_go_goes_back_to_its_place() {
    let mut harness = Harness::new(ListOptions::TREE);
    // Every row stands for Camera, which is dragged: no place takes it.
    harness.rules.members = (1..=7).map(|id| (id, 2)).collect();
    harness.drag_to(Harness::row(1), Harness::row(4));
    assert_eq!(harness.list.drag.and_then(|drag| drag.target), None);
    assert_eq!(harness.state.cursor(), CursorShape::NotAllowed);
    harness.settle();
    // Its place stays open: every row lies where it was.
    assert_eq!(
        tops(&harness.list),
        [0.0, 20.0, 40.0, 60.0, 80.0, 100.0, 120.0]
    );
    // Back in its place, it draws no more frames (#360).
    harness.frame();
    assert_eq!(harness.state.redraw_at(), None);
    harness.input.primary_button(false, Harness::row(4));
    assert_eq!(harness.frame().dropped, None);
}

#[test]
fn the_place_a_row_leaves_never_moves_what_the_pointer_points_at() {
    let mut harness = Harness::new(ListOptions::TREE);
    // Lights and Sun, below Camera, take nothing: Camera nudged over its own place has nowhere
    // to go, whether its place shows or not (#360).
    harness.rules.refused = vec![3, 4];
    harness.drag_to(Harness::row(1), Harness::row(1) + Vec2::new(0.0, 6.0));
    assert_eq!(harness.list.drag.and_then(|drag| drag.target), None);
    harness.settle();
    harness.settle();
    assert_eq!(harness.list.drag.and_then(|drag| drag.target), None);
    assert_eq!(
        tops(&harness.list),
        [0.0, 20.0, 40.0, 60.0, 80.0, 100.0, 120.0]
    );
    harness.frame();
    assert_eq!(harness.state.redraw_at(), None);
}

#[test]
fn rows_the_delegate_holds_do_not_drag() {
    let mut harness = Harness::new(ListOptions::TREE);
    harness.rules.fixed = vec![2];
    harness.drag_to(Harness::row(1), Harness::row(5));
    assert!(!harness.list.is_dragging());
    assert_eq!(harness.list.drag, None);
}

#[test]
fn a_summary_counts_up_to_ten_kinds_in_the_order_they_came() {
    let mut summary = RowSummary::default();
    assert!(summary.is_empty());
    let kinds = [
        koebi_icons::objects::FOLDER,
        koebi_icons::shapes::RECTANGLE,
        koebi_icons::shapes::ELLIPSE,
        koebi_icons::objects::DOCUMENT,
        koebi_icons::curves::BEZIER,
        koebi_icons::curves::FREE,
        koebi_icons::curves::POLY_LINE,
        koebi_icons::curves::NURBS_PATH,
        koebi_icons::curves::NURBS_CIRCLE,
        koebi_icons::curves::BEZIER_CIRCLE,
        koebi_icons::curves::FOLLOW,
    ];
    for kind in [0, 1, 0, 2, 3, 4, 5, 6, 7, 8, 9, 10] {
        summary.add(kinds[kind], 1);
    }
    summary.add(kinds[1], 0);
    summary.add_selected(kinds[2], 2);
    let parts: Vec<_> = summary
        .parts()
        .map(|part| (part.icon, part.count, part.selected))
        .collect();
    assert_eq!(parts.len(), 10);
    assert_eq!(
        parts[..4],
        [
            (kinds[0], 2, false),
            (kinds[1], 1, false),
            (kinds[2], 3, true),
            (kinds[3], 1, false)
        ]
    );
    assert_eq!(parts[9], (kinds[9], 1, false));
}

#[test]
fn several_rows_travel_as_a_pill_counting_them_by_their_icons() {
    let mut harness = Harness::new(ListOptions::TREE);
    harness.state.set_fonts(Fonts::with_embedded());
    let folder = koebi_icons::objects::FOLDER;
    let shape = koebi_icons::shapes::RECTANGLE;
    for (index, icon) in [(1, folder), (5, shape), (6, shape)] {
        harness.items[index] = harness.items[index].with_icon(icon);
    }
    harness.click(Harness::row(1));
    harness.input.set_modifiers(primary());
    harness.click(Harness::row(5));
    harness.click(Harness::row(6));
    harness.input.set_modifiers(Modifiers::NONE);
    harness.frame();
    let at_rest = (harness.scene.icon_count(), harness.scene.glyph_count());
    harness.drag_to(Harness::row(5), Harness::row(3));
    assert_eq!(harness.list.dragged(), [2, 6, 7]);
    // No row slides: the pill shows a folder and a shape, with "1" and "2".
    assert_eq!(harness.list.lift, None);
    let style = harness.styles.list;
    let pill = style
        .drag_background
        .with_alpha(style.drag_background.a * style.drag_opacity);
    assert!(filled(&harness, pill));
    assert_eq!(harness.scene.icon_count(), at_rest.0 + 2);
    assert_eq!(harness.scene.glyph_count(), at_rest.1 + 2);
}
