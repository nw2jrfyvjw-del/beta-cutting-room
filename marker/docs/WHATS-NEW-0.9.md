# What is new in BETA Cutting Room 0.9

Version 0.9 makes BETA work like a production system for a cutting room.
This page says what a factory user will see. 0.9 was not released on its own;
it is part of [1.0.0](RELEASE-1.0.0.md).

## One screen layout for the whole app

- A menu bar (File, Edit, View, Job, Marker, Cutting, Tools, Help) at the top.
- An explorer on the left. It shows your orders, styles, markers, lays and rolls as a tree.
  Drag its right edge to make it wider; BETA remembers the width.
- A status bar at the bottom. It shows when your work was saved and the units.
- Press **Ctrl+K** to search orders, styles, rolls and commands from any screen.
  Press **?** to see all keyboard shortcuts.
- Tables can sort, filter, resize columns and export to Excel or CSV.
  Right-click a row for its commands.
- Phones keep a simple layout. **View › Larger text and controls** gives bigger
  text and buttons on a PC.

## One production process

One process bar shows the steps of a job:
Style › Pattern › Grade › Marker › Cut plan › Rolls › Spread › Cut › Bundles › Sewing.
The Style flow steps (Lay, Gaps, Stripes, Nest, Cut files) are now inside the Marker step.
Inside Marker you can also switch between the marker editor and Batch markers.

## One job database

All screens now share one job database in your browser (or on your own BETA server):
style › order › markers › cut plan and lays › rolls › bundles.

- **Library** lists every order, style, marker, lay and roll, with status and search.
- **Order** screen: quantities by colour and size, fabric groups, markers, lays and progress
  (ordered, planned, spread, cut, issued). The numbers come from the Rust engine.
- The header shows the **current order**. Cut plan, Rolls and the cutting floor use it,
  so you do not type the same quantities twice.
- **File › Save project file** keeps all your work in one file.

## Markers in the job database

- In the marker editor, choose **Marker › Save marker to job database** (Ctrl+Shift+S).
  Choose the order and the fabric group. The name comes from your naming rule,
  for example `jersey-S1M1L1-175cm`.
- A marker is a **draft** until you **approve it for cutting**. An approved marker is locked.
  If you change it, BETA saves a new **version**. The old version stays as it was.
- To approve, the marker must pass its checks.
- Open a saved marker again from the Library, the explorer or Ctrl+K.
- The **Cut plan** shows the approved markers of the current order. Choose one and BETA
  uses it for the plan.

## Batch markers

- **Marker › Batch markers** (G then Q) makes many markers one after the other.
  Leave it running at lunch or overnight.
- Choose the quality: Quick (30 s), Production (2 min) or Overnight (15 min) for each marker.
- While a marker nests, the table shows the **best length and efficiency so far**.
- Remove a marker order that is still waiting. Stop keeps the best checked result.
- When you approve a batch marker, it goes into the job database for the current order.

## Plot and print

**File › Plot and print marker** opens the plot dialog:

- plotter profiles (paper width, start point, rotation), saved for next time;
- a title block on the marker: style, order, fabric, plies, sizes and ratio, date, length and efficiency;
- notches, drill holes and piece labels on or off;
- plotter calibration: plot a test square, measure it, type the sizes;
- a preview of the pages or the plotter roll, then PDF (full size) or a PLT plot file.

## More production tools

- Notch types (slit, V, T, castle, U) and drill holes in all outputs.
- Cutter path order with shorter travel.
- Fractional inches (1/8, 1/16, 1/32) when the units are inches.
- Table length in the marker, with a warning for long markers when no table length is set.
- Nesting uses several processor cores in the browser. Quality presets: Quick, Production, Overnight.

## A sample factory

**File › Open sample factory** fills every screen with a believable, invented cutting room:
two orders (PO-24117 crew neck tee and PO-24118 pique polo, 3 colours, 5 sizes), checked and
approved markers (about 85 % efficiency, with rib markers), cut plans, lays, 30 rolls with lot
and dye numbers, bundles, alerts for short rolls and close delivery dates, and a batch queue.
The marker editor opens the sample's approved marker if it does not hold your own work.
All names and numbers are invented.

## Known limits of 0.9

- Table capacity profiles for the cutting floor are not in the job database yet.
- The cutting floor's day records (spreading sheets, actuals) are not yet linked to the job database.
