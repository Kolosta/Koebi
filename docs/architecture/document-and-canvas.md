# The document, its canvas and the editors

How Koebi's documents are modelled, rendered and edited, and the order the work is done in.
The decisions are ADRs 0028 to 0038. The features still to come are issues, ordered by the
[roadmap](https://github.com/Kolosta/Koebi/issues/571).

## The model in one page

```text
                       ┌────────────────────────── koebi-doc ─────────────────────────────┐
  Viewport ─┐          │ Session                                                          │
  Outliner ─┤ ops ───► │   Document = typed node graph ──evaluate──► Program per page    │
  Properties┤          │   History (transactions)      (revisions,    (draw, merge,      │
  Node Graph┘          │   Selection, edit context      caches)        blend, mask)      │
     ▲                 └──────────────────────────────────────┬───────────────────────────┘
     │ immediate mode: every editor reads the session         │ Program + View
     │ each frame                                             ▼
     │                                         koebi-canvas: curves on the GPU, compositing
     │                                                        │ view target (Rgba16Float)
     └── koebi-ui (spaces, components) ◄── image primitive ───┘
```

- **The document is a typed node graph** (ADR 0028). Objects, pages, paints, modifiers and
  their composition are nodes. Any output can feed any compatible input; invalid links are kept
  and shown. Layers and Collections are views of it.
- **Values computed from values**: a Math, Vector Math, Map Range, Clamp, Mix, Combine or
  Separate XY, RGB, HSV and OKLCH, Float to Integer, Boolean Math, Compare or Random Value node
  computes its outputs from its inputs by one function (`kinds::computed` in koebi-doc), which
  evaluation and the editors' graph reader both call: a field, a mark's width or a placement
  shows what the canvas draws. A result that is not finite gives 0. A Switch gives one of its
  two inputs as a boolean says, whatever their type: a value, or a geometry, a paint, a layer. A
  Mix of colors mixes by the blend modes the canvas composites with (`BlendMode::blend` and
  `BlendMode::composite`); color channels are RGB in linear light, HSV over gamma-encoded sRGB
  as the color picker reads them, and OKLCH perceptual, brought into sRGB by less chroma; and a
  Random Value draws from its seed alone, the same on every platform. Channels of colors are
  not bounded there: the canvas bounds them where it takes a paint, and what blend modes make of
  them, to ±32,768 for an opaque pixel (half of what its `Rgba16Float` targets hold) and in
  proportion to its alpha for another. However many layers lie over one another, no pixel of a
  view turns infinite, then NaN. A channel that is no finite number gives 0.
- **What paints cover is geometry, and geometry gives values** (ADR 0043): Paint to Geometry and
  Object to Geometry give the outline of a stroke or the region of a fill as the canvas draws
  it, and Geometry Info measures a geometry. `koebi_doc::ops::paints_to_object` makes an object
  that follows what another's strokes or fills cover. The editors' graph reader leaves such a measure to
  an evaluator the graph keeps, so that an object placed by one is where its handles are.
- **Nodes of several data types** (ADR 0039) are families of kinds, one kind per type
  (`kinds::FAMILIES`): a Switch of numbers and a Switch of layers are two kinds, each declaring
  its sockets statically. A node takes another type of its family in one step
  (`ops::set_data_type`), staying the node it was.
- **Swatches** are the document's named colors, outside the graph and kept in order. A color
  input follows one through a Swatch node linked into it, which keeps the swatch's color in
  its settings: the graph alone decides what every input shows, and recoloring a swatch
  recolors its nodes in one step (`koebi_doc::ops::set_swatch_color`). The input keeps the
  color as its own value too, which shows once the link goes. Copies bring the swatches they
  follow to another document, or follow one of the same name and color there.
- **Operations** (`koebi_doc::ops`) are how the application edits the graph without the user
  touching it: add a shape, set a blend mode, group, parent, add a modifier. Every editor calls
  them, and the graph stays in canonical form. An input another node drives names its source
  (`ops::link_source`: the output, and the object that holds its node, found along the
  structural links), and unlinking it keeps the value it showed as its own
  (`ops::unlink_input`). The Fill and Stroke editors edit paints across the selection by their
  place, a family (fills or strokes) and a rank in it top first (`ops::PaintPlace`): an input
  read there is one value or mixed; setting it, removing, muting or moving at a place edits
  every selected path object holding a paint of the active one's kind there, and adding gives
  every selected path object a paint, each in one step. A color they all follow one swatch for
  recolors the swatch; otherwise each takes the value as its own, and a vector's part edited
  keeps each paint's other part (`ops::edit_input_at`). Only a color input follows a swatch: a
  number a Swatch node drives (by its luminance) is driven like any other link.
- **A modal gesture is a live transaction** (ADR 0032): the document is in its intermediate
  state, so every editor shows the gesture. The selection shows in every editor; the previews
  of an action in progress (guides, axis lines, pivot) only in the editor it runs from.
- **The canvas** is drawn from the curves of every outline, with coverage computed per pixel
  (ADR 0029): exact at every zoom, with no tessellation. Compositing runs the evaluated program
  with every blend mode, Erase and masks.
- **Pages lie in the world**, each at its position, side by side by default, and their objects
  in world coordinates: moving a page moves what it holds. The canvas draws every page's
  program; a page that clips its contents masks them by its rectangle. Picking ignores what
  masks hide, a page's or an object's, and what an object clips outside it. The active page is
  part of the selection, a step of the history.
- **The interface scales in spaces** (ADR 0030): the Node Graph's nodes are ordinary
  components inside a zoomed space.
- **Files** are `.koebi` binary containers with an embedded preview (ADR 0031), known to
  Windows (icon, open, thumbnails), Linux (type, thumbnailer), macOS, iOS and Android (icon,
  type).
- **Extensions** (ADR 0038): add-ons add to Koebi; modules (IOF, Typographie) specialize it
  while they are active. Every document opens in every module, and the module can be switched
  with the document open. IOF and Typographie are built in and off by default.

## Crates

| Crate | Depends on | Holds |
|---|---|---|
| `koebi-geom` | core | paths (Bézier, NURBS, poly), measures, hit tests, stroke outlines, booleans, curve preparation |
| `koebi-image` | — | PNG encoding and decoding (from `koebi-testkit`), later image decoding (#20) |
| `koebi-doc` | core, geom, i18n | the graph, node kinds, edits and history, operations, evaluation, session, the `.koebi` codec |
| `koebi-canvas` | gpu, geom, doc | curve coverage, paints, compositing, views |
| `koebi-thumbnails` | image (Windows only) | the Explorer thumbnail provider (COM, FFI) |
| `koebi` (app) | all | editors, tools, operations' interface, modules, splash screen |

`koebi-render` gains image primitives and the dot grid. `koebi-ui` gains spaces. `render`,
`ui` and `canvas` never see SDL. `doc` and `geom` never see the GPU.

## Phases

Each item becomes an issue under the epic once the ADRs are accepted. Phases are ordered; items
inside a phase can overlap.

### 1. Foundations

1. `koebi-geom`: paths, NURBS (de Boor), builders, measures, hit tests.
2. `koebi-geom`: stroke outlines with every align, cap, join, dash and fit; overlaps united.
3. `koebi-geom`: booleans on curves; cubic-to-quadratic preparation by zoom octave.
4. `koebi-doc`: graph, socket types and conversions, links and validity, node registry, the
   first node kinds.
5. `koebi-doc`: edits, transactions, history; the first operations; collections.
6. `koebi-doc`: evaluation with revisions and caches, producing programs.
7. `koebi-ui`: spaces, pointer reads through `Ui`, the clippy rule.
8. `koebi-render`: image primitives; the dot grid fill.
9. `koebi-canvas`: outline coverage, solid paints, views, steady state, picking.
10. `koebi-canvas`: compositing (merge, the 16 blend modes and Erase, masks), patterns,
    instanced fills, repeats and marks.
11. Viewport:
    - an infinite camera with every navigation gesture;
    - the dot grid with its levels, toggled from the overlays menu;
    - the default A4 landscape page;
    - rulers on four sides with units and the corner button.
12. `koebi-image` and the `.koebi` file:
    - sections, graph records, preview and preview zone;
    - New, Open, Save, Save As and recent files;
    - unsaved-changes dialog;
    - `koebi file.koebi` and `--thumbnail`.
13. The systems:
    - Windows association and the thumbnail DLL;
    - Linux type, thumbnailer and desktop file;
    - macOS and iOS document type;
    - Android intent filters.

### 2. Editing in the Viewport

1. Session, operations, transactions with ownership, the overlay policy; keymap contexts by
   mode and tool; status-bar hints.
2. Relative mouse mode, the wrapped virtual cursor and the operation cursors.
3. Select tool:
   - click, Shift, box, click-drag move;
   - selection overlays and the origin and parent lines.
4. Modal Move, Rotate and Scale:
   - axis constraints, precision, typed values;
   - five pivots and five orientations;
   - the operator redo panel.
5. Snapping:
   - increment, grid, vertex, edge, face, edge center;
   - bases, affected transforms, increments;
   - candidates and engaged markers.
6. The 2D cursor tool and the Shift+S pie.
7. The Viewport's header:
   - mode, the fill and stroke chips, orientation, pivot, snapping;
   - the overlays menu: rulers, unit, 2D cursor, print preview, grid, other overlays.
8. Pages in the Viewport:
   - pages side by side in the world, each one's frame and name, the active page;
   - a name moves its page with what it holds; clipping to the page;
   - the Page menu: preview, rename, sizes, clipping, new page.
9. Shape tool with its variants and constraints; the Add menu; context menus.
10. Curve tool:
    - Bézier, Bézier circle, NURBS path and circle, poly line, free;
    - closing, finishing, removing points, continuing and branching.
11. Follow curve.
12. Edit mode:
    - selection of elements, handle kinds, point and handle drags, element transforms;
    - handle type menu, delete, merge, spline type, cyclic, extrude;
    - more, less, linked and grouped selections; hide and reveal; join.
13. Line Mark mode: marks, gaps, repeats; the mark tool and its keys; copy and paste.
14. The N panel: three stages, tabs, animated; the Item and Marks tabs; module tabs.
15. Clipboard, duplicate, duplicate linked, group, ungroup, parent, apply scale, set origin.

### 3. Editors

1. Outliner, Collections mode:
   - rows, guides, collapsed summaries;
   - search, its matches highlighted;
   - filters (Objects, Groups, Pages, Collections) and states (All, Visible, Selected, Active,
     Selectable) with invert;
   - eye, lock and selectable toggles;
   - selection rules and rename;
   - drag and drop of every row kind, with its rules and animations;
   - context menus with every submenu;
   - viewport synchronization with its effect and preview;
   - frame selected.
2. Outliner, Layers mode:
   - the stacks;
   - live previews;
   - clip, mask and customized badges;
   - drops onto masks, clips and positions;
   - a consumer's rows.
3. Properties:
   - Object: transform with padlocks, curve, compositing, instance;
   - Paint: fills, strokes, paint order;
   - Modifiers: Array, Along Path, Boolean;
   - Document;
   - linked inputs shown with their source.
4. Fill, Stroke and Strokes & Fills editors, with mixed values across a selection.

### 4. Node Graph

1. Nodes as components in a zoomed space:
   - sockets colored by type;
   - links dragged from either end, compatibility colors, and invalid links kept;
   - box selection, moving, collapsing, muting.
2. Add menu with search; node groups; the Preview node; live previews; automatic layout of
   canonical clusters; breadcrumb; *Reset to automatic*.

### 5. Application

1. The splash screen: presets, page formats, recent files with previews, modules.
2. Modules: the `Module` API; IOF and Typographie as empty modules; workspace presets (#444,
   #445; the rest follows ADR 0038).
3. The file menu and the application menu; the Info log of operations.

### 6. Completion and corrections

The maintainer's review of December 2026, mixed with the work under way:
1. The Node Graph complete (#449).
2. The side panel reworked (#450).
3. The corrections to the Viewport (#446), the menus and components (#447), and the
   editors, the workspace and documents (#448).

### After the canvas

The roadmap (#571) orders the next milestones:
1. Performance at scale and a complete benchmark (#451).
2. A stable command API, then MCP and the headless mode (#452).
3. Extensions (#453), then the IOF module (#454).
4. The Typographie module, a base for glyph editing (#455).
5. Python scripting over the command API (#456).

### Later

- Gradients, images (#20), text objects.
- Print proofing (overprint, separations, flattener), after the export of #544.
- The swatch table (Palette) and Colour Usage editors.
- GPU picking.
