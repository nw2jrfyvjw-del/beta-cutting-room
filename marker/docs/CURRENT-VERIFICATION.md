# Current source verification

This is the development source update requested on 16 November 2026. It includes the integrated pattern, stock, production, server, accessibility, documentation and recovery work through the latest cutting-room corrections.

## Confirmed for this source update

- The public source tree was produced with the repository's Git archive export-ignore rules and public-root templates.
- The public export scan reported no internal-file, internal-wording or local-path findings. Its remaining failure is the readiness source fingerprint mismatch.
- The pinned public npm dependency snapshot regenerated without changes, with lifecycle scripts disabled.
- The export check's existing planted-file self-test passed.

## Open before a verified release

- Readiness measurements refer to a different source fingerprint. Rebuild the complete final source and record a fresh measured run before using its performance table as evidence for this snapshot.
- Earlier validation records include failing regression checks. A complete final merged regression run and the previously deferred durability/load gates are still required. This source push does not establish that those failures are fixed.
- Matching diagnosis has a documented minor warning limitation (C19-C06).
- Physical printer/scanner/cutter and factory acceptance remain separate requirements.

CI on main is expected to expose the remaining readiness issue. Do not interpret older passing test totals, benchmarks, downloads or the hosted application as verification of this exact source snapshot. This push creates no version tag or release assets and does not update the hosted site.
