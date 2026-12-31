//! The tabs, and the Paint tab's rails: Fills, Strokes and Paint Order, each change one undo
//! step.

use koebi_ui::{DropPlace, ListItem};

use koebi_doc::kinds;

use super::super::Tab;
use super::*;
use crate::editors::paint::rail::{self as paint, ids as paint_ids};

/// The id of the top bar's button of `tab`.
pub(super) fn tab(tab: Tab) -> WidgetId {
    ID.with(ids::TABS).with(tab.index() as u64)
}

/// The id of the part `part` of the rail of panel `panel`.
pub(super) fn rail(panel: u64, part: u64) -> WidgetId {
    ID.with(panel).with(part)
}

/// The id of the eye at the end of `paint`'s row in the rail of panel `panel`.
fn eye(panel: u64, paint: NodeId) -> WidgetId {
    rail(panel, paint_ids::LIST)
        .with(paint_ids::EYES)
        .with(paint.0)
}

/// The square of [`document`] with a stroke over its fill and a second fill on top, in an
/// editor showing the Paint tab whole once the chosen paints' panels fold: the editor, the
/// square and its paints, bottom first.
fn painted() -> (Harness, NodeId, [NodeId; 3]) {
    let (mut document, [square, _]) = document(0);
    let fill = ops::paints(&document, square)
        .next()
        .expect("a shape comes with a fill");
    let stroke = ops::add_stroke(&mut document, square).unwrap();
    let top = ops::add_fill(&mut document, square).unwrap();
    let mut harness = Harness::with_bar(document, 480.0);
    harness.show_tab(Tab::Paint);
    (harness, square, [fill, stroke, top])
}

#[test]
fn the_rails_show_each_paint_s_vignette_on_rows_taller_than_a_list_s() {
    let (mut harness, _, [fill, stroke, top]) = painted();
    // Asked for by the rows in sight, once each: Fills' and Paint Order's at one size.
    let mut asked: Vec<_> = harness.previews.asked().collect();
    asked.sort_unstable();
    let mut paints = vec![fill, stroke, top];
    paints.sort_unstable();
    assert_eq!(asked, paints);
    let height: f32 = harness
        .design
        .get(koebi_tokens::component::PROPERTIES_PAINT_ROW_HEIGHT_DEFAULT);
    assert!(height > harness.styles.list.row_height);
    assert_eq!(harness.rect_of(eye(ids::FILLS, fill)).height(), height);
    assert_eq!(harness.rect_of(eye(ids::STROKES, stroke)).height(), height);
    // Their kinds' icons until the GPU drew them, then their vignettes.
    assert_eq!(harness.scene.image_count(), 0);
    harness
        .previews
        .pretend_drawn(koebi_render::ImageId::from_raw(1));
    harness.frame();
    assert!(
        harness.scene.image_count() >= 3,
        "the rows show their vignettes"
    );
}

impl Harness {
    /// Clicks the tab `tab`; its panels show whole the frame after their first, which measures
    /// them.
    pub(super) fn show_tab(&mut self, tab: Tab) {
        self.click(self::tab(tab));
        self.frame();
    }

    /// The paints `panel`'s rail lists, top first, by their eyes' places.
    fn listed(&self, panel: u64, object: NodeId) -> Vec<NodeId> {
        let mut rows: Vec<(f32, NodeId)> = ops::paints(self.document(), object)
            .filter_map(|paint| {
                let at = self.state.widget_rect(eye(panel, paint))?;
                Some((at.min.y, paint))
            })
            .collect();
        rows.sort_by(|a, b| a.0.total_cmp(&b.0));
        // A paint feeding the object twice has one row.
        rows.dedup_by_key(|(_, paint)| *paint);
        rows.into_iter().map(|(_, paint)| paint).collect()
    }

    /// Where a press on `paint`'s row in `panel`'s rail lands: on its label, before its eye.
    pub(super) fn row_of(&self, panel: u64, paint: NodeId) -> Vec2 {
        let eye = self.rect_of(eye(panel, paint));
        Vec2::new(eye.min.x - 60.0, eye.center().y)
    }

    /// Drags from `from` to `to`, a second after the last.
    fn drag(&mut self, from: Vec2, to: Vec2) {
        self.input
            .set_time(self.input.time() + Duration::from_secs(1));
        self.input.pointer_moved(from);
        self.frame();
        self.input.primary_button(true, from);
        self.frame();
        self.input.pointer_moved(to);
        self.frame();
        self.frame();
        self.input.primary_button(false, to);
        self.frame();
        self.frame();
    }

    /// Opens every panel at once; they show whole the frame after the one that measures them.
    pub(super) fn open_every_panel(&mut self) {
        self.open_but(&[]);
    }

    /// Opens Paint Order, and the rails above it, folding the chosen paints' panels: the whole
    /// tab shows in the editor.
    fn open_order(&mut self) {
        self.open_but(&[Panel::Fill, Panel::Stroke]);
    }

    /// Opens every panel but `folded` at once.
    pub(super) fn open_but(&mut self, folded: &[Panel]) {
        self.view.restore(super::super::Saved {
            open: Panel::ALL.map(|panel| !folded.contains(&panel)),
            ..self.view.saved()
        });
        self.frame();
        self.frame();
    }

    /// `object`'s paints, bottom first.
    pub(super) fn paints(&self, object: NodeId) -> Vec<NodeId> {
        ops::paints(self.document(), object).collect()
    }

    /// Whether `paint` is muted.
    fn is_muted(&self, paint: NodeId) -> bool {
        (self.document().graph().node(paint)).is_some_and(koebi_doc::Node::is_muted)
    }
}

#[test]
fn the_paint_tab_shows_for_a_path_object_and_stays_chosen_through_another() {
    let (document, [square, group]) = document(0);
    let mut harness = Harness::with_bar(document, 360.0);
    assert_eq!(harness.view.saved().tab, Tab::Object);
    assert!(harness.state.widget_rect(field(0)).is_some());
    // Choosing a tab is no step.
    let steps = harness.steps();
    harness.show_tab(Tab::Paint);
    assert_eq!(harness.steps(), steps);
    assert_eq!(harness.view.saved().tab, Tab::Paint);
    assert!(harness.state.widget_rect(field(0)).is_none());
    assert!(
        (harness.state)
            .widget_rect(rail(ids::FILLS, paint_ids::ADD))
            .is_some()
    );
    // A group has no paints: its Object tab shows, the choice staying.
    harness.activate(group);
    assert!(harness.state.widget_rect(field(0)).is_some());
    assert!(
        (harness.state)
            .widget_rect(rail(ids::FILLS, paint_ids::ADD))
            .is_none()
    );
    harness.show_tab(Tab::Paint);
    assert!(harness.state.widget_rect(field(0)).is_some());
    assert_eq!(harness.view.saved().tab, Tab::Paint);
    harness.activate(square);
    assert!(harness.state.widget_rect(field(0)).is_none());
    harness.show_tab(Tab::Object);
    assert_eq!(harness.view.saved().tab, Tab::Object);
    assert!(harness.state.widget_rect(field(0)).is_some());
}

#[test]
fn each_rail_lists_its_paints_top_first() {
    let (harness, square, [fill, stroke, top]) = painted();
    assert_eq!(harness.listed(ids::FILLS, square), [top, fill]);
    assert_eq!(harness.listed(ids::STROKES, square), [stroke]);
    // Paint Order starts folded.
    assert_eq!(harness.listed(ids::ORDER, square), []);
}

#[test]
fn the_buttons_add_and_remove_a_paint_in_one_step_each() {
    let (mut harness, square, [fill, stroke, top]) = painted();
    let steps = harness.steps();
    harness.click(rail(ids::STROKES, paint_ids::ADD));
    let added = *harness.paints(square).last().expect("a paint");
    assert!(
        (harness
            .document()
            .graph()
            .typed::<kinds::stroke::Stroke>(added))
        .is_some()
    );
    assert_eq!(harness.steps(), steps + 1);
    assert_eq!(harness.last_step(), Some("Add Stroke"));
    // The panel grows the frame after it measures its new row.
    harness.frame();
    assert_eq!(harness.listed(ids::STROKES, square), [added, stroke]);
    // The paint added is chosen: Remove removes it.
    harness.click(rail(ids::STROKES, paint_ids::REMOVE));
    assert_eq!(harness.paints(square), [fill, stroke, top]);
    assert_eq!(harness.last_step(), Some("Remove Stroke"));
    // The top fill is chosen as the rail first shows.
    harness.click(rail(ids::FILLS, paint_ids::REMOVE));
    assert_eq!(harness.paints(square), [fill, stroke]);
    assert_eq!(harness.last_step(), Some("Remove Fill"));
    harness.click(rail(ids::FILLS, paint_ids::ADD));
    assert_eq!(harness.paints(square).len(), 3);
    assert_eq!(harness.last_step(), Some("Add Fill"));
    assert_eq!(harness.steps(), steps + 4);
}

#[test]
fn a_click_on_a_row_chooses_the_paint_removed() {
    let (mut harness, square, [fill, stroke, top]) = painted();
    let at = harness.row_of(ids::FILLS, fill);
    harness.input.pointer_moved(at);
    harness.frame();
    harness.input.primary_button(true, at);
    harness.frame();
    harness.input.primary_button(false, at);
    harness.frame();
    harness.click(rail(ids::FILLS, paint_ids::REMOVE));
    assert_eq!(harness.paints(square), [stroke, top]);
    // Without fills, the rail says so and nothing is to remove.
    harness.click(rail(ids::FILLS, paint_ids::REMOVE));
    assert_eq!(harness.paints(square), [stroke]);
    let steps = harness.steps();
    harness.click(rail(ids::FILLS, paint_ids::REMOVE));
    assert_eq!(harness.steps(), steps);
}

#[test]
fn the_eye_mutes_a_paint_and_shows_it_again_in_one_step_each() {
    let (mut harness, _, [fill, _, _]) = painted();
    let steps = harness.steps();
    harness.click(eye(ids::FILLS, fill));
    assert!(harness.is_muted(fill));
    assert_eq!(harness.last_step(), Some("Hide Paint"));
    harness.click(eye(ids::FILLS, fill));
    assert!(!harness.is_muted(fill));
    assert_eq!(harness.last_step(), Some("Show Paint"));
    assert_eq!(harness.steps(), steps + 2);
}

#[test]
fn a_muted_paint_s_row_is_struck_and_dimmed() {
    let (mut document, [square, _]) = document(0);
    let fill = ops::paints(&document, square).next().unwrap();
    ops::set_muted(&mut document, fill, true).unwrap();
    let item = paint::row(&document, fill).expect("a paint's row");
    assert!(item.struck && item.dimmed);
    ops::set_muted(&mut document, fill, false).unwrap();
    let item = paint::row(&document, fill).expect("a paint's row");
    assert!(!item.struck && !item.dimmed);
}

#[test]
fn a_drag_in_a_rail_moves_a_paint_among_its_kind_the_others_keeping_their_places() {
    let (mut harness, square, [fill, stroke, top]) = painted();
    let steps = harness.steps();
    // The bottom fill dragged above the top one: the fills swap, the stroke stays between.
    let from = harness.row_of(ids::FILLS, fill);
    let over = harness.rect_of(eye(ids::FILLS, top));
    harness.drag(from, Vec2::new(from.x, over.min.y + 2.0));
    assert_eq!(harness.paints(square), [top, stroke, fill]);
    assert_eq!(harness.steps(), steps + 1);
    assert_eq!(harness.last_step(), Some("Move Paint"));
    assert_eq!(harness.listed(ids::FILLS, square), [fill, top]);
}

#[test]
fn a_drag_among_the_strokes_leaves_the_fills_in_their_places() {
    let (mut harness, square, [fill, stroke, top]) = painted();
    harness.click(rail(ids::STROKES, paint_ids::ADD));
    harness.frame();
    let second = *harness.paints(square).last().expect("a paint");
    // The first stroke dragged above the second one: the strokes swap their places.
    let from = harness.row_of(ids::STROKES, stroke);
    let over = harness.rect_of(eye(ids::STROKES, second));
    harness.drag(from, Vec2::new(from.x, over.min.y + 2.0));
    assert_eq!(harness.paints(square), [fill, second, top, stroke]);
}

#[test]
fn paint_order_moves_a_stroke_under_a_fill() {
    let (mut harness, square, [fill, stroke, top]) = painted();
    harness.open_order();
    assert_eq!(harness.listed(ids::ORDER, square), [top, stroke, fill]);
    // No buttons beside it: the rails of fills and strokes add and remove.
    for part in [paint_ids::ADD, paint_ids::REMOVE] {
        assert!(harness.state.widget_rect(rail(ids::ORDER, part)).is_none());
    }
    let from = harness.row_of(ids::ORDER, stroke);
    let under = harness.rect_of(eye(ids::ORDER, fill));
    harness.drag(from, Vec2::new(from.x, under.max.y - 2.0));
    assert_eq!(harness.paints(square), [stroke, fill, top]);
    assert_eq!(harness.last_step(), Some("Move Paint"));
}

#[test]
fn a_rail_s_order_keeps_the_others_in_their_places() {
    let (harness, square, [fill, stroke, top]) = painted();
    let items = [ListItem::new(top.0, "top"), ListItem::new(fill.0, "fill")];
    let moved =
        |key: NodeId, place| paint::moved_to(harness.document(), square, &items, (key.0, place));
    assert_eq!(moved(fill, DropPlace::Before(top.0)), [top, stroke, fill]);
    assert_eq!(moved(top, DropPlace::After(fill.0)), [top, stroke, fill]);
    assert_eq!(moved(fill, DropPlace::After(top.0)), [fill, stroke, top]);
    // A place naming no row of the rail leaves the order as it is.
    assert_eq!(
        moved(fill, DropPlace::Before(stroke.0)),
        [fill, stroke, top]
    );
}

#[test]
fn a_paint_feeding_the_object_twice_moves_from_its_top_place_only() {
    // Regression test: the rail lists it once, but its places among the paints took a row
    // each, giving another set of paints, or another order for the same rows.
    let (mut harness, square, [fill, stroke, top]) = painted();
    let fill_kind = kinds::fill::PAINT.index();
    harness
        .session
        .run("Link", |document| {
            let paints = SocketRef::new(square, kinds::path_object::PAINTS.index());
            document.link(SocketRef::new(fill, fill_kind), paints)
        })
        .unwrap();
    // Bottom first: fill, stroke, top, fill; the rail lists the fill at its top place.
    harness.frame();
    harness.frame();
    assert_eq!(harness.paints(square), [fill, stroke, top, fill]);
    assert_eq!(harness.listed(ids::FILLS, square), [fill, top]);
    let items = [ListItem::new(fill.0, "fill"), ListItem::new(top.0, "top")];
    let moved =
        |key: NodeId, place| paint::moved_to(harness.document(), square, &items, (key.0, place));
    // Back where it was: nothing changes.
    assert_eq!(
        moved(fill, DropPlace::Before(top.0)),
        [fill, stroke, top, fill]
    );
    assert_eq!(
        moved(top, DropPlace::Before(fill.0)),
        [fill, stroke, fill, top]
    );
    // Dragged in the rail, as one step.
    let from = harness.row_of(ids::FILLS, top);
    let over = harness.rect_of(eye(ids::FILLS, fill));
    harness.drag(from, Vec2::new(from.x, over.min.y + 2.0));
    assert_eq!(harness.paints(square), [fill, stroke, fill, top]);
    assert_eq!(harness.last_step(), Some("Move Paint"));
}

#[test]
fn what_feeds_the_paints_without_being_a_paint_is_not_listed_and_stays_in_place() {
    let (mut harness, square, [fill, stroke, top]) = painted();
    let color = harness
        .session
        .run("Link", |document| {
            let color = document.add_node(kinds::color::KIND)?;
            let paints = SocketRef::new(square, kinds::path_object::PAINTS.index());
            document.link(SocketRef::new(color, 0), paints)?;
            Ok::<_, koebi_doc::EditError>(color)
        })
        .unwrap();
    harness.open_order();
    assert_eq!(harness.paints(square), [fill, stroke, top, color]);
    assert_eq!(harness.listed(ids::ORDER, square), [top, stroke, fill]);
    assert!(paint::row(harness.document(), color).is_none());
    assert!(harness.state.widget_rect(eye(ids::ORDER, color)).is_none());
    // The stroke dragged above the top fill: the color stays on top of all.
    let from = harness.row_of(ids::ORDER, stroke);
    let over = harness.rect_of(eye(ids::ORDER, top));
    harness.drag(from, Vec2::new(from.x, over.min.y + 2.0));
    assert_eq!(harness.paints(square), [fill, top, stroke, color]);
}

#[test]
fn the_rails_wait_while_a_gesture_runs() {
    let (mut harness, square, [fill, _, top]) = painted();
    let controls = [
        rail(ids::FILLS, paint_ids::ADD),
        rail(ids::FILLS, paint_ids::REMOVE),
        eye(ids::FILLS, fill),
    ];
    let places = controls.map(|control| harness.rect_of(control).center());
    let from = harness.row_of(ids::FILLS, fill);
    let over = harness.rect_of(eye(ids::FILLS, top));
    let held = harness.hold_elsewhere();
    let paints = harness.paints(square);
    for at in places {
        harness.click_at(at);
    }
    harness.drag(from, Vec2::new(from.x, over.min.y + 2.0));
    assert_eq!(harness.paints(square), paints);
    assert!(!harness.is_muted(fill));
    harness.session.cancel(held);
}

#[test]
fn a_steady_frame_of_the_paint_tab_allocates_nothing() {
    let (mut harness, _, _) = painted();
    harness.open_every_panel();
    harness.frame();
    let (count, ()) = koebi_testkit::allocations(|| harness.frame());
    assert_eq!(count, 0, "a steady frame of the Paint tab allocated");
    // Its vignettes shown, as once the GPU drew them.
    harness
        .previews
        .pretend_drawn(koebi_render::ImageId::from_raw(1));
    harness.frame();
    let (count, ()) = koebi_testkit::allocations(|| harness.frame());
    assert_eq!(count, 0, "a steady frame showing vignettes allocated");
}

#[test]
fn the_paint_tab_cuts_no_label_in_any_language() {
    for language in koebi_i18n::languages() {
        koebi_i18n::with_language(language, || {
            let (mut harness, _, _) = painted();
            harness.open_every_panel();
            let cut: Vec<_> = harness.state.truncated_labels().collect();
            assert!(cut.is_empty(), "{}: {cut:?}", language.code());
        });
    }
}

#[test]
fn the_paint_tab_golden() {
    // A fill, a stroke over it and a muted instanced fill on top.
    let (mut document, [square, _]) = document(0);
    ops::add_stroke(&mut document, square).unwrap();
    let dots = ops::add_instanced_fill(&mut document, square).unwrap();
    ops::set_muted(&mut document, dots, true).unwrap();
    let mut harness = Harness::with_bar(document, 240.0);
    harness.show_tab(Tab::Paint);
    harness.input.pointer_moved(Vec2::new(-10.0, -10.0));
    for _ in 0..3 {
        harness.frame();
    }
    assert_golden(&mut harness, "properties_paint");
}

#[test]
fn the_rails_vignettes_golden() {
    // A red fill under a pattern of orange circles, and a wide blue stroke.
    let (mut document, [square, _]) = document(0);
    let set = |document: &mut Document, node, index, value| {
        document
            .apply(koebi_doc::Edit::SetInput { node, index, value })
            .unwrap();
    };
    let color = |r, g, b| koebi_doc::Value::Color(koebi_core::LinearRgba::new(r, g, b, 1.0));
    let fill = ops::paints(&document, square).next().expect("a fill");
    set(
        &mut document,
        fill,
        kinds::fill::COLOR.index(),
        color(0.8, 0.05, 0.05),
    );
    let page = ops::pages(&document).next().expect("a page");
    let stack = ops::page_stack(&document, page).expect("a stack");
    let circle = Shape::Ellipse(Vector::new(12.0, 12.0));
    let motif = ops::add_shape(&mut document, stack, circle).unwrap();
    let motif_fill = ops::paints(&document, motif).next().expect("a fill");
    set(
        &mut document,
        motif_fill,
        kinds::fill::COLOR.index(),
        color(0.9, 0.45, 0.02),
    );
    ops::add_pattern_fill(&mut document, square, motif).unwrap();
    let stroke = ops::add_stroke(&mut document, square).unwrap();
    set(
        &mut document,
        stroke,
        kinds::stroke::COLOR.index(),
        color(0.05, 0.2, 0.9),
    );
    let wide = koebi_doc::Value::Float(3.0);
    set(&mut document, stroke, kinds::stroke::WIDTH.index(), wide);
    let mut selection = Selection::default();
    selection.select(square);
    document.select(selection, "Select");
    // The Paint tab without its bar, the chosen paints' panels and Paint Order folded: both
    // rails whole in the image.
    let mut harness = Harness::sized(document, 240.0);
    let folded = [Panel::Fill, Panel::Stroke, Panel::Order];
    harness.view.restore(super::super::Saved {
        tab: Tab::Paint,
        open: Panel::ALL.map(|panel| !folded.contains(&panel)),
    });
    harness.input.pointer_moved(Vec2::new(-10.0, -10.0));
    for _ in 0..3 {
        harness.frame();
    }
    assert_golden(&mut harness, "properties_vignettes");
}

#[test]
fn a_paint_feeding_the_object_twice_dropped_under_the_last_row_lands_there() {
    // Regression test (#399): its top link alone went to the rank of the row it was dropped
    // under, its lower place among those ranks, which landed its row above that one.
    let (mut harness, square, [fill, stroke, top]) = painted();
    harness.click(rail(ids::FILLS, paint_ids::ADD));
    let third = *harness.paints(square).last().expect("a paint");
    let fill_kind = kinds::fill::PAINT.index();
    harness
        .session
        .run("Link", |document| {
            let paints = SocketRef::new(square, kinds::path_object::PAINTS.index());
            document.link(SocketRef::new(top, fill_kind), paints)
        })
        .unwrap();
    harness.frame();
    harness.frame();
    assert_eq!(harness.listed(ids::FILLS, square), [top, third, fill]);
    let from = harness.row_of(ids::FILLS, top);
    let under = harness.rect_of(eye(ids::FILLS, fill));
    harness.drag(from, Vec2::new(from.x, under.max.y - 2.0));
    assert_eq!(harness.listed(ids::FILLS, square), [third, fill, top]);
    assert_eq!(harness.paints(square), [top, stroke, top, fill, third]);
}

#[test]
fn a_rail_still_chooses_a_row_while_a_gesture_runs() {
    let (mut harness, square, [fill, _, top]) = painted();
    let row = harness.row_of(ids::FILLS, fill);
    let held = harness.hold_elsewhere();
    let chosen = |harness: &Harness| {
        (harness.view.rails).chosen(
            crate::editors::paint::rail::Rail::Fills,
            harness.session.document(),
            square,
        )
    };
    assert_eq!(chosen(&harness), Some(top));
    harness.click_at(row);
    assert_eq!(chosen(&harness), Some(fill));
    harness.session.cancel(held);
}
