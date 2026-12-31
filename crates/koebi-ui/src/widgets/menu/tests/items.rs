//! The look of a menu's items: icons tinted by what they set, labels indented as a tree.

use super::*;

#[test]
fn tinted_choices_keep_their_color_while_enabled_and_indented_ones_lie_in() {
    let red = koebi_core::Color::rgb(0.9, 0.1, 0.2);
    let folder = koebi_icons::objects::FOLDER;
    let items = [
        MenuItem::action("Plain").icon(folder),
        MenuItem::action("Red").icon(folder).tinted(red),
        MenuItem::action("Nested")
            .icon(folder)
            .tinted(red)
            .indented(2),
        MenuItem::action("Off")
            .icon(folder)
            .tinted(red)
            .enabled(false),
    ];
    let mut harness = Harness::new();
    harness.menu.open_at(Vec2::new(10.0, 10.0));
    let (_, scene) = harness.frame_with(&items);
    let icons: Vec<([f32; 4], [f32; 4])> = scene.icon_draws().collect();
    assert_eq!(icons.len(), 4);
    let red = [red.r, red.g, red.b, red.a];
    let near = |color: [f32; 4]| color.iter().zip(red).all(|(a, b)| (a - b).abs() < 1e-6);
    let colors: Vec<bool> = icons.iter().map(|&(_, color)| near(color)).collect();
    // The plain one and the disabled one take the menu's colors.
    assert_eq!(colors, [false, true, true, false]);
    let style = &harness.styles.menu;
    let step = style.icon_size + style.icon_gap;
    let x = |index: usize| icons[index].0[0];
    assert!((x(1) - x(0)).abs() < 1e-3);
    assert!((x(2) - x(0) - 2.0 * step).abs() < 1e-3, "{} {}", x(2), x(0));
    // The panel makes room for an indented label.
    let mut width = |items: &[MenuItem<'_>]| {
        let mut scene = Scene::new();
        let mut ui = Ui::new(
            &mut scene,
            &harness.styles,
            &harness.input,
            &mut harness.state,
        );
        layout::measure(&mut ui, items).size.x
    };
    let flat = width(&[MenuItem::action("Nested").icon(folder)]);
    let nested = width(&[MenuItem::action("Nested").icon(folder).indented(2)]);
    assert!((nested - flat - 2.0 * step).abs() <= 1.0, "{nested} {flat}");
}

/// Options the harness changes as they are chosen, as an application does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Options {
    grid: bool,
    axes: bool,
    unit: usize,
}

impl Options {
    const FIRST: Self = Self {
        grid: true,
        axes: false,
        unit: 0,
    };

    fn items(self) -> [MenuItem<'static>; 8] {
        [
            MenuItem::action("Grid").checked(self.grid),
            MenuItem::action("Axes").checked(self.axes),
            MenuItem::Separator,
            MenuItem::action("Metric").radio(self.unit == 0),
            MenuItem::action("Imperial").radio(self.unit == 1),
            MenuItem::Separator,
            MenuItem::action("Local").radio(true),
            MenuItem::action("Reset"),
        ]
    }

    /// A frame of their menu, the option chosen changed; the item chosen, and what it drew.
    fn frame(&mut self, harness: &mut Harness) -> (Option<usize>, Scene) {
        let (chosen, scene) = harness.frame_with(&self.items());
        let chosen = chosen.map(|choice| choice.index());
        match chosen {
            Some(0) => self.grid = !self.grid,
            Some(1) => self.axes = !self.axes,
            Some(index @ 3..=4) => self.unit = index - 3,
            _ => {}
        }
        (chosen, scene)
    }
}

/// What `scene` draws, compared to tell whether two frames look the same.
fn drawn(scene: &Scene) -> String {
    format!("{scene:?}")
}

#[test]
fn options_change_one_after_the_other_in_a_menu_that_stays_open() {
    let (mut harness, mut options) = (Harness::new(), Options::FIRST);
    harness.menu.open_at(Vec2::new(10.0, 10.0));
    options.frame(&mut harness);
    for (item, wanted) in [
        (1, (true, true, 0)),
        (0, (false, true, 0)),
        (4, (false, true, 1)),
        (4, (false, true, 1)),
    ] {
        let at = harness.row(0, item, &options.items());
        harness.input.pointer_moved(at);
        options.frame(&mut harness);
        harness.input.primary_button(true, at);
        let (chosen, scene) = options.frame(&mut harness);
        assert_eq!(chosen, Some(item));
        assert_eq!((options.grid, options.axes, options.unit), wanted);
        assert!(harness.menu.is_open());
        // The frame of the press shows the option as it is now, and nothing else moved.
        let (chosen, after) = options.frame(&mut harness);
        assert_eq!(chosen, None);
        assert_eq!(drawn(&scene), drawn(&after), "item {item}");
        harness.input.primary_button(false, at);
        assert_eq!(options.frame(&mut harness).0, None);
    }
    // Another item closes it.
    let reset = harness.row(0, 7, &options.items());
    harness.click(reset);
    assert_eq!(options.frame(&mut harness).0, Some(7));
    assert!(!harness.menu.is_open());
}

#[test]
fn the_keyboard_changes_options_and_leaves_the_menu_open() {
    let (mut harness, mut options) = (Harness::new(), Options::FIRST);
    harness.menu.open_at(Vec2::new(10.0, 10.0));
    options.frame(&mut harness);
    for wanted in [false, true] {
        if !wanted {
            harness.input.trigger(&MENU_NEXT);
            options.frame(&mut harness);
        }
        harness.input.trigger(&MENU_CHOOSE);
        let (chosen, scene) = options.frame(&mut harness);
        assert_eq!((chosen, options.grid), (Some(0), wanted));
        assert_eq!(harness.menu.highlighted(), Some(0));
        let (chosen, after) = options.frame(&mut harness);
        assert_eq!(chosen, None);
        assert_eq!(drawn(&scene), drawn(&after));
    }
    harness.input.trigger(&MENU_CLOSE);
    options.frame(&mut harness);
    assert!(!harness.menu.is_open());
}

#[test]
fn a_choice_made_as_another_submenu_opens_marks_nothing_there() {
    let units: [MenuItem<'_>; 8] =
        core::array::from_fn(|index| MenuItem::action("Unit").radio(index == 0));
    let sides = [
        MenuItem::action("Left").radio(true),
        MenuItem::action("Right").radio(false),
    ];
    let items = [
        MenuItem::submenu("Units", &units),
        MenuItem::submenu("Sides", &sides),
    ];
    let mut harness = Harness::new();
    harness.menu.open_at(Vec2::new(10.0, 10.0));
    harness.frame_with(&items);
    for key in [
        &MENU_NEXT,
        &MENU_OPEN_SUBMENU,
        &MENU_NEXT,
        &MENU_NEXT,
        &MENU_NEXT,
    ] {
        harness.input.trigger(key);
        harness.frame_with(&items);
    }
    assert_eq!(harness.menu.highlighted(), Some(3));
    // The pointer rests on the other submenu's item, which opens in the frame of the choice.
    let sides_row = harness.row(0, 1, &items);
    harness.input.pointer_moved(sides_row);
    harness.frame_with(&items);
    harness.at(harness.styles.input.submenu_delay);
    harness.input.trigger(&MENU_CHOOSE);
    let (chosen, scene) = harness.frame_with(&items);
    assert_eq!(
        chosen.map(|choice| choice.path().to_vec()),
        Some(vec![0, 3])
    );
    let (chosen, after) = harness.frame_with(&items);
    assert_eq!(chosen, None);
    assert_eq!(harness.menu.levels[1].parent, 1);
    assert_eq!(drawn(&scene), drawn(&after));
}
