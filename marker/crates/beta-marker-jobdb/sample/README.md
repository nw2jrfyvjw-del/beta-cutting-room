# Synthetic checked sample markers

These JSON files are outputs of BETA's release Rust WASM nester, using original
BETA blocks and no factory data. Reproduce through `../examples/nest_sample.mjs`.
Requested allowance: 120 s; seed: 24117. Runtime is stored honestly in each result.
The fixed outputs make sample opening deterministic. Regeneration is time-based
and need not be byte-identical. Every payload passes the independent Rust marker
validator. See `marker/docs/JOB-DATABASE.md` for widths, ratios and measured results.
