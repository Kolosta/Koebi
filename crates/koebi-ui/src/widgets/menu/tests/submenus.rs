//! Tests of submenus: the delays that open and switch them, the safe triangle towards an open
//! one, the gap beside their menu, and their room, the whole window.

use super::*;

const MESH: [MenuItem<'static>; 2] = [MenuItem::action("Cube"), MenuItem::action("Sphere")];
const LIGHT: [MenuItem<'static>; 4] = [
    MenuItem::action("Point"),
    MenuItem::action("Sun"),
    MenuItem::action("Spot"),
    MenuItem::action("Area"),
];

/// Submenus one above the other, then an action.
const GROUPS: [MenuItem<'static>; 4] = [
    MenuItem::submenu("Light", &LIGHT),
    MenuItem::submenu("Mesh", &MESH),
    MenuItem::submenu("Curve", &MESH),
    MenuItem::action("Camera"),
];

const fn ms(milliseconds: u64) -> Duration {
    Duration::from_millis(milliseconds)
}

/// The menu of [`GROUPS`], the submenu of its first item open, the pointer over that item.
fn opened() -> Harness {
    let mut harness = Harness::new();
    harness.menu.open_at(Vec2::new(10.0, 10.0));
    harness.frame_with(&GROUPS);
    let light = harness.row(0, 0, &GROUPS);
    harness.click(light);
    harness.frame_with(&GROUPS);
    harness.frame_with(&GROUPS);
    assert_eq!(harness.menu.depth(), 2);
    harness
}

impl Harness {
    /// The pointer at `at` at `time`: the item open beside the root, and the one highlighted.
    fn moves(&mut self, time: Duration, at: Vec2) -> (Option<usize>, Option<usize>) {
        self.input.pointer_moved(at);
        self.waits(time)
    }

    /// The same, the pointer still.
    fn waits(&mut self, time: Duration) -> (Option<usize>, Option<usize>) {
        self.at(time);
        self.frame_with(&GROUPS);
        let open = (self.menu.depth() > 1).then(|| self.menu.levels[1].parent);
        (open, self.menu.levels[0].highlighted)
    }
}

#[test]
fn submenus_open_when_the_pointer_rests_on_their_item() {
    let mut harness = Harness::new();
    let delay = harness.styles.input.submenu_delay;
    harness.menu.open_at(Vec2::new(10.0, 10.0));
    harness.frame();
    let add = harness.row(0, 5, &items());
    harness.input.pointer_moved(add);
    harness.frame();
    assert_eq!(harness.menu.depth(), 1);
    // The frame of the end of the rest is asked for.
    assert_eq!(harness.state.redraw_at(), Some(delay));
    harness.at(delay / 2);
    harness.frame();
    assert_eq!(harness.menu.depth(), 1);
    harness.at(delay);
    harness.frame();
    assert_eq!(harness.menu.depth(), 2);
    // The submenu opened beside its item, its first row level with it.
    harness.frame();
    let cube = harness.row(1, 0, &ADD);
    assert!((cube.y - add.y).abs() < 1.0, "{cube:?} {add:?}");
    assert!(harness.menu.levels[1].rect.min.x >= harness.menu.levels[0].rect.max.x - 1.0);
    harness.click(cube);
    assert_eq!(
        harness.frame().map(|choice| choice.path()[..].to_vec()),
        Some(vec![5, 0])
    );
}

#[test]
fn a_click_opens_a_submenu_at_once() {
    let mut harness = Harness::new();
    harness.menu.open_at(Vec2::new(10.0, 10.0));
    harness.frame();
    let add = harness.row(0, 5, &items());
    harness.click(add);
    assert_eq!(harness.frame(), None);
    assert_eq!(harness.menu.depth(), 2);
}

#[test]
fn another_submenu_takes_over_after_the_shorter_delay() {
    let mut harness = opened();
    let input = harness.styles.input;
    assert!(input.submenu_switch_delay < input.submenu_delay);
    // Straight down: away from the open submenu, over the next item.
    let mesh = harness.row(0, 1, &GROUPS);
    let below = Vec2::new(mesh.x - 10.0, mesh.y);
    let start = ms(1000);
    assert_eq!(harness.moves(start, below), (Some(0), Some(1)));
    assert_eq!(
        harness.state.redraw_at(),
        Some(start + input.submenu_switch_delay)
    );
    let due = start + input.submenu_switch_delay;
    assert_eq!(
        harness.waits(start + input.submenu_switch_delay / 2),
        (Some(0), Some(1))
    );
    assert_eq!(harness.waits(due), (Some(1), Some(1)));
    // An action closes it as fast; with none open, the first delay is back.
    let camera = harness.row(0, 3, &GROUPS);
    let start = ms(2000);
    harness.moves(start, Vec2::new(camera.x - 20.0, camera.y));
    assert_eq!(harness.waits(start + input.submenu_switch_delay).0, None);
    let start = ms(3000);
    harness.moves(start, mesh);
    assert_eq!(harness.waits(start + input.submenu_switch_delay).0, None);
    assert_eq!(harness.waits(start + input.submenu_delay).0, Some(1));
}

/// Where the pointer goes from the open submenu's item towards that submenu's last item, a
/// `share` of the way.
fn towards_submenu(harness: &Harness, share: f32) -> Vec2 {
    let start = harness.row(0, 0, &GROUPS);
    let end = harness.row(1, 3, &LIGHT);
    start + (end - start) * share
}

#[test]
fn the_pointer_heading_for_a_submenu_does_not_switch_it() {
    let mut harness = opened();
    let input = harness.styles.input;
    // It rested on the item far longer than the grace: the wait counts from when it leaves.
    let start = ms(5000);
    assert_eq!(harness.waits(start), (Some(0), Some(0)));
    let panel = harness.menu.levels[0].rect;
    let mut crossed = false;
    for step in 1..=20_u8 {
        let share = f32::from(step) / 20.0;
        let at = towards_submenu(&harness, share);
        let time = start + input.submenu_grace.mul_f32(share * 0.9);
        let (open, highlighted) = harness.moves(time, at);
        assert_eq!((open, highlighted), (Some(0), Some(0)), "{share}");
        crossed |= panel.contains(at) && at.y > harness.row(0, 1, &GROUPS).y;
    }
    assert!(crossed, "the way crosses other items");
    // Arrived: the submenu's own item is highlighted.
    assert_eq!(harness.menu.highlighted(), Some(3));
}

#[test]
fn a_rest_a_turn_or_the_end_of_the_grace_ends_the_wait_for_a_submenu() {
    let start = ms(1000);
    // A rest in the triangle: the item under the pointer takes over, then its submenu opens.
    let mut harness = opened();
    let input = harness.styles.input;
    let still = input.submenu_switch_delay;
    let on_mesh = towards_submenu(&harness, 0.4);
    assert_eq!(harness.moves(start, on_mesh), (Some(0), Some(0)));
    assert_eq!(harness.state.redraw_at(), Some(start + still));
    assert_eq!(harness.waits(start + still), (Some(0), Some(1)));
    assert_eq!(harness.waits(start + still * 2), (Some(1), Some(1)));

    // Out of the triangle: at once, and coming back into it does not wait again.
    let mut harness = opened();
    assert_eq!(harness.moves(start, on_mesh), (Some(0), Some(0)));
    let away = Vec2::new(20.0, on_mesh.y);
    assert_eq!(harness.moves(start + ms(10), away), (Some(0), Some(1)));
    assert_eq!(harness.moves(start + ms(20), on_mesh), (Some(0), Some(1)));
    assert_eq!(harness.waits(start + ms(10) + still).0, Some(1));

    // Never still, but too slow: the grace bounds the wait.
    let mut harness = opened();
    harness.moves(start, on_mesh);
    let step = still / 2;
    let mut time = start;
    while time + step < start + input.submenu_grace {
        time += step;
        let at = on_mesh
            + Vec2::new(
                if harness.menu.pointer == Some(on_mesh) {
                    1.0
                } else {
                    0.0
                },
                0.0,
            );
        assert_eq!(harness.moves(time, at), (Some(0), Some(0)), "{time:?}");
    }
    let at = on_mesh + Vec2::new(2.0, 0.0);
    assert_eq!(
        harness.moves(start + input.submenu_grace, at),
        (Some(0), Some(1))
    );
}

#[test]
fn submenus_open_a_gap_away_from_their_menu_on_either_side() {
    let mut harness = opened();
    let gap = harness.styles.menu.submenu_gap;
    assert!(gap >= 2.0);
    let [menu, submenu] = [0, 1].map(|level: usize| harness.menu.levels[level].rect);
    assert!((submenu.min.x - menu.max.x - gap).abs() < 0.01);
    // Near the window's right edge, it opens on the left.
    harness
        .menu
        .open_at(Vec2::new(bounds().max.x - 120.0, 10.0));
    harness.frame_with(&GROUPS);
    let light = harness.row(0, 0, &GROUPS);
    harness.click(light);
    harness.frame_with(&GROUPS);
    harness.frame_with(&GROUPS);
    let [menu, submenu] = [0, 1].map(|level: usize| harness.menu.levels[level].rect);
    assert!((menu.min.x - submenu.max.x - gap).abs() < 0.01);
}

#[test]
fn a_menu_shown_from_a_small_region_opens_its_submenus_over_the_window() {
    let mut harness = Harness::new();
    let region = Rect::from_origin_size(Vec2::new(200.0, 50.0), Vec2::new(90.0, 40.0));
    let frame = |harness: &mut Harness| {
        let mut scene = Scene::new();
        let mut ui = Ui::new(
            &mut scene,
            &harness.styles,
            &harness.input,
            &mut harness.state,
        );
        let chosen = ui.clipped(region, |ui| {
            ui.menu(MENU_ID, &mut harness.menu, &GROUPS, bounds())
        });
        drop(ui);
        harness.input.end_frame();
        chosen
    };
    harness.menu.open_below(region);
    frame(&mut harness);
    let light = harness.row(0, 0, &GROUPS);
    harness.click(light);
    frame(&mut harness);
    frame(&mut harness);
    let submenu = harness.menu.levels[1].rect;
    assert!(submenu.min.x > region.max.x, "{submenu:?}");
    let sun = harness.row(1, 1, &LIGHT);
    harness.click(sun);
    let chosen = frame(&mut harness).expect("it takes the pointer there");
    assert_eq!(chosen.path(), &[0, 1]);
}

#[test]
fn heading_for_one_submenu_does_not_hold_the_items_of_another_level() {
    // Three menus open: the pointer goes back to the root's item, then into its submenu, on the
    // items below the one whose own submenu is open.
    let inner = [
        MenuItem::submenu("Point", &LIGHT),
        MenuItem::action("Sun"),
        MenuItem::action("Spot"),
    ];
    let root = [MenuItem::submenu("Light", &inner)];
    let mut harness = Harness::new();
    harness.menu.open_at(Vec2::new(10.0, 10.0));
    harness.frame_with(&root);
    for level in 0..2 {
        let items: &[MenuItem<'_>] = if level == 0 { &root } else { &inner };
        let item = harness.row(level, 0, items);
        harness.click(item);
        harness.frame_with(&root);
        harness.frame_with(&root);
    }
    assert_eq!(harness.menu.depth(), 3);
    let light = harness.row(0, 0, &root);
    harness.input.pointer_moved(light);
    harness.frame_with(&root);
    assert_eq!(harness.menu.depth(), 3);
    let sun = harness.row(1, 1, &inner);
    harness.input.pointer_moved(sun);
    harness.frame_with(&root);
    assert_eq!(harness.menu.levels[1].highlighted, Some(1));
}

#[test]
fn a_press_in_the_gap_between_two_menus_closes_neither() {
    let mut harness = opened();
    let [menu, submenu] = [0, 1].map(|level: usize| harness.menu.levels[level].rect);
    let gap = Vec2::new(
        f32::midpoint(menu.max.x, submenu.min.x),
        harness.row(0, 0, &GROUPS).y,
    );
    harness.click(gap);
    let (chosen, _) = harness.frame_with(&GROUPS);
    assert_eq!((chosen, harness.menu.depth()), (None, 2));
}
