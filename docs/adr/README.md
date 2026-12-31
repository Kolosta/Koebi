# Architecture decision records

An ADR records one significant decision: its context, the decision, its consequences and the
alternatives that were rejected. Write one before adding a dependency, changing a public API
shape, choosing a rendering technique or changing the platform strategy (`/adr` in Claude Code
creates it from the [template](0000-template.md)).

ADRs are immutable once accepted. To change a decision, write a new ADR that supersedes the old
one and link both.

| ADR | Title | Status |
|---|---|---|
| [0001](0001-vulkan-only-rhi.md) | Vulkan-only render hardware interface | Accepted |
| [0002](0002-sdl3-platform-layer.md) | SDL3 platform layer with main callbacks | Accepted |
| [0003](0003-minimal-dependencies.md) | Minimal dependencies | Accepted |
| [0004](0004-color-pipeline.md) | Color pipeline: sRGB values, gamma-space blending, OKLCH tokens | Accepted, token item superseded by 0008 |
| [0005](0005-shader-toolchain.md) | Ahead-of-time GLSL to SPIR-V, committed binaries | Accepted |
| [0006](0006-testing-strategy.md) | Testing strategy: five levels, software GPUs in CI | Accepted, Miri dropped |
| [0007](0007-gitflow-and-delivery.md) | Gitflow with automated delivery | Accepted |
| [0008](0008-design-token-system.md) | Design token system: typed tiers, compiled tables, layered resolution | Accepted |
| [0009](0009-design-state-persistence.md) | Persistence of the design system state: a versioned binary file keyed by paths | Accepted |
| [0010](0010-design-token-interchange.md) | Design token interchange: the W3C Design Tokens format with a Koebi extension | Accepted |
| [0011](0011-token-driven-components.md) | Token-driven components: typed styles and immediate-mode interaction | Accepted, hit testing superseded by 0013, `Ui` methods by builders in 0017 |
| [0012](0012-actions-and-shortcuts.md) | Actions and shortcuts: an action-centred keymap resolved through pointer contexts | Accepted |
| [0013](0013-layered-hit-testing.md) | Layered hit testing against the previous frame, and zones as shortcut contexts | Accepted |
| [0014](0014-text-basics.md) | Text basics: in-house TrueType reading, CPU coverage glyphs, single-line labels | Accepted |
| [0015](0015-workspace-layout.md) | Workspace layout: areas tiling an integer grid, edited by lines, joins that fill gaps | Accepted, join item superseded by 0016 |
| [0016](0016-partial-joins.md) | Joins of partly aligned areas | Accepted |
| [0017](0017-component-library.md) | Component library: theme values declared once, overridable per call, configurable behaviours | Accepted |
| [0018](0018-easing-curves.md) | Easing curves of several segments as a token kind | Accepted |
| [0019](0019-window-chrome.md) | Custom window chrome through the system's hit test | Accepted |
| [0020](0020-vector-icons.md) | Vector icons compiled at build time, covered from their curves in the shader | Accepted |
| [0021](0021-contrast-ordered-palettes.md) | Palettes ordered by contrast, made for each theme | Accepted |
| [0022](0022-text-on-the-gpu.md) | Text on the GPU from glyph curves, shaping and paragraphs | Accepted |
| [0023](0023-translations.md) | Translations: gettext catalogs compiled into the binary | Accepted |
| [0024](0024-layout.md) | Layout: rectangles handed out in immediate mode, no retained tree | Accepted |
| [0025](0025-batching-across-clips.md) | Batching across clips: each instance carries its clip, overlaps found in a grid | Accepted, the batch joined superseded by 0041 |
| [0026](0026-counting-allocations-in-tests.md) | Counting allocations in tests with a global allocator of the test binaries | Accepted |
| [0027](0027-themes-generated-from-chosen-colors.md) | Themes generated from chosen colors, by contrast rules | Accepted |
| [0028](0028-document-as-a-typed-node-graph.md) | The document is a typed node graph; layers and collections are views of it | Accepted |
| [0029](0029-canvas-rendering-from-curves.md) | Canvas rendering: paths from their curves, compositing as a program, exact at any zoom | Accepted |
| [0030](0030-interface-in-zoomable-spaces.md) | The interface in zoomable spaces: every component scales with the space it lies in | Accepted, detail by scale superseded by 0041 |
| [0031](0031-koebi-document-file.md) | The `.koebi` document: a versioned binary container with its preview, known to each system | Accepted |
| [0032](0032-editing-across-editors.md) | Editing across editors: one session, operations as live transactions, tool visuals where the pointer is | Accepted |
| [0033](0033-modules-and-splash-screen.md) | Modules specialize the application; the splash screen starts documents and modules | Accepted, modules superseded by 0038 |
| [0034](0034-muted-nodes.md) | Muted nodes pass their input of the same type through, or give nothing | Accepted |
| [0035](0035-unused-sockets-per-node.md) | Each node keeps whether the Node Graph shows its unused sockets | Accepted, default superseded by 0040 |
| [0036](0036-node-groups.md) | Node groups are functions of their inputs, evaluated in a scope of their own for each use | Accepted |
| [0037](0037-inspecting-values-in-the-node-graph.md) | The Node Graph shows values: the Preview node shows what enters it, and nodes keep a live preview | Accepted |
| [0038](0038-extensions-add-ons-and-modules.md) | Extensions: add-ons add to Koebi, modules specialize it, and every document opens in every module | Accepted |
| [0039](0039-nodes-of-several-data-types.md) | Nodes of several data types are families of kinds, one kind per type | Accepted |
| [0040](0040-every-socket-shown-by-default.md) | A node shows every socket unless it hides its unused ones | Accepted |
| [0041](0041-nodes-drawn-whole-at-any-scale.md) | The Node Graph draws its nodes whole at any scale | Accepted |
| [0042](0042-object-inputs.md) | An object input refers to an object by its id, an edge that evaluation and cycles see | Accepted |
| [0043](0043-regions-and-measures.md) | What paints cover is geometry, and what is measured on geometry is read by the editors | Accepted |
| [0044](0044-act-on-press.md) | Components act on press, unless the press may start a drag | Accepted |
