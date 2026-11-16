# Real photo-reader sample

`sample-tshirt.png` is original project material, Apache-2.0. It contains no
factory or vendor data. Generate it with `deploy/video/make-paper-sample.mjs`.
That script calls the real Rust Pattern WASM T-shirt block (size M of the
Indian adult chart) and draws its cut outlines **at full size**: front, back,
one sleeve (cut as a left and right pair) and the neck binding, with an A4
sheet between the pieces, on a dark matte floor. The picture is rendered by
headless Chrome with a slight perspective, at 1.4 pixels per mm (2072 x 1554),
without AI image generation, downloaded textures, fonts or third-party photos.

Before 1.0 the sample was a 30% teaching scale, so the Shop's sample
answer ("0.66 m for 10 T-shirts") was not believable. Now the Shop
names the pieces (Front, Back, Sleeve, Neck binding), marks the sleeve as a
pair and starts from 60 inch cloth, so the answer is a real size M T-shirt
estimate. It is still labelled as the sample's result.

Known straight edges (from the generated geometry): the side seam of the front
and back is **479.5 mm** (length check) and the hem is **550.0 mm** (width
check). The app shows them for the sample's two tape checks. Real paper needs a
real tape check.

With one A4 sheet on a full-size pattern, the scanner reports that the scale
far from the sheet is uncertain (`scale_low_confidence`, estimated error about
7 mm at the far corners). The pieces still read within about 1 mm of their
drawn size. This is the same message a real photo gets, and the two tape
checks are what settle it.

`sample-scan.mjs`, called by `scan-status.test.ts`, uses the actual Rust WASM
scanner. It asserts four pieces in the Shop's naming order, each within 3 mm of
its drawn size, detected grain lines, and no warning other than grain review,
review required and the one-sheet scale note. `make-paper-sample.mjs` also
writes `sample-truth.json` with these sizes and edges.
