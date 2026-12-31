---
paths:
  - "crates/koebi-render/**"
  - "**/*.vert"
  - "**/*.frag"
  - "**/*.comp"
---

# koebi-render and shaders

- Scenes are in logical pixels, origin top-left, y down. Shaders convert to physical pixels
  with the `scale_factor` push constant; keep rectangle edges on whole logical pixels.
- Colors: `Color` is gamma-encoded sRGB with straight alpha; upload `premultiplied()` values.
  Targets are UNORM and blending is `ONE, ONE_MINUS_SRC_ALPHA` (ADR 0004). Never output
  straight alpha from a fragment shader.
- One primitive type = one instance struct (`#[repr(C)]`, `Pod`, size asserted) + one pipeline
  + GLSL pair. A push gives the scene what the primitive draws, the pixel grid's additions
  included: it joins the earliest batch of its type drawn after every batch it overlaps
  (`Scene::join_batch`, ADR 0041).
  Follow the `/render-primitive` skill when adding one.
- Instance layouts and push-constant blocks must match the GLSL exactly; update both sides and
  the comment at the top of the shader together.
- GLSL: `#version 450`, explicit `layout(location = N)` on every input/output, `flat` for
  per-instance data, no implicit derivatives tricks without a comment.
- After editing GLSL run `cargo xtask shaders` and commit the regenerated `shaders/spirv/*.spv`
  (CI rejects stale SPIR-V). Visual changes require `cargo xtask bless` and reviewing the PNG
  diffs in the pull request.
- GPU structs (`#[repr(C)]`) implement `koebi_gpu::Pod` with a `// SAFETY:` comment and a
  compile-time size check: the only `unsafe` allowed here.
- Per-frame paths must not allocate: grow instance buffers geometrically, reuse the `Scene`.
