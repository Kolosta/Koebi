//! The document drawn for the viewports of a window: each viewport asks for its view while the
//! interface is built ([`CanvasViews`]), the window's GPU draws every view into a target of its
//! own and shows it as an image of the window's renderer ([`CanvasTargets`]).
//!
//! A view seen for the first time shows from the next frame, once its target exists; a view
//! that changes size keeps its image and its target while the new size fits the target's
//! texture, the image showing the part the view covers ([`ViewTarget::set_extent`]), and a
//! texture made anew shows in the same image; a view no viewport asked for in a frame gives
//! back its target and its image.
//!
//! A viewport may also ask what object lies at a pixel of its view ([`CanvasViews::pick`]):
//! the target answers before it draws the next frame, from what it drew last, which is what
//! the person clicked on; the viewport reads the answer the frame after
//! ([`CanvasViews::picked`]).
//!
//! The rows that show previews of objects ask for them as viewports ask for views, through the
//! same frame ([`CanvasViews::previews`], [`previews`]).

pub(crate) mod previews;

use std::sync::Arc;

use koebi_canvas::{Canvas, View, ViewTarget};
use koebi_core::{Extent, Rect, Vec2};
use koebi_doc::NodeId;
use koebi_doc::eval::Program;
use koebi_gpu::{CommandEncoder, Device};
use koebi_render::{ImageContent, ImageId, Renderer2D};
use koebi_workspace::EditorId;
pub(crate) use previews::{PreviewAtlas, Previews};

/// The views of the document the viewports of one window ask for, frame after frame, and the
/// previews of objects its rows ask for. Its storage stays.
#[derive(Clone, Debug, Default)]
pub(crate) struct CanvasViews {
    views: Vec<CanvasView>,
    /// The previews of objects the rows of its editors ask for.
    pub(crate) previews: Previews,
}

/// One viewport's view.
#[derive(Clone, Copy, Debug, PartialEq)]
struct CanvasView {
    editor: EditorId,
    view: View,
    /// The image showing it, once the GPU made one.
    image: Option<ImageId>,
    /// The size of its target's texture, as the last draw left it.
    capacity: Option<Extent>,
    /// Whether a viewport asked for it this frame.
    wanted: bool,
    /// A pixel of the view to find the object at, and how near it, not answered yet.
    pick: Option<([f64; 2], f64)>,
    /// What the last pick found, not read yet.
    picked: Option<Picked>,
}

/// What a pick found at a pixel of a view.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Picked {
    /// This object.
    Object(NodeId),
    /// Nothing: the page, or the canvas around it.
    Nothing,
}

impl Picked {
    /// The object found, if one was.
    pub(crate) const fn object(self) -> Option<NodeId> {
        match self {
            Self::Object(object) => Some(object),
            Self::Nothing => None,
        }
    }
}

impl CanvasViews {
    /// Starts a frame: no view and no preview is asked for yet.
    pub(crate) fn begin_frame(&mut self) {
        for view in &mut self.views {
            view.wanted = false;
        }
        self.previews.begin_frame();
    }

    /// Asks for `editor`'s view `view`; returns the image showing it, once there is one, and
    /// the part of the image the view covers (its texture may be larger), as the draw of this
    /// frame leaves it.
    pub(crate) fn show(&mut self, editor: EditorId, view: View) -> Option<(ImageId, Rect)> {
        if let Some(known) = self.views.iter_mut().find(|known| known.editor == editor) {
            known.view = view;
            known.wanted = true;
            let image = known.image?;
            // The size the draw gives the texture, by the same rule.
            let capacity = known.capacity.map_or(view.extent, |kept| {
                ViewTarget::capacity_for(kept, view.extent)
            });
            let [width, height] = ViewTarget::part(capacity, view.extent);
            return Some((
                image,
                Rect::from_min_max(Vec2::ZERO, Vec2::new(width, height)),
            ));
        }
        self.views.push(CanvasView {
            editor,
            view,
            image: None,
            capacity: None,
            wanted: true,
            pick: None,
            picked: None,
        });
        None
    }

    /// Asks what object `editor`'s view shows at `pixel` (physical pixels of its target), or
    /// within `tolerance` pixels of it: answered before the next frame is drawn.
    pub(crate) fn pick(&mut self, editor: EditorId, pixel: [f64; 2], tolerance: f64) {
        if let Some(known) = self.views.iter_mut().find(|known| known.editor == editor) {
            known.pick = Some((pixel, tolerance));
            known.picked = None;
        }
    }

    /// The answer to `editor`'s last pick, once; `None` while it is not answered.
    pub(crate) fn picked(&mut self, editor: EditorId) -> Option<Picked> {
        self.views
            .iter_mut()
            .find(|known| known.editor == editor)
            .and_then(|known| known.picked.take())
    }

    /// Whether a viewport asked for a view this frame.
    pub(crate) fn any_wanted(&self) -> bool {
        self.views.iter().any(|view| view.wanted)
    }

    /// The views asked for this frame.
    fn wanted(&self) -> impl Iterator<Item = (EditorId, View)> + '_ {
        self.views
            .iter()
            .filter(|view| view.wanted)
            .map(|view| (view.editor, view.view))
    }
}

/// The targets a window's views are drawn into, each shown as an image of its renderer.
#[derive(Default)]
pub(crate) struct CanvasTargets {
    targets: Vec<Shown>,
}

/// A view's target and the image showing it.
struct Shown {
    editor: EditorId,
    target: ViewTarget,
    image: ImageId,
    /// Whether the image still shows a texture the target dropped: replaced until it is.
    stale: bool,
}

impl std::fmt::Debug for CanvasTargets {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CanvasTargets")
            .field("targets", &self.targets.len())
            .finish()
    }
}

impl CanvasTargets {
    /// No target yet.
    pub(crate) const fn new() -> Self {
        Self {
            targets: Vec::new(),
        }
    }

    /// Forgets every target, as when the renderer showing them is made anew: its images are
    /// gone, and the views get new ones.
    pub(crate) fn reset(&mut self, views: &mut CanvasViews) {
        self.targets.clear();
        for view in &mut views.views {
            view.image = None;
            view.capacity = None;
        }
    }

    /// Draws `program` into the target of every view asked for this frame, made or resized as
    /// it must be, and gives back the targets of the views no longer asked for. Returns `true`
    /// when a view got its first image: the frame shows it from the next one.
    ///
    /// # Errors
    ///
    /// When a target or an image cannot be made, or the canvas cannot draw.
    pub(crate) fn render(
        &mut self,
        device: &Device,
        encoder: &mut CommandEncoder<'_>,
        canvas: &mut Canvas,
        renderer: &mut Renderer2D,
        views: &mut CanvasViews,
        pages: &[Arc<Program>],
    ) -> koebi_gpu::Result<bool> {
        let drawn = !pages.is_empty();
        // The views no longer asked for, or with nothing to draw, give back their targets.
        self.targets.retain(|shown| {
            let kept = drawn && views.wanted().any(|(editor, _)| editor == shown.editor);
            if !kept {
                renderer.remove_image(shown.image);
            }
            kept
        });
        views
            .views
            .retain(|view| view.wanted && (drawn || view.image.is_none()));
        for view in &mut views.views {
            if !drawn {
                view.image = None;
            }
        }
        if !drawn {
            return Ok(false);
        }
        let mut appeared = false;
        for index in 0..views.views.len() {
            let CanvasView {
                editor,
                view,
                image,
                ..
            } = views.views[index];
            let at = self.targets.iter().position(|shown| shown.editor == editor);
            let shown = if let Some(at) = at {
                let shown = &mut self.targets[at];
                shown.stale |= shown.target.set_extent(device, view.extent)?;
                if shown.stale {
                    // The same image, showing the target's new texture.
                    renderer.replace_image(
                        shown.image,
                        shown.target.texture(),
                        ImageContent::Linear,
                    )?;
                    shown.stale = false;
                }
                shown
            } else {
                let target = ViewTarget::new(device, view.extent)?;
                let image = renderer.add_image(target.texture(), ImageContent::Linear)?;
                self.targets.push(Shown {
                    editor,
                    target,
                    image,
                    stale: false,
                });
                self.targets.last_mut().expect("just pushed")
            };
            if image != Some(shown.image) {
                views.views[index].image = Some(shown.image);
                appeared = true;
            }
            views.views[index].capacity = Some(shown.target.capacity());
            // A pick is answered from what the target drew last: what the person saw.
            if let Some((pixel, tolerance)) = views.views[index].pick.take() {
                views.views[index].picked = Some(
                    shown
                        .target
                        .pick(pixel, tolerance)
                        .map_or(Picked::Nothing, Picked::Object),
                );
            }
            canvas.render_pages(encoder, &mut shown.target, pages, &view)?;
        }
        Ok(appeared)
    }
}

#[cfg(test)]
mod tests {
    use koebi_core::Extent;
    use koebi_geom::Point;

    use super::*;

    fn view(width: u32) -> View {
        View {
            center: Point::ORIGIN,
            zoom: 1.0,
            extent: Extent::new(width, 10),
        }
    }

    #[test]
    fn views_are_asked_for_frame_by_frame() {
        let mut views = CanvasViews::default();
        let editor = EditorId::from_saved(3);
        views.begin_frame();
        assert_eq!(views.show(editor, view(10)), None);
        assert_eq!(views.wanted().count(), 1);
        views.begin_frame();
        assert_eq!(views.wanted().count(), 0);
        views.show(editor, view(20));
        views.show(EditorId::from_saved(4), view(30));
        let wanted: Vec<_> = views.wanted().collect();
        assert_eq!(
            wanted,
            [(editor, view(20)), (EditorId::from_saved(4), view(30))]
        );
    }
}
