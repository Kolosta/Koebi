//! A viewport resized pixel by pixel, as a dragged separator resizes it (#496): its view keeps
//! its target and its image while the new size fits the target's texture, and drawing such a
//! frame allocates nothing.

use koebi_canvas::ViewTarget;

use super::*;

#[test]
fn a_viewport_resized_pixel_by_pixel_keeps_its_target_and_allocates_nothing() {
    // #496: every pixel of a drag made a texture, an image and group targets anew.
    let Some(gpu) = koebi_testkit::gpu_or_skip(
        "a_viewport_resized_pixel_by_pixel_keeps_its_target_and_allocates_nothing",
    ) else {
        return;
    };
    let mut harness = Harness::new();
    let mut offscreen = Offscreen::new(&gpu);
    offscreen.settled(&mut harness);
    let editor = EditorId::from_saved(1);
    let view = |harness: &mut Harness| harness.view.canvas(harness.area(), 1.0).expect("a view").0;
    let image = |harness: &mut Harness| {
        let view = view(harness);
        harness.views.show(editor, view).map(|(image, _)| image)
    };
    let first = image(&mut harness).expect("an image");
    // The view's target starts at its exact size.
    let mut capacity = view(&mut harness).extent;
    let width = harness.rect.width();
    let (mut made, mut allocated) = (0, Vec::new());
    for step in 1..=60_u8 {
        // Wider, then narrower again, a pixel each frame.
        let offset = f32::from(if step <= 30 { step } else { 60 - step });
        harness.rect = Rect::from_origin_size(Vec2::ZERO, Vec2::new(width + offset, 240.0));
        let (_, appeared, count) = offscreen.render(&mut harness);
        assert!(!appeared, "step {step}: the view kept its image");
        // Only a frame that outgrows the texture makes one, by the target's own rule.
        let next = ViewTarget::capacity_for(capacity, view(&mut harness).extent);
        if next == capacity {
            if count > 0 {
                allocated.push((step, count));
            }
        } else {
            made += 1;
        }
        capacity = next;
    }
    assert_eq!(image(&mut harness), Some(first));
    assert_eq!(offscreen.renderer.image_count(), 1);
    assert!(made <= 2, "{made} textures made for 30 pixels");
    assert!(allocated.is_empty(), "frames that allocated: {allocated:?}");
    gpu.assert_no_validation_errors();
}
