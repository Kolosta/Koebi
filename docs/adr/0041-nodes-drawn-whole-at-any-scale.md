# 0041. The Node Graph draws its nodes whole at any scale

- Status: Accepted
- Date: 2026-12-29
- Deciders: @Kolosta
- Supersedes: *Detail by scale* in [ADR 0030](0030-interface-in-zoomable-spaces.md), for the
  Node Graph, its only user. ADR 0030's transform stands, and so does `Ui::readable`, which now
  decides what a press may edit rather than what is drawn. Also the batch a primitive joins in
  [ADR 0025](0025-batching-across-clips.md): the earliest it may join, not the latest.

## Context

ADR 0030 let a component drop detail below a readable size, and the Node Graph did:

- where its labels could no longer be read, its nodes kept only their boxes and sockets;
- where its headers could no longer be read, each node became a block of its header's tint.

A node therefore changed its look as the view zoomed out: its inputs and its values vanished,
and the graph read differently at each zoom. The maintainer wants a node to look the same at
any zoom, smaller as the view zooms out, never another shape (#519).

The levels existed for speed. Text is drawn from its curves (ADR 0022), one instance per glyph,
so a graph seen from far out draws thousands of glyphs too small to read.

## Decision

**Every node is drawn whole at any scale. The readable size decides only what a press edits in
place.**

- **Drawing:**
  - A node always shows its header and name, its socket labels, its fields with their values,
    its type dropdown and its previews.
  - Text scales with the space, however small (ADR 0030's transform).
  - No other look stands in for a node far out: no boxes, no blocks.
- **Interaction:** what takes a press is what is drawn.
  - Where the nodes' label font is below the readable size (`Ui::readable`), their fields are
    *inert* (`Ui::inert`). They are drawn as they are, but take no press, which reaches the
    node beneath: a click selects the node, a drag moves it, a drag beside it starts a box.
  - A field already held or open keeps working until it ends, even if the view zooms out
    meanwhile. A text field editing goes on from the keyboard, and any press ends its edit as
    one outside it does, since none reaches it.
  - Sockets start links only where a header is readable, as before. Farther out, a press on a
    socket selects or moves its node: a socket a few pixels wide among hundreds is a target
    no one aims at.
- **Previews:** a node asks for what it shows of its sockets wherever it is drawn, a picture
  at its size on screen: far out, a few pixels.
- **Speed:**
  - **Pictures of the nodes.** Where its fields are inert and none of the graph's fields may
    own the input, whatever else holds it, a node is recorded once (`Ui::record`,
    `Scene::begin_picture`) and given again in later frames (`Scene::push_picture`): moved where
    the node lies, scaled with the view.
    - A node is recorded at 100 %, its top-left corner on a pixel corner, whatever the view.
      Its picture then holds the same wherever the node lies and however the view moved since,
      and given smaller, an edge lands less than half a pixel from where drawing it anew would
      put it.
    - It is recorded again when what it shows changes: its revision (inputs, settings, the
      links into it), its title, its muting, its selection, or what it lays out (its rows, its
      size, the names of a node group's sockets). Every picture is recorded again when what the
      nodes are measured on changes (the document, its unit, the language, fonts, metrics), when
      the design changes, when the fields may edit or not, or when the window's pixels do (its
      scale factor). A node that comes or goes leaves the others' pictures as they were.
    - What a node shows of its sockets is asked for every frame, which keeps it, and has a
      picture of its own, recorded again when what it shows changes.
    - A text field of the graph editing, a field's open menu or picker, or a field held draw
      the nodes anew, as before.
    - A picture keeps its primitives and batches, not the grid of overlaps it was recorded with,
      which the scene lends each recording. It holds one layer, and a recording begun inside
      another goes to that one. What it records is inert.
  - **Batching.** A primitive joins the earliest batch of its type it may join, not only the
    latest: nodes side by side draw their boxes, texts and fields in a handful of draws, not
    thousands. Overlap is judged on what a primitive draws rather than with an anti-aliasing
    margin: its geometry, with what the pixel grid adds (a side thinner than two pixels drawn a
    pixel thick, a baseline on a whole pixel, a hairline a pixel wide). A picture is taken to
    cover what it covered once recorded, scaled with it: given smaller, what the pixel grid adds
    to its thin shapes and text, a pixel at most, may draw in either order with a picture less
    than a pixel away, as the fringes of two edges do. Taking it in would draw every node after
    the last where a framed graph's nodes lie a fraction of a pixel apart: 200 nodes at 2 % in
    406 draws instead of 11.
  - The scene drops text whose em would be smaller than a quarter of a physical pixel once
    drawn (`LEAST_TEXT_SIZE`, `Scene::set_scale_factor`, which `Ui::new` sets), a line or a
    block whole before looking at its glyphs (`Scene::push_text` and the like), and a picture's
    glyphs as it gives them, unless a picture records them. It drops nothing that shows: such a
    glyph's ink covers a few hundredths of a pixel at most.
  - What lies outside the view is skipped, as before: nodes, links and the text inside them.
  - Steady frames allocate nothing at any zoom, on 2 000 nodes as on 200.

## Consequences

- A node looks the same at every zoom, and its fields keep their values in sight, only
  smaller: someone zooming out sees the same graph.
- Far out, a frame draws every node whole: more rectangles than blocks did, and text where
  there was none, copied from the nodes' pictures. The baseline records the Node Graph over
  2 000 nodes at 100 %, 25 % and 5 %, before and after. A change that measures every node again
  (another language, another unit) records every picture once.
- A picture copies what it holds every frame: the CPU still touches each primitive a node
  draws. Giving pictures from the GPU with a transform of their own would remove that cost;
  it is left for the performance work.
- The golden of boxes goes. Goldens of the graph at half its size and at a tenth show the
  same look, smaller, and the goldens whose first framing showed boxes now show whole nodes,
  drawn from their pictures.
- `Ui::inert` and `Ui::record` are part of `koebi-ui`, and pictures part of `koebi-render`: any
  space that draws many components too small to edit can show them without letting them take
  presses, at the cost of a copy. Inert, components, zones and the tooltips of cut labels take
  no pointer; only what they open on a floating layer does.
- ADR 0025 stands but for the batch a primitive joins: an interface draws in as many batches or
  fewer, and pixels change only where two shapes share the pixel their edges cross.

## Alternatives considered

- **Keep the levels with lower thresholds.** Still a level of detail: a node would change its
  look at some zoom, which the maintainer asked to remove.
- **Disable the fields below the readable size** (`enabled(false)`). A disabled field is
  dimmed: another look at another zoom.
- **Let fields edit at any scale.** Far out, a press meant to select or move a node would land
  on a field a few pixels high and edit it.
- **Draw every node anew each frame.** Even batched, laying out and shaping the labels and
  fields of 200 nodes takes several milliseconds a frame in a debug build, past the budget of
  a frame at 500 frames a second.
- **Record a node at the view's scale.** Its edges would snap to the pixels of the view it was
  recorded in: after the view moves or zooms, they would land up to a pixel off, more when
  zooming in on a picture recorded far out, and the result would depend on the view's history.
