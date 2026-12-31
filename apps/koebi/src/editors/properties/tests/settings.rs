//! The panels of the paints chosen in the Paint tab: each kind's fields, shown for the choices
//! they apply to, each change one undo step.

use core::f64::consts::FRAC_PI_2;

use koebi_doc::kinds::{fill, float, instanced_fill, path_object, stroke};
use koebi_doc::{EnumKind, Value};
use koebi_ui::MENU_CLOSE;

use super::super::Tab;
use super::paint::rail;
use super::*;
use crate::editors::paint::rail::ids as paint_ids;

/// The id of the field of input `input` in the chosen paint's panel `panel`.
pub(super) fn setting(panel: u64, input: usize) -> WidgetId {
    ID.with(panel).with(input as u64)
}

/// An editor tall enough to show every panel of the Paint tab, showing it for the square of
/// [`document`] once `paint` has painted it.
pub(super) fn tall(paint: impl FnOnce(&mut Document, NodeId)) -> (Harness, NodeId) {
    let (mut document, [square, _]) = document(0);
    paint(&mut document, square);
    let mut harness = Harness::with_bar(document, 960.0);
    harness.show_tab(Tab::Paint);
    (harness, square)
}

/// The square of [`document`] with a stroke over its fill, in a [`tall`] editor: the editor,
/// the square, the fill and the stroke.
fn stroked() -> (Harness, NodeId, [NodeId; 2]) {
    let (harness, square) = tall(|document, square| {
        ops::add_stroke(document, square).unwrap();
    });
    let paints = harness.paints(square);
    (harness, square, [paints[0], paints[1]])
}

impl Harness {
    /// The value input `input` of `node` holds.
    #[track_caller]
    fn input(&self, node: NodeId, input: usize) -> Value {
        (self.document().graph().node(node))
            .and_then(|node| node.input(input))
            .cloned()
            .expect("an input of the node")
    }

    /// The number input `input` of `node` holds.
    #[track_caller]
    fn number(&self, node: NodeId, input: usize) -> f64 {
        match self.input(node, input) {
            Value::Float(number) => number,
            other => panic!("not a number: {other:?}"),
        }
    }

    /// Whether the field of input `input` shows in panel `panel` (a vector's by its first).
    fn shows(&self, panel: u64, input: usize) -> bool {
        let id = setting(panel, input);
        (self.state.widget_rect(id))
            .or_else(|| self.state.widget_rect(id.with(0)))
            .is_some()
    }

    /// Chooses item `index` of the dropdown of input `input` in panel `panel`; the rows it
    /// shows or hides settle the frame after.
    fn choose_setting(&mut self, panel: u64, input: usize, index: usize) {
        self.choose(setting(panel, input), index);
        self.frame();
    }
}

#[test]
fn the_chosen_fill_s_panel_edits_it_in_one_step_each() {
    let (mut harness, _, [fill, _]) = stroked();
    assert!(harness.shows(ids::FILL, fill::COLOR.index()));
    let steps = harness.steps();
    harness.type_in(setting(ids::FILL, fill::OPACITY.index()), "0.25");
    assert!((harness.number(fill, fill::OPACITY.index()) - 0.25).abs() < 1e-9);
    assert_eq!(harness.last_step(), Some("Opacity"));
    harness.choose_setting(ids::FILL, fill::RULE.index(), 1);
    assert_eq!(
        harness.input(fill, fill::RULE.index()),
        Value::Enum(EnumKind::FillRule, 1)
    );
    assert_eq!(harness.last_step(), Some("Fill Rule"));
    harness.choose_setting(ids::FILL, fill::BLEND.index(), 1);
    let (multiply, _) = crate::editors::blend_modes::BLENDS[1];
    assert_eq!(
        harness.input(fill, fill::BLEND.index()),
        Value::Enum(EnumKind::BlendMode, multiply as u32)
    );
    assert_eq!(harness.last_step(), Some("Blend Mode"));
    assert_eq!(harness.steps(), steps + 3);
}

#[test]
fn the_panel_shows_the_paint_chosen_in_the_rail() {
    let (mut harness, square) = tall(|document, square| {
        ops::add_fill(document, square).unwrap();
    });
    let [fill, top] = [harness.paints(square)[0], harness.paints(square)[1]];
    // The top fill is chosen as the rail first shows.
    harness.type_in(setting(ids::FILL, fill::OPACITY.index()), "0.5");
    assert!((harness.number(top, fill::OPACITY.index()) - 0.5).abs() < 1e-9);
    assert!((harness.number(fill, fill::OPACITY.index()) - 1.0).abs() < 1e-9);
    let at = harness.row_of(ids::FILLS, fill);
    harness.input.pointer_moved(at);
    harness.frame();
    harness.input.primary_button(true, at);
    harness.frame();
    harness.input.primary_button(false, at);
    harness.frame();
    harness.type_in(setting(ids::FILL, fill::OPACITY.index()), "0.75");
    assert!((harness.number(fill, fill::OPACITY.index()) - 0.75).abs() < 1e-9);
    assert!((harness.number(top, fill::OPACITY.index()) - 0.5).abs() < 1e-9);
    // Without fills, no fill's panel shows.
    harness.click(rail(ids::FILLS, paint_ids::REMOVE));
    harness.click(rail(ids::FILLS, paint_ids::REMOVE));
    harness.frame();
    assert_eq!(harness.paints(square).len(), 0);
    assert!(!harness.shows(ids::FILL, fill::COLOR.index()));
}

#[test]
fn the_stroke_panel_shows_each_detail_for_the_choice_it_applies_to() {
    let (mut harness, _, [_, line]) = stroked();
    let shows = |harness: &Harness, input: usize| harness.shows(ids::STROKE, input);
    // Centered, with butt caps and mitered joins.
    assert!(!shows(&harness, stroke::OFFSET.index()));
    assert!(shows(&harness, stroke::CAP_TILT.index()));
    assert!(!shows(&harness, stroke::TAPER.index()));
    assert!(shows(&harness, stroke::MITER_LIMIT.index()));
    // Inside: how far in.
    harness.choose_setting(ids::STROKE, stroke::ALIGN.index(), 1);
    assert!(shows(&harness, stroke::OFFSET.index()));
    // Tapered caps: no tilt, a length.
    harness.choose_setting(ids::STROKE, stroke::CAP.index(), 3);
    assert!(!shows(&harness, stroke::CAP_TILT.index()));
    assert!(shows(&harness, stroke::TAPER.index()));
    // Round joins: no miter limit.
    harness.choose_setting(ids::STROKE, stroke::JOIN.index(), 1);
    assert!(!shows(&harness, stroke::MITER_LIMIT.index()));
    assert_eq!(
        harness.input(line, stroke::JOIN.index()),
        Value::Enum(EnumKind::StrokeJoin, 1)
    );
    assert_eq!(harness.last_step(), Some("Join"));
}

#[test]
fn a_stroke_s_lengths_read_in_the_view_s_pixels_when_it_counts_them() {
    let (mut harness, _, [_, line]) = stroked();
    let width = setting(ids::STROKE, stroke::WIDTH.index());
    // In millimetres, the document's unit.
    harness.type_in(width, "1in");
    assert!((harness.number(line, stroke::WIDTH.index()) - 25.4).abs() < 1e-9);
    // In the view's pixels, 96 to the inch.
    harness.choose_setting(ids::STROKE, stroke::UNITS.index(), 1);
    harness.type_in(width, "1in");
    assert!((harness.number(line, stroke::WIDTH.index()) - 96.0).abs() < 1e-9);
    assert_eq!(harness.last_step(), Some("Width"));
}

#[test]
fn an_instanced_fill_shows_the_settings_of_its_layout() {
    use instanced_fill as i;
    let (mut harness, square) = tall(|document, square| {
        ops::add_instanced_fill(document, square).unwrap();
    });
    let dots = *harness.paints(square).last().expect("a paint");
    let shows = |harness: &Harness, input: usize| harness.shows(ids::FILL, input);
    // On a grid.
    assert!(shows(&harness, i::SPACING.index()));
    assert!(shows(&harness, i::TRIANGULAR.index()));
    assert!(!shows(&harness, i::SCATTER.index()));
    assert!(!shows(&harness, i::MIN_DISTANCE.index()));
    let steps = harness.steps();
    let spacing = setting(ids::FILL, i::SPACING.index()).with(0);
    harness.type_in(spacing, "12");
    assert_eq!(
        harness.input(dots, i::SPACING.index()),
        Value::Vector(Vector::new(12.0, 24.0))
    );
    assert_eq!(harness.last_step(), Some("Spacing"));
    // Scattered by distance, then by count.
    harness.choose_setting(ids::FILL, i::LAYOUT.index(), 1);
    assert!(!shows(&harness, i::SPACING.index()));
    assert!(shows(&harness, i::SCATTER.index()));
    assert!(shows(&harness, i::MIN_DISTANCE.index()));
    assert!(!shows(&harness, i::COUNT.index()));
    harness.choose_setting(ids::FILL, i::SCATTER.index(), 1);
    assert!(shows(&harness, i::COUNT.index()));
    assert!(!shows(&harness, i::MIN_DISTANCE.index()));
    assert!(!shows(&harness, i::MAX_DISTANCE.index()));
    harness.type_in(setting(ids::FILL, i::COUNT.index()), "50");
    assert_eq!(harness.input(dots, i::COUNT.index()), Value::Int(50));
    assert_eq!(harness.last_step(), Some("Count"));
    // A switch is a step of its own.
    harness.click(setting(ids::FILL, i::AVOID_COLLISIONS.index()));
    assert_eq!(
        harness.input(dots, i::AVOID_COLLISIONS.index()),
        Value::Bool(false)
    );
    assert_eq!(harness.last_step(), Some("Avoid Collisions"));
    assert_eq!(harness.steps(), steps + 5);
}

#[test]
fn a_drag_of_a_setting_is_one_step() {
    let (mut harness, _, [_, line]) = stroked();
    let steps = harness.steps();
    let at = harness
        .rect_of(setting(ids::STROKE, stroke::WIDTH.index()))
        .center();
    harness.input.pointer_moved(at);
    harness.frame();
    harness.input.primary_button(true, at);
    harness.frame();
    for step in 1..=5 {
        // As the window feeds it: the position, and the motion a locked pointer reports alone.
        harness.input.pointer_moved_by(Vec2::new(12.0, 0.0));
        harness
            .input
            .pointer_moved(at + Vec2::new(12.0 * step as f32, 0.0));
        harness.frame();
    }
    harness
        .input
        .primary_button(false, at + Vec2::new(60.0, 0.0));
    harness.frame();
    assert!(harness.number(line, stroke::WIDTH.index()) > 1.0);
    assert_eq!(harness.steps(), steps + 1);
    assert_eq!(harness.last_step(), Some("Width"));
    assert_eq!(harness.session.owner(), None);
}

#[test]
fn an_input_a_link_drives_is_not_edited() {
    let (mut harness, _, [paint, _]) = stroked();
    let number = harness
        .session
        .run("Link", |document| {
            let number = document.add_node(float::KIND)?;
            let opacity = SocketRef::new(paint, fill::OPACITY.index());
            document.link(SocketRef::new(number, 0), opacity)?;
            Ok::<_, koebi_doc::EditError>(number)
        })
        .unwrap();
    harness
        .session
        .run("Set", |document| {
            ops::set_property(document, number, float::VALUE.index(), Value::Float(0.5))
        })
        .unwrap();
    harness.frame();
    let steps = harness.steps();
    harness.type_in(setting(ids::FILL, fill::OPACITY.index()), "0.25");
    assert!((harness.number(paint, fill::OPACITY.index()) - 1.0).abs() < 1e-9);
    assert_eq!(harness.steps(), steps);
}

#[test]
fn an_input_an_invalid_link_reaches_is_edited() {
    // A layer into a number does not convert: evaluation reads the input's own value.
    let (mut harness, square) = tall(|document, square| {
        let paint = ops::paints(document, square).next().expect("a fill");
        let page = ops::active_page(document).expect("a page");
        let stack = ops::page_stack(document, page).expect("a page's stack");
        let other = ops::add_shape(document, stack, Shape::Ellipse(Vector::new(2.0, 2.0)));
        let layer = SocketRef::new(other.unwrap(), path_object::LOCAL_LAYER.index());
        let opacity = SocketRef::new(paint, fill::OPACITY.index());
        document.link(layer, opacity).unwrap();
    });
    let paint = harness.paints(square)[0];
    harness.type_in(setting(ids::FILL, fill::OPACITY.index()), "0.25");
    assert!((harness.number(paint, fill::OPACITY.index()) - 0.25).abs() < 1e-9);
    assert_eq!(harness.last_step(), Some("Opacity"));
}

#[test]
fn the_picker_s_changes_are_one_color_step() {
    let (mut harness, _, [paint, _]) = stroked();
    let color = setting(ids::FILL, fill::COLOR.index());
    let steps = harness.steps();
    harness.click(color);
    // The picker shows the frame after it opens.
    harness.frame();
    // Two colors typed in the picker's hex field (its sixth mode), then Escape: it closes,
    // the color kept.
    let picker = color.with(1);
    harness.click(picker.with(25));
    // Its hex field settles the frame after.
    harness.frame();
    let hex = picker.with(30);
    harness.type_in(hex, "FF0000");
    harness.type_in(hex, "0000FF");
    harness.input.trigger(&MENU_CLOSE);
    harness.frame();
    harness.frame();
    let blue = Color::from_hex(0x00_00_FF).to_linear();
    assert_eq!(
        harness.input(paint, fill::COLOR.index()),
        Value::Color(blue)
    );
    assert_eq!(harness.steps(), steps + 1);
    assert_eq!(harness.last_step(), Some("Color"));
    assert_eq!(harness.session.owner(), None);
}

#[test]
fn angles_read_in_degrees_and_numbers_keep_their_bounds() {
    let (mut harness, _, [_, line]) = stroked();
    harness.type_in(setting(ids::STROKE, stroke::CAP_TILT.index()), "90");
    let tilt = harness.number(line, stroke::CAP_TILT.index());
    assert!((tilt - FRAC_PI_2).abs() < 1e-9, "{tilt}");
    assert_eq!(harness.last_step(), Some("Cap Tilt"));
    harness.type_in(setting(ids::STROKE, stroke::MITER_LIMIT.index()), "0.5");
    assert!((harness.number(line, stroke::MITER_LIMIT.index()) - 1.0).abs() < 1e-9);
    let (mut harness, square) = tall(|document, square| {
        ops::add_instanced_fill(document, square).unwrap();
    });
    let dots = *harness.paints(square).last().expect("a paint");
    let jitter = setting(ids::FILL, instanced_fill::ROTATION_JITTER.index());
    harness.type_in(jitter, "-10");
    assert_eq!(
        harness.number(dots, instanced_fill::ROTATION_JITTER.index()),
        0.0
    );
}

#[test]
fn the_settings_wait_while_a_gesture_runs() {
    let (mut harness, _, [paint, line]) = stroked();
    let place = |panel, input| harness.rect_of(setting(panel, input)).center();
    let opacity = place(ids::FILL, fill::OPACITY.index());
    let choices = [
        place(ids::FILL, fill::RULE.index()),
        place(ids::STROKE, stroke::CAP.index()),
    ];
    let held = harness.hold_elsewhere();
    harness.click_at(opacity);
    harness.input.typed("0.25");
    harness.frame();
    harness.input.trigger(&TEXT_CONFIRM);
    harness.frame();
    for at in choices {
        harness.click_at(at);
        for _ in 0..2 {
            harness.input.trigger(&MENU_NEXT);
            harness.frame();
        }
        harness.input.trigger(&MENU_CHOOSE);
        harness.frame();
    }
    assert!((harness.number(paint, fill::OPACITY.index()) - 1.0).abs() < 1e-9);
    assert_eq!(
        harness.input(paint, fill::RULE.index()),
        Value::Enum(EnumKind::FillRule, 0)
    );
    assert_eq!(
        harness.input(line, stroke::CAP.index()),
        Value::Enum(EnumKind::StrokeCap, 0)
    );
    harness.session.cancel(held);
}

#[test]
fn a_steady_frame_of_the_paint_settings_allocates_nothing() {
    let steady = |mut harness: Harness| {
        harness.open_every_panel();
        harness.frame();
        let (count, ()) = koebi_testkit::allocations(|| harness.frame());
        assert_eq!(count, 0, "a steady frame of the paints' settings allocated");
    };
    // A fill and a stroke; an instanced fill's vectors, number, switch and choices.
    steady(stroked().0);
    steady(
        tall(|document, square| {
            ops::add_instanced_fill(document, square).unwrap();
        })
        .0,
    );
}

#[test]
fn the_paint_settings_cut_no_label_in_any_language() {
    // Every field of each kind shows in one of these.
    let painted: [fn(&mut Document, NodeId); 5] = [
        |document, square| {
            ops::add_stroke(document, square).unwrap();
        },
        |document, square| {
            let line = ops::add_stroke(document, square).unwrap();
            ops::set_property(
                document,
                line,
                stroke::ALIGN.index(),
                Value::Enum(EnumKind::StrokeAlign, 1),
            )
            .unwrap();
            ops::set_property(
                document,
                line,
                stroke::CAP.index(),
                Value::Enum(EnumKind::StrokeCap, 3),
            )
            .unwrap();
            let dots = ops::add_instanced_fill(document, square).unwrap();
            ops::set_property(
                document,
                dots,
                instanced_fill::LAYOUT.index(),
                Value::Enum(EnumKind::InstancedLayout, 1),
            )
            .unwrap();
            ops::set_property(
                document,
                dots,
                instanced_fill::SCATTER.index(),
                Value::Enum(EnumKind::ScatterMode, 1),
            )
            .unwrap();
        },
        |document, square| {
            ops::add_instanced_fill(document, square).unwrap();
        },
        |document, square| {
            let dots = ops::add_instanced_fill(document, square).unwrap();
            ops::set_property(
                document,
                dots,
                instanced_fill::LAYOUT.index(),
                Value::Enum(EnumKind::InstancedLayout, 1),
            )
            .unwrap();
        },
        |document, square| {
            let page = ops::active_page(document).expect("a page");
            let stack = ops::page_stack(document, page).expect("a page's stack");
            let motif = ops::add_shape(document, stack, Shape::Ellipse(Vector::new(2.0, 2.0)));
            ops::add_pattern_fill(document, square, motif.unwrap()).unwrap();
        },
    ];
    let mut cut = Vec::new();
    for language in koebi_i18n::languages() {
        koebi_i18n::with_language(language, || {
            for paint in painted {
                let (harness, _) = tall(paint);
                let code = language.code();
                // Every row shows in the editor: a row out of it is not measured.
                let height = harness.view.columns[Tab::Paint.index()].height();
                assert!(height <= 960.0 - BAR.0, "{code}: {height}");
                cut.extend(
                    (harness.state.truncated_labels()).map(|label| format!("{code}: {label}")),
                );
            }
        });
    }
    assert_eq!(cut, Vec::<String>::new());
}

#[test]
fn the_stroke_settings_golden() {
    let (mut document, [square, _]) = document(0);
    ops::add_stroke(&mut document, square).unwrap();
    let mut harness = Harness::with_bar(document, 240.0);
    harness.show_tab(Tab::Paint);
    // Every panel folded but the stroke's: its fields show.
    harness.open_but(&[Panel::Fills, Panel::Fill, Panel::Strokes, Panel::Order]);
    harness.input.pointer_moved(Vec2::new(-10.0, -10.0));
    for _ in 0..3 {
        harness.frame();
    }
    assert_golden(&mut harness, "properties_stroke");
}
