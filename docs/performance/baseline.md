# Performance baseline

Taken with `cargo xtask bench` on 2026-12-27 (windows x86_64), CPU Intel64 Family 6 Model 165 Stepping 2, GenuineIntel, GPU NVIDIA GeForce RTX 3060 Laptop GPU (Discrete, Vulkan 1.4.329, driver NVIDIA 596.08).

Wall times, in microseconds, of release builds. Compare them on one machine only. *CPU scene* builds the scene of a screen, as each frame does (warm, 200 frames). *Text layout* lays a sample paragraph out at 600 px. *Offscreen frame* records the frame, waits for the GPU and reads the image back (40 frames, after the two that store glyphs and icons). See issue #30. *Join*, *Delete* and *Apply All Transforms* run Object mode's operations over 1 000 selected paths of 10 000, each on a document of its own (5 runs), then *Delete* over 999 children of one path; see issues #336 and #422. The *Node Graph* rows build that editor over 200 nodes in 1280 by 720, among them five uses of node groups, ten objects showing their live previews and five Preview nodes: still, laid out anew (another document each frame), up close where fields and the previews' pictures show, then also giving the previews what the document gives as the window does each frame, and every node moving with G; see issues #405 and #421.

| Screen | Measure | Median (µs) | p95 (µs) | Max (µs) | Scene |
| --- | --- | ---: | ---: | ---: | --- |
| Settings › Theme | CPU scene | 617 | 809 | 1349 | 253 rects, 1013 glyphs, 9 icons, 40 draws |
| Settings › Customisation | CPU scene | 116 | 130 | 193 | 16 rects, 204 glyphs, 14 icons, 18 draws |
| Settings › Keymaps | CPU scene | 249 | 302 | 814 | 57 rects, 397 glyphs, 34 icons, 18 draws |
| Settings › Inputs | CPU scene | 159 | 305 | 418 | 78 rects, 467 glyphs, 33 icons, 18 draws |
| Settings › Icons | CPU scene | 117 | 224 | 821 | 11 rects, 161 glyphs, 118 icons, 18 draws |
| Settings › Language | CPU scene | 80 | 98 | 165 | 14 rects, 281 glyphs, 9 icons, 24 draws |
| Gallery | CPU scene | 489 | 734 | 1172 | 272 rects, 1042 glyphs, 24 icons, 26 draws |
| Gallery, a token dragged | CPU scene | 815 | 1035 | 2100 |  |
| Gallery, the accent dragged | CPU scene | 1273 | 1918 | 2657 |  |
| Gallery, the background dragged | CPU scene | 7196 | 8864 | 10367 |  |
| 10 000 paths, 1 000 selected | Join | 62522 | 64065 | 64065 |  |
| 10 000 paths, 1 000 selected | Delete | 25702 | 26222 | 26222 |  |
| 10 000 paths, 1 000 selected | Apply All Transforms | 27448 | 27654 | 27654 |  |
| 10 000 children of one path, 999 selected | Delete | 29591 | 30790 | 30790 |  |
| Node Graph, 200 nodes | CPU scene | 137 | 223 | 323 | 201 rects, 0 glyphs, 0 icons, 4 draws |
| Node Graph, 200 nodes laid out anew | CPU scene | 482 | 555 | 867 | 201 rects, 0 glyphs, 0 icons, 4 draws |
| Node Graph, 200 nodes up close | CPU scene | 257 | 472 | 632 | 415 rects, 892 glyphs, 8 icons, 36 draws |
| Node Graph, 200 nodes up close, previews given | CPU scene | 251 | 291 | 583 | 415 rects, 892 glyphs, 8 icons, 36 draws |
| Node Graph, 200 nodes moved | CPU scene | 530 | 606 | 1119 | 285 rects, 887 glyphs, 17 icons, 37 draws |
| Paragraph (Latin) | text layout | 21 | 22 | 57 |  |
| Paragraph (Japanese) | text layout | 8 | 10 | 181 |  |
| Settings › Theme | offscreen frame | 2600 | 3088 | 3311 |  |
| Settings › Customisation | offscreen frame | 2183 | 2354 | 2407 |  |
| Settings › Keymaps | offscreen frame | 2282 | 2555 | 2825 |  |
| Settings › Inputs | offscreen frame | 2574 | 3163 | 3313 |  |
| Settings › Icons | offscreen frame | 2741 | 3216 | 3290 |  |
| Settings › Language | offscreen frame | 2318 | 2816 | 3037 |  |
| Gallery | offscreen frame | 4015 | 4566 | 5033 |  |
| Node Graph, 200 nodes | offscreen frame | 2913 | 3579 | 3964 |  |

## Geometry

Stroke outlines in `koebi-geom`, within 1/16 of a unit, one stroker kept from stroke to stroke (11 runs after a warm-up). *Smooth strokes* are drawn paths of five cubics; *scribbles* have handles at random, full of loops and near cusps, where the offsets fold; *closed shapes* are ellipses and polygons stroked inside, exactly (the region between two offsets of the shape, by booleans). See issues #258 and #259.

| Geometry | Measure | Median (µs) | p95 (µs) | Max (µs) | Output |
| --- | --- | ---: | ---: | ---: | --- |
| 10 000 smooth strokes | outline, centered, round | 180212 | 221395 | 222517 | 300988 segments |
| 10 000 smooth strokes | outline, centered, miter | 172796 | 184437 | 186624 | 280988 segments |
| 10 000 smooth strokes | outline, right, miter | 100814 | 108140 | 113024 | 243083 segments |
| 10 000 scribbles | outline, centered, round | 413108 | 424254 | 438462 | 1998452 segments |
| 10 000 closed shapes | outline, inside, miter | 966647 | 999493 | 1022582 | 135809 segments |
| One long dashed curve | outline, round caps | 114378 | 117787 | 121458 | 177473 long, 17748 dashes, 108884 segments |
| A drawing by hand, 2000 points | fit within 0.5 | 2627 | 2686 | 2902 | 28 anchors |

## Document

Evaluation of `koebi-doc` into per-page programs (11 runs after a warm-up), on a page of 10 000 rectangles with a fill each: from nothing, then again with one evaluator that keeps its caches (see issue #261); then every object's world transform, the objects parented in chains of ten (see issue #336).

| Document | Measure | Median (µs) | p95 (µs) | Max (µs) | Output |
| --- | --- | ---: | ---: | ---: | --- |
| 10 000 objects | evaluate from nothing | 108571 | 141492 | 149660 | 10001 steps |
| 10 000 objects | evaluate again, nothing changed | 0 | 0 | 0 |  |
| 10 000 objects | one fill recolored, evaluated again | 2455 | 2807 | 3247 | 4 outputs computed |
| 10 000 objects | one object moved, evaluated again | 2593 | 2822 | 4308 | 3 outputs computed |
| 10 000 objects | every world transform, in chains of ten parents | 29132 | 30396 | 30517 | 2835 the farthest |

## Canvas

Views of `koebi-canvas` (11 runs after a warm-up), full HD, on the document above, all 10 000 objects in sight; then 500 groups blended in every mode; then 10 000 strokes one pixel wide. Times are the render and the GPU's work, waited for, unless a row says the CPU alone; no validation layers. Preparing outlines (an octave of zoom crossed, strokes in pixels at a new level) runs on the render thread for now. See issues #16 and #19.

| Canvas | Measure | Median (µs) | p95 (µs) | Max (µs) | Output |
| --- | --- | ---: | ---: | ---: | --- |
| 10 000 paths | first render, every cell prepared | 47554 | 56306 | 58977 | 10233 cells |
| 10 000 paths | still view, nothing recorded (CPU) | 0 | 0 | 0 |  |
| 10 000 paths | pan by 7 px, cells kept | 2541 | 2884 | 3040 | 0 outlines prepared |
| 10 000 paths | zoom sweep, 49 steps over 3 octaves and back | 2305 | 10892 | 57311 | 18481 outlines prepared |
| 10 000 paths | one object moved: evaluated and drawn | 7793 | 8481 | 8668 | 12 outlines prepared |
| 10 000 paths | one fill recolored: evaluated and drawn | 7493 | 8179 | 8383 | 0 outlines prepared |
| 10 000 paths | pick under the pointer, 2 px of tolerance (CPU) | 0 | 1 | 20 | 489 hits in 1 000 |
| 500 blended groups | first render, targets made | 27955 | 29759 | 34324 | 1 000 groups, 500 blended in a mode |
| 500 blended groups | pan by 7 px, targets pooled | 15212 | 15970 | 23662 |  |
| 500 blended groups | pan by 7 px, recording alone (CPU) | 5123 | 5638 | 5880 |  |
| 10 000 hairlines | first render, every stroke outlined | 270449 | 310717 | 317958 | 10000 outlined |
| 10 000 hairlines | zoom to the next level and back | 8549 | 10135 | 10659 | 8600 outlined |

## Start-up

`koebi --frames 1` to its exit, 5 runs: median 1155 ms, fastest 1122 ms (window, Vulkan, pipelines, fonts and the first frame).
