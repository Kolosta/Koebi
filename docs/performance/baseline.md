# Performance baseline

Taken with `cargo xtask bench` on 2026-12-26 (windows x86_64), CPU Intel64 Family 6 Model 165 Stepping 2, GenuineIntel, GPU NVIDIA GeForce RTX 3060 Laptop GPU (Discrete, Vulkan 1.4.329, driver NVIDIA 596.08).

Wall times, in microseconds, of release builds. Compare them on one machine only. *CPU scene* builds the scene of a screen, as each frame does (warm, 200 frames). *Text layout* lays a sample paragraph out at 600 px. *Offscreen frame* records the frame, waits for the GPU and reads the image back (40 frames, after the two that store glyphs and icons). See issue #30. *Join* and *Delete* run Object mode's operations over 1 000 selected paths of 10 000, each on a document of its own (5 runs); see issue #336. The *Node Graph* rows build that editor over 200 nodes in 1280 by 720: still, laid out anew (another document each frame), up close where fields show, and every node moving with G; see issue #405.

| Screen | Measure | Median (µs) | p95 (µs) | Max (µs) | Scene |
| --- | --- | ---: | ---: | ---: | --- |
| Settings › Theme | CPU scene | 677 | 1183 | 2391 | 253 rects, 1013 glyphs, 9 icons, 40 draws |
| Settings › Customisation | CPU scene | 132 | 217 | 606 | 16 rects, 204 glyphs, 14 icons, 18 draws |
| Settings › Keymaps | CPU scene | 212 | 294 | 432 | 57 rects, 397 glyphs, 34 icons, 18 draws |
| Settings › Inputs | CPU scene | 176 | 300 | 847 | 78 rects, 467 glyphs, 33 icons, 18 draws |
| Settings › Icons | CPU scene | 127 | 143 | 330 | 11 rects, 161 glyphs, 118 icons, 18 draws |
| Settings › Language | CPU scene | 94 | 157 | 555 | 14 rects, 281 glyphs, 9 icons, 24 draws |
| Gallery | CPU scene | 483 | 785 | 1160 | 272 rects, 1042 glyphs, 24 icons, 26 draws |
| Gallery, a token dragged | CPU scene | 778 | 1087 | 1254 |  |
| Gallery, the accent dragged | CPU scene | 1215 | 1486 | 1980 |  |
| Gallery, the background dragged | CPU scene | 7318 | 9810 | 11347 |  |
| 10 000 paths, 1 000 selected | Join | 4449698 | 5271724 | 5271724 |  |
| 10 000 paths, 1 000 selected | Delete | 5085010 | 5407491 | 5407491 |  |
| Node Graph, 200 nodes | CPU scene | 158 | 190 | 327 | 201 rects, 0 glyphs, 0 icons, 4 draws |
| Node Graph, 200 nodes laid out anew | CPU scene | 518 | 886 | 1043 | 201 rects, 0 glyphs, 0 icons, 4 draws |
| Node Graph, 200 nodes up close | CPU scene | 506 | 986 | 6431 | 191 rects, 913 glyphs, 8 icons, 35 draws |
| Node Graph, 200 nodes moved | CPU scene | 695 | 1006 | 1499 | 190 rects, 921 glyphs, 17 icons, 36 draws |
| Paragraph (Latin) | text layout | 42 | 54 | 333 |  |
| Paragraph (Japanese) | text layout | 10 | 10 | 213 |  |
| Settings › Theme | offscreen frame | 3281 | 3981 | 6211 |  |
| Settings › Customisation | offscreen frame | 2333 | 2913 | 3217 |  |
| Settings › Keymaps | offscreen frame | 2390 | 2758 | 3071 |  |
| Settings › Inputs | offscreen frame | 2485 | 3248 | 3459 |  |
| Settings › Icons | offscreen frame | 2510 | 3012 | 3442 |  |
| Settings › Language | offscreen frame | 2321 | 2766 | 3215 |  |
| Gallery | offscreen frame | 4230 | 5371 | 11465 |  |
| Node Graph, 200 nodes | offscreen frame | 3078 | 3656 | 4324 |  |

## Geometry

Stroke outlines in `koebi-geom`, within 1/16 of a unit, one stroker kept from stroke to stroke (11 runs after a warm-up). *Smooth strokes* are drawn paths of five cubics; *scribbles* have handles at random, full of loops and near cusps, where the offsets fold; *closed shapes* are ellipses and polygons stroked inside, exactly (the region between two offsets of the shape, by booleans). See issues #258 and #259.

| Geometry | Measure | Median (µs) | p95 (µs) | Max (µs) | Output |
| --- | --- | ---: | ---: | ---: | --- |
| 10 000 smooth strokes | outline, centered, round | 199770 | 227556 | 239205 | 300988 segments |
| 10 000 smooth strokes | outline, centered, miter | 199501 | 210138 | 232607 | 280988 segments |
| 10 000 smooth strokes | outline, right, miter | 122972 | 135246 | 152839 | 243083 segments |
| 10 000 scribbles | outline, centered, round | 451732 | 476820 | 479866 | 1998452 segments |
| 10 000 closed shapes | outline, inside, miter | 1271593 | 1323830 | 1354667 | 135809 segments |
| One long dashed curve | outline, round caps | 146942 | 162425 | 184615 | 177473 long, 17748 dashes, 108884 segments |
| A drawing by hand, 2000 points | fit within 0.5 | 3242 | 4393 | 4951 | 28 anchors |

## Document

Evaluation of `koebi-doc` into per-page programs (11 runs after a warm-up), on a page of 10 000 rectangles with a fill each: from nothing, then again with one evaluator that keeps its caches (see issue #261); then every object's world transform, the objects parented in chains of ten (see issue #336).

| Document | Measure | Median (µs) | p95 (µs) | Max (µs) | Output |
| --- | --- | ---: | ---: | ---: | --- |
| 10 000 objects | evaluate from nothing | 138363 | 145570 | 158240 | 10001 steps |
| 10 000 objects | evaluate again, nothing changed | 0 | 0 | 0 |  |
| 10 000 objects | one fill recolored, evaluated again | 5117 | 6233 | 7891 | 4 outputs computed |
| 10 000 objects | one object moved, evaluated again | 5153 | 5983 | 6341 | 3 outputs computed |
| 10 000 objects | every world transform, in chains of ten parents | 39559 | 48080 | 48707 | 2835 the farthest |

## Canvas

Views of `koebi-canvas` (11 runs after a warm-up), full HD, on the document above, all 10 000 objects in sight; then 500 groups blended in every mode; then 10 000 strokes one pixel wide. Times are the render and the GPU's work, waited for, unless a row says the CPU alone; no validation layers. Preparing outlines (an octave of zoom crossed, strokes in pixels at a new level) runs on the render thread for now. See issues #16 and #19.

| Canvas | Measure | Median (µs) | p95 (µs) | Max (µs) | Output |
| --- | --- | ---: | ---: | ---: | --- |
| 10 000 paths | first render, every cell prepared | 45448 | 48237 | 51054 | 10233 cells |
| 10 000 paths | still view, nothing recorded (CPU) | 0 | 0 | 0 |  |
| 10 000 paths | pan by 7 px, cells kept | 3183 | 3991 | 4586 | 0 outlines prepared |
| 10 000 paths | zoom sweep, 49 steps over 3 octaves and back | 2568 | 11529 | 64110 | 18481 outlines prepared |
| 10 000 paths | one object moved: evaluated and drawn | 7905 | 8160 | 8175 | 12 outlines prepared |
| 10 000 paths | one fill recolored: evaluated and drawn | 8980 | 9811 | 12234 | 0 outlines prepared |
| 10 000 paths | pick under the pointer, 2 px of tolerance (CPU) | 0 | 1 | 11 | 489 hits in 1 000 |
| 500 blended groups | first render, targets made | 27844 | 30413 | 31594 | 1 000 groups, 500 blended in a mode |
| 500 blended groups | pan by 7 px, targets pooled | 15171 | 15600 | 16253 |  |
| 500 blended groups | pan by 7 px, recording alone (CPU) | 5425 | 8176 | 8987 |  |
| 10 000 hairlines | first render, every stroke outlined | 241486 | 259978 | 268647 | 10000 outlined |
| 10 000 hairlines | zoom to the next level and back | 13280 | 18431 | 19725 | 8600 outlined |

## Start-up

`koebi --frames 1` to its exit, 5 runs: median 1146 ms, fastest 1085 ms (window, Vulkan, pipelines, fonts and the first frame).
