# Native 0.9 matrix

The runner executes trials sequentially. Every child inherits the same eight-CPU affinity and nice level 10 from its parent. One-worker results do not run concurrently with other trials. The larger portfolios therefore use more CPU at the same wall-time allowance.

`prepare SAMPLE_JSONL MARKER_DIR OUT` freezes 100 of the existing 300 eligible public Lectra tasks: 25 in each piece-count group, with eight or nine from each original efficiency stratum. SHA-256 ranking of `round09-20261030:<id>` selects tasks without looking at results. Five per stratum (60 total) form the Production subset. The plan records every input hash and ID before timing begins.

The garment suite contains Simon, Teagan and Titan FreeSewing ratio jobs and all seven original BETA blocks at S1/M2/L1. Each uses open/folded and clean/20 mm starting-defect variants. Folded width is half the flat width. Teagan fold lines follow the previous public launch benchmark recipe. BETA blocks use the original Indian adult example chart and 0.5 mm curve tolerance.

Conditions are 0.8 one worker / 60 seconds; candidate four and eight workers / 60 seconds; candidate Production eight workers / 120 seconds. Every garment has all four conditions. Condition order rotates by task. There are 520 trials. The native legacy time allowance excludes some preparation; the new shared deadline includes packing preparation after entry. Actual wall time is retained for every trial.

Build both CLIs from committed `git archive` snapshots. Put immutable binaries at `ROOT/bin/beta-marker08` and `ROOT/bin/beta-marker09`, and the frozen plan at `ROOT/out/plan.json`. `run ROOT` resumes completed rows only when plan and binary hashes match. A trial ceiling of budget plus 180 seconds prevents an upstream construction hang from stopping the entire matrix; checkpoint recovery is recorded explicitly. Every saved result is checked by the candidate CLI's independent validator.

`summarize ROOT` requires the completion marker and exports geometry-free evidence in the existing `beta-launch8-paired/1` summary shape, with added condition fields. It reports paired changes and changes against Lectra by piece-count group, plus occupied efficiency and useful yield for each garment suite/layout/defect group. Ties use 0.1 percentage points, as in the existing native public runner. Failed or invalid trials remain in attempt counts.

Keep server addresses, keys, private data and machine-specific local paths out of these files. Keep source archives, downloaded public inputs, trial layouts and temporary build products in a benchmark folder outside the repository.
