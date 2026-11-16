# Small shop mode

Small shop mode is BETA for a tailor or a small workshop: one cheap Android phone, paper patterns, a measuring tape, patchy internet and maybe an A4 printer. No CAD knowledge is needed.

The first visit asks one question: **Small shop** or **Factory office**. The choice stays on the phone. Either mode can switch to the other later (Shop: Menu › Factory office; Factory: View › Small shop mode, or the Home "Start here" list).

## What it does

Three jobs, one question per screen, big buttons, plain numbers.

| Job | Steps | Engines (all Rust, in the browser) |
|---|---|---|
| **Cloth calculator** | garment → how many of each size → cloth width → (layers, for more than 10 garments) → cutting table length → result | Pattern WASM: garment block and the Indian adult size chart. Rust lists the garment's fabrics; each gets its own markers and its own "Buy" line (the T-shirt and polo rib, the trouser pocket lining). Up to 10 garments: one marker with every garment on one layer when it fits the table (browser nester); a longer marker is split by the cut planner into markers that fit, one layer each. More garments: the cut planner chooses markers and layers. No marker is longer than the table. |
| **Photo of paper pattern** | photo (camera or gallery) → check pieces → how many garments → tape check → cloth width → (layers) → cutting table length → result | Marker WASM: photo reader (A4 sheet as the scale), two-axis tape gate, nester, cut planner as above. |
| **Print or send** | result → A4 pages, chalk guide (one page; two for a long marker), send or save | Marker WASM: tiled A4 PDF (assembly map, crosses, 100 mm scale line) and the chalk guide PDF. Web Share sends the PDF or the text; otherwise the PDF downloads. |

Small shop opens on its Home with these three jobs. A short three-step photo guide shows the first time **Photo of paper pattern** is chosen (and any time from Home, **How to use**). **New calculation** starts with no garment and no quantities.

Every screen has **Back** (the phone's Back button also works) and **Undo**. Every change is saved on the phone at once, so a power cut or a closed browser does not lose work. Photos are not saved; the pieces found in them are.

The result is one big number: **Buy N m**. It includes 2 cm extra at each end of every layer. It does not add an allowance for shrinkage or cloth faults; the screen tells the user to buy a little extra.

### Garments in the calculator

T-shirt, shirt, kurta, trouser, polo T-shirt, track pant and A-line skirt: the seven blocks of the pattern engine, graded on its Indian adult size chart (S to XXL). These are standard blocks, not the user's pattern. For a different garment or the shop's own pattern, use Photo of paper pattern.

### Tape check

The photo reader measures through the A4 sheet. One sheet cannot prove that the photo has no tilt or curl, so before a marker is made the user checks the photo with a tape, one question per screen (the same rule as Photo to marker):

1. one distance along the grain of a piece (the app draws it in red),
2. one distance across the grain.

The Shop has no outline editor: a piece read wrongly is removed and the photo is taken again. (The factory's Photo to marker can correct an outline by hand; such a piece then needs one more tape check.)

Rust records each check on the piece (`quick_edit add-check`), decides the gate (2 mm tolerance by default) and refuses a marker job whose pieces have not passed it (`tolerance_mm` in `toJob`). A reading outside the tolerance is shown with both numbers and not kept. The red line is a straight outline edge in that direction when the piece has one, else a straight line across the paper through its middle. The sample photo is a full-size size M T-shirt pattern (front, back, a sleeve cut as a pair, neck binding; side seam 47.95 cm along, hem 55.00 cm across), so its answer is a real estimate for that pattern; it is labelled as the sample's result.

## Words and numbers

Shop mode is in English, with few words: short sentences, pictures and one big number per answer. All Shop words are in `apps/web/src/shop/locales/en.json`; the mode chooser has its few words in `shop/chooser.ts`.

Numbers use standard grouping (100,000) and digits 0–9. Cloth width and tape checks can be in cm or inch. The PDFs from Rust (A4 pages and the chalk guide) are in English.

## Low-end phones and patchy internet

- The entry script decides the mode and loads only that part. Shop mode never downloads the factory screens (about 360 KB compressed JavaScript and 40 KB CSS).
- Shop start-up is about 28 KB compressed JavaScript and 5 KB CSS (English-only build). Engines load when a step needs them and start downloading one step earlier (calculator: when the garment screen opens).
- A returning visitor's mode chunk starts downloading with the page (a small inline script reads the saved choice; `vite.config.ts` `modePreload`).
- Offline: a few seconds after the first screen is usable, Shop mode registers `sw.js?set=shop`. It precaches only Shop files (`precache.json` `groups.shop`: no factory chunk, no floor or job-database engines) and keeps any other app file fetched later. The app makes no network calls of its own; sending uses the phone's share sheet.

Load timings: see the first-load figures in the [1.0.0 release notes](RELEASE-1.0.0.md).

## Limits

- Calculator garments are standard blocks; real fit needs the shop's own pattern.
- The planner limits a marker to 6 garments, and every marker fits the cutting table the tailor chose. With a table it offers only size ratios that can fit it, so a short table still gets several garments per marker (7 T-shirts on a 3 m table: 2 lays and about 5.1 m; before this fix, 7 lays and 5.59 m). The Shop plans with its own defaults (Rust `PlanOptions::shop()`: a lay costs 0.3 m of cloth, one layer is a normal lay, a new marker must save 0.3 m), not the factory's. A long kurta on a 2 m table still gets one garment per marker: two do not fit.
- Plans and markers are searched with a time budget on the device; no real-phone planning time is established. Stop keeps the best checked result. Because the search has a time limit, the same question can give a slightly different answer on a faster or slower phone (for example 4.47 m instead of 4.49 m for six T-shirts); every answer is a checked marker.
- Full-size A4 printing of a long marker needs many pages (a 3 m marker on 150 cm cloth is about 110 pages). The chalk guide (one page, or two for a long marker) is the practical choice for most tailors. The main fabric's print buttons say how many pages they make, and the pages use the tailor's unit (cm or inch) and paper (A4 or US Letter).
- The app is in English only. A tailor who reads little English may need help with the first job.
- A phone that opens BETA from a shop PC over plain `http://` on the local network cannot keep an offline copy (browsers allow service workers only on https or localhost).

## Code

`apps/web/src/main.ts` (entry and mode choice), `shop/mode.ts`, `shop/chooser.ts`, `shop/shop.ts` (frame, router, home, guide, printable sheet, menu), `shop/flows.ts` (calculator, photo, width, layers, run), `shop/result.ts`, `shop/engines.ts` (lazy engines), `shop/logic.ts`, `shop/store.ts` (saved data and undo), `shop/i18n.ts`, `shop/offline.ts`. Tests: `shop/shop.test.ts`.
