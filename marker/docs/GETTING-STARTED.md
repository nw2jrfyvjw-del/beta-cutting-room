# Four 10-minute starts

Open the [browser app](https://sohitqwer-del.github.io/beta-cutting-room/app/).
No account is needed. The first visit asks: **Small shop** or **Factory office**.
You can switch later (Small shop: Menu › Factory office; Factory office:
View › Small shop mode). Use the built-in samples first. Every task step by
step, with pictures: the [user manual](https://sohitqwer-del.github.io/beta-cutting-room/docs/user-manual.html) (in the app: Help › User manual). These are time boxes
for learning, not promises of production readiness.

## 1. Small shop: how much cloth to buy (phone)

1. **Minutes 0–2:** choose **Small shop**, then **Cloth calculator**. Pick a garment (T-shirt, shirt, kurta, trouser, polo, track pant or A-line skirt).
2. **Minutes 2–4:** enter how many of each size, then the cloth width (cm or inch).
3. **Minutes 4–6:** for more than 10 garments, choose how many layers you cut at once; then choose the length of your cutting table. No marker is longer than the table.
4. **Minutes 6–10:** read the answer, **Buy N m**. A T-shirt or polo also says how much rib to buy, on its own line. Open **Print or send** for A4 pages or the chalk guide, or send it with the phone's share sheet.

Expected result: one cloth length. The calculator uses standard blocks, not your
own pattern; for your own pattern use start 2. It adds 2 cm at each end of every
layer but no allowance for shrinkage or faults: buy a little extra.
See [Small shop mode](SHOP-MODE.md).

## 2. Small shop: your paper pattern (phone)

You need flat paper pieces, a whole A4 sheet, good light and a tape measure.
One photo is one size; take separate photos for other sizes. Try **Try with a
sample photo** first.

1. **Minutes 0–2:** **Photo of paper pattern**. Put the pieces apart on a contrasting surface with the A4 sheet beside them, in the same plane. Photograph from above with the whole sheet in view.
2. **Minutes 2–5:** check every piece. Retake the photo if a piece is wrong. Confirm copies and left/right pairs.
3. **Minutes 5–7:** tape checks. Measure the red line along the grain, then across it, on the paper. BETA makes no marker until the checks pass (2 mm by default).
4. **Minutes 7–10:** enter garments, cloth width and layers; read the result and print a small part at full size. Measure it before you trust the full print.

Expected result: a marker for your pattern, or a clear reason to retake the
photo. A tape check proves two distances, not every curve. Real phone photos are
not yet acceptance-tested. See [paper patterns](PAPER-PATTERNS-MSME-2026-10-26.md).

## 3. Factory office: the sample factory

1. **Minutes 0–2:** choose **Factory office**, then **Open sample factory** on Home (or File › Open sample factory). All names and numbers are invented.
2. **Minutes 2–4:** open order **PO-24117** from Home or the Library. Read its quantities by colour and size, fabric groups, markers, lays and progress.
3. **Minutes 4–6:** open an approved marker from the order. Check its version, status, length and efficiency. **Marker › Batch markers** shows the queue.
4. **Minutes 6–8:** from the order, choose **Make cut plan**. Pick a colour, use the order quantities and run the plan. For several colours, **Plan all colours of the order** makes one plan per colour.
5. **Minutes 8–10:** open **Rolls**, **Stock** and **Cutting floor**. Save everything with **File › Save project file**.

Expected result: you have seen one job from order to lays. A cut plan is a
reviewed proposal, not an authorization to cut. See [job database](JOB-DATABASE.md)
and [plies](PLIES.md).

## 4. Make a style, or start from DXF files

**From a block:**

1. **Minutes 0–2:** **Make a style** on Home; name a trial and choose the **T-shirt** block. The example size chart is not a certified standard.
2. **Minutes 2–5:** in **Pattern**, inspect the pieces; try one small edit, then Undo. In **Grade**, check the sizes, block checks and spec sheet.
3. **Minutes 5–10:** in **Marker**, set the lay (open fabric, usable width, ratio, layers, gaps) and run a short nest. Inspect labels, quantities and validation. In **Cut files**, export a PDF, print at actual size and measure a known distance.

**From DXF files:** **Marker from DXF files** on Home. Confirm units, sizes, names
and warnings, and decide the left/right pairs. Set width, nap, gaps and ratio,
nest briefly, check every validation issue, then save. For a graded import from
a base-size DXF, add its .rul file in the Open DXF dialog (**Grade rules (.RUL)**);
the CLI does the same with `beta-marker import --rules`.

Expected result: a saved draft and a checked sample marker. Before cutting
orders, sew a sample and have a pattern master review fit and seam allowances.
See [block checks](../../pattern/docs/BLOCK-CHECKS.md).
