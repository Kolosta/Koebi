//! Everything Vulkan: one instance, one device and one document canvas for the application,
//! and what each window needs of its own to show frames (a presenter and a renderer, whose
//! streaming buffers follow the frames of that presenter, and the targets its viewports'
//! views are drawn into).

use std::sync::Arc;
use std::time::{Duration, Instant};

use koebi_canvas::Canvas;
use koebi_core::Extent;
use koebi_doc::eval::Program;
use koebi_gpu::{
    AdapterPreference, Device, Instance, InstanceDesc, PresentMode, Presenter, PresenterDesc,
    RenderOutcome, Surface, Validation,
};
use koebi_platform::{AppError, VulkanSupport, Window, exit_code};
use koebi_render::{Renderer2D, Scene};
use koebi_text::Fonts;

use crate::canvas::{CanvasTargets, CanvasViews, PreviewAtlas};
use crate::preview::{PreviewRequest, Readback};
use crate::splash::{RecentAtlas, RecentPreviews};

/// What every window shares. Declared after the windows in
/// [`KoebiApp`](crate::app::KoebiApp), so that it drops last.
pub(crate) struct Gpu {
    present_mode: PresentMode,
    /// Whether the GPU measures frame times.
    pub(crate) timestamps: bool,
    /// What glyphs are rasterized from: the interface's fonts.
    fonts: Fonts,
    /// What draws the document for every window, made when a viewport first shows it.
    canvas: Option<Canvas>,
    pub(crate) device: Device,
    pub(crate) instance: Instance,
}

impl Gpu {
    /// Creates the instance and the device for `window`, and what it needs to show frames.
    pub(crate) fn new(
        window: &Window,
        vulkan: &VulkanSupport,
        present_mode: PresentMode,
        fonts: Fonts,
    ) -> Result<(Self, WindowGpu), AppError> {
        let extensions = vulkan.required_extensions();
        let default_validation = if cfg!(debug_assertions) {
            Validation::Enabled
        } else {
            Validation::Disabled
        };
        let desc = InstanceDesc {
            application_name: "Koebi",
            application_version: version(),
            validation: Validation::from_env_or(default_validation),
            required_extensions: &extensions,
        };
        // SAFETY: SDL keeps its Vulkan loader loaded until after `App::quit`, which drops
        // every Vulkan object.
        let instance = unsafe { Instance::new(vulkan.get_instance_proc_addr(), &desc) }
            .map_err(|e| gpu_error(&e))?;
        let surface = create_surface(&instance, window)?;
        let adapter = instance
            .select_adapter(AdapterPreference::default(), Some(&surface))
            .map_err(|e| gpu_error(&e))?;
        let device = Device::new(&instance, &adapter).map_err(|e| gpu_error(&e))?;
        let gpu = Self {
            present_mode,
            timestamps: adapter.supports_timestamps(),
            fonts,
            canvas: None,
            device,
            instance,
        };
        let mut first = WindowGpu::empty();
        first.attach(&gpu, window, surface)?;
        Ok((gpu, first))
    }

    /// Replaces the fonts new renderers draw glyphs from.
    pub(crate) fn set_fonts(&mut self, fonts: Fonts) {
        self.fonts = fonts;
    }

    /// What `window` needs to show frames.
    pub(crate) fn for_window(&self, window: &Window) -> Result<WindowGpu, AppError> {
        let surface = create_surface(&self.instance, window)?;
        let mut gpu = WindowGpu::empty();
        gpu.attach(self, window, surface)?;
        Ok(gpu)
    }
}

/// What one window needs to show frames. Declared before the native window in
/// [`AppWindow`](crate::window::AppWindow): surfaces must be destroyed before their window.
pub(crate) struct WindowGpu {
    /// Rebuilt when the swapchain format changes.
    renderer: Option<Renderer2D>,
    /// `None` while the window surface is gone (mobile background).
    presenter: Option<Presenter>,
    /// The pixels read back last, their vector going round between the presenter and the
    /// interface so that reading back never allocates once it has grown.
    pixels: koebi_gpu::FramePixels,
    /// The targets of its viewports' views, shown as images of its renderer: dropped after
    /// it.
    targets: CanvasTargets,
    /// The atlas of the previews its rows show, an image of its renderer: dropped after it.
    previews: PreviewAtlas,
    /// The atlas of the previews of recent documents its splash screen shows, an image of its
    /// renderer: dropped after it.
    recent: RecentAtlas,
}

/// What rendering a window's frame did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Rendered {
    /// Whether the frame was shown.
    pub(crate) outcome: RenderOutcome,
    /// The CPU time spent recording its commands, without the waits for the display.
    pub(crate) recording: Duration,
    /// Whether a view of the document got its first image: the next frame shows it.
    pub(crate) redraw: bool,
}

impl WindowGpu {
    /// Replaces the fonts the window's renderer draws glyphs from: its glyphs are stored again.
    pub(crate) fn set_fonts(&mut self, fonts: Fonts) {
        if let Some(renderer) = &mut self.renderer {
            renderer.set_fonts(fonts);
        }
    }

    const fn empty() -> Self {
        Self {
            renderer: None,
            presenter: None,
            pixels: koebi_gpu::FramePixels {
                origin: (0, 0),
                center: (0, 0),
                extent: Extent::new(0, 0),
                pixels: Vec::new(),
            },
            targets: CanvasTargets::new(),
            previews: PreviewAtlas::new(),
            recent: RecentAtlas::new(),
        }
    }

    /// Creates the presenter for a (new) surface.
    fn attach(&mut self, gpu: &Gpu, window: &Window, surface: Surface) -> Result<(), AppError> {
        let desc = PresenterDesc {
            extent: window.size_in_pixels(),
            present_mode: gpu.present_mode,
        };
        self.presenter =
            Some(Presenter::new(&gpu.device, surface, &desc).map_err(|e| gpu_error(&e))?);
        Ok(())
    }

    /// Drops the swapchain and surface (the native window is going away).
    pub(crate) fn detach(&mut self) {
        self.presenter = None;
    }

    /// Creates the presenter again after [`Self::detach`].
    pub(crate) fn reattach(&mut self, gpu: &Gpu, window: &Window) -> Result<(), AppError> {
        if self.presenter.is_none() {
            let surface = create_surface(&gpu.instance, window)?;
            self.attach(gpu, window, surface)?;
        }
        Ok(())
    }

    /// The window has a new size in pixels.
    pub(crate) fn resize(&mut self, extent: Extent) {
        if let Some(presenter) = &mut self.presenter {
            presenter.resize(extent);
        }
    }

    /// Draws the programs of the document's `pages` into the views `views` asks for, the
    /// previews it asks for that changed, and `preview` when a save waits for one, uploads the
    /// previews of recent documents its splash screen shows (`recent`), then renders `scene`,
    /// which shows them.
    #[allow(
        clippy::too_many_arguments,
        reason = "the scene of a frame and each of the drawings it shows"
    )]
    pub(crate) fn render(
        &mut self,
        gpu: &mut Gpu,
        scene: &Scene,
        scale_factor: f32,
        views: &mut CanvasViews,
        pages: &[Arc<Program>],
        preview: Option<&mut PreviewRequest>,
        mut recent: Option<&mut RecentPreviews>,
    ) -> koebi_gpu::Result<Rendered> {
        let Self {
            renderer,
            presenter,
            targets,
            previews,
            recent: atlas,
            ..
        } = self;
        let Some(presenter) = presenter.as_mut() else {
            return Ok(Rendered {
                outcome: RenderOutcome::Skipped,
                recording: Duration::ZERO,
                redraw: false,
            });
        };
        let Gpu {
            fonts,
            canvas,
            device,
            ..
        } = gpu;
        // The canvas, the first time a viewport shows the document.
        let wanted = !pages.is_empty() && views.any_wanted() || views.previews.any_wanted();
        if canvas.is_none() && (wanted || preview.is_some()) {
            *canvas = Some(Canvas::new(device)?);
        }
        let mut recorded = Ok(());
        let mut recording = Duration::ZERO;
        let mut redraw = false;
        let outcome = presenter.render(|encoder, frame| {
            let started = Instant::now();
            let target = frame.render_target();
            if renderer
                .as_ref()
                .is_none_or(|r| r.target_format() != target.format())
            {
                match Renderer2D::new(device, target.format()) {
                    Ok(mut created) => {
                        created.set_fonts(fonts.clone());
                        // The build script's set is always valid.
                        if let Err(error) = created.set_icons(koebi_icons::packed()) {
                            koebi_core::warn!("icons are not drawn: {error}");
                        }
                        *renderer = Some(created);
                        // The images of the old renderer went with it.
                        targets.reset(views);
                        previews.reset(&mut views.previews);
                        atlas.reset(recent.as_deref_mut());
                    }
                    Err(error) => {
                        recorded = Err(error);
                        return;
                    }
                }
            }
            if let Some(renderer) = renderer.as_mut() {
                if let Some(canvas) = canvas.as_mut()
                    && let Some(request) = preview
                    && request.readback.is_none()
                {
                    match Readback::record(device, encoder, canvas, &request.pages, &request.view) {
                        Ok(readback) => request.readback = Some(readback),
                        Err(error) => {
                            koebi_core::warn!("cannot draw the preview: {error}");
                            request.failed = true;
                        }
                    }
                }
                if let Some(canvas) = canvas.as_mut() {
                    {
                        koebi_core::profile_scope!("render.canvas");
                        match targets.render(device, encoder, canvas, renderer, views, pages) {
                            Ok(appeared) => redraw = appeared,
                            Err(error) => {
                                recorded = Err(error);
                                return;
                            }
                        }
                    }
                    // Never fatal: what fails is logged, and rows keep their icons.
                    koebi_core::profile_scope!("render.previews");
                    redraw |=
                        previews.render(device, encoder, canvas, renderer, &mut views.previews);
                }
                // Never fatal either: rows keep their icons.
                redraw |= atlas.render(device, encoder, renderer, recent);
                recorded =
                    renderer.render(encoder, target, scene, frame.frame_index(), scale_factor);
            }
            recording = started.elapsed();
        })?;
        recorded.map(|()| Rendered {
            outcome,
            recording,
            redraw,
        })
    }

    /// Asks the next frame to copy the square of `side` physical pixels around `center` (an
    /// eyedropper), read frames later without waiting ([`Self::deliver_pixels`]).
    pub(crate) fn request_pixels(&mut self, center: (u32, u32), side: u32) {
        if let Some(presenter) = self.presenter.as_mut() {
            presenter.request_pixels(center, side);
        }
    }

    /// Whether the window's frames can be read back (see [`Presenter::can_read_pixels`]).
    pub(crate) fn can_read_pixels(&self) -> bool {
        self.presenter
            .as_ref()
            .is_some_and(Presenter::can_read_pixels)
    }

    /// Gives `state` the pixels read back from a presented frame since the last call, if any,
    /// swapping vectors rather than copying them.
    pub(crate) fn deliver_pixels(&mut self, state: &mut koebi_ui::UiState) {
        let Some(presenter) = self.presenter.as_mut() else {
            return;
        };
        if !presenter.take_pixels_into(&mut self.pixels) {
            return;
        }
        let into = state.screen_pixels_to_fill();
        into.origin = self.pixels.origin;
        into.center = self.pixels.center;
        into.width = self.pixels.extent.width;
        into.height = self.pixels.extent.height;
        core::mem::swap(&mut into.pixels, &mut self.pixels.pixels);
    }

    /// GPU time of the latest measured frame (see [`Presenter::gpu_frame_time`]).
    pub(crate) fn gpu_frame_time(&self) -> Option<Duration> {
        self.presenter.as_ref().and_then(Presenter::gpu_frame_time)
    }
}

fn create_surface(instance: &Instance, window: &Window) -> Result<Surface, AppError> {
    // SAFETY: the instance comes from SDL's loader with SDL's required extensions. `Surface`
    // takes ownership and is dropped before the window (field order of `AppWindow`).
    let raw = unsafe { window.create_vulkan_surface(instance.handle()) }
        .map_err(|error| AppError::new(exit_code::FAILURE, format!("surface creation: {error}")))?;
    // SAFETY: `raw` was just created from `instance` and is owned by nobody else.
    unsafe { Surface::from_raw(instance, raw) }.map_err(|e| gpu_error(&e))
}

fn gpu_error(error: &koebi_gpu::Error) -> AppError {
    let code = if error.is_unsupported_environment() {
        exit_code::UNSUPPORTED
    } else {
        exit_code::FAILURE
    };
    AppError::new(code, format!("GPU initialization failed: {error}"))
}

fn version() -> (u32, u32, u32) {
    let part = |text: &str| text.parse().unwrap_or(0);
    (
        part(env!("CARGO_PKG_VERSION_MAJOR")),
        part(env!("CARGO_PKG_VERSION_MINOR")),
        part(env!("CARGO_PKG_VERSION_PATCH")),
    )
}
