# Frequently asked questions

These answers describe BETA Cutting Room 1.0.0.
See [features](FEATURES.md) for screen locations and [getting started](GETTING-STARTED.md)
for short tasks. The first eight answers are also on the website.

## 1. Is it free?

Yes. BETA's Apache-2.0 code has no licence fee. You still pay for hardware,
hosting, printing and any help you arrange. See [licence notices](../THIRD-PARTY-LICENSES.md).

## 2. Is it really open source?

Yes. You can inspect, build and change the code. Third-party code and data
have separate terms; keep their notices. See [credits](../README.md#credits-and-licences).

## 3. Who built it, and how was AI used?

Sohit and contributors built it with help from modern AI tools. It is a fun,
young project. It needs real users and independent review. The repository
history records contributions; see [how to help](../../CONTRIBUTING.md).

## 4. Can I trust software built with AI?

Judge the checks and results, not the tool used to write it. Tests and an
independent marker validator help, but do not prove fit or machine safety.
Treat 1.0 as a pilot. No permission-cleared sewn-sample series, measured real-phone-photo trial or named plotter/cutter acceptance trial is published. Check scale, fit, layer counts and output before production. See [release limits](RELEASE-1.0.0.md#honest-limits).

## 5. Does it replace Gerber, Lectra, Tukatech, Optitex or Gemini?

That is not established. BETA covers useful workflows but lacks commercial
CAD breadth, certified exchange and proven hardware support. There is no
general superiority claim. See [features and limits](FEATURES.md), the [1.0.0 known limits](RELEASE-1.0.0.md) and [benchmarks](benchmarks.md).

## 6. Where does my factory data go?

Static browser work stays in the browser profile; desktop work stays on the PC.
If you choose a server, requests go there. There is no analytics or automatic
upload. Public feedback attachments become public. See [privacy](PRIVACY.md).

## 7. Does it work offline?

The browser can work offline after its first successful load and cache. Test
this before relying on it. Desktop computation is local. Save file backups;
browser storage can be cleared or evicted. See [installation](INSTALL.md).

## 8. How good is the nesting, in numbers?

BETA is behind Lectra on average. The newest full public comparison ran on
0.8.0: 300 tasks from Lectra's public client dataset at 60 s, mean 1.39 points
below Lectra's recorded efficiency (median 1.57 below), 77 wins / 12 ties /
211 losses. 1.0 has no new full Lectra run; its nesting gains (+0.70 points for
eight cores over one, +0.98 over the 0.9 eight-core setting, on 28 cases) were
measured against BETA's own earlier versions only. See the
[method and caveats](benchmarks.md).

## 9. What is the business model?

The current project offers open-source code without a licence fee. No paid
support commitment or future funding plan is promised here. Ask the maintainer
before depending on a service contract; see [support](#30-is-there-support).

## 10. May I use it commercially or change it for my factory?

Yes, under Apache-2.0 and the applicable dependency/data terms. Preserve required
notices when distributing copies. The licence provides no warranty. See
[third-party licences](../THIRD-PARTY-LICENSES.md).

## 11. Does it need an account or a server?

No account. The static browser edition runs patterns, nesting, cutting-room
planning and exports locally. Only the separate board-photo digitizer needs
desktop/server. See [browser coverage](BROWSER-CUTROOM-API.md).

## 12. Which pattern files can I import?

Supported DXF-AAMA/ASTM entities, optional bounded ASCII RUL grading and a
Seamly2D subset. Not every vendor dialect is supported. Review units, counts,
pairs, marks and warnings. See [DXF coverage](BROWSER-EXPORT-API.md).

## 13. Can I use PLT/HPGL?

Yes, for plotting output and PLT reference import in Compare. A plot file does
not retain all editable pattern semantics. Check scale and pen behaviour on
your device. See [exports](BROWSER-EXPORT-API.md).

## 14. What about ISO cutter files and my cutter?

Generic ISO output exists. It is not certification for a particular cutter.
Review the machine profile and do an operator-approved dry run. Vendor cutter
formats are not promised. See [installation checks](INSTALL.md#before-cutting-cloth).

## 15. Can I print full size on A4, A3 or a roll plotter?

Yes. PDF supports full-size and tiled output; PLT/HPGL serves compatible plotters.
Print at actual size, turn off fit-to-page and measure the calibration marks.
See [browser exports](BROWSER-EXPORT-API.md).

## 16. Can it import patterns from a PDF?

There is no general PDF pattern importer. PDF is an output. Use a supported
DXF or the reviewed paper-photo workflow instead; see [features](FEATURES.md).

## 17. How accurate is phone photo digitizing?

Real factory-photo accuracy has not been established. Keep the A4 reference
flat beside the paper and check known distances. Perspective, curl and lens
distortion can cause errors. One passing distance does not validate every
curve. See [paper-pattern limits](PAPER-PATTERNS-MSME-2026-10-26.md).

## 18. Can photos make all my sizes automatically?

No. Photograph each physical size in the paper workflow. The separate Style
workflow grades from charts/rules; photos do not recover those rules. See
[getting started](GETTING-STARTED.md).

## 19. Can I save a paper-pattern library?

Photo to marker saves one reusable style set with outlines and fabric profiles.
It excludes source photos and restarts review/tape checks on reopening. It is
not a searchable multi-style library. See [paper sets](PAPER-PATTERNS-MSME-2026-10-26.md).

## 20. Does it support folded and tube knitwear?

Yes, with physical-layer allocation and useful-yield reporting. Small odd
orders can still use substantially more fabric than open lays. Compare metres
per garment, surplus and layer counts. See [fold results](../crates/beta-marker-nest/FOLD7_RESULTS.md).

## 21. What is a ply, a pass and a lay?

A ply is one fabric layer. A pass lays one length from the roll: one ply open,
two folded/tube. A lay is the stack for a marker. See [examples and file versions](PLIES.md).

## 22. Can it handle stripes, checks, nap and shrinkage?

Yes, within supported repeat/match rules and measured shrinkage inputs. Inspect
the overlay and rule report. Left and right copies are matched hand to hand (left
sleeve to left front). The lay sheet carries the stripe repeat, where the first
stripe sits from the table head and the match pairs, or the one-way nap; on
striped fabric each pass is a whole number of repeats, in the cut plan and on the
floor. GSM does not infer shrinkage or stretch. See
[Style rules](../../pattern/docs/STYLE-API.md).

## 23. Are the blocks ready for production?

They are starting drafts. Shape/seam tests and measurement sheets do not prove
fit. Have a pattern master review and sew a sample. See [block checks](../../pattern/docs/BLOCK-CHECKS.md).

## 24. Does grading support factory rule tables?

Yes: chart grading, point rules, and reviewed JSON/bounded RUL libraries.
Universal vendor RUL compatibility and a finished-garment constraint solver
are not provided. See [production tools](../../pattern/docs/PRODUCTION-TOOLS.md).

## 25. Can it compare fabric widths and order cost?

The cost comparison (experimental) compares open-fabric width offers, ratio menus and optional
eligible stock using measured nesting. It is a bounded shortlist, not an exact
global optimum. Zero prices are not quotations. See [Features](FEATURES.md) for the limits.

## 26. Which languages does it support?

English only. Screens, printouts, the manual and support are in English. If a
word is unclear on the cutting floor, please report it with screen context;
see [contributing](../../CONTRIBUTING.md).

## 27. What about Mac, Linux and phones?

Use a compatible browser. Phones suit small tasks; large markers need a larger
screen and more memory. The packaged desktop is Windows x64; Linux is a server
route. No packaged Mac desktop is promised. See [installation](INSTALL.md).

## 28. Can I host it for my factory?

Yes. The Rust server defaults to loopback. Remote use needs per-user sign-in
or a bearer token, an HTTPS proxy, firewall rules and backups. With
`BETA_JOB_FILE` and `BETA_JOB_USERS` the server keeps one shared job database
for all PCs, with sign-in (a password of at least 8 characters), six roles
(admin, pattern, marker, cutting, store, viewer) and an audit log with the old
and new values of every change. Other people's changes appear after a few
seconds. Without a connection the app refuses changes; nothing is kept to send
later. The server locks its job file, checks its change journal at start, and
makes consistent backups (`beta-marker jobdb backup`, or Download a backup in the
app). See [self-hosting](SELF-HOSTING.md#shared-job-database-and-roles).

## 29. Does it connect to ERP or control my spreader?

It exchanges reviewed CSV/XLSX/JSON and generic spreading instructions. There
is no live Tally/SAP connector, machine tension/speed control or automatic
sewing receipt. See [features](FEATURES.md#cutting-room-and-files) and the [job database API](JOB-API.md).

## 30. Is there support?

Community issues and Discussions are the current routes; no response-time
guarantee is offered. Use the app's Feedback button or contact
sohitqwer@gmail.com. Share only cleared examples. See [contributing](../../CONTRIBUTING.md).

## 31. How do I report a bug or security issue?

For bugs, give the version, screen, steps and expected/actual result with a
synthetic input. For security, report privately as described in
[security policy](../SECURITY.md). Never post tokens or private patterns.

## 32. How can a non-developer help?

Report unclear words, test print scale, time a trial or explain a confusing step.
Offer a permission-cleared example before uploading it publicly. See
[contribution options](../../CONTRIBUTING.md).

## 33. Can developers contribute?

Yes. Keep computation in Rust, test failure cases and preserve validation,
offline use and licence notices. See [contributing](../../CONTRIBUTING.md).

## 34. What is next?

Measured photo and hardware trials, folded/tube quality, safer release checks
and clearer daily work. The [roadmap](ROADMAP.md) separates current work from
ideas. It is not a delivery-date promise.

## 35. Does it train AI on my patterns?

No automatic pattern upload or training service is part of the app. AI-assisted
development is separate from using the software. Review [privacy](PRIVACY.md)
and your own browser/OS settings.

## 36. What is new in 1.0?

Small shop mode for phones, a job database with a sample factory, production
screens, stock and remnants, all colours in one plan, overcut approval, pattern
revisions with stale markers, history import and a DXF/RUL check. See the
[release notes](RELEASE-1.0.0.md) and [features](FEATURES.md).

## How long does the first load take?

Use the five-run readiness measurements and raw traces in the [release notes](RELEASE-1.0.0.md#first-load-measurements). A welcome screen is not a ready job database. The check requires a persistent database and a working first interaction. It uses a throttled desktop browser, not a real phone; link speed, CPU and other host work affect the wait.

The measured table is generated from [the readiness dataset](readiness-1.0.0.json). The data records cold, unthrottled-localhost and second-visit profiles; they are not real-phone predictions.

Factory office first opens Home, the explorer, search and the real job database. Imports, sample-factory creation, migration tools and the work screens download when first requested. Opening a tool for the first time can take longer than returning to a loaded screen. Nesting keeps its existing optimization settings.

The complete offline copy downloads in the background after the first screen is usable. Keep the page open until it says **Ready offline**, then test without a connection before relying on it. A usable Home does not mean that the complete offline copy has finished. Updates become available only after every file in the new copy has been checked; an interrupted update keeps the previous complete copy.

## How do I correct a mistaken cut record?

In Orders, Lays, right-click the lay. Admin can choose **Correct actual plies…** to correct its count, or **Correct cut lay…** to return a mistaken cut record to spread. Enter who and why. Issued bundles, damage and recuts must be resolved first. Measured cloth use stays recorded. Print new tickets and stickers after changing actual plies.

## Why does the server refuse its journal?

If confirmed journal changes are missing or damaged, the server and `jobdb check` refuse to start. Keep the job file and its sidecars together. Restore a checked backup with `jobdb restore`, or use `jobdb repair` only after reviewing its stated loss. After a restore or repair, open pages show a notice and must reload before more work.


### What happens if the server cannot answer on my first visit?

On a page delivered by a BETA server, a first-visit network or server error makes the app wait and retry. **Use this browser only** explicitly chooses a separate local factory. Sign in after the connection returns; the server keeps the shared work.
