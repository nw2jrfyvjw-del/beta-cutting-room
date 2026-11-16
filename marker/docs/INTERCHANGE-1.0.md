# Trustworthy interchange: DXF-AAMA/ASTM and RUL round trips (1.0)

"The file opens" proves little. Since 1.0, BETA compares actual geometry and marks in
millimetres after a round trip, and lists every part of a drawing that BETA did
not import.

## What is checked

For each piece, `beta_marker_dxf::roundtrip_check` imports a file, writes it
again in the same units, imports that copy and compares:

| Item | Comparison |
|---|---|
| Cut line | Largest two-way distance between the outlines |
| Grain | Change of direction in degrees |
| Notches, drill holes, internal lines, sew lines, text anchors | Matched by kind; largest distance; counts must be equal |
| Seam allowance | Smallest and largest distance from the sew line to the cut line, before and after |
| Name, size, material, copies (normal and mirrored), fold line | Must be equal |

The regression fixtures in `testdata/dxf/roundtrip/` (CC BY 4.0, drawn by BETA
from formulas) are also compared with the drafted geometry, which an
independent writer put into the files. Tolerance: 0.001 mm.

BETA's own garment blocks (T-shirt, shirt, trouser, polo, kurta) are exported
from the pattern engine in every size, imported, and compared with the graded
pattern: cut line, grain, notches, drills and internal lines within 0.001 mm,
and the seam allowance (stitch line on AAMA layer 14) unchanged
(`pattern/crates/beta-pattern-core/tests/interchange.rs`).

## Results

Run on 2026-11-06 with `cargo run -p beta-marker-dxf --example roundtrip_report` (tolerance 0.001 mm; values in mm, scientific notation; 0.0e0 is exact):

| File | Units | Dialect | Pieces | With grain | Notches | Drills | Internal lines | Sew lines | Cut line vs drafted (mm) | Cut line round trip (mm) | Marks round trip (mm) | Allowance change (mm) | Not imported | Result |
|---|---|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---|---|
| rt-mm.dxf | Mm | aama | 3 | 3 | 8 | 5 | 4 | 3 | 2.8e-14 | 2.8e-14 | 5.3e-9 | 0.0e0 | 0 | pass |
| rt-inch.dxf | Inch | aama | 3 | 3 | 8 | 5 | 4 | 3 | 1.5e-9 | 1.7e-7 | 1.7e-7 | 6.6e-8 | 0 | pass |
| rt-cm.dxf | Cm | aama | 3 | 3 | 8 | 5 | 4 | 3 | 8.0e-14 | 5.7e-14 | 5.0e-8 | 0.0e0 | 0 | pass |
| rt-units-text-inch.dxf | Inch | aama | 3 | 3 | 8 | 5 | 4 | 3 | 1.5e-9 | 1.7e-7 | 1.7e-7 | 6.6e-8 | 0 | pass |
| rt-astm-mm.dxf | Mm | astm | 3 | 3 | 8 | 5 | 4 | 3 | 2.8e-14 | 2.8e-14 | 5.3e-9 | 0.0e0 | 0 | pass |
| rt-unsupported-mm.dxf | Mm | aama | 3 | 3 | 8 | 5 | 4 | 3 | 2.8e-14 | 2.8e-14 | 5.3e-9 | 0.0e0 | 5 (DIMENSION entity, ELLIPSE entity, HATCH entity, LINE in a piece, LWPOLYLINE outside any piece) | pass |
| rt-fold-mm.dxf | Mm | aama | 1 | 1 | 2 | 2 | 0 | 0 | 1.2e-13 | 1.2e-13 | 0.0e0 | — | 0 | pass |
| rt-graded-base-mm.dxf + rt-graded.rul | Mm | aama | 4 | 4 | 0 | 0 | 0 | 0 | 0.0e0 | 0.0e0 | 0.0e0 | — | 0 | pass |
| shirt-aama-mm.dxf | Mm | aama | 32 | 32 | 64 | 12 | 0 | 0 | — | 1.1e-13 | 0.0e0 | — | 0 | pass |
| trouser-aama-inch.dxf | Inch | aama | 20 | 20 | 40 | 0 | 0 | 0 | — | 1.1e-13 | 0.0e0 | — | 0 | pass |
| tee-astm-mm.dxf | Mm | astm | 12 | 12 | 24 | 0 | 0 | 0 | — | 1.1e-13 | 0.0e0 | — | 0 | pass |
| generic-polylines.dxf | Mm | generic | 2 | 2 | 0 | 0 | 1 | 0 | — | 0.0e0 | 0.0e0 | — | 0 | pass |
| grade-base-mm.dxf + grade-cumulative.rul | Mm | aama | 3 | 3 | 0 | 0 | 0 | 0 | — | 0.0e0 | 0.0e0 | — | 0 | pass |
| seamly/baseline-shirt-50.dxf | Mm | aama | 2 | 2 | 4 | 0 | 4 | 0 | — | 6.6e-9 | 5.5e-9 | — | 0 | pass |
| seamly/default-labels-shirt-front-back.dxf | Mm | aama | 2 | 2 | 4 | 0 | 4 | 0 | — | 6.6e-9 | 5.5e-9 | — | 0 | pass |
| seamly/hidden-grain-shirt-front-back.dxf | Mm | aama | 2 | 0 | 4 | 0 | 4 | 0 | — | 6.6e-9 | 5.5e-9 | — | 0 | pass |
| seamly/hidden-labels-shirt-front-back.dxf | Mm | aama | 2 | 2 | 4 | 0 | 4 | 0 | — | 6.6e-9 | 5.5e-9 | — | 0 | pass |
| seamly/shirt-50-r27.dxf | Mm | aama | 2 | 2 | 4 | 0 | 4 | 0 | — | 6.6e-9 | 5.5e-9 | — | 0 | pass |
| seamly/shirt-front-back-50.dxf | Mm | aama | 2 | 2 | 4 | 0 | 4 | 0 | — | 6.6e-9 | 5.5e-9 | — | 0 | pass |

Units: the unit the file was read in. "vs drafted" applies to the round-trip
fixtures only. "Not imported" lists the report rows; the pieces in that file
still import unchanged.

## Import report in the app

After a DXF opens in the marker editor, an Import report lists anything not
imported (entity, layer, count, what happened and what to do). Revisions and
imports > DXF check runs the full round trip in the browser (Rust WASM) for any
DXF, with an optional RUL rule table and a tolerance in mm.

## Limits

- A round trip shows that BETA reads back what it writes and that the reader
  matches geometry from an independent writer. It does not show that another
  CAD system reads BETA files the same way. No shareable files from other CAD
  systems are available; vendor files and specifications are not used.
- The RUL support is BETA's documented ASCII subset, not full standard or
  vendor-dialect compliance.
- Measure a printed piece before cutting.
