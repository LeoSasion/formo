# Sheet composition and scale in Qt

[简体中文](../../composer-plan.md) · [Layer output](layers.md#10-sheets) · [Example projects](examples/README.md)

Open **File → Sheet composer** in the Qt desktop to lay out plans, elevations, sections and axonometric views of the same model. Sheets and scenes travel with the project. This page describes Qt behavior and scale calculations. See the [roadmap](../../../ROADMAP.md) for current priorities.

## Compose a sheet

1. Choose the page size, orientation and margins. The canvas uses millimetres on paper.
2. Place a model frame showing the current view, a saved scene or a standard view. Set a parallel projection and choose a scale such as 1:50, 1:100 or a custom ratio.
3. Add frames for other views, resize them with handles and align them with guides. Add a title block, images, a scale bar, text, dimensions and view titles. Each frame can show the layers of its own scene.
4. Export a PDF for one sheet, a multi-page PDF with individual page sizes, or a DXF in model units. Compare the drawings with the [fountain sheet](../../../examples/pileta-fuente-yanque.pdf).

## Check the scale

At 1:N, a frame H millimetres high spans `H × N / 1000` metres of the model. For parallel projection the camera distance equals half the model height divided by the tangent of half the field of view. Rendering uses the frame aspect ratio, then restores the camera, aspect and layer visibility.

A 1 m cube at 1:100 should have **10 mm** edges on paper. Rasterizing the PDF at 300 dpi gives `10 × 300 / 25.4 ≈ 118` pixels, with a tolerance of one pixel in the original check. Print at actual size with automatic page fitting disabled.

## Output options

| Output | What to check |
|---|---|
| Raster frame | Materials, shadows and images. At 300 dpi each paper millimetre covers about 11.81 pixels |
| Vector frame | Zoom into visible edges, profiles, sections and fills. Layer pen widths and cut patterns have separate settings |
| DXF R12 | Measure extents in the receiving application and check layers, line types and cut patterns. PDF uses paper measurements and DXF uses model units |

Top and bottom sheet views use an exact 90° projection to prevent double lines along walls. Screen overlays are distinct from sheet annotations. The frame determines output dimensions and scale independently of the live viewport.

## Implementation and original checks

Qt uses a `QGraphicsScene` canvas and `QPdfWriter`. See the [sheet model](../../../core/composition.py), [hidden-line processing](../../../core/hlr.py) and [DXF writer](../../../formats/dxf_out.py). During the C1–C4 scale checks the DXF extent of 9.144 m agreed with the scaled PDF measurement.
