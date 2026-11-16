# DXF-AAMA/ASTM and RUL round-trip fixtures

Project BETA drew every shape in these files from simple formulas in
`crates/beta-marker-dxf/examples/make_roundtrip_fixtures.rs`. They contain no
vendor files, vendor specifications or factory patterns.

Copyright 2026 Project BETA contributors. The fixtures and `expected.json` are
licensed under **Creative Commons Attribution 4.0 International (CC BY 4.0)**.
Attribution: "Original round-trip exercises by Project BETA contributors, 2026,
CC BY 4.0." The generator is Apache-2.0, like the project code.

Rebuild from `marker/`:

```sh
cargo run -p beta-marker-dxf --example make_roundtrip_fixtures
cargo run -p beta-marker-dxf --example roundtrip_report
```

The generator writes the DXF text with its own small writer, not with the
crate's exporter, so the tests check the reader against geometry it did not
write. `expected.json` stores the drafted geometry in millimetres.

| File | What it checks |
|---|---|
| rt-mm.dxf | Front, sleeve, pocket in mm. Grain, slit and point notches, POINT and CIRCLE drills, internal lines (layers 8, 11), sew lines (layer 14) 10 mm inside the cut line, an annotation |
| rt-inch.dxf | The same pieces in inches (`$INSUNITS` 1 and `Units: ENGLISH`) |
| rt-cm.dxf | The same pieces in centimetres (`$INSUNITS` 5) |
| rt-units-text-inch.dxf | Inches given only by the AAMA `Units:` text, no header unit |
| rt-astm-mm.dxf | The same pieces marked as ASTM style |
| rt-unsupported-mm.dxf | The same pieces plus an ELLIPSE, a HATCH, a DIMENSION, a line on layer 5 and loose geometry outside any piece. The pieces must import unchanged and the report must list each unsupported item with its count |
| rt-fold-mm.dxf | A half back with a layer-6 fold line; it must unfold to the full piece with mirrored marks |
| rt-graded-base-mm.dxf + rt-graded.rul | A base M panel with five rule anchors and one unnumbered point; S, L and XL must match the drafted rule movement, with the unnumbered point moved by distance along the outline |

Tests (`src/roundtrip_tests.rs`) require:

- First import against the drafted geometry: cut lines, grain, notches, drills,
  internal lines and sew lines within 0.001 mm; seam allowance 10 mm.
- Export in the same units and import again: everything within 0.001 mm,
  including mark counts, texts, quantities, material and fold line.
- Export in inches, centimetres and millimetres from the same import: within 0.001 mm.
- A check that cannot fail proves nothing: moving one notch 0.5 mm or growing
  the outline 1 % must fail the comparison.
