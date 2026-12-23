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
