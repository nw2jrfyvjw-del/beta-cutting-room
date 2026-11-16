# Screenshots

## Home page paths (1.0)

Real BETA Cutting Room 1.0 browser app (static build, real Rust engines in the browser), captured headlessly with
built-in sample data only (the invented sample factory and the T-shirt block) and saved as WebP. Only these files
are loaded by the website.

| File | Data and screen |
|---|---|
| `path-paper-390.webp`, `-600.webp` | Small shop mode on a 390 px phone: Cloth calculator result for 6 T-shirts (S1 M2 L2 XL1) on 150 cm cloth and a 3 m table, with the rib on its own line |
| `path-factory-800.webp`, `-1200.webp` | Factory office at 1600 × 900: sample factory, order PO-24117 (quantities, fabric groups, progress) |
| `path-pattern-800.webp`, `-1200.webp` | Make a style · Pattern at 1600 × 900: the T-shirt block on the drafting canvas |

The capture tool (`marker/deploy/critic/r3/readme-shots.mjs` in the development repository; retaken from the
merged 1.0 build on 13 November 2026) drives the app through the Chrome DevTools
Protocol in the light theme and converts the PNG captures with the browser's own WebP encoder. The same PNGs are the
README images in `docs/images/` of the public repository (`marker/docs/public-root/docs/images/`), with two more from
`marker/deploy/critic/r4/int14-server-shots.mjs`: `server-sign-in.png` and `server-audit.png` (a real
`beta-marker serve` with a new job file, set up in the app, the sample factory, two invented people). No factory or
private data.

## Older release screenshots (0.7.0)


Real BETA Cutting Room 0.7.0 browser app, captured headlessly against the local
Rust server and the local Rust WASM. All seven files are 1920 x 1200 PNGs in
the light theme, with device scale 1. No visible windows open.

| File | Data and screen |
|---|---|
| `marker-editor.png` | Built-in original synthetic shirt, nested and checked |
| `style-pattern.png` | Editable original T-shirt block in the Style pattern canvas |
| `pattern.png` | Built-in BETA teaching bodice with four graded sizes |
| `cut-plan.png` | Same synthetic shirt, 40 L and 40 M garments |
| `rolls.png` | Original sample stock DEMO-001 and DEMO-002; inspected locally |
| `spreading.png` | Checked sample shirt; 20 plies released from sample stock |
| `bundles.png` | Eight physical-part bundles from the same sample marker |

These samples and captures are original BETA material under Apache-2.0.
No factory, buyer, private pattern, vendor geometry or production record is used.

Reproduce after building the CLI and all three WASM modules from the repository
root. Set a temporary `BETA_TOKEN`, then run:

```sh
node marker/deploy/app-screenshots.mjs http://127.0.0.1:47881 <output-dir> <CLI-binary>
```

The script owns and stops its loopback server and headless browser. Review the
seven images, then copy only the PNG files here. Keep its diagnostic JSON outside
the repository. Rebuild with `npm run build -w @beta/marker-site`.
