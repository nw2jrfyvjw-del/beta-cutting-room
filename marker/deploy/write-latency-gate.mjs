// A write-latency gate for the normal-rate 200-order r5 load case.
// Run fix15b-load.mjs with 30 people, 5 minutes, speed 1 and the 200-order fixture,
// then: node write-latency-gate.mjs <summary.json> [max-p50-ms] [max-p95-ms]
// Single-run sentinel: 115% of the published 94/312 ms baseline.
// Release acceptance separately compares paired medians (15%).
import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
import {dirname, join} from 'node:path';
import {pathToFileURL} from 'node:url';

export function writeLatencyFailures(summary, {p50 = 108.1, p95 = 358.8} = {}) {
  const failures = [];
  const write = summary?.ms?.write;
  if (summary?.people !== 30 || summary?.minutes < 5 || summary?.speed !== 1)
    failures.push('Use 30 people, at least five minutes, and normal speed 1.');
  if (summary?.failed !== 0) failures.push('The load run contains failed requests.');
  if (!Number.isFinite(write?.n) || write.n < 80)
    failures.push('At least 80 successful write replies are required.');
  for (const [key, limit] of [['p50', p50], ['p95', p95]]) {
    if (!Number.isFinite(limit) || limit <= 0) throw Error('Latency limits must be positive milliseconds.');
    const value = write?.[key];
    if (!Number.isFinite(value) || value < 0 || value > limit)
      failures.push(`Write ${key} ${value ?? 'missing'} ms exceeds ${limit} ms or is invalid.`);
  }
  if (Number.isFinite(write?.p50) && Number.isFinite(write?.p95) && write.p50 > write.p95)
    failures.push('Write percentiles are inconsistent.');
  return failures;
}

export function pairedMedianFailures(baseline, candidate) {
  const failures = [];
  if (!Array.isArray(baseline) || !Array.isArray(candidate) || baseline.length < 3 || baseline.length !== candidate.length)
    return ['Supply at least three complete paired baseline/candidate summaries.'];
  for (const run of [...baseline, ...candidate]) failures.push(...writeLatencyFailures(run, {p50: Number.MAX_VALUE, p95: Number.MAX_VALUE}));
  if (failures.length) return failures;
  const median = values => { const a = [...values].sort((a,b)=>a-b), n=a.length; return n%2 ? a[n>>1] : (a[n/2-1]+a[n/2])/2; };
  for (const key of ['p50', 'p95']) {
    const before = median(baseline.map(s=>s.ms.write[key])), after = median(candidate.map(s=>s.ms.write[key]));
    if (after > before * 1.15) failures.push(`Paired median write ${key}: ${after} ms exceeds baseline ${before} ms by more than 15%.`);
  }
  return failures;
}

if (import.meta.url === pathToFileURL(process.argv[1] ?? '').href) {
const [file, p50Arg, p95Arg] = process.argv.slice(2);
if (file === '--paired') {
  const baseline = JSON.parse(readFileSync(p50Arg, 'utf8').replace(/^\uFEFF/, ''));
  const candidate = JSON.parse(readFileSync(p95Arg, 'utf8').replace(/^\uFEFF/, ''));
  const failures = pairedMedianFailures(baseline, candidate);
  console.log(JSON.stringify({rule: 'paired-median acceptance: both percentiles within 15%', pass: !failures.length, failures}, null, 2));
  if (failures.length) process.exitCode = 1;
} else if (file === '--self-test') {
  const valid = {people: 30, minutes: 5, speed: 1, failed: 0, ms: {write: {n: 98, p50: 104, p95: 330}}};
  assert.deepEqual(writeLatencyFailures(valid), []);
  for (const [p50, p95] of [[119, 379], [120, 330], [104, 380], [207, 909], [null, 330]]) {
    const bad = structuredClone(valid); bad.ms.write.p50 = p50; bad.ms.write.p95 = p95;
    assert.ok(writeLatencyFailures(bad).length);
  }
  for (const patch of [{failed: 1}, {people: 1}, {minutes: 1}, {speed: 6}, {ms: {write: {n: 1, p50: 1, p95: 2}}}])
    assert.ok(writeLatencyFailures({...valid, ...patch}).length);
  assert.deepEqual(writeLatencyFailures(valid, {p50: 104, p95: 330}), []);
  assert.ok(writeLatencyFailures({...valid, ms: {write: {n: 100, p50: 119, p95: 379}}}).length);
  assert.deepEqual(pairedMedianFailures([valid,valid,valid],[valid,valid,valid]), []);
  const slow = {...valid, ms: {write: {n: 100, p50: 150, p95: 450}}};
  assert.equal(pairedMedianFailures([valid,valid,valid],[slow,slow,slow]).length, 2);
  assert.deepEqual(pairedMedianFailures([valid,valid,valid],[valid,slow,valid]), []);
  console.log('PASS: write latency gate accepts limits and rejects regressions, failed or undersized runs (16 cases, including synthetic 119/379 and paired medians).');
} else {
  if (!file) throw Error('Supply the normal-rate 200-order load summary.json or --self-test.');
  const summary = JSON.parse(readFileSync(file, 'utf8').replace(/^\uFEFF/, ''));
  const note = readFileSync(join(dirname(file), 'load.log'), 'utf8')
    .split('\n').find(line => line.startsWith('NOTE job database'));
  const fixture = note && JSON.parse(note.slice(note.indexOf('{')));
  assert.equal(fixture?.orders, 200, 'The gate requires the 200-order fixture.');
  assert.ok(fixture.records >= 53000, 'The gate requires the complete large fixture.');
  const limits = {p50: p50Arg === undefined ? 108.1 : Number(p50Arg), p95: p95Arg === undefined ? 358.8 : Number(p95Arg)};
  const failures = writeLatencyFailures(summary, limits);
  console.log(JSON.stringify({pass: failures.length === 0, rule: p50Arg === undefined && p95Arg === undefined ? "per-run sentinel (published baseline x 1.15); paired medians required for release acceptance" : "custom per-run sentinel; paired medians required for release acceptance", limits_ms: limits, write_ms: summary.ms?.write, failures}, null, 2));
  if (failures.length) process.exitCode = 1;
}
}
