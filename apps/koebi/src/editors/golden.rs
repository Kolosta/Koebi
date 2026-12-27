//! Golden images of what the application draws, for its tests: an editor's frame rendered 320
//! by 240 on the editors' background, after the vignettes its rails ask for are drawn as the
//! window's GPU draws them, or any scene on the background given (the splash screen), its
//! images added first.

use koebi_core::{Color, Extent};
use koebi_design::DesignSystem;
use koebi_doc::Document;
use koebi_render::Scene;
use koebi_text::Fonts;

use crate::canvas::{PreviewAtlas, Previews};

/// The format the golden images render to.
const FORMAT: koebi_gpu::TextureFormat = koebi_gpu::TextureFormat::Rgba8Unorm;

/// A test's editor in a window of its own, frame by frame.
pub(crate) trait Framed {
    /// Draws the next frame.
    fn frame(&mut self);
    /// The document it shows, and the previews its rows ask for.
    fn parts(&mut self) -> (&Document, &mut Previews);
    /// The scene its last frame drew.
    fn scene(&self) -> &Scene;
    /// The design it draws with.
    fn design(&self) -> &DesignSystem;
}

/// Renders `harness`'s frame 320 by 240 and compares it with the golden image `name`: the
/// last one, or when its rails ask for vignettes, the frame after they are drawn.
pub(crate) fn assert_golden(harness: &mut impl Framed, name: &str) {
    let Some(gpu) = koebi_testkit::gpu_or_skip(name) else {
        return;
    };
    let mut renderer = koebi_render::Renderer2D::new(&gpu.device, FORMAT).expect("a renderer");
    renderer.set_fonts(Fonts::with_embedded());
    renderer
        .set_icons(koebi_icons::packed())
        .expect("a valid icon set");
    if harness.parts().1.any_wanted() {
        let mut canvas = koebi_canvas::Canvas::new(&gpu.device).expect("a canvas");
        let mut atlas = PreviewAtlas::new();
        let mut evaluator = koebi_doc::eval::Evaluator::new();
        // Drawn after the frame that asked for them, shown by the next.
        for _ in 0..2 {
            let (document, previews) = harness.parts();
            let mut previewer = evaluator.previewer(document);
            previews.programs(|asked| crate::canvas::previews::give(&mut previewer, asked));
            gpu.device
                .submit_and_wait(|encoder| {
                    atlas.render(&gpu.device, encoder, &mut canvas, &mut renderer, previews)
                })
                .expect("submitted");
            harness.frame();
        }
    }
    let background: Color = harness
        .design()
        .get(koebi_tokens::component::EDITOR_BACKGROUND_COLOR_DEFAULT);
    render_and_compare(&gpu, &mut renderer, harness.scene(), background, name);
}

/// Renders `scene` 320 by 240 on `background` and compares it with the golden image `name`.
pub(crate) fn assert_scene_golden(scene: &Scene, background: Color, name: &str) {
    assert_drawn_golden(background, name, |_, _| scene.clone());
}

/// Renders the scene `draw` gives 320 by 240 on `background` and compares it with the golden
/// image `name`: `draw` first adds the images its scene shows to the renderer it is given, as
/// the window's GPU would (the splash screen's previews).
pub(crate) fn assert_drawn_golden(
    background: Color,
    name: &str,
    draw: impl FnOnce(&koebi_testkit::HeadlessGpu, &mut koebi_render::Renderer2D) -> Scene,
) {
    let Some(gpu) = koebi_testkit::gpu_or_skip(name) else {
        return;
    };
    let mut renderer = koebi_render::Renderer2D::new(&gpu.device, FORMAT).expect("a renderer");
    renderer.set_fonts(Fonts::with_embedded());
    renderer
        .set_icons(koebi_icons::packed())
        .expect("a valid icon set");
    let scene = draw(&gpu, &mut renderer);
    render_and_compare(&gpu, &mut renderer, &scene, background, name);
}

/// Renders `scene` with `renderer` on `background` and compares it with the golden image
/// `name`.
fn render_and_compare(
    gpu: &koebi_testkit::HeadlessGpu,
    renderer: &mut koebi_render::Renderer2D,
    scene: &Scene,
    background: Color,
    name: &str,
) {
    let mut scene = scene.clone();
    scene.set_clear_color(background);
    let image = gpu
        .render_offscreen(Extent::new(320, 240), FORMAT, |encoder, target| {
            renderer
                .render(encoder, target, &scene, 0, 1.0)
                .expect("the frame rendered");
        })
        .expect("offscreen rendering");
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    koebi_testkit::assert_golden_at(
        &root.join("tests").join("golden"),
        &std::env::temp_dir().join("koebi-golden-failures"),
        name,
        &image,
        koebi_testkit::Tolerance::new(3, 8),
    );
    gpu.assert_no_validation_errors();
}
