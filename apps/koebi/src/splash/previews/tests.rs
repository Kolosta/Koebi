//! Tests of the recent documents' previews: when they are read and at what side, the cells
//! they keep, what a file gives, and what the atlas holds once uploaded, for a splash screen
//! shown again too; a steady frame uploads nothing and allocates nothing.

use koebi_gpu::{BufferDesc, BufferUsage, MemoryLocation, TextureFormat, TextureState};
use koebi_render::Renderer2D;

use super::*;

const IMAGE: ImageId = ImageId::from_raw(7);

fn paths(names: &[&str]) -> Vec<PathBuf> {
    names
        .iter()
        .map(|name| Path::new("documents").join(format!("{name}.koebi")))
        .collect()
}

/// `paths` as the list gives them, when each was saved unknown.
fn documents(paths: &[PathBuf]) -> impl Iterator<Item = (&Path, Option<SystemTime>)> + Clone {
    paths.iter().map(|path| (path.as_path(), None))
}

/// A reader that fails as a damaged file could make it.
fn panicking(_: &Path, _: u32) -> Option<Thumbnail> {
    panic!("a preview that cannot be read");
}

/// Previews of the documents `names`, read at `side` and taken as uploaded.
fn read(names: &[&str], side: u32) -> (RecentPreviews, Vec<PathBuf>) {
    let mut previews = RecentPreviews::new(painted);
    let paths = paths(names);
    previews.set_documents(documents(&paths));
    previews.ask(side);
    previews.wait();
    previews.pretend_uploaded(IMAGE);
    (previews, paths)
}

/// The top left texel of the preview of `path` in the atlas, from its part of the atlas.
fn texel_of(previews: &RecentPreviews, path: &Path, side: u32) -> Option<(u32, u32)> {
    let preview = previews.preview(path)?;
    let (width, height) = extent(side);
    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "texels of a small atlas"
    )]
    Some((
        (preview.uv.min.x * width as f32).round() as u32,
        (preview.uv.min.y * height as f32).round() as u32,
    ))
}

#[test]
fn the_atlas_has_a_cell_for_each_document_the_list_keeps() {
    assert_eq!(usize::try_from(SLOTS), Ok(crate::files::KEPT));
    // Five columns of four rows, a texel between the cells.
    assert_eq!(extent(32), (5 * 33 - 1, 4 * 33 - 1));
    assert_eq!(origin(0, 32), (0, 0));
    assert_eq!(origin(6, 32), (33, 33));
    assert_eq!(origin(SLOTS - 1, 32), (4 * 33, 3 * 33));
}

#[test]
fn previews_are_read_once_a_frame_asks_for_a_side() {
    let mut previews = RecentPreviews::new(painted);
    let paths = paths(&["a", "none"]);
    previews.set_documents(documents(&paths));
    // No side yet: nothing to read at.
    assert!(!previews.is_reading());
    previews.ask(16);
    assert!(previews.is_reading());
    previews.wait();
    assert!(!previews.is_reading());
    // Read, not uploaded yet: the rows show their icons.
    assert_eq!(previews.preview(&paths[0]), None);
    assert_eq!(previews.waiting_count(), 1);
    previews.pretend_uploaded(IMAGE);
    let preview = previews.preview(&paths[0]).expect("a preview");
    assert_eq!(preview.image, IMAGE);
    assert_eq!(preview.size, Vec2::splat(16.0));
    let (width, height) = extent(16);
    #[allow(clippy::cast_precision_loss, reason = "a small atlas")]
    let cell = Vec2::new(16.0 / width as f32, 16.0 / height as f32);
    assert_eq!(preview.uv, Rect::from_origin_size(Vec2::ZERO, cell));
    // Without a preview: its icon.
    assert_eq!(previews.preview(&paths[1]), None);
    // Asked again at the same side: nothing read again.
    previews.ask(16);
    assert!(!previews.is_reading());
}

#[test]
fn a_document_keeps_its_cell_and_one_that_comes_takes_a_cell_left_free() {
    let (mut previews, mut paths) = read(&["a", "b", "c"], 8);
    let at = |previews: &RecentPreviews, path: &PathBuf| texel_of(previews, path, 8);
    assert_eq!(at(&previews, &paths[2]), Some((18, 0)));
    // `b` goes, `d` comes: `c` stays in its cell, `d` takes the one `b` left.
    paths.remove(1);
    paths.extend(self::paths(&["d"]));
    previews.set_documents(documents(&paths));
    assert!(previews.is_reading());
    // Those kept are not read again.
    assert_eq!(at(&previews, &paths[0]), Some((0, 0)));
    assert_eq!(at(&previews, &paths[1]), Some((18, 0)));
    previews.wait();
    previews.pretend_uploaded(IMAGE);
    assert_eq!(at(&previews, &paths[2]), Some((9, 0)));
}

#[test]
fn what_a_thread_read_for_a_batch_no_longer_awaited_is_dropped() {
    let mut previews = RecentPreviews::new(painted);
    let paths = paths(&["a"]);
    previews.set_documents(documents(&paths));
    // Read by the thread of batch 2, as after a new side: no thread runs.
    previews.side = 12;
    previews.cells[0].state = State::Reading(2);
    let late = Message::Read {
        batch: 1,
        path: paths[0].clone(),
        thumbnail: painted(&paths[0], 8),
    };
    previews.sender.send(late).expect("sent");
    assert!(!previews.poll());
    assert!(matches!(previews.cells[0].state, State::Reading(2)));
    // Its own thread done without sending it: its icon, and nothing to wait for.
    previews.sender.send(Message::Done(1)).expect("sent");
    previews.poll();
    assert!(previews.is_reading());
    previews.sender.send(Message::Done(2)).expect("sent");
    previews.poll();
    assert!(!previews.is_reading());
    assert!(matches!(previews.cells[0].state, State::Nothing));
}

#[test]
fn a_reading_thread_that_fails_ends_its_batch() {
    let mut previews = RecentPreviews::new(panicking);
    let paths = paths(&["a", "b"]);
    previews.set_documents(documents(&paths));
    previews.ask(8);
    assert!(previews.is_reading());
    previews.wait();
    assert!(!previews.is_reading());
    previews.pretend_uploaded(IMAGE);
    assert_eq!(previews.preview(&paths[0]), None);
}

#[test]
fn a_document_saved_since_is_read_again_and_one_unchanged_is_not() {
    let (mut previews, paths) = read(&["a", "b"], 8);
    let saved = Some(SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(60));
    previews.set_documents([(paths[0].as_path(), None), (paths[1].as_path(), saved)].into_iter());
    assert!(previews.preview(&paths[0]).is_some());
    assert_eq!(previews.preview(&paths[1]), None);
    assert!(previews.is_reading());
    previews.wait();
    previews.pretend_uploaded(IMAGE);
    assert!(previews.preview(&paths[1]).is_some());
}

#[test]
fn another_side_reads_every_preview_again() {
    let (mut previews, paths) = read(&["a", "Wide"], 8);
    assert_eq!(
        previews.preview(&paths[1]).map(|preview| preview.size),
        Some(Vec2::new(8.0, 4.0))
    );
    previews.ask(12);
    assert_eq!(previews.preview(&paths[0]), None);
    previews.wait();
    previews.pretend_uploaded(IMAGE);
    assert_eq!(
        previews.preview(&paths[0]).map(|preview| preview.size),
        Some(Vec2::splat(12.0))
    );
    assert_eq!(
        previews.preview(&paths[1]).map(|preview| preview.size),
        Some(Vec2::new(12.0, 6.0))
    );
}

#[test]
fn a_preview_that_does_not_fit_its_cell_shows_the_icon() {
    let (previews, paths) = read(&["large"], 8);
    assert_eq!(previews.preview(&paths[0]), None);
    assert_eq!(previews.waiting_count(), 0);
}

#[test]
fn a_saved_document_gives_its_preview_shrunk_and_one_without_gives_none() {
    let folder = std::env::temp_dir().join(format!("koebi-recent-previews-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let save = |name: &str, preview: Option<Vec<u8>>| {
        let (document, _) = koebi_doc::ops::new_document().unwrap();
        let bytes = koebi_doc::file::write(&koebi_doc::file::DocumentFile {
            document,
            preview,
            ..koebi_doc::file::DocumentFile::default()
        });
        let path = folder.join(name);
        std::fs::write(&path, bytes).unwrap();
        path
    };
    // Twice as wide as tall, opaque red.
    let png = koebi_image::encode_png(64, 32, &[255, 0, 0, 255].repeat(64 * 32)).unwrap();
    let with = save("with.koebi", Some(png));
    let without = save("without.koebi", None);
    let thumbnail = read_preview(&with, 16).expect("a preview");
    assert_eq!((thumbnail.width, thumbnail.height), (16, 8));
    // Premultiplied RGBA.
    assert_eq!(thumbnail.rgba[..4], [255, 0, 0, 255]);
    assert_eq!(read_preview(&without, 16), None);
    assert_eq!(read_preview(&folder.join("gone.koebi"), 16), None);
    std::fs::remove_dir_all(&folder).unwrap();
}

/// The atlas's texels, as uploaded: RGBA, row by row.
fn texels(gpu: &koebi_testkit::HeadlessGpu, atlas: &RecentAtlas) -> (u32, Vec<u8>) {
    let texture = atlas.texture().expect("an atlas");
    let extent = texture.extent();
    let buffer = gpu
        .device
        .create_buffer(&BufferDesc {
            label: "recent previews readback",
            size: u64::from(extent.width) * u64::from(extent.height) * 4,
            usage: BufferUsage::TRANSFER_DST,
            location: MemoryLocation::GpuToCpu,
        })
        .expect("a buffer");
    gpu.device
        .submit_and_wait(|encoder| {
            encoder.texture_barrier(texture, TextureState::ShaderRead, TextureState::TransferSrc);
            encoder.copy_texture_to_buffer(texture, &buffer)?;
            encoder.texture_barrier(texture, TextureState::TransferSrc, TextureState::ShaderRead);
            Ok::<_, koebi_gpu::Error>(())
        })
        .expect("submitted")
        .expect("copied");
    let mut bytes = vec![0_u8; (extent.width * extent.height * 4) as usize];
    buffer.read(0, &mut bytes).expect("read");
    (extent.width, bytes)
}

fn texel((width, bytes): &(u32, Vec<u8>), (x, y): (u32, u32)) -> [u8; 4] {
    let at = ((y * width + x) * 4) as usize;
    bytes[at..at + 4].try_into().expect("four bytes")
}

#[test]
fn the_atlas_holds_what_was_read_in_each_cell_and_goes_with_the_splash_screen() {
    let Some(gpu) = koebi_testkit::gpu_or_skip(
        "the_atlas_holds_what_was_read_in_each_cell_and_goes_with_the_splash_screen",
    ) else {
        return;
    };
    let mut renderer = Renderer2D::new(&gpu.device, TextureFormat::Rgba8Unorm).expect("renderer");
    let mut atlas = RecentAtlas::new();
    let mut previews = RecentPreviews::new(painted);
    let paths = paths(&["a", "Wide", "none"]);
    previews.set_documents(documents(&paths));
    let mut render = |atlas: &mut RecentAtlas, previews: Option<&mut RecentPreviews>| {
        gpu.device
            .submit_and_wait(|encoder| {
                koebi_testkit::allocations(|| {
                    atlas.render(&gpu.device, encoder, &mut renderer, previews)
                })
            })
            .expect("submitted")
    };
    // Nothing read yet: no atlas.
    assert!(!render(&mut atlas, Some(&mut previews)).1);
    assert!(atlas.texture().is_none());
    previews.ask(8);
    previews.wait();
    assert!(render(&mut atlas, Some(&mut previews)).1);
    let shown = previews.preview(&paths[0]).expect("a preview");
    assert_eq!(previews.preview(&paths[2]), None);
    let pixels = texels(&gpu, &atlas);
    assert_eq!(texel(&pixels, (0, 0)), [b'a', 0x40, 0x80, 0xff]);
    assert_eq!(texel(&pixels, (7, 7)), [b'a', 0x40, 0x80, 0xff]);
    // The texel between the cells, and what the wide one leaves below it, stay transparent.
    assert_eq!(texel(&pixels, (8, 0)), [0; 4]);
    assert_eq!(texel(&pixels, (9, 3)), [b'W', 0x40, 0x80, 0xff]);
    assert_eq!(texel(&pixels, (9, 4)), [0; 4]);
    // A steady frame uploads nothing and allocates nothing.
    assert_eq!(render(&mut atlas, Some(&mut previews)), (0, false));
    assert_eq!(previews.preview(&paths[0]), Some(shown));
    // The renderer made anew: uploaded again into a new atlas.
    atlas.reset(Some(&mut previews));
    assert_eq!(previews.preview(&paths[0]), None);
    assert!(render(&mut atlas, Some(&mut previews)).1);
    assert!(previews.preview(&paths[0]).is_some());
    // The splash screen shown again over the window, the atlas still there: its previews go
    // into it.
    let mut again = RecentPreviews::new(painted);
    again.set_documents(documents(&paths));
    again.ask(8);
    again.wait();
    assert!(render(&mut atlas, Some(&mut again)).1);
    assert!(again.preview(&paths[0]).is_some());
    assert!(again.preview(&paths[1]).is_some());
    // The splash screen closed: the atlas goes, its image the frame after.
    assert!(!render(&mut atlas, None).1);
    assert!(atlas.texture().is_none());
    assert!(!render(&mut atlas, None).1);
    gpu.assert_no_validation_errors();
}
