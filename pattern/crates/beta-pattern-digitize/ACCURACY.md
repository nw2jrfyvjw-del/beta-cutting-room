# Synthetic accuracy report

Measured 19 October 2026 on the shared Windows x86-64 development machine,
Rust `1.98.1 (48a229cea 2026-09-01)`. The digitizer package was compiled with
optimization level 3 in the dev profile. No physical camera or printer was
used. These results establish a reproducible synthetic regression, not a
factory accuracy guarantee.

## Results

Every input is a **4000 × 3000 JPEG (12 MP)**. The target is landscape A3,
420 × 297 mm, with 14 original BETA square codes. Rectification uses
0.5 mm/pixel, followed by 0.25 mm polygon simplification. All six scans found
14 codes, retaining all 56 corner correspondences.

| FreeSewing outline | Photo | Mean error, mm | Maximum error, mm | Area error, % | Notches | False notches | Processing, s |
|---|---|---:|---:|---:|---:|---:|---:|
| Bella back | Scan-like | 0.064 | 0.838 | 0.017 | 2/2 | 0 | 2.387 |
| Bella back | Phone-like | 0.059 | 0.655 | 0.017 | 2/2 | 0 | 1.434 |
| Bella front side dart | Scan-like | 0.049 | 0.832 | 0.009 | 2/2 | 0 | 2.608 |
| Bella front side dart | Phone-like | 0.045 | 0.860 | 0.012 | 2/2 | 0 | 2.242 |
| Bella sleeve | Scan-like | 0.090 | 1.125 | 0.201 | 2/2 | 0 | 1.751 |
| Bella sleeve | Phone-like | 0.074 | 1.079 | 0.118 | 2/2 | 0 | 2.532 |

All six meet **mean < 1 mm and sampled maximum < 2 mm**. The inserted drill
dot was found in all six. Grain angle error was at most 0.0061 degrees.
The notch result is 12/12 (100%) with zero false positives **on this small
synthetic set**. It does not measure handwritten annotations or worn paper.

Processing time includes marker detection, lens fitting when enabled,
rectification, segmentation, contours, mark recognition, and overlay creation.
It excludes file decoding/writing and synthetic-photo generation. Times vary
with other work on the same computer. The algorithm is single-threaded;
`CARGO_BUILD_JOBS=2` limits build work, not scan execution.

## Photo construction and scoring

The source is the first three pieces in
`marker/testdata/open/freesewing/bella-M.job.json`. The outlines are MIT,
copyright Joost De Cock and FreeSewing contributors. Each is scaled to fit
the A3 working area: back **0.475154×**, front **0.440748×**, sleeve **0.322951×**.
Their tested heights are 197 mm. Full-size garment pieces generally require
a larger tiled target or table border; those have not had an accuracy trial.

Each source receives an independently specified 3 mm-deep, 4 mm-wide physical
V cut on a long edge, a 4 mm drawn tick, a 2.6 mm drill dot, and a 0.65 mm-wide
grain line. The paper is rendered at 8 pixels/mm on the original target.
The camera image is inverse-warped from that scene, illuminated, given seeded
noise, blurred, saved as JPEG, and decoded by the actual scan entry point.

- **Scan-like:** frontal quadrilateral; Gaussian blur sigma 0.4 photo pixels;
  uniform noise ±1 intensity level; smooth illumination loss parameter 0.08;
  zero radial distortion; lens fitting disabled.
- **Phone-like:** oblique quadrilateral at normalized corners
  `(0.080,0.130), (0.915,0.060), (0.955,0.880), (0.105,0.940)`;
  blur sigma 0.9 pixels; noise ±4 levels; illumination loss parameter 0.28;
  radial `k1=0.035`; lens fitting enabled. It recovered `k1=0.035`.
- Noise seed is 42. Lighting combines a spatial gradient and a low-frequency
  sinusoidal variation. This is uneven light, not a simulated sharp fold shadow.
- Mean and maximum distances sample both polygons at no more than 0.5 mm
  along each edge, measuring nearest-segment distance to the other polygon.
  No alignment or scale correction is applied after recovery.
- The maximum is a sampled symmetric contour distance, not a proven continuous
  Hausdorff bound. Area error is absolute relative error. Notches match
  one-to-one within 2 mm of their true positions, with extra candidates counted
  separately. Drill centres use the same 2 mm matching radius.

Calibration reprojection RMS was 0.816 pixels for scan-like cases and 0.699
pixels for phone-like cases. A low calibration RMS alone cannot detect a wrong
print scale, non-flat paper, or an incorrectly spaced target assembly.

## Reproduce

From `pattern/`, with `BETA_DATA_DIR` set to the caller's external data directory:

```powershell
$env:CARGO_TARGET_DIR="$env:BETA_DATA_DIR/cargo-target/digitize"
$env:CARGO_BUILD_JOBS='2'
cargo test --workspace
cargo clippy --workspace --all-targets
cargo build --package beta-pattern-digitize --bin beta-digitize --config 'profile.dev.package.beta-pattern-digitize.opt-level=3'
& "$env:CARGO_TARGET_DIR/debug/beta-digitize.exe" benchmark --input '../marker/testdata/open/freesewing/bella-M.job.json' --output-dir "$env:BETA_DATA_DIR/datasets/digitize/bella"
```

The data directory contains six JPEG photos, six overlays, true/recovered JSON
geometry, the printable target and its manifest, and complete `accuracy.json`
measurements. Large assets are deliberately excluded from git. The benchmark
returns a nonzero status if any outline misses the 1 mm mean / 2 mm maximum goal.
Notch/drill/grain measurements are reported, rather than hidden behind that gate.

## Validation and remaining work

- `cargo test --workspace`: **9 tests passed**; binary and doc-test targets pass.
  Tests cover RANSAC outliers, degenerate calibration, radial inversion/fitting,
  rotated codes, payload corruption, duplicate IDs, invalid options, contour
  separation, multiple pieces, manual grain, border rejection, and a degraded
  synthetic photo with scored outline, drill, notch, and grain recovery.
- `cargo clippy --workspace --all-targets`: **passed with no warnings**.
- CLI smoke checks: A3 PDF/SVG; 2 × 2 A2 tiled PDF; 4 × 6 A3 table-border PDF;
  JPEG scan with overlay, metric image, report, manual grain and a 1500 mm job.
- Poppler identified A3 pages as 1190.55 × 841.89 points and A2 pages as
  1683.78 × 1190.55 points. The A2 target has four pages; the table target emits
  only its sixteen perimeter pages. First-page renders were visually checked
  for scale layout, code visibility, checker border, and printable labels.

Next validation should use ruler-measured physical paper on a checked printer,
several phone models, actual drill holes and slit cuts, shadows, text near
edges, mixed paper/card colours, and multiple pieces on large assembled boards.
Folds and wrinkles violate the planar model. White-on-white and overlapping
pieces are unsupported. Very narrow cuts can be closed by the ink-bridging
step. Text can still look like marks; these six clean examples do not establish
production mark-recognition precision. See [README.md](README.md) for operator
instructions and the complete limitations.

No shared contract changes are needed. The maintainer must regenerate the workspace
lockfile after merging; it is deliberately not included in this commit.


# Quick Marker phone path: 20 October 2026

These are **synthetic** measurements from the new bounded Quick Marker API,
not real phone photographs. The older table above is the original target-only
path and remains a separate baseline. Inputs below are 4000 x 3000 JPEG (12 MP),
decoded by `quick::scan_bytes`, then reduced to a 2000 pixel long edge.
Processing includes decode, segmentation, assist and PNG overlay encoding.
It does not include TypeScript JSON transfer or photo rendering.

Same three MIT FreeSewing Bella outlines as above. A4 scenes place the actual
210 x 297 mm reference on an 800 x 600 mm dark textured floor beside one piece.
The piece is scaled to fit 330 x 420 mm. Its left edge is 110 mm from the sheet's
right edge; far edges extend several hundred mm beyond it. Target scenes still
scale each piece to the A3 working area, about 197 mm high. **The two modes do
not test equal physical piece sizes**; do not read this as a controlled ranking
of their absolute performance on full garment pieces.

Coordinates are compared directly against independent renderer truth, using
bidirectional samples every 0.5 mm. No translation, rotation or rescaling is
fitted to the recovered outline. All 18 scans found one piece and the expected
reference. Raw measurements, including warnings, are in `QUICK-ACCURACY.json`.

## A4 mode

| Piece | Photo case | Mean mm | Sampled max mm | Area error % | Native seconds |
|---|---|---:|---:|---:|---:|
| back | frontal | 0.096 | 0.317 | 0.036 | 0.826 |
| back | perspective-shadow-texture | 0.120 | 0.564 | 0.047 | 0.915 |
| back | blur-brown | 0.643 | 1.631 | 0.606 | 0.909 |
| back | radial-lens | 3.725 | 11.163 | 5.135 | 0.766 |
| frontSideDart | frontal | 0.070 | 0.363 | 0.061 | 0.875 |
| frontSideDart | perspective-shadow-texture | 0.108 | 0.537 | 0.105 | 1.003 |
| frontSideDart | blur-brown | 0.537 | 1.672 | 0.831 | 1.160 |
| frontSideDart | radial-lens | 3.707 | 13.652 | 6.538 | 1.114 |
| sleeve | frontal | 0.084 | 0.397 | 0.038 | 1.118 |
| sleeve | perspective-shadow-texture | 0.107 | 0.388 | 0.048 | 1.061 |
| sleeve | blur-brown | 0.629 | 1.521 | 0.777 | 1.111 |
| sleeve | radial-lens | 3.225 | 8.509 | 4.887 | 1.065 |

The nine cases without lens distortion meet the proposed mean < 1 mm / sampled
max < 2 mm engineering target. The three radial-distortion cases **fail** it.
One plain sheet supplies no lens calibration; errors reach **13.652 mm** here.
The returned `expectedErrorMm` models corner sampling, distance from the sheet
and perspective only. These lens errors exceed it. It is not a statistical
confidence bound and cannot account for curled paper, wrinkles or height offsets.
Use the BETA target and physical checks when accuracy matters.

- Frontal: blur sigma 0.5 photo pixels, smooth lighting loss 0.08, noise +/-1.
- Perspective/shadow/texture: quadrilateral corners `(0.05,0.10), (0.93,0.04),
  (0.97,0.92), (0.08,0.96)` of the photo; sigma 1.2; lighting loss 0.40;
  seeded noise +/-5. Background has fine crossed sinusoidal cloth texture.
  A smooth localized shadow crosses the piece; this is not every kind of hard shadow.
- Blur/brown: same perspective; paper intensity 185 rather than 231; sigma 3.0;
  lighting loss 0.30; noise +/-4.
- Radial lens: same perspective; k1=0.035; sigma 0.9; lighting loss 0.28;
  noise +/-4. This mode deliberately does not fit a radial coefficient.
- World renderer uses 4 pixels/mm and inverse projective sampling. Noise seed 42.
- The A4 shape itself is 242 grey on a nominal 38-grey floor. This controlled
  contrast does not establish performance on worn cards, glossy paper or busy floors.

## BETA target through Quick Marker

| Piece | Photo case | Mean mm | Sampled max mm | Area error % | Native seconds |
|---|---|---:|---:|---:|---:|
| back | frontal | 0.045 | 0.655 | 0.032 | 0.638 |
| back | phone | 0.050 | 0.655 | 0.050 | 0.783 |
| frontSideDart | frontal | 0.065 | 0.865 | 0.007 | 0.913 |
| frontSideDart | phone | 0.061 | 0.856 | 0.071 | 0.953 |
| sleeve | frontal | 0.048 | 1.025 | 0.034 | 0.964 |
| sleeve | phone | 0.049 | 1.094 | 0.065 | 1.005 |

All six target cases meet the same engineering target. The phone cases use
k1=0.035 and fit it using the BETA tags. These use the original target renderer
(8 pixels/mm, dark marks and printed codes), with the PhotoOptions defaults
except the stated front/phone perspective and radial setting. Detection sees the
downsampled photo. There is still no physical-camera or printer validation.

## Assist and reproduction

The shape classifier scores **17/78 (21.79%)** with whole styles held out; this
is below the global majority-class baseline. All name suggestions are low
confidence. See `model/MODEL.md` and `model/evaluation.json`, including per-class
counts, duplicate exclusions and the important limits of this very small sample.
Symmetry, mirror pairing, duplicate checks and grain fallback are geometry
heuristics with unit tests; they have no measured real-photo precision yet.

From the repository root, with your own `CARGO_TARGET_DIR` and three build jobs:

```sh
cargo run --manifest-path pattern/Cargo.toml -p beta-pattern-digitize \
  --example quick_benchmark --config 'profile.dev.package.beta-pattern-digitize.opt-level=3' \
  -- marker/testdata/open/freesewing/bella-M.job.json \
  pattern/crates/beta-pattern-digitize/tmp/full
```

`--quick` selects 1600 x 1200 input for iteration; it is not the table above.
Large generated JPEG/PNG files are ignored under the crate's `tmp/` directory.
Runtime varies on the shared i9-11900H laptop. Native scans above take
0.638-1.160 seconds. Browser/WASM timings and memory are reported in
`QUICK-MARKER-API.md` after the headless WASM check. Phone timing is only an
estimate until an actual phone run is made.

Follow `REAL-PHOTO-TEST.md` for the ten-photo physical test. A4-shaped pattern
pieces remain ambiguous; inspect the highlighted reference or select its corners.
Two sheets provide a consistency check, not a full two-reference lens calibration.
Touching/overlapping pieces and arbitrary interior shadows can still merge or
split outlines; the engine warns heuristically and never claims automatic repair.


The final RGB WASM run took 4.00 s cold and 3.41-3.61 s warm. Its linear memory
high-water mark was 140.1 MiB; total Node peak was 288.4 MB. See
`WASM-PERFORMANCE.json`. This is one synthetic RGB JPEG, not an entire phone
browser memory guarantee. A mid-range phone estimate is 10-25 s for a comparable
photo, pending physical testing. The geometry benchmark above used grayscale JPEG
encoding; the separate RGB fixture was used to test decoder memory realistically.

The new Quick API leaves grain unaccepted even when a drawn line is detected.
Consequently the raw contour benchmark's `grain_error_deg` can be null; that is
not a measured grain-recognition failure. The drawn-line regression checks its
candidate and visible blue overlay, while the old target-only benchmark above
still reports accepted native grain-angle measurements. No real-photo grain,
notch or drill precision is claimed for Quick mode.

# 1.0: synthetic phone-photo set, before and after (6 November 2026)

**Synthetic only.** These photos are rendered, not taken. They show what the
software does on controlled, realistic-looking inputs. **Real-photo accuracy
still needs real factory photos** (`REAL-PHOTO-TEST.md`), measured paper and an
agreed factory tolerance. Nothing here is a guarantee for a real phone.

## Set

`src/photo_sim.rs` renders 60 scenes (4000 x 3000 JPEG): the first three MIT
FreeSewing Bella M pieces at **full size** (back 242 x 415 mm, front 644 x 447 mm,
sleeve 330 x 610 mm) beside a reference sheet on a dark textured cloth. Each piece
has a 4 x 3 mm V notch, a drill hole and an inked grain line. The camera is a
pinhole with a 26 mm-equivalent lens, moved back until the scene fits, with tilt,
turn and roll; radial lens terms (k1 0.008 by default); a curled-sheet mesh that
keeps paper length; paper fibre and cloth weave texture; light gradient,
vignetting and soft shadows; Gaussian blur; shot and read noise; JPEG.

Conditions (A4 sheet, all three pieces): overhead (3°), tilt 10/20/30/40°, lens
(k1 0.03, k2 0.005), shadow over a third of the piece, shadow over half the
sheet, curl 3 mm and 10 mm, blur sigma 2 and 4.5 px, dim + noisy + JPEG 62,
brown paper. A3, Letter and the BETA calibration sheet: overhead and 20° tilt.

Regenerate and score (release build; set and results stay outside git):

```sh
cargo run --release -p beta-pattern-digitize --example sim_generate --   ../marker/testdata/open/freesewing/bella-M.job.json "$BETA_DATA_DIR/datasets/digitize10/full"
cargo run --release -p beta-pattern-digitize --example sim_evaluate --   "$BETA_DATA_DIR/datasets/digitize10/full" after.json after
```

`sim_evaluate` uses only `quick::scan_bytes` and JSON, so the **same file** was
built against the 0.9 base (`b09645e`) for the "before" column. The 0.9 code reads
A4 only; other sheets count as failures before.

## Scoring

Coordinates are the scan's own frame (reference sheet axes, mm). The reported
sheet corners identify which true corner is which; no fitting, rotation or
rescaling of the recovered outline is applied. **Landmarks** are the sharp
corners of each piece (turning at least 30°): the intersection of lines fitted
4-16 mm along both sides, built the same way on the truth and on the recovered
outline. Errors are reported **in both directions**: x across the sheet, y along
it. **Length / width spans** are the distances between the two landmarks farthest
apart in y and in x (what a tape check measures); the error is recovered minus
true length. **Outline** is the symmetric sampled distance every 0.5 mm.
"Operator corners" taps the four true corners with up to 10 px of random error.

## Summary

| Mode | Scenes failed | Landmark x mean / p95 mm | Landmark y mean / p95 mm | Landmarks within 2 mm | Length / width span mean error mm | Outline mean mm |
|---|---|---|---|---|---|---|
| Automatic, A4 only (comparable) | 3 → 3 | 1.56 / 5.13 → **0.46 / 1.74** | 0.92 / 3.32 → **0.31 / 0.94** | 71 % → **95 %** | 2.21 / 2.43 → **0.76 / 0.80** | 1.02 → **0.32** |
| Automatic, all sheets | 21 → 3 | → **0.39 / 1.59** | → **0.27 / 0.80** | → **97 %** | → **0.61 / 0.67** | → **0.28** |
| Operator corners, A4 | 0 → 0 | 7.09 / 24.46 → **0.54 / 2.04** | 4.99 / 18.04 → **0.30 / 0.83** | 12 % → **95 %** | 9.51 / 14.03 → **0.54 / 0.77** | 6.97 → **0.34** |
| Operator corners, all sheets | 18 → 0 | → **0.52 / 1.91** | → **0.29 / 0.83** | → **95 %** | → **0.54 / 0.78** | → **0.31** |

The three automatic failures are the shadow-over-sheet scenes ("No clear A4 sheet
found"); with operator corners they read and are **rejected** with the shadow
reason. The largest gains come from (1) the lens term found from the straight
sheet edges, which removes the scale growth towards the photo corners (lens case
worst landmark 28 mm → 0.7 mm), and (2) refining corners onto the measured edges
(operator taps no longer need to be exact).

## Tables

### Automatic sheet detection — A4 sheet only (comparable: 0.9 reads only A4)

| Condition | Scenes | Failed (before → after) | Landmark x mean / p95 mm | Landmark y mean / p95 mm | Worst landmark mm | Length span mean / max mm | Width span mean / max mm | Outline mean mm |
|---|---:|---:|---|---|---|---|---|---|
| overhead | 3 | 0 → 0 | 1.31/3.83 → **0.15/0.38** | 0.77/1.67 → **0.14/0.38** | 5.7 → **0.5** | 1.42/2.0 → **0.05/0.1** | 2.40/5.0 → **0.26/0.4** | 0.83 → **0.11** |
| tilt10 | 3 | 0 → 0 | 0.82/2.25 → **0.79/2.98** | 0.54/1.30 → **0.29/0.69** | 3.4 → **4.5** | 1.70/3.8 → **1.13/3.1** | 1.48/2.7 → **1.57/4.6** | 0.63 → **0.36** |
| tilt20 | 3 | 0 → 0 | 1.68/5.30 → **0.49/1.62** | 0.93/1.63 → **0.35/0.96** | 7.6 → **2.7** | 3.08/8.3 → **0.98/2.1** | 2.95/6.6 → **1.18/3.1** | 0.99 → **0.28** |
| tilt30 | 3 | 0 → 0 | 1.12/3.21 → **0.29/0.98** | 0.54/1.14 → **0.22/0.49** | 3.9 → **1.1** | 1.25/1.8 → **0.33/0.8** | 1.67/3.4 → **0.43/0.9** | 0.67 → **0.18** |
| tilt40 | 3 | 0 → 0 | 0.68/1.63 → **0.34/0.83** | 0.38/1.11 → **0.23/0.67** | 1.9 → **1.1** | 0.81/1.2 → **0.49/1.1** | 1.19/2.0 → **0.64/1.0** | 0.48 → **0.29** |
| lens | 3 | 0 → 0 | 4.64/18.60 → **0.18/0.28** | 3.79/12.80 → **0.18/0.38** | 28.4 → **0.7** | 11.61/29.9 → **0.41/0.6** | 6.88/13.5 → **0.40/0.8** | 3.34 → **0.12** |
| shadow-piece | 3 | 0 → 0 | 1.37/2.75 → **0.37/0.85** | 0.64/1.43 → **0.32/0.71** | 4.7 → **1.2** | 1.66/4.4 → **0.77/1.2** | 1.77/2.6 → **0.71/1.6** | 1.00 → **0.30** |
| shadow-sheet | 3 | 3 → 3 | –/– → **–/–** | –/– → **–/–** | – → **–** | –/– → **–/–** | –/– → **–/–** | – → **–** |
| curl-small | 3 | 0 → 0 | 2.75/6.25 → **1.49/2.23** | 0.83/2.36 → **0.61/2.55** | 8.1 → **3.0** | 1.23/1.9 → **1.70/4.1** | 2.73/5.6 → **1.14/2.6** | 1.59 → **1.01** |
| curl-large | 3 | 0 → 0 | 1.03/2.78 → **0.52/1.09** | 0.71/1.70 → **0.68/1.49** | 4.2 → **2.1** | 1.15/2.3 → **1.55/2.2** | 1.71/3.7 → **0.96/1.1** | 0.74 → **0.56** |
| blur | 3 | 0 → 0 | 1.49/4.91 → **0.33/0.92** | 0.86/1.70 → **0.26/0.65** | 7.0 → **1.4** | 1.31/1.7 → **0.61/1.3** | 2.72/6.2 → **0.82/1.6** | 0.92 → **0.25** |
| blur-strong | 3 | 0 → 0 | 1.31/3.69 → **0.52/1.33** | 0.80/2.03 → **0.32/0.91** | 5.6 → **2.3** | 1.05/1.2 → **0.81/1.7** | 2.46/5.1 → **1.21/2.1** | 0.83 → **0.38** |
| dim-noisy-jpeg | 3 | 0 → 0 | 1.45/4.16 → **0.21/0.39** | 0.84/1.49 → **0.16/0.49** | 6.3 → **0.9** | 1.40/1.8 → **0.38/0.8** | 2.45/5.7 → **0.39/0.8** | 0.90 → **0.16** |
| brown-paper | 3 | 0 → 0 | 0.68/1.64 → **0.29/0.67** | 0.41/1.30 → **0.24/0.61** | 2.9 → **0.9** | 1.10/3.0 → **0.62/1.1** | 1.23/3.0 → **0.70/1.2** | 0.40 → **0.24** |
| **All** | 42 | 3 → 3 | 1.56/5.13 → **0.46/1.74** | 0.92/3.32 → **0.31/0.94** | 28.4 → **4.5** | 2.21/29.9 → **0.76/4.1** | 2.43/13.5 → **0.80/4.6** | 1.02 → **0.32** |

### Automatic sheet detection — All sheets (A4, A3, Letter, BETA sheet)

| Condition | Scenes | Failed (before → after) | Landmark x mean / p95 mm | Landmark y mean / p95 mm | Worst landmark mm | Length span mean / max mm | Width span mean / max mm | Outline mean mm |
|---|---:|---:|---|---|---|---|---|---|
| overhead | 12 | 9 → 0 | 1.31/3.83 → **0.19/0.54** | 0.77/1.67 → **0.16/0.38** | 5.7 → **1.2** | 1.42/2.0 → **0.11/0.4** | 2.40/5.0 → **0.31/1.6** | 0.83 → **0.14** |
| tilt10 | 3 | 0 → 0 | 0.82/2.25 → **0.79/2.98** | 0.54/1.30 → **0.29/0.69** | 3.4 → **4.5** | 1.70/3.8 → **1.13/3.1** | 1.48/2.7 → **1.57/4.6** | 0.63 → **0.36** |
| tilt20 | 12 | 9 → 0 | 1.68/5.30 → **0.34/1.24** | 0.93/1.63 → **0.24/0.67** | 7.6 → **2.7** | 3.08/8.3 → **0.59/2.1** | 2.95/6.6 → **0.65/3.1** | 0.99 → **0.21** |
| tilt30 | 3 | 0 → 0 | 1.12/3.21 → **0.29/0.98** | 0.54/1.14 → **0.22/0.49** | 3.9 → **1.1** | 1.25/1.8 → **0.33/0.8** | 1.67/3.4 → **0.43/0.9** | 0.67 → **0.18** |
| tilt40 | 3 | 0 → 0 | 0.68/1.63 → **0.34/0.83** | 0.38/1.11 → **0.23/0.67** | 1.9 → **1.1** | 0.81/1.2 → **0.49/1.1** | 1.19/2.0 → **0.64/1.0** | 0.48 → **0.29** |
| lens | 3 | 0 → 0 | 4.64/18.60 → **0.18/0.28** | 3.79/12.80 → **0.18/0.38** | 28.4 → **0.7** | 11.61/29.9 → **0.41/0.6** | 6.88/13.5 → **0.40/0.8** | 3.34 → **0.12** |
| shadow-piece | 3 | 0 → 0 | 1.37/2.75 → **0.37/0.85** | 0.64/1.43 → **0.32/0.71** | 4.7 → **1.2** | 1.66/4.4 → **0.77/1.2** | 1.77/2.6 → **0.71/1.6** | 1.00 → **0.30** |
| shadow-sheet | 3 | 3 → 3 | –/– → **–/–** | –/– → **–/–** | – → **–** | –/– → **–/–** | –/– → **–/–** | – → **–** |
| curl-small | 3 | 0 → 0 | 2.75/6.25 → **1.49/2.23** | 0.83/2.36 → **0.61/2.55** | 8.1 → **3.0** | 1.23/1.9 → **1.70/4.1** | 2.73/5.6 → **1.14/2.6** | 1.59 → **1.01** |
| curl-large | 3 | 0 → 0 | 1.03/2.78 → **0.52/1.09** | 0.71/1.70 → **0.68/1.49** | 4.2 → **2.1** | 1.15/2.3 → **1.55/2.2** | 1.71/3.7 → **0.96/1.1** | 0.74 → **0.56** |
| blur | 3 | 0 → 0 | 1.49/4.91 → **0.33/0.92** | 0.86/1.70 → **0.26/0.65** | 7.0 → **1.4** | 1.31/1.7 → **0.61/1.3** | 2.72/6.2 → **0.82/1.6** | 0.92 → **0.25** |
| blur-strong | 3 | 0 → 0 | 1.31/3.69 → **0.52/1.33** | 0.80/2.03 → **0.32/0.91** | 5.6 → **2.3** | 1.05/1.2 → **0.81/1.7** | 2.46/5.1 → **1.21/2.1** | 0.83 → **0.38** |
| dim-noisy-jpeg | 3 | 0 → 0 | 1.45/4.16 → **0.21/0.39** | 0.84/1.49 → **0.16/0.49** | 6.3 → **0.9** | 1.40/1.8 → **0.38/0.8** | 2.45/5.7 → **0.39/0.8** | 0.90 → **0.16** |
| brown-paper | 3 | 0 → 0 | 0.68/1.64 → **0.29/0.67** | 0.41/1.30 → **0.24/0.61** | 2.9 → **0.9** | 1.10/3.0 → **0.62/1.1** | 1.23/3.0 → **0.70/1.2** | 0.40 → **0.24** |
| **All** | 60 | 21 → 3 | 1.56/5.13 → **0.39/1.59** | 0.92/3.32 → **0.27/0.80** | 28.4 → **4.5** | 2.21/29.9 → **0.61/4.1** | 2.43/13.5 → **0.67/4.6** | 1.02 → **0.28** |

### Automatic sheet detection — by reference sheet (overhead and 20° tilt scenes for A3/Letter/BETA)

| Condition | Scenes | Failed (before → after) | Landmark x mean / p95 mm | Landmark y mean / p95 mm | Worst landmark mm | Length span mean / max mm | Width span mean / max mm | Outline mean mm |
|---|---:|---:|---|---|---|---|---|---|
| a4 | 42 | 3 → 3 | 1.56/5.13 → **0.46/1.74** | 0.92/3.32 → **0.31/0.94** | 28.4 → **4.5** | 2.21/29.9 → **0.76/4.1** | 2.43/13.5 → **0.80/4.6** | 1.02 → **0.32** |
| a3 | 6 | 6 → 0 | –/– → **0.15/0.54** | –/– → **0.16/0.44** | – → **0.7** | –/– → **0.18/0.3** | –/– → **0.20/0.6** | – → **0.11** |
| letter | 6 | 6 → 0 | –/– → **0.32/0.65** | –/– → **0.17/0.42** | – → **1.2** | –/– → **0.25/0.6** | –/– → **0.45/1.6** | – → **0.21** |
| beta-sheet | 6 | 6 → 0 | –/– → **0.27/1.04** | –/– → **0.21/0.57** | – → **1.9** | –/– → **0.46/1.5** | –/– → **0.55/2.2** | – → **0.18** |

### Operator-tapped corners (each tap up to 10 px off) — A4 sheet only (comparable: 0.9 reads only A4)

| Condition | Scenes | Failed (before → after) | Landmark x mean / p95 mm | Landmark y mean / p95 mm | Worst landmark mm | Length span mean / max mm | Width span mean / max mm | Outline mean mm |
|---|---:|---:|---|---|---|---|---|---|
| overhead | 3 | 0 → 0 | 3.76/7.29 → **0.24/0.62** | 3.10/13.22 → **0.21/0.54** | 22.6 → **1.0** | 5.81/9.0 → **0.42/1.1** | 9.87/20.2 → **0.43/0.8** | 4.70 → **0.22** |
| tilt10 | 3 | 0 → 0 | 12.91/50.75 → **0.53/1.48** | 8.83/33.50 → **0.28/0.74** | 53.5 → **2.7** | 16.49/25.3 → **0.63/1.7** | 23.79/57.8 → **1.11/3.0** | 10.49 → **0.25** |
| tilt20 | 3 | 0 → 0 | 6.55/20.82 → **0.21/0.47** | 5.52/13.80 → **0.21/0.60** | 32.1 → **1.0** | 14.79/38.1 → **0.47/0.7** | 13.83/21.3 → **0.56/1.3** | 5.79 → **0.15** |
| tilt30 | 3 | 0 → 0 | 8.24/30.55 → **0.12/0.30** | 5.10/16.66 → **0.21/0.50** | 34.3 → **0.6** | 11.02/21.3 → **0.38/0.7** | 20.42/29.5 → **0.12/0.2** | 8.21 → **0.12** |
| tilt40 | 3 | 0 → 0 | 8.41/28.60 → **0.32/0.74** | 7.78/20.42 → **0.26/0.56** | 35.1 → **1.2** | 11.09/23.0 → **0.62/0.9** | 18.09/28.8 → **0.45/0.7** | 10.31 → **0.28** |
| lens | 3 | 0 → 0 | 3.79/24.34 → **0.19/0.48** | 4.03/26.29 → **0.18/0.40** | 35.8 → **0.6** | 2.84/5.7 → **0.31/0.4** | 8.22/21.4 → **0.31/0.7** | 5.08 → **0.16** |
| shadow-piece | 3 | 0 → 0 | 6.13/15.72 → **0.40/1.02** | 3.62/9.35 → **0.28/0.57** | 24.8 → **1.2** | 2.81/4.1 → **0.70/1.0** | 10.73/26.9 → **0.85/2.1** | 4.72 → **0.29** |
| shadow-sheet | 3 | 0 → 0 | 11.13/45.79 → **0.16/0.33** | 7.66/28.68 → **0.13/0.32** | 52.2 → **0.4** | 18.57/48.9 → **0.31/0.4** | 21.70/45.8 → **0.34/0.5** | 10.37 → **0.13** |
| curl-small | 3 | 0 → 0 | 4.81/10.15 → **2.88/8.73** | 2.54/7.14 → **1.03/2.09** | 25.4 → **11.6** | 5.83/8.0 → **0.96/1.4** | 8.93/20.6 → **2.81/6.5** | 6.12 → **1.58** |
| curl-large | 3 | 0 → 0 | 5.84/18.37 → **0.76/2.10** | 3.62/7.00 → **0.47/1.12** | 22.6 → **2.8** | 6.32/7.9 → **1.40/1.6** | 11.46/22.5 → **0.90/2.0** | 4.29 → **0.48** |
| blur | 3 | 0 → 0 | 10.32/39.30 → **0.33/1.14** | 6.77/20.73 → **0.16/0.38** | 40.9 → **1.2** | 18.02/37.0 → **0.20/0.5** | 11.67/22.7 → **0.30/0.9** | 9.15 → **0.17** |
| blur-strong | 3 | 0 → 0 | 3.67/8.59 → **0.53/1.49** | 2.82/6.23 → **0.30/1.11** | 14.0 → **2.4** | 4.27/6.4 → **0.52/1.2** | 8.61/9.8 → **1.20/2.2** | 3.95 → **0.37** |
| dim-noisy-jpeg | 3 | 0 → 0 | 8.75/32.46 → **0.44/1.07** | 5.56/21.20 → **0.24/0.76** | 35.2 → **2.1** | 11.71/29.7 → **0.47/0.7** | 14.97/36.1 → **1.03/2.2** | 7.74 → **0.23** |
| brown-paper | 3 | 0 → 0 | 6.52/35.25 → **0.42/0.83** | 3.90/9.22 → **0.21/0.53** | 35.3 → **1.0** | 3.60/5.4 → **0.18/0.3** | 14.07/29.6 → **0.38/0.5** | 6.67 → **0.29** |
| **All** | 42 | 0 → 0 | 7.09/24.46 → **0.54/2.04** | 4.99/18.04 → **0.30/0.83** | 53.5 → **11.6** | 9.51/48.9 → **0.54/1.7** | 14.03/57.8 → **0.77/6.5** | 6.97 → **0.34** |

### Operator-tapped corners (each tap up to 10 px off) — All sheets (A4, A3, Letter, BETA sheet)

| Condition | Scenes | Failed (before → after) | Landmark x mean / p95 mm | Landmark y mean / p95 mm | Worst landmark mm | Length span mean / max mm | Width span mean / max mm | Outline mean mm |
|---|---:|---:|---|---|---|---|---|---|
| overhead | 12 | 9 → 0 | 3.76/7.29 → **0.26/0.80** | 3.10/13.22 → **0.16/0.41** | 22.6 → **1.2** | 5.81/9.0 → **0.22/1.1** | 9.87/20.2 → **0.31/0.8** | 4.70 → **0.17** |
| tilt10 | 3 | 0 → 0 | 12.91/50.75 → **0.53/1.48** | 8.83/33.50 → **0.28/0.74** | 53.5 → **2.7** | 16.49/25.3 → **0.63/1.7** | 23.79/57.8 → **1.11/3.0** | 10.49 → **0.25** |
| tilt20 | 12 | 9 → 0 | 6.55/20.82 → **0.57/3.90** | 5.52/13.80 → **0.34/1.32** | 32.1 → **8.3** | 14.79/38.1 → **0.80/6.9** | 13.83/21.3 → **1.13/8.7** | 5.79 → **0.30** |
| tilt30 | 3 | 0 → 0 | 8.24/30.55 → **0.12/0.30** | 5.10/16.66 → **0.21/0.50** | 34.3 → **0.6** | 11.02/21.3 → **0.38/0.7** | 20.42/29.5 → **0.12/0.2** | 8.21 → **0.12** |
| tilt40 | 3 | 0 → 0 | 8.41/28.60 → **0.32/0.74** | 7.78/20.42 → **0.26/0.56** | 35.1 → **1.2** | 11.09/23.0 → **0.62/0.9** | 18.09/28.8 → **0.45/0.7** | 10.31 → **0.28** |
| lens | 3 | 0 → 0 | 3.79/24.34 → **0.19/0.48** | 4.03/26.29 → **0.18/0.40** | 35.8 → **0.6** | 2.84/5.7 → **0.31/0.4** | 8.22/21.4 → **0.31/0.7** | 5.08 → **0.16** |
| shadow-piece | 3 | 0 → 0 | 6.13/15.72 → **0.40/1.02** | 3.62/9.35 → **0.28/0.57** | 24.8 → **1.2** | 2.81/4.1 → **0.70/1.0** | 10.73/26.9 → **0.85/2.1** | 4.72 → **0.29** |
| shadow-sheet | 3 | 0 → 0 | 11.13/45.79 → **0.16/0.33** | 7.66/28.68 → **0.13/0.32** | 52.2 → **0.4** | 18.57/48.9 → **0.31/0.4** | 21.70/45.8 → **0.34/0.5** | 10.37 → **0.13** |
| curl-small | 3 | 0 → 0 | 4.81/10.15 → **2.88/8.73** | 2.54/7.14 → **1.03/2.09** | 25.4 → **11.6** | 5.83/8.0 → **0.96/1.4** | 8.93/20.6 → **2.81/6.5** | 6.12 → **1.58** |
| curl-large | 3 | 0 → 0 | 5.84/18.37 → **0.76/2.10** | 3.62/7.00 → **0.47/1.12** | 22.6 → **2.8** | 6.32/7.9 → **1.40/1.6** | 11.46/22.5 → **0.90/2.0** | 4.29 → **0.48** |
| blur | 3 | 0 → 0 | 10.32/39.30 → **0.33/1.14** | 6.77/20.73 → **0.16/0.38** | 40.9 → **1.2** | 18.02/37.0 → **0.20/0.5** | 11.67/22.7 → **0.30/0.9** | 9.15 → **0.17** |
| blur-strong | 3 | 0 → 0 | 3.67/8.59 → **0.53/1.49** | 2.82/6.23 → **0.30/1.11** | 14.0 → **2.4** | 4.27/6.4 → **0.52/1.2** | 8.61/9.8 → **1.20/2.2** | 3.95 → **0.37** |
| dim-noisy-jpeg | 3 | 0 → 0 | 8.75/32.46 → **0.44/1.07** | 5.56/21.20 → **0.24/0.76** | 35.2 → **2.1** | 11.71/29.7 → **0.47/0.7** | 14.97/36.1 → **1.03/2.2** | 7.74 → **0.23** |
| brown-paper | 3 | 0 → 0 | 6.52/35.25 → **0.42/0.83** | 3.90/9.22 → **0.21/0.53** | 35.3 → **1.0** | 3.60/5.4 → **0.18/0.3** | 14.07/29.6 → **0.38/0.5** | 6.67 → **0.29** |
| **All** | 60 | 18 → 0 | 7.09/24.46 → **0.52/1.91** | 4.99/18.04 → **0.29/0.83** | 53.5 → **11.6** | 9.51/48.9 → **0.54/6.9** | 14.03/57.8 → **0.78/8.7** | 6.97 → **0.31** |

### Operator-tapped corners (each tap up to 10 px off) — by reference sheet (overhead and 20° tilt scenes for A3/Letter/BETA)

| Condition | Scenes | Failed (before → after) | Landmark x mean / p95 mm | Landmark y mean / p95 mm | Worst landmark mm | Length span mean / max mm | Width span mean / max mm | Outline mean mm |
|---|---:|---:|---|---|---|---|---|---|
| a4 | 42 | 0 → 0 | 7.09/24.46 → **0.54/2.04** | 4.99/18.04 → **0.30/0.83** | 53.5 → **11.6** | 9.51/48.9 → **0.54/1.7** | 14.03/57.8 → **0.77/6.5** | 6.97 → **0.34** |
| a3 | 6 | 6 → 0 | –/– → **0.22/0.48** | –/– → **0.15/0.37** | – → **0.8** | –/– → **0.15/0.3** | –/– → **0.23/0.5** | – → **0.12** |
| letter | 6 | 6 → 0 | –/– → **0.38/0.98** | –/– → **0.20/0.80** | – → **1.4** | –/– → **0.16/0.6** | –/– → **0.55/1.6** | – → **0.24** |
| beta-sheet | 6 | 6 → 0 | –/– → **0.85/5.55** | –/– → **0.45/2.26** | – → **8.3** | –/– → **1.28/6.9** | –/– → **1.60/8.7** | – → **0.40** |

### Reference verdicts after the change (automatic mode; shadow-on-sheet uses operator corners)

| Condition | Verdicts (count) |
|---|---|
| overhead | 12× ok (-) |
| tilt10 | 3× ok (-) |
| tilt20 | 11× ok (-); 1× warn (tilt) |
| tilt30 | 3× warn (tilt) |
| tilt40 | 3× reject (tilt) |
| lens | 3× ok (-) |
| shadow-piece | 3× ok (-) |
| shadow-sheet | 3× reject (shadow) |
| curl-small | 3× ok (-) |
| curl-large | 2× ok (-); 1× warn (curl) |
| blur | 3× ok (-) |
| blur-strong | 3× reject (blur) |
| dim-noisy-jpeg | 3× ok (-) |
| brown-paper | 3× ok (-) |


## Limits found

- **Curl** is detected in 1 of 6 curl scenes. A uniformly lifted edge stays
  straight, a phone held ~1 m above the paper shows small parallax, and the lens
  fit absorbs part of the bow. Curl scenes keep errors of 1-3 mm (span errors up
  to 4.1 mm). The two tape checks per photo are the safeguard: they catch scale
  errors above the agreed tolerance.
- **Lens estimate** is noisy when the sheet sits near the photo centre (one 10°
  tilt scene over-corrected: worst landmark 4.5 mm). It is shrunk towards zero by
  its own standard error; only k1 is fitted (the lens scenes also had k2).
- **BETA sheet** with operator corners at 20° tilt had one poor scene (worst
  landmark 8.3 mm); the automatic BETA-sheet scenes were fine (max 1.2 mm).
- Verdict limits (`reference::Limits`) were set on this set: tilt 40° and blur
  4.5 px were rejected 3/3, shadow over the sheet 3/3, no false rejections in the
  other 51 scenes. Real phones, papers and floors will differ.
- Paper is flat on a flat floor here except the curl cases; no wrinkles, folds,
  torn edges, glossy paper, busy floors or hand-drawn notches were simulated.

