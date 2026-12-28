//! The performance baseline (`cargo xtask bench`, issue #30): how long the application takes to
//! build the scenes of real screens on the CPU, to lay text out, and to render a frame
//! offscreen, measured on the machine that runs it.
//!
//! These are tests ignored by default: `cargo xtask bench` runs them in release, one at a time,
//! and gathers the table each prints between `BENCH-BEGIN` and `BENCH-END`. Timings are wall
//! time with `Instant`: compare them on one machine, never across machines.

use core::time::Duration;
use std::time::Instant;

use koebi_core::{Color, Extent, Rect, Vec2};
use koebi_design::{DesignSystem, Scope};
use koebi_render::{Renderer2D, Scene};
use koebi_text::{Align as TextAlign, Fonts, Paragraph, TextBlock, TextStyle};
use koebi_tokens::{KOEBI, component, palettes, semantic};
use koebi_ui::{Input, StyleCache, Ui, UiState};

use crate::gallery::Gallery;
use crate::settings::Page;
use crate::settings::tests::Harness;

/// Frames measured per screen, after the warm-up.
pub(crate) const FRAMES: usize = 200;
/// Frames drawn before those measured.
pub(crate) const WARM_UP: usize = 10;
/// Offscreen frames measured per screen: each waits for the GPU and reads the frame back.
const GPU_FRAMES: usize = 40;

/// The median, 95th percentile and slowest of `times`, in microseconds.
fn summary(times: &mut [Duration]) -> (f64, f64, f64) {
    times.sort_unstable();
    let micros = |time: Duration| time.as_secs_f64() * 1e6;
    let at = |share: f64| {
        #[allow(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "an index into a few hundred times"
        )]
        let index = ((times.len() - 1) as f64 * share).round() as usize;
        micros(times[index])
    };
    (at(0.5), at(0.95), micros(times[times.len() - 1]))
}

/// Prints the row of the table for the screen `name`: what was measured, its times and the
/// counts of its `scene`.
pub(crate) fn row(name: &str, what: &str, times: &mut [Duration], scene: Option<&Scene>) {
    let (median, p95, max) = summary(times);
    let counts = scene.map_or_else(String::new, |scene| {
        format!(
            "{} rects, {} glyphs, {} icons, {} draws",
            scene.rect_count(),
            scene.glyph_count(),
            scene.icon_count(),
            scene.draw_count()
        )
    });
    println!("| {name} | {what} | {median:.0} | {p95:.0} | {max:.0} | {counts} |");
}

fn header() {
    println!("BENCH-BEGIN");
    println!("| Screen | Measure | Median (µs) | p95 (µs) | Max (µs) | Scene |");
    println!("| --- | --- | ---: | ---: | ---: | --- |");
}

/// The settings pages measured, with their names in the table.
const PAGES: [(Page, &str); 6] = [
    (Page::Theme, "Settings › Theme"),
    (Page::Customisation, "Settings › Customisation"),
    (Page::Keymaps, "Settings › Keymaps"),
    (Page::Inputs, "Settings › Inputs"),
    (Page::Icons, "Settings › Icons"),
    (Page::Language, "Settings › Language"),
];

/// Runs of each operation over many objects, each on a document of its own.
const OPERATION_RUNS: usize = 5;

/// Object mode's operations over 1 000 selected objects of 10 000 paths (issue #336): each
/// object's place and parent are looked up, and each object deleted with what only it uses or
/// baked with what it holds. Deleting 1 000 children of one parent reads what each holds up its
/// own links, never the parent's other children's (issue #422).
fn operations_over_many_objects() {
    use koebi_doc::Selection;
    use koebi_doc::ops::{self, Shape};
    use koebi_geom::{Path, Point, Vector};

    use crate::operations::object;

    let (mut document, page) = ops::new_document().expect("a document");
    let mut selection = Selection::default();
    let mut objects = Vec::with_capacity(10_000);
    for i in 0..10_000_u32 {
        let at = Point::new(f64::from(i % 100) * 3.0, f64::from(i / 100) * 3.0);
        let square = Path::rectangle(koebi_geom::Rect::from_origin_size(
            at,
            Vector::new(2.0, 2.0),
        ));
        let object =
            ops::add_shape(&mut document, page.stack, Shape::Path(square)).expect("a path object");
        if i % 10 == 0 {
            selection.select(object);
        }
        objects.push(object);
    }
    document.select(selection.clone(), "Select");
    document.reset_history();
    let runs = [
        (&object::JOIN, "Join"),
        (&object::DELETE, "Delete"),
        (&object::origin::APPLY_ALL, "Apply All Transforms"),
    ];
    for (action, name) in runs {
        operation_runs(&document, action, "10 000 paths, 1 000 selected", name);
    }
    // The same paths, children of the first; the selected ones deleted.
    let (parent, children) = objects.split_first().expect("paths");
    for &child in children {
        ops::parent(&mut document, child, *parent).expect("parented");
    }
    selection.deselect(*parent);
    document.select(selection, "Select");
    document.reset_history();
    let shown = "10 000 children of one path, 999 selected";
    operation_runs(&document, &object::DELETE, shown, "Delete");
}

/// Runs `action` [`OPERATION_RUNS`] times, each on a copy of `document` of its own, and adds
/// the row of `shown` and `name`.
fn operation_runs(
    document: &koebi_doc::Document,
    action: &koebi_input::ActionDef,
    shown: &str,
    name: &str,
) {
    let mut times = Vec::with_capacity(OPERATION_RUNS);
    for _ in 0..OPERATION_RUNS {
        let mut session = koebi_doc::Session::new(document.clone());
        let start = Instant::now();
        crate::operations::run(action.id, &mut session).expect("it runs");
        times.push(start.elapsed());
    }
    row(shown, name, &mut times, None);
}

/// Builds the scene of the gallery in a window of `size`.
fn gallery_frame(
    gallery: &mut Gallery,
    design: &mut DesignSystem,
    styles: &mut StyleCache,
    state: &mut UiState,
    size: Vec2,
) -> Scene {
    let area = Rect::from_origin_size(Vec2::ZERO, size);
    let mut scene = Scene::new();
    let input = Input::new();
    let styles = styles.update(design, 1.0);
    let mut ui = Ui::new(&mut scene, styles, &input, state);
    gallery.show(&mut ui, design, area, area);
    drop(ui);
    scene
}

#[test]
#[ignore = "benchmark: cargo xtask bench"]
fn baseline() {
    header();
    let mut scenes: Vec<(&str, Scene, Extent)> = Vec::new();

    // Scenes built on the CPU, as each frame builds them.
    for (page, name) in PAGES {
        let mut harness = Harness::new();
        harness.settings.page = page;
        for _ in 0..WARM_UP {
            harness.frame();
        }
        let mut times = Vec::with_capacity(FRAMES);
        let mut last = Scene::new();
        for _ in 0..FRAMES {
            let start = Instant::now();
            last = harness.frame();
            times.push(start.elapsed());
        }
        let background = harness
            .design
            .get(component::WINDOW_BACKGROUND_COLOR_DEFAULT);
        last.set_clear_color(background);
        row(name, "CPU scene", &mut times, Some(&last));
        scenes.push((name, last, Extent::new(960, 680)));
    }
    let mut design = DesignSystem::new(&KOEBI).expect("Koebi's schema is valid");
    let mut gallery = Gallery::new();
    let mut state = UiState::new();
    state.set_fonts(Fonts::with_embedded());
    let mut styles = StyleCache::new(&design);
    let size = Vec2::new(1600.0, 1000.0);
    for _ in 0..WARM_UP {
        gallery_frame(&mut gallery, &mut design, &mut styles, &mut state, size);
    }
    let mut times = Vec::with_capacity(FRAMES);
    let mut last = Scene::new();
    for _ in 0..FRAMES {
        let start = Instant::now();
        last = gallery_frame(&mut gallery, &mut design, &mut styles, &mut state, size);
        times.push(start.elapsed());
    }
    last.set_clear_color(design.get(component::WINDOW_BACKGROUND_COLOR_DEFAULT));
    row("Gallery", "CPU scene", &mut times, Some(&last));
    scenes.push(("Gallery", last, Extent::new(1600, 1000)));

    // A drag that edits the design: a token every frame, then a theme's accent, whose palette
    // is made again every frame. The styles follow each change at once.
    let mut times = Vec::with_capacity(FRAMES);
    for frame in 0..FRAMES {
        let shade = if frame % 2 == 0 { 0.30 } else { 0.32 };
        let start = Instant::now();
        design
            .set_value(
                Scope::Global,
                semantic::BACKGROUND_APP_CONTROL,
                Color::rgb(shade, shade, shade),
            )
            .expect("a color for a color token");
        gallery_frame(&mut gallery, &mut design, &mut styles, &mut state, size);
        times.push(start.elapsed());
    }
    row("Gallery, a token dragged", "CPU scene", &mut times, None);
    let accent = palettes::editable()
        .find(|palette| palette.key == "accent")
        .expect("an accent palette");
    let theme = design.active_theme();
    let mut times = Vec::with_capacity(FRAMES);
    for frame in 0..FRAMES {
        let hue = if frame % 2 == 0 { 0.55 } else { 0.6 };
        let start = Instant::now();
        palettes::seed(&mut design, theme, &accent, Color::rgb(0.2, hue, 0.9))
            .expect("a palette made from a color");
        gallery_frame(&mut gallery, &mut design, &mut styles, &mut state, size);
        times.push(start.elapsed());
    }
    row("Gallery, the accent dragged", "CPU scene", &mut times, None);
    // The background dragged: the whole theme is made again every frame (ADR 0027), its
    // neutral palette, 18 hues, roles and structure.
    let neutral = palettes::editable()
        .find(|palette| palette.family == palettes::Family::Neutral)
        .expect("the neutral palette");
    let mut times = Vec::with_capacity(FRAMES);
    for frame in 0..FRAMES {
        let shade = if frame % 2 == 0 { 0.10 } else { 0.12 };
        let start = Instant::now();
        palettes::seed(
            &mut design,
            theme,
            &neutral,
            Color::rgb(shade, shade, shade * 1.3),
        )
        .expect("a theme made from a background");
        gallery_frame(&mut gallery, &mut design, &mut styles, &mut state, size);
        times.push(start.elapsed());
    }
    row(
        "Gallery, the background dragged",
        "CPU scene",
        &mut times,
        None,
    );

    operations_over_many_objects();

    // The Node Graph over 200 nodes: still, laid out anew, up close and moving them.
    let (scene, extent) = crate::editors::node_graph::tests::large::bench();
    scenes.push(("Node Graph, 200 nodes", scene, extent));
    // Over 2 000 nodes, at their size and far out.
    crate::editors::node_graph::tests::far::bench();

    // Text laid out in paragraphs, Latin and Japanese.
    let fonts = Fonts::with_embedded();
    for (script, sample) in [
        ("Latin", crate::gallery::typography::SAMPLES[0].1),
        ("Japanese", crate::gallery::typography::SAMPLES[1].1),
    ] {
        let family = if script == "Latin" {
            koebi_text::embedded::NOTO_SANS
        } else {
            koebi_text::embedded::NOTO_SANS_JP
        };
        let font = fonts.select(family, 400).expect("an embedded font");
        let style = TextStyle::new(font, 16.0);
        let paragraph = Paragraph {
            width: Some(600.0),
            line_height: 1.4,
            align: TextAlign::Start,
        };
        let mut block = TextBlock::new();
        let mut times = Vec::with_capacity(FRAMES);
        for _ in 0..FRAMES {
            let start = Instant::now();
            block.layout(&fonts, sample, &style, &paragraph);
            times.push(start.elapsed());
        }
        row(
            &format!("Paragraph ({script})"),
            "text layout",
            &mut times,
            None,
        );
    }

    // Frames rendered offscreen: recording, the GPU's work, and reading the frame back.
    if let Some(gpu) = koebi_testkit::gpu_or_skip("bench") {
        let format = koebi_gpu::TextureFormat::Rgba8Unorm;
        let mut renderer = Renderer2D::new(&gpu.device, format).expect("renderer creation");
        renderer.set_fonts(Fonts::with_embedded());
        renderer
            .set_icons(koebi_icons::packed())
            .expect("a valid icon set");
        for (name, scene, extent) in &scenes {
            let mut times = Vec::with_capacity(GPU_FRAMES);
            for frame in 0..GPU_FRAMES + 2 {
                let start = Instant::now();
                gpu.render_offscreen(*extent, format, |encoder, target| {
                    renderer
                        .render(
                            encoder,
                            target,
                            scene,
                            frame % koebi_gpu::FRAMES_IN_FLIGHT,
                            1.0,
                        )
                        .expect("render");
                })
                .expect("offscreen rendering");
                // The first frames store the glyphs and icons: measured apart from the rest.
                if frame >= 2 {
                    times.push(start.elapsed());
                }
            }
            row(name, "offscreen frame", &mut times, None);
        }
    }
    println!("BENCH-END");
}
