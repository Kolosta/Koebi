# Performance baseline

Taken with `cargo xtask bench` on 2026-12-29 (windows x86_64), CPU Intel64 Family 6 Model 165 Stepping 2, GenuineIntel, GPU NVIDIA GeForce RTX 3060 Laptop GPU (Discrete, Vulkan 1.4.329, driver NVIDIA 596.08).

Wall times, in microseconds, of release builds. Compare them on one machine only. *CPU scene* builds the scene of a screen, as each frame does (warm, 200 frames). *Text layout* lays a sample paragraph out at 600 px. *Offscreen frame* records the frame, waits for the GPU and reads the image back (40 frames, after the two that store glyphs and icons). See issue #30. *Join*, *Delete* and *Apply All Transforms* run Object mode's operations over 1 000 selected paths of 10 000, each on a document of its own (5 runs), then *Delete* over 999 children of one path; see issues #336 and #422. The *Node Graph* rows build that editor over 200 nodes in 1280 by 720, among them five uses of node groups, ten objects showing their live previews and five Preview nodes: still, laid out anew (another document each frame), up close where fields and the previews' pictures show, then also giving the previews what the document gives as the window does each frame, and every node moving with G; see issues #405 and #421. Then ten times as many nodes of each sort, shown at 100 %, 25 % and 5 %, every node drawn whole (ADR 0041); see issue #519.

| Screen | Measure | Median (µs) | p95 (µs) | Max (µs) | Scene |
| --- | --- | ---: | ---: | ---: | --- |
| Settings › Theme | CPU scene | 694 | 1112 | 1740 | 253 rects, 1013 glyphs, 9 icons, 12 draws |
| Settings › Customisation | CPU scene | 130 | 184 | 1138 | 16 rects, 204 glyphs, 14 icons, 9 draws |
| Settings › Keymaps | CPU scene | 194 | 278 | 604 | 58 rects, 409 glyphs, 35 icons, 9 draws |
| Settings › Inputs | CPU scene | 211 | 336 | 1068 | 78 rects, 467 glyphs, 33 icons, 9 draws |
| Settings › Icons | CPU scene | 146 | 186 | 396 | 11 rects, 161 glyphs, 120 icons, 9 draws |
| Settings › Language | CPU scene | 106 | 127 | 463 | 14 rects, 281 glyphs, 9 icons, 9 draws |
| Gallery | CPU scene | 543 | 1121 | 2816 | 272 rects, 1042 glyphs, 24 icons, 11 draws |
| Gallery, a token dragged | CPU scene | 839 | 1156 | 1556 |  |
| Gallery, the accent dragged | CPU scene | 1265 | 1503 | 2204 |  |
| Gallery, the background dragged | CPU scene | 6893 | 7965 | 15448 |  |
| 10 000 paths, 1 000 selected | Join | 61607 | 64140 | 64140 |  |
| 10 000 paths, 1 000 selected | Delete | 24831 | 25990 | 25990 |  |
| 10 000 paths, 1 000 selected | Apply All Transforms | 27785 | 29496 | 29496 |  |
| 10 000 children of one path, 999 selected | Delete | 32110 | 34766 | 34766 |  |
| Node Graph, 200 nodes | CPU scene | 408 | 510 | 708 | 8983 rects, 17152 glyphs, 114 icons, 11 draws |
| Node Graph, 200 nodes laid out anew | CPU scene | 5600 | 10082 | 24115 | 8983 rects, 17152 glyphs, 114 icons, 11 draws |
| Node Graph, 200 nodes up close | CPU scene | 401 | 1014 | 1688 | 551 rects, 720 glyphs, 6 icons, 10 draws |
| Node Graph, 200 nodes up close, previews given | CPU scene | 444 | 768 | 1622 | 551 rects, 720 glyphs, 6 icons, 10 draws |
| Node Graph, 200 nodes moved | CPU scene | 666 | 1080 | 1540 | 556 rects, 766 glyphs, 15 icons, 11 draws |
| Node Graph, 2 000 nodes at 100 % | CPU scene | 586 | 1009 | 1512 | 94 rects, 424 glyphs, 4 icons, 9 draws |
| Node Graph, 2 000 nodes at 25 % | CPU scene | 491 | 710 | 838 | 752 rects, 1770 glyphs, 12 icons, 9 draws |
| Node Graph, 2 000 nodes at 5 % | CPU scene | 590 | 860 | 1648 | 3610 rects, 8148 glyphs, 54 icons, 9 draws |
| Paragraph (Latin) | text layout | 23 | 30 | 67 |  |
| Paragraph (Japanese) | text layout | 9 | 15 | 214 |  |
| Settings › Theme | offscreen frame | 2742 | 3352 | 3620 |  |
| Settings › Customisation | offscreen frame | 2443 | 2917 | 3083 |  |
| Settings › Keymaps | offscreen frame | 2412 | 2862 | 3265 |  |
| Settings › Inputs | offscreen frame | 2626 | 3263 | 4129 |  |
| Settings › Icons | offscreen frame | 2817 | 3479 | 5518 |  |
| Settings › Language | offscreen frame | 2834 | 3987 | 4810 |  |
| Gallery | offscreen frame | 4734 | 5472 | 15292 |  |
| Node Graph, 200 nodes | offscreen frame | 5594 | 6455 | 6596 |  |

## Geometry

Stroke outlines in `koebi-geom`, within 1/16 of a unit, one stroker kept from stroke to stroke (11 runs after a warm-up). *Smooth strokes* are drawn paths of five cubics; *scribbles* have handles at random, full of loops and near cusps, where the offsets fold; *closed shapes* are ellipses and polygons stroked inside, exactly (the region between two offsets of the shape, by booleans). See issues #258 and #259.

| Geometry | Measure | Median (µs) | p95 (µs) | Max (µs) | Output |
| --- | --- | ---: | ---: | ---: | --- |
| 10 000 smooth strokes | outline, centered, round | 217645 | 233650 | 244665 | 300988 segments |
| 10 000 smooth strokes | outline, centered, miter | 194880 | 218293 | 231152 | 280988 segments |
| 10 000 smooth strokes | outline, right, miter | 116480 | 122812 | 139193 | 243083 segments |
| 10 000 scribbles | outline, centered, round | 445123 | 449943 | 456197 | 1998452 segments |
| 10 000 closed shapes | outline, inside, miter | 1068392 | 1091034 | 1147888 | 135809 segments |
| One long dashed curve | outline, round caps | 122661 | 133169 | 133858 | 177473 long, 17748 dashes, 108884 segments |
| A drawing by hand, 2000 points | fit within 0.5 | 2780 | 2824 | 3584 | 28 anchors |

## Document

Evaluation of `koebi-doc` into per-page programs (11 runs after a warm-up), on a page of 10 000 rectangles with a fill each: from nothing, then again with one evaluator that keeps its caches (see issue #261); then every object's world transform, the objects parented in chains of ten (see issue #336).

| Document | Measure | Median (µs) | p95 (µs) | Max (µs) | Output |
| --- | --- | ---: | ---: | ---: | --- |
| 10 000 objects | evaluate from nothing | 120205 | 133499 | 146850 | 10001 steps |
| 10 000 objects | evaluate again, nothing changed | 0 | 0 | 0 |  |
| 10 000 objects | one fill recolored, evaluated again | 3452 | 4041 | 8450 | 4 outputs computed |
| 10 000 objects | one object moved, evaluated again | 3434 | 4118 | 4241 | 3 outputs computed |
| 10 000 objects | every world transform, in chains of ten parents | 41116 | 42240 | 43427 | 2835 the farthest |

## Canvas

Views of `koebi-canvas` (11 runs after a warm-up), full HD, on the document above, all 10 000 objects in sight; then 500 groups blended in every mode; then 10 000 strokes one pixel wide. Times are the render and the GPU's work, waited for, unless a row says the CPU alone; no validation layers. Preparing outlines (an octave of zoom crossed, strokes in pixels at a new level) runs on the render thread for now. See issues #16 and #19.

| Canvas | Measure | Median (µs) | p95 (µs) | Max (µs) | Output |
| --- | --- | ---: | ---: | ---: | --- |
| 10 000 paths | first render, every cell prepared | 45747 | 47476 | 47651 | 10233 cells |
| 10 000 paths | still view, nothing recorded (CPU) | 0 | 0 | 0 |  |
| 10 000 paths | pan by 7 px, cells kept | 2812 | 3070 | 3286 | 0 outlines prepared |
| 10 000 paths | zoom sweep, 49 steps over 3 octaves and back | 2216 | 11164 | 72903 | 18481 outlines prepared |
| 10 000 paths | one object moved: evaluated and drawn | 7704 | 9680 | 10062 | 12 outlines prepared |
| 10 000 paths | one fill recolored: evaluated and drawn | 7476 | 7906 | 7923 | 0 outlines prepared |
| 10 000 paths | pick under the pointer, 2 px of tolerance (CPU) | 0 | 1 | 1834 | 489 hits in 1 000 |
| 500 blended groups | first render, targets made | 28260 | 29500 | 30800 | 1 000 groups, 500 blended in a mode |
| 500 blended groups | pan by 7 px, targets pooled | 15912 | 16472 | 18541 |  |
| 500 blended groups | pan by 7 px, recording alone (CPU) | 8243 | 9153 | 9461 |  |
| 500 blended groups | resized by 1 px, target kept | 15139 | 17087 | 18754 |  |
| 500 blended groups | resized by 1 px, target made anew | 20414 | 21319 | 21759 | what every resize did before |
| 10 000 hairlines | first render, every stroke outlined | 240478 | 253022 | 272323 | 10000 outlined |
| 10 000 hairlines | zoom to the next level and back | 12322 | 12746 | 13080 | 8600 outlined |

## Start-up

`koebi --frames 1` to its exit, 5 runs: median 1146 ms, fastest 1114 ms (window, Vulkan, pipelines, fonts and the first frame).
