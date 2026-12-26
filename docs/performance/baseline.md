# Performance baseline

Taken with `cargo xtask bench` on 2026-12-26 (windows x86_64), CPU Intel64 Family 6 Model 165 Stepping 2, GenuineIntel, GPU NVIDIA GeForce RTX 3060 Laptop GPU (Discrete, Vulkan 1.4.329, driver NVIDIA 596.08).

Wall times, in microseconds, of release builds. Compare them on one machine only. *CPU scene* builds the scene of a screen, as each frame does (warm, 200 frames). *Text layout* lays a sample paragraph out at 600 px. *Offscreen frame* records the frame, waits for the GPU and reads the image back (40 frames, after the two that store glyphs and icons). See issue #30. *Join*, *Delete* and *Apply All Transforms* run Object mode's operations over 1 000 selected paths of 10 000, each on a document of its own (5 runs), then *Delete* over 999 children of one path; see issues #336 and #422. The *Node Graph* rows build that editor over 200 nodes in 1280 by 720: still, laid out anew (another document each frame), up close where fields show, and every node moving with G; see issue #405.

| Screen | Measure | Median (µs) | p95 (µs) | Max (µs) | Scene |
| --- | --- | ---: | ---: | ---: | --- |
| Settings › Theme | CPU scene | 642 | 1117 | 1503 | 253 rects, 1013 glyphs, 9 icons, 40 draws |
| Settings › Customisation | CPU scene | 120 | 143 | 177 | 16 rects, 204 glyphs, 14 icons, 18 draws |
| Settings › Keymaps | CPU scene | 300 | 507 | 1239 | 57 rects, 397 glyphs, 34 icons, 18 draws |
| Settings › Inputs | CPU scene | 258 | 331 | 577 | 78 rects, 467 glyphs, 33 icons, 18 draws |
| Settings › Icons | CPU scene | 125 | 194 | 364 | 11 rects, 161 glyphs, 118 icons, 18 draws |
| Settings › Language | CPU scene | 88 | 149 | 272 | 14 rects, 281 glyphs, 9 icons, 24 draws |
| Gallery | CPU scene | 452 | 742 | 954 | 272 rects, 1042 glyphs, 24 icons, 26 draws |
| Gallery, a token dragged | CPU scene | 860 | 1265 | 1484 |  |
| Gallery, the accent dragged | CPU scene | 1353 | 1961 | 3095 |  |
| Gallery, the background dragged | CPU scene | 7275 | 8924 | 12243 |  |
| 10 000 paths, 1 000 selected | Join | 69630 | 74144 | 74144 |  |
| 10 000 paths, 1 000 selected | Delete | 26423 | 32394 | 32394 |  |
| 10 000 paths, 1 000 selected | Apply All Transforms | 29344 | 32919 | 32919 |  |
| 10 000 children of one path, 999 selected | Delete | 32162 | 35547 | 35547 |  |
| Node Graph, 200 nodes | CPU scene | 144 | 240 | 297 | 201 rects, 0 glyphs, 0 icons, 4 draws |
| Node Graph, 200 nodes laid out anew | CPU scene | 483 | 617 | 1066 | 201 rects, 0 glyphs, 0 icons, 4 draws |
| Node Graph, 200 nodes up close | CPU scene | 273 | 334 | 528 | 191 rects, 913 glyphs, 8 icons, 35 draws |
| Node Graph, 200 nodes moved | CPU scene | 507 | 650 | 1429 | 190 rects, 921 glyphs, 17 icons, 36 draws |
| Paragraph (Latin) | text layout | 23 | 25 | 54 |  |
| Paragraph (Japanese) | text layout | 9 | 9 | 198 |  |
| Settings › Theme | offscreen frame | 2791 | 3276 | 4210 |  |
| Settings › Customisation | offscreen frame | 2421 | 2730 | 3369 |  |
| Settings › Keymaps | offscreen frame | 2457 | 2770 | 2980 |  |
| Settings › Inputs | offscreen frame | 2620 | 3053 | 3335 |  |
| Settings › Icons | offscreen frame | 2526 | 3098 | 4297 |  |
| Settings › Language | offscreen frame | 2453 | 2839 | 2968 |  |
| Gallery | offscreen frame | 4825 | 5598 | 5941 |  |
| Node Graph, 200 nodes | offscreen frame | 3089 | 3561 | 4786 |  |

## Geometry

Stroke outlines in `koebi-geom`, within 1/16 of a unit, one stroker kept from stroke to stroke (11 runs after a warm-up). *Smooth strokes* are drawn paths of five cubics; *scribbles* have handles at random, full of loops and near cusps, where the offsets fold; *closed shapes* are ellipses and polygons stroked inside, exactly (the region between two offsets of the shape, by booleans). See issues #258 and #259.

| Geometry | Measure | Median (µs) | p95 (µs) | Max (µs) | Output |
| --- | --- | ---: | ---: | ---: | --- |
| 10 000 smooth strokes | outline, centered, round | 196907 | 201610 | 228494 | 300988 segments |
| 10 000 smooth strokes | outline, centered, miter | 188498 | 207824 | 209142 | 280988 segments |
| 10 000 smooth strokes | outline, right, miter | 114317 | 128564 | 134040 | 243083 segments |
| 10 000 scribbles | outline, centered, round | 450372 | 477969 | 490694 | 1998452 segments |
| 10 000 closed shapes | outline, inside, miter | 1343229 | 1362330 | 1365398 | 135809 segments |
| One long dashed curve | outline, round caps | 153806 | 170191 | 171278 | 177473 long, 17748 dashes, 108884 segments |
| A drawing by hand, 2000 points | fit within 0.5 | 3201 | 4675 | 5098 | 28 anchors |

## Document

Evaluation of `koebi-doc` into per-page programs (11 runs after a warm-up), on a page of 10 000 rectangles with a fill each: from nothing, then again with one evaluator that keeps its caches (see issue #261); then every object's world transform, the objects parented in chains of ten (see issue #336).

| Document | Measure | Median (µs) | p95 (µs) | Max (µs) | Output |
| --- | --- | ---: | ---: | ---: | --- |
| 10 000 objects | evaluate from nothing | 125532 | 132468 | 137737 | 10001 steps |
| 10 000 objects | evaluate again, nothing changed | 0 | 0 | 0 |  |
| 10 000 objects | one fill recolored, evaluated again | 3416 | 4340 | 4459 | 4 outputs computed |
| 10 000 objects | one object moved, evaluated again | 3303 | 3718 | 4159 | 3 outputs computed |
| 10 000 objects | every world transform, in chains of ten parents | 34109 | 34794 | 38997 | 2835 the farthest |

## Canvas

Views of `koebi-canvas` (11 runs after a warm-up), full HD, on the document above, all 10 000 objects in sight; then 500 groups blended in every mode; then 10 000 strokes one pixel wide. Times are the render and the GPU's work, waited for, unless a row says the CPU alone; no validation layers. Preparing outlines (an octave of zoom crossed, strokes in pixels at a new level) runs on the render thread for now. See issues #16 and #19.

| Canvas | Measure | Median (µs) | p95 (µs) | Max (µs) | Output |
| --- | --- | ---: | ---: | ---: | --- |
| 10 000 paths | first render, every cell prepared | 51650 | 59870 | 60712 | 10233 cells |
| 10 000 paths | still view, nothing recorded (CPU) | 0 | 0 | 0 |  |
| 10 000 paths | pan by 7 px, cells kept | 2980 | 3481 | 3610 | 0 outlines prepared |
| 10 000 paths | zoom sweep, 49 steps over 3 octaves and back | 2254 | 11804 | 61208 | 18481 outlines prepared |
| 10 000 paths | one object moved: evaluated and drawn | 8982 | 9605 | 10638 | 12 outlines prepared |
| 10 000 paths | one fill recolored: evaluated and drawn | 9602 | 10047 | 11178 | 0 outlines prepared |
| 10 000 paths | pick under the pointer, 2 px of tolerance (CPU) | 0 | 1 | 26 | 489 hits in 1 000 |
| 500 blended groups | first render, targets made | 26852 | 32019 | 32951 | 1 000 groups, 500 blended in a mode |
| 500 blended groups | pan by 7 px, targets pooled | 15664 | 18773 | 22772 |  |
| 500 blended groups | pan by 7 px, recording alone (CPU) | 6680 | 9348 | 10602 |  |
| 10 000 hairlines | first render, every stroke outlined | 240241 | 250635 | 254488 | 10000 outlined |
| 10 000 hairlines | zoom to the next level and back | 13432 | 15075 | 20417 | 8600 outlined |

## Start-up

`koebi --frames 1` to its exit, 5 runs: median 1175 ms, fastest 1156 ms (window, Vulkan, pipelines, fonts and the first frame).
