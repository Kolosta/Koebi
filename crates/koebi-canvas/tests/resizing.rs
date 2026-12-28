//! A view that changes size keeps its target while the new size fits (#496): the view is drawn
//! in the top-left corner of the texture as the CPU reference draws it, blends and their group
//! targets included; a target made larger or smaller does the same. Its passes cover the view
//! alone: the rest of a new texture stays transparent, and what a larger view drew stays there.

mod common;

use std::sync::Arc;

use common::{assert_matches, circle, color, pixels_of, read_back};
use koebi_canvas::{Canvas, View, ViewTarget, reference};
use koebi_core::{Extent, LinearRgba};
use koebi_doc::eval::{Draw, MergeInput, Program, Step, StepId};
use koebi_doc::{BlendMode, NodeId};
use koebi_geom::{FillRule, Point, Vector};
use koebi_gpu::{BufferDesc, BufferUsage, MemoryLocation};
use koebi_testkit::gpu_or_skip;

/// Discs over a page of 400 × 300, every other one multiplied: the blends draw through group
/// targets of the texture's size.
fn blended_discs() -> Program {
    let mut steps = Vec::new();
    for i in 0..24_u32 {
        let center = Point::new(
            20.0 + 60.0 * f64::from(i % 6),
            20.0 + 70.0 * f64::from(i / 6),
        );
        #[allow(clippy::cast_precision_loss, reason = "a small index")]
        let hue = (i % 5) as f32 / 5.0;
        steps.push(Step::Draw(Draw {
            object: None,
            outline: Arc::new(circle(center, 34.0)),
            line: None,
            rule: FillRule::NonZero,
            color: color(hue, 0.6, 1.0 - hue, 0.9),
            opacity: 1.0,
        }));
    }
    let inputs = (0..steps.len())
        .map(|index| MergeInput {
            step: StepId(index),
            blend: if index % 2 == 0 {
                BlendMode::Normal
            } else {
                BlendMode::Multiply
            },
            opacity: 1.0,
        })
        .collect();
    steps.push(Step::Merge(inputs));
    let root = Some(StepId(steps.len() - 1));
    Program::new(
        NodeId(0),
        Vector::new(400.0, 300.0),
        LinearRgba::new(1.0, 1.0, 1.0, 1.0),
        steps,
        root,
    )
}

#[test]
fn a_resized_view_draws_in_its_corner_of_the_texture_as_the_reference() {
    let Some(gpu) =
        gpu_or_skip("a_resized_view_draws_in_its_corner_of_the_texture_as_the_reference")
    else {
        return;
    };
    let program = blended_discs();
    let mut canvas = Canvas::new(&gpu.device).expect("a canvas");
    let mut target = ViewTarget::new(&gpu.device, Extent::new(200, 120)).expect("a target");
    let readback = gpu
        .device
        .create_buffer(&BufferDesc {
            label: "resized readback",
            size: 768 * 512 * 8,
            usage: BufferUsage::TRANSFER_DST,
            location: MemoryLocation::GpuToCpu,
        })
        .expect("a readback buffer");
    // Each size, whether the texture is made anew for it, and the texture's size then.
    // `reached` is the largest view the texture held: drawn over, the rest never.
    let mut reached = target.extent();
    let sizes = [
        (200, 120, false, (200, 120)),
        (230, 140, true, (256, 256)),
        (250, 200, false, (256, 256)),
        (120, 90, false, (256, 256)),
        (600, 200, true, (768, 256)),
        (100, 80, true, (256, 256)),
    ];
    for (width, height, made, (cap_width, cap_height)) in sizes {
        let extent = Extent::new(width, height);
        assert_eq!(
            target.set_extent(&gpu.device, extent).expect("resized"),
            made,
            "{extent:?}"
        );
        assert_eq!(target.extent(), extent);
        reached = if made {
            extent
        } else {
            Extent::new(reached.width.max(width), reached.height.max(height))
        };
        let capacity = target.capacity();
        assert_eq!(capacity, Extent::new(cap_width, cap_height), "{extent:?}");
        let view = View {
            center: Point::new(150.0, 100.0),
            zoom: 1.0,
            extent,
        };
        gpu.device
            .submit_and_wait(|encoder| {
                assert!(canvas.render(encoder, &mut target, &program, &view)?);
                read_back(encoder, &target, &readback)
            })
            .expect("submitted")
            .expect("recorded");
        let texels = pixels_of(&readback, capacity);
        let row = capacity.width as usize;
        let within =
            |at: usize, of: Extent| at % row < of.width as usize && at / row < of.height as usize;
        let (shown, around): (Vec<_>, Vec<_>) = texels
            .iter()
            .enumerate()
            .partition(|&(at, _)| within(at, extent));
        let shown: Vec<[f32; 4]> = shown.into_iter().map(|(_, texel)| *texel).collect();
        assert_matches(&shown, &reference::render(&program, &view), &view);
        let (left, never): (Vec<_>, Vec<_>) =
            around.into_iter().partition(|&(at, _)| within(at, reached));
        assert!(
            never
                .iter()
                .all(|(_, texel)| texel.iter().all(|channel| channel.to_bits() == 0)),
            "the texture beyond every view of {extent:?}'s texture is not transparent"
        );
        assert!(
            left.iter()
                .all(|(_, texel)| texel.iter().all(|channel| channel.is_finite())),
            "what a larger view left beside {extent:?} is not finite"
        );
        if !left.is_empty() {
            assert!(
                left.iter().any(|(_, texel)| texel[3] > 0.0),
                "a pass over {extent:?} cleared beyond the view"
            );
        }
        assert_eq!(
            target.shown_part(),
            ViewTarget::part(capacity, extent),
            "{extent:?}"
        );
    }
    // A view of no pixels is refused, whatever the texture could hold, and changes nothing.
    let held = target.extent();
    assert!(target.set_extent(&gpu.device, Extent::new(0, 50)).is_err());
    assert!(target.set_extent(&gpu.device, Extent::new(50, 0)).is_err());
    assert_eq!(target.extent(), held);
    gpu.assert_no_validation_errors();
}
