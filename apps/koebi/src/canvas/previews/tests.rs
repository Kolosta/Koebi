//! Tests of previews: where the atlas lays its cells, what rows get frame by frame, and the
//! pixels the canvas draws into a cell; a steady frame draws nothing and allocates nothing.

use koebi_core::LinearRgba;
use koebi_doc::eval::Evaluator;
use koebi_doc::kinds::{fill, path_object};
use koebi_doc::ops::{self, Shape};
use koebi_doc::{Document, Edit, Value};
use koebi_geom::Vector;
use koebi_gpu::{BufferDesc, BufferUsage, MemoryLocation, TextureFormat};

use super::*;
use koebi_canvas::{Canvas, ViewTarget};
use koebi_gpu::TextureState;
use koebi_render::Renderer2D;

const CELL: Extent = Extent::new(32, 32);

fn object(number: u64) -> NodeId {
    NodeId(number)
}

#[test]
fn an_atlas_holds_a_power_of_two_of_cells_in_a_square_within_its_largest_side() {
    assert_eq!(Layout::holding(1, CELL), (4, 4));
    assert_eq!(Layout::holding(16, CELL), (4, 4));
    // Seventeen: room for 32, six columns of six rows.
    assert_eq!(Layout::holding(17, CELL), (6, 6));
    // Cells too large for many: what 2048 pixels hold.
    assert_eq!(Layout::holding(1000, Extent::new(512, 512)), (4, 4));
    assert_eq!(Layout::holding(10, Extent::new(512, 64)), (4, 4));
    let layout = Layout {
        image: ImageId::from_raw(1),
        columns: 4,
        rows: 2,
        cell: CELL,
    };
    assert_eq!(layout.extent(), Extent::new(128, 64));
    assert_eq!(layout.origin(5), [32, 32]);
    let uv = layout.uv(5, CELL);
    assert_eq!(
        (uv.min, uv.max),
        (Vec2::new(0.25, 0.5), Vec2::new(0.5, 1.0))
    );
}

#[test]
fn rows_get_their_preview_once_drawn_and_give_back_their_place_when_out_of_sight() {
    let (document, objects) = document_of(&[(0.0, Vector::new(4.0, 4.0))]);
    let program = Evaluator::new().preview(&document, objects[0]);
    let program = program.expect("a preview");
    let give = |previews: &mut Previews| previews.programs(rows(|_| Some(Arc::clone(&program))));
    let mut previews = Previews::default();
    previews.begin_frame();
    assert_eq!(previews.show(object(1), CELL), None);
    assert_eq!(previews.show(object(2), CELL), None);
    // The same object asked again by another row: the same cell.
    assert_eq!(previews.show(object(1), CELL), None);
    assert_eq!(previews.cells.len(), 2);
    assert!(previews.any_wanted());
    // A place in the atlas once given a picture, first asked first.
    give(&mut previews);
    let slots: Vec<_> = previews.cells.iter().map(|cell| cell.slot).collect();
    assert_eq!(slots, [Some(0), Some(1)]);
    // As the GPU leaves them once drawn.
    let image = ImageId::from_raw(3);
    previews.atlas = Some(Layout {
        image,
        columns: 4,
        rows: 4,
        cell: CELL,
    });
    for cell in &mut previews.cells {
        cell.drawn = Some(1);
        cell.pictured = true;
    }
    previews.begin_frame();
    assert!(!previews.any_wanted());
    let shown = previews.show(object(2), CELL).expect("drawn");
    assert_eq!(shown.image, image);
    assert_eq!(shown.uv.min, Vec2::new(0.25, 0.0));
    // Object 1 was not asked for: its place goes to the next one.
    give(&mut previews);
    assert_eq!(previews.cells.len(), 1);
    previews.begin_frame();
    previews.show(object(2), CELL);
    assert_eq!(previews.show(object(4), CELL), None);
    give(&mut previews);
    assert_eq!(previews.cells[1].slot, Some(0));
    // Rows of other sizes in the same frame: cells of their own, drawn before they show,
    // beside those of the first size; the atlas's cells as wide and as tall as the largest.
    // One of the same shape shows the first size's picture meanwhile, one of another nothing.
    previews.begin_frame();
    let first = previews.show(object(2), CELL);
    assert!(first.is_some());
    assert_eq!(previews.show(object(2), Extent::new(64, 64)), first);
    assert_eq!(previews.show(object(2), Extent::new(40, 20)), None);
    assert_eq!(previews.show(object(4), Extent::new(16, 41)), None);
    give(&mut previews);
    assert_eq!(previews.cells.len(), 4);
    assert_eq!(previews.extent, Extent::new(64, 64));
    // A smaller one shows the top left corner of its cell.
    let layout = Layout {
        image,
        columns: 2,
        rows: 2,
        cell: Extent::new(64, 64),
    };
    let uv = layout.uv(3, Extent::new(16, 32));
    assert_eq!(
        (uv.min, uv.max),
        (Vec2::new(0.5, 0.5), Vec2::new(0.625, 0.75))
    );
    // No preview for nothing, or past the largest cell.
    assert_eq!(previews.show(object(5), Extent::new(0, 40)), None);
    assert_eq!(previews.show(object(5), Extent::new(600, 40)), None);
    // A row whose node gives no picture gives its place back, and takes none from the size of
    // the atlas's cells.
    previews.begin_frame();
    previews.show(object(2), CELL);
    previews.show(object(4), Extent::new(64, 64));
    previews.programs(rows(|object| {
        (object == objects[0]).then(|| Arc::clone(&program))
    }));
    let slots: Vec<_> = previews.cells.iter().map(|cell| cell.slot).collect();
    assert_eq!(slots, [None, None]);
    assert_eq!(previews.extent, Extent::new(0, 0));
}

#[test]
fn values_take_no_place_and_draw_the_window_again_only_when_they_change() {
    let mut previews = Previews::default();
    let socket = (&[][..], object(1), Inspected::Input(0));
    let ask = |previews: &mut Previews| {
        previews.begin_frame();
        previews.inspect(
            socket,
            Extent::new(1, 1),
            LinearRgba::new(0.0, 0.0, 0.0, 1.0),
        )
    };
    // Not known the first frame, then the value, which draws the window again.
    assert_eq!(ask(&mut previews), Showing::Pending);
    previews.programs(|_| Inspection::Value(Value::Float(f64::NAN)));
    assert!(previews.take_changed());
    assert_eq!(previews.cells[0].slot, None);
    assert_eq!(previews.extent, Extent::new(0, 0));
    assert!(matches!(ask(&mut previews), Showing::Value(Value::Float(value)) if value.is_nan()));
    // The same value, a number that is not one included: nothing to draw again.
    previews.programs(|_| Inspection::Value(Value::Float(f64::NAN)));
    assert!(!previews.take_changed());
    ask(&mut previews);
    previews.programs(|_| Inspection::Value(Value::Float(2.0)));
    assert!(previews.take_changed());
    // Nothing, then a picture of nothing: each shows otherwise.
    ask(&mut previews);
    previews.programs(|_| Inspection::Nothing);
    assert!(previews.take_changed());
    assert_eq!(ask(&mut previews), Showing::Nothing);
    previews.programs(|_| Inspection::Empty);
    assert!(previews.take_changed());
    assert_eq!(ask(&mut previews), Showing::Blank);
}

#[test]
fn rows_seen_for_the_first_time_draw_the_window_again_only_through_the_atlas() {
    let mut previews = Previews::default();
    previews.begin_frame();
    previews.show(object(1), CELL);
    previews.programs(|_| Inspection::Empty);
    assert!(!previews.take_changed());
}

/// A page with red rectangles of `sizes`, each centered on `(x, 0)`.
fn document_of(rectangles: &[(f64, Vector)]) -> (Document, Vec<NodeId>) {
    let (mut document, page) = ops::new_document().expect("a document");
    let objects = rectangles
        .iter()
        .map(|&(x, size)| {
            let object =
                ops::add_shape(&mut document, page.stack, Shape::Rectangle(size)).expect("a shape");
            let set = |document: &mut Document, node, index, value| {
                document
                    .apply(Edit::SetInput { node, index, value })
                    .expect("a value of its type");
            };
            let location = Value::Vector(Vector::new(x, 0.0));
            set(
                &mut document,
                object,
                path_object::LOCATION.index(),
                location,
            );
            let paint = ops::paints(&document, object).next().expect("its fill");
            let red = Value::Color(LinearRgba::new(1.0, 0.0, 0.0, 1.0));
            set(&mut document, paint, fill::COLOR.index(), red);
            object
        })
        .collect();
    (document, objects)
}

/// What a window keeps to draw previews, on a headless GPU.
struct Drawing<'a> {
    gpu: &'a koebi_testkit::HeadlessGpu,
    canvas: Canvas,
    renderer: Renderer2D,
    atlas: PreviewAtlas,
    previews: Previews,
    evaluator: Evaluator,
    /// The size of the previews rows ask for.
    extent: Extent,
}

impl<'a> Drawing<'a> {
    fn new(gpu: &'a koebi_testkit::HeadlessGpu) -> Self {
        Self {
            gpu,
            canvas: Canvas::new(&gpu.device).expect("a canvas"),
            renderer: Renderer2D::new(&gpu.device, TextureFormat::Rgba8Unorm).expect("a renderer"),
            atlas: PreviewAtlas::new(),
            previews: Previews::default(),
            evaluator: Evaluator::new(),
            extent: CELL,
        }
    }

    /// A frame whose rows ask for the previews of `objects`: what they got, and whether a
    /// preview got its cell.
    fn frame(&mut self, document: &Document, objects: &[NodeId]) -> (Vec<bool>, bool) {
        let extent = self.extent;
        let asked: Vec<_> = objects.iter().map(|&object| (object, extent)).collect();
        self.frame_of(document, &asked)
    }

    /// A frame whose rows ask for the previews of `asked`, each at its size.
    fn frame_of(&mut self, document: &Document, asked: &[(NodeId, Extent)]) -> (Vec<bool>, bool) {
        self.previews.begin_frame();
        let shown = asked
            .iter()
            .map(|&(object, extent)| self.previews.show(object, extent).is_some())
            .collect();
        let evaluator = &mut self.evaluator;
        self.previews
            .programs(rows(|object| evaluator.preview(document, object)));
        let Self {
            gpu,
            canvas,
            renderer,
            atlas,
            previews,
            ..
        } = self;
        let appeared = gpu
            .device
            .submit_and_wait(|encoder| {
                atlas.render(&gpu.device, encoder, canvas, renderer, previews)
            })
            .expect("submitted");
        (shown, appeared)
    }

    /// The allocations of a frame whose rows ask for the previews of `objects`: theirs, the
    /// programs', and the atlas's recording.
    fn allocations(&mut self, document: &Document, objects: &[NodeId]) -> u64 {
        let extent = self.extent;
        let asked: Vec<_> = objects.iter().map(|&object| (object, extent)).collect();
        self.allocations_of(document, &asked)
    }

    /// The allocations of a frame whose rows ask for the previews of `asked`, each at its
    /// size.
    fn allocations_of(&mut self, document: &Document, asked: &[(NodeId, Extent)]) -> u64 {
        self.previews.begin_frame();
        let evaluator = &mut self.evaluator;
        let previews = &mut self.previews;
        let (asked, ()) = koebi_testkit::allocations(|| {
            for &(object, extent) in asked {
                previews.show(object, extent);
            }
            previews.programs(rows(|object| evaluator.preview(document, object)));
        });
        let Self {
            gpu,
            canvas,
            renderer,
            atlas,
            previews,
            ..
        } = self;
        let (drawn, appeared) = gpu
            .device
            .submit_and_wait(|encoder| {
                koebi_testkit::allocations(|| {
                    atlas.render(&gpu.device, encoder, canvas, renderer, previews)
                })
            })
            .expect("submitted");
        assert!(!appeared);
        asked + drawn
    }

    /// The atlas's pixels, 8-bit sRGB with straight alpha, row by row.
    fn pixels(&self) -> (Extent, Vec<u8>) {
        let texture = self.atlas.atlas.as_ref().expect("an atlas");
        let extent = texture.extent();
        let buffer = self
            .gpu
            .device
            .create_buffer(&BufferDesc {
                label: "previews readback",
                size: u64::from(extent.width) * u64::from(extent.height) * 8,
                usage: BufferUsage::TRANSFER_DST,
                location: MemoryLocation::GpuToCpu,
            })
            .expect("a buffer");
        self.gpu
            .device
            .submit_and_wait(|encoder| {
                encoder.texture_barrier(
                    texture,
                    TextureState::ShaderRead,
                    TextureState::TransferSrc,
                );
                encoder.copy_texture_to_buffer(texture, &buffer)?;
                encoder.texture_barrier(
                    texture,
                    TextureState::TransferSrc,
                    TextureState::ShaderRead,
                );
                Ok::<_, koebi_gpu::Error>(())
            })
            .expect("submitted")
            .expect("copied");
        let mut texels = vec![[0_u16; 4]; (extent.width * extent.height) as usize];
        buffer.read(0, &mut texels).expect("read");
        (extent, crate::preview::rgba8(&texels))
    }
}

/// The pixel at `(x, y)` of `pixels`, an image `extent` wide.
fn pixel((extent, pixels): &(Extent, Vec<u8>), x: u32, y: u32) -> [u8; 4] {
    let at = ((y * extent.width + x) * 4) as usize;
    pixels[at..at + 4].try_into().expect("four bytes")
}

#[test]
fn a_preview_draws_its_object_fitted_into_its_cell_and_again_only_when_it_changes() {
    let Some(gpu) = koebi_testkit::gpu_or_skip(
        "a_preview_draws_its_object_fitted_into_its_cell_and_again_only_when_it_changes",
    ) else {
        return;
    };
    // Twice as wide as tall, and a square beside it.
    let (mut document, objects) = document_of(&[
        (0.0, Vector::new(20.0, 10.0)),
        (40.0, Vector::new(4.0, 4.0)),
    ]);
    let mut drawing = Drawing::new(&gpu);
    // The first frame shows icons and draws the cells; the next shows them.
    let (shown, appeared) = drawing.frame(&document, &objects);
    assert_eq!((shown, appeared), (vec![false, false], true));
    let (shown, appeared) = drawing.frame(&document, &objects);
    assert_eq!((shown, appeared), (vec![true, true], false));
    // 30 of the cell's 32 pixels wide, a pixel inside each side, 15 tall in its middle.
    let pixels = drawing.pixels();
    let red = [255, 0, 0, 255];
    // Nothing there: transparent, but for the faintest coverage at an edge.
    let clear = |at: [u8; 4]| at[3] == 0;
    assert_eq!(pixel(&pixels, 16, 16), red);
    assert_eq!(pixel(&pixels, 2, 10), red);
    assert_eq!(pixel(&pixels, 29, 22), red);
    for (x, y) in [(0, 16), (31, 16), (16, 4), (16, 27)] {
        assert!(clear(pixel(&pixels, x, y)), "({x}, {y})");
    }
    // The square fills its own cell, beside it, but for the pixel along each side.
    assert_eq!(pixel(&pixels, 32 + 16, 16), red);
    assert_eq!(pixel(&pixels, 32 + 1, 1), red);
    assert!(clear(pixel(&pixels, 32, 16)));
    // The cells no preview holds are cleared, as a new atlas is.
    for (x, y) in [(64, 0), (64 + 16, 16), (127, 127)] {
        assert_eq!(pixel(&pixels, x, y), [0, 0, 0, 0], "({x}, {y})");
    }
    // A steady frame draws nothing, and allocates nothing.
    drawing.canvas.reset_stats();
    let count = drawing.allocations(&document, &objects);
    assert_eq!(count, 0, "a steady frame allocated {count} times");
    assert_eq!(drawing.canvas.stats().rendered, 0);
    // The square recolored: its cell alone is drawn again, in the same frame.
    let paint = ops::paints(&document, objects[1]).next().expect("its fill");
    let blue = Value::Color(LinearRgba::new(0.0, 0.0, 1.0, 1.0));
    document
        .apply(Edit::SetInput {
            node: paint,
            index: fill::COLOR.index(),
            value: blue,
        })
        .unwrap();
    drawing.canvas.reset_stats();
    let (shown, appeared) = drawing.frame(&document, &objects);
    assert_eq!((shown, appeared), (vec![true, true], false));
    assert_eq!(drawing.canvas.stats().rendered, 1);
    let pixels = drawing.pixels();
    assert_eq!(pixel(&pixels, 32 + 16, 16), [0, 0, 255, 255]);
    assert_eq!(pixel(&pixels, 16, 16), red);
    gpu.assert_no_validation_errors();
}

#[test]
fn an_atlas_too_small_is_made_anew_and_the_old_given_back_a_frame_later() {
    let Some(gpu) = koebi_testkit::gpu_or_skip(
        "an_atlas_too_small_is_made_anew_and_the_old_given_back_a_frame_later",
    ) else {
        return;
    };
    let squares: Vec<_> = (0..20)
        .map(|i| (f64::from(i) * 10.0, Vector::new(4.0, 4.0)))
        .collect();
    let (document, objects) = document_of(&squares);
    let mut drawing = Drawing::new(&gpu);
    drawing.frame(&document, &objects[..4]);
    let first = drawing.previews.atlas.expect("an atlas");
    assert_eq!((first.columns, first.rows), (4, 4));
    // Twenty rows in sight: an atlas of 36 cells, all drawn into it while the frame shows the
    // first one's four.
    let (shown, appeared) = drawing.frame(&document, &objects);
    assert!(appeared);
    assert_eq!(shown.iter().filter(|shown| **shown).count(), 4);
    let second = drawing.previews.atlas.expect("an atlas");
    assert_eq!((second.columns, second.rows), (6, 6));
    assert_ne!(second.image, first.image);
    assert_eq!(drawing.atlas.retired, [first.image]);
    // The next frame shows them all from the new one, and gives the old one back.
    let (shown, appeared) = drawing.frame(&document, &objects);
    assert!(!appeared);
    assert!(shown.iter().all(|shown| *shown));
    assert_eq!(drawing.atlas.retired.len(), 0);
    let pixels = drawing.pixels();
    assert_eq!(pixels.0, Extent::new(6 * 32, 6 * 32));
    // The twentieth square, in the fourth row's second cell.
    assert_eq!(pixel(&pixels, 32 + 16, 3 * 32 + 16), [255, 0, 0, 255]);
    // No row asks for one: the atlas goes.
    drawing.frame(&document, &[]);
    assert!(drawing.atlas.atlas.is_none() && drawing.previews.atlas.is_none());
    gpu.assert_no_validation_errors();
}

#[test]
fn a_preview_that_goes_asks_for_a_frame_and_one_with_nothing_to_fit_is_done_with() {
    let Some(gpu) = koebi_testkit::gpu_or_skip(
        "a_preview_that_goes_asks_for_a_frame_and_one_with_nothing_to_fit_is_done_with",
    ) else {
        return;
    };
    // A rectangle, and one of no size.
    let (mut document, objects) = document_of(&[
        (0.0, Vector::new(20.0, 10.0)),
        (40.0, Vector::new(0.0, 0.0)),
    ]);
    let mut drawing = Drawing::new(&gpu);
    drawing.frame(&document, &objects);
    let (shown, _) = drawing.frame(&document, &objects);
    assert_eq!(shown, [true, false]);
    // Nothing to fit: done with for its revision, and never drawn again.
    let empty = &drawing.previews.cells[1];
    assert_eq!(empty.drawn, empty.program().map(|p| p.revision()));
    assert!(!empty.pictured);
    drawing.canvas.reset_stats();
    assert_eq!(
        drawing.frame(&document, &objects),
        (vec![true, false], false)
    );
    assert_eq!(drawing.canvas.stats().rendered, 0);
    assert!(!drawing.previews.take_changed());
    // The rectangle's fill removed: it draws nothing now, its place given back, and its row
    // must show its icon: the window draws again.
    let paint = ops::paints(&document, objects[0]).next().expect("its fill");
    ops::remove_paint(&mut document, objects[0], paint).expect("removed");
    let (shown, _) = drawing.frame(&document, &objects);
    assert_eq!(shown, [true, false]);
    assert!(drawing.previews.take_changed());
    assert_eq!(
        drawing.frame(&document, &objects),
        (vec![false, false], false)
    );
    gpu.assert_no_validation_errors();
}

#[test]
fn rows_of_another_size_get_a_new_atlas_and_target() {
    let Some(gpu) = koebi_testkit::gpu_or_skip("rows_of_another_size_get_a_new_atlas_and_target")
    else {
        return;
    };
    let (document, objects) = document_of(&[(0.0, Vector::new(4.0, 4.0))]);
    let mut drawing = Drawing::new(&gpu);
    drawing.frame(&document, &objects);
    let first = drawing.previews.atlas.expect("an atlas");
    // Smaller rows: drawn again in the atlas there is, the larger picture showing meanwhile.
    drawing.extent = Extent::new(16, 16);
    let (shown, appeared) = drawing.frame(&document, &objects);
    assert_eq!((shown, appeared), (vec![true], true));
    assert_eq!(drawing.previews.cells.len(), 2);
    assert_eq!(drawing.previews.atlas.expect("an atlas").image, first.image);
    // Then the larger cell goes: drawn again in an atlas and a target of their size.
    assert_eq!(drawing.frame(&document, &objects).0, vec![true]);
    let second = drawing.previews.atlas.expect("an atlas");
    assert_ne!(second.image, first.image);
    assert_eq!(second.cell, Extent::new(16, 16));
    let targets: Vec<_> = drawing
        .atlas
        .targets
        .iter()
        .map(ViewTarget::extent)
        .collect();
    assert_eq!(targets, [Extent::new(16, 16)]);
    assert_eq!(drawing.frame(&document, &objects), (vec![true], false));
    let pixels = drawing.pixels();
    assert_eq!(pixels.0, Extent::new(4 * 16, 4 * 16));
    // Asked for while the larger cell still held the first place, then moved to it as the
    // new atlas was made: no hole before it.
    assert_eq!(drawing.previews.cells[0].slot, Some(0));
    assert_eq!(pixel(&pixels, 8, 8), [255, 0, 0, 255]);
    assert_eq!(pixel(&pixels, 16 + 8, 8), [0, 0, 0, 0]);
    gpu.assert_no_validation_errors();
}

#[test]
fn rows_of_two_sizes_share_one_atlas_each_drawn_at_its_own() {
    let Some(gpu) =
        koebi_testkit::gpu_or_skip("rows_of_two_sizes_share_one_atlas_each_drawn_at_its_own")
    else {
        return;
    };
    let (document, objects) =
        document_of(&[(0.0, Vector::new(4.0, 4.0)), (40.0, Vector::new(4.0, 4.0))]);
    let small = Extent::new(16, 16);
    // An Outliner's rows and a Properties editor's, the first object in both.
    let asked = [(objects[0], CELL), (objects[1], small), (objects[0], small)];
    let mut drawing = Drawing::new(&gpu);
    assert_eq!(drawing.frame_of(&document, &asked), (vec![false; 3], true));
    assert_eq!(drawing.frame_of(&document, &asked), (vec![true; 3], false));
    let layout = drawing.previews.atlas.expect("an atlas");
    assert_eq!(layout.cell, CELL);
    let mut targets: Vec<_> = drawing
        .atlas
        .targets
        .iter()
        .map(ViewTarget::extent)
        .collect();
    targets.sort_by_key(|extent| extent.width);
    assert_eq!(targets, [small, CELL]);
    // Each square fills the part of its cell its size takes, a pixel inside each side.
    let pixels = drawing.pixels();
    let red = [255, 0, 0, 255];
    assert_eq!(pixel(&pixels, 30, 30), red);
    for cell in [1, 2] {
        let x = cell * 32;
        assert_eq!(pixel(&pixels, x + 8, 8), red, "cell {cell}");
        assert_eq!(pixel(&pixels, x + 14, 14), red, "cell {cell}");
        assert_eq!(pixel(&pixels, x + 24, 24), [0, 0, 0, 0], "cell {cell}");
    }
    // A steady frame draws nothing, and allocates nothing.
    drawing.canvas.reset_stats();
    let count = drawing.allocations_of(&document, &asked);
    assert_eq!(count, 0, "a steady frame allocated {count} times");
    assert_eq!(drawing.canvas.stats().rendered, 0);
    gpu.assert_no_validation_errors();
}
