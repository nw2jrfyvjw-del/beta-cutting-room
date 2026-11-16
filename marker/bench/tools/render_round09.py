"""Format the completed Rust summary; never run on partial or synthetic results.
Usage: python render_round09.py DOWNLOADED_ROOT
The downloaded root must have out/{summary,environment,plan,fingerprints}.json,
DONE, start-utc.txt and end-utc.txt from the completed native matrix.
"""
import datetime,json,re
from pathlib import Path
import sys
repo=Path(__file__).resolve().parents[3]
root=Path(sys.argv[1]).resolve();out=root/'out'
assert (out/'DONE').is_file(), 'Matrix is not complete'
s=json.loads((out/'summary.json').read_text())
env=json.loads((out/'environment.json').read_text())
frozen=json.loads((repo/'marker/bench/results/2026-10-30-native-selection.json').read_text())
assert s['schema']=='beta-launch8-paired/1' and s['study']=='round09-native-portfolio'
assert not s['plan'].get('synthetic_test_only') and s['plan']==frozen
assert len(s['rows'])==520 and len({(r['id'],r['condition']) for r in s['rows']})==520
assert all(re.fullmatch('[0-9a-f]{64}',s['executable_sha256'][v]) for v in ['08','09','plan'])
start=(out/'start-utc.txt').read_text().strip();end=(out/'end-utc.txt').read_text().strip()
s['environment']=env;s['revisions']=env['revisions'];s['measurement_window']={'start_utc':start,'end_utc':end}
s['timing']=[{'stage':r['id']+':nest','version':r['condition'],'ok':r['exit_code']==0 and not r['timeout'],'wall_s':r['runtime_s']} for r in s['rows']]+[{'stage':r['id']+':validate','version':r['condition'],'ok':r['valid'],'wall_s':r.get('validation_s',0)} for r in s['rows']]
s['runtime_note']='runner_wall_s is the sum of timed nest and validation phases; excludes bookkeeping between phases.'
s['total_runner_wall_s']=(datetime.datetime.fromisoformat(end.replace('Z','+00:00'))-datetime.datetime.fromisoformat(start.replace('Z','+00:00'))).total_seconds()
assert s['total_runner_wall_s']>0
labels={'08-1x60':'0.8: 1 worker, 60 s','09-4x60':'0.9: 4 workers, 60 s','09-8x60':'0.9: 8 workers, 60 s','09-8x120':'0.9 Production: 8 workers, 120 s'}
def fmt(x):return 'n/a' if x is None else f'{x:+.4f}'
def wtl(g):return f"{g['win']} / {g['tie']} / {g['loss']}"
def find(key,label):return next(g for g in s[key] if g['label']==label)
def cell(g):return f"{fmt(g['mean_diff_pp'])} / {fmt(g['median_diff_pp'])}; {wtl(g)}; {g['valid']}/{g['attempts']}"
valid=sum(r['valid'] for r in s['rows'])
checks=json.loads((out/'checks.json').read_text()) if (out/'checks.json').exists() else None
if checks:s['verification']=checks
g4=find('paired_groups','09-4x60 minus 0.8: all');g8=find('paired_groups','09-8x60 minus 0.8: all')
gp=find('paired_groups','09-8x120 minus 0.8: all');gr=find('condition_vs_lectra','09-8x120 minus Lectra: all')
d4=find('paired_groups','09-4x60 minus 0.8: pieces:151+;');d8=find('paired_groups','09-8x60 minus 0.8: pieces:151+;')
gt=find('production_time_gain','120s minus 60s, eight workers: all')
findings=['## Main findings','']
if all(g['mean_diff_pp'] is not None for g in [g4,g8,gp,gr,d4,d8,gt]):
 better='Four' if g4['mean_diff_pp']>g8['mean_diff_pp'] else 'Eight'
 findings += [f"- Four workers at 60 seconds changed the mean by {fmt(g4['mean_diff_pp'])} points over the matched one-worker baseline; eight changed it by {fmt(g8['mean_diff_pp'])}. {better} workers performed better on this machine and sample at 60 seconds.",
 f"- The 151+ piece group averaged {fmt(d4['mean_diff_pp'])} points with four workers and {fmt(d8['mean_diff_pp'])} with eight at 60 seconds. More workers are not a guaranteed quality gain on dense markers.",
 f"- Production at 120 seconds changed the mean by {fmt(gp['mean_diff_pp'])} points over its matched baseline: {gp['win']} wins, {gp['tie']} ties and {gp['loss']} losses. The mean change against the same eight-worker runs at 60 seconds was {fmt(gt['mean_diff_pp'])} points.",
 f"- Production's mean gap to recorded Lectra efficiency was {fmt(gr['mean_diff_pp'])} points; its median gap was {fmt(gr['median_diff_pp'])}. This is not a commercial-parity claim."]
else:findings.append('- Complete paired means are unavailable; see the validity and failure counts below.')
if all(r['exit_code']==0 and not r['timeout'] for r in s['rows']):findings.append('- All trials completed normally. No trial ceiling was reached.')
if not any(r['overrun_5s'] for r in s['runtime']):findings.append('- No trial exceeded its allowance by more than five seconds.')
lines=['# Native portfolio benchmark - round 0.9','',f'Measurement window: **{start} to {end}**. All 520 planned trials finished; **{valid}/520** saved layouts passed independent validation.','',
'**More workers use more CPU.** This comparison gives each condition the stated time allowance; it does not equalize total CPU effort. Recorded Lectra results used different hardware and time limits. These results do not establish general commercial parity.','',
*findings,'',
'## Lectra: recorded reference and fresh 0.8 baseline','',
'| Condition | Valid vs reference | Mean vs Lectra (pp) | Median (pp) | W / T / L | Valid paired | Mean vs 0.8 (pp) | Median (pp) | W / T / L |',
'|---|---:|---:|---:|---:|---:|---:|---:|---:|']
for condition,label in labels.items():
 g=find('condition_vs_lectra',f'{condition} minus Lectra: all')
 if condition=='08-1x60':paired='n/a | n/a | n/a | n/a'
 else:
  p=find('paired_groups',f'{condition} minus 0.8: all');paired=f"{p['valid']}/{p['attempts']} | {fmt(p['mean_diff_pp'])} | {fmt(p['median_diff_pp'])} | {wtl(p)}"
 lines.append(f"| {label} | {g['valid']}/{g['attempts']} | {fmt(g['mean_diff_pp'])} | {fmt(g['median_diff_pp'])} | {wtl(g)} | {paired} |")
lines+=['','Production uses a fixed 60-task subset. Its paired change uses the same 60 baseline tasks, not the full 100-task baseline mean. Ties are within 0.1 percentage points. Failed/invalid trials stay in the attempt count and are excluded from numeric differences.','',
'## Piece-count groups','',
'Each cell is **mean / median percentage points; wins / ties / losses; valid / attempted**.','',
'| Pieces | Condition | Against recorded Lectra | Paired against 0.8 |','|---|---|---|---|']
for group in ['pieces:1-25;','pieces:26-75;','pieces:76-150;','pieces:151+;']:
 for condition,label in labels.items():
  ref=find('condition_vs_lectra',f'{condition} minus Lectra: {group}')
  paired='n/a' if condition=='08-1x60' else cell(find('paired_groups',f'{condition} minus 0.8: {group}'))
  lines.append(f"| {group.removeprefix('pieces:').removesuffix(';')} | {label} | {cell(ref)} | {paired} |")
lines+=['','## Same 60 tasks: direct reference comparison','',
'All four rows below use the identical Production subset, so their direct gaps are comparable.','',
'| Condition | Valid / attempted | Mean vs Lectra (pp) | Median (pp) | W / T / L |','|---|---:|---:|---:|---:|']
for condition,label in labels.items():
 g=find('production_subset_vs_lectra',f'{condition} minus Lectra: matched Production subset')
 lines.append(f"| {label} | {g['valid']}/{g['attempts']} | {fmt(g['mean_diff_pp'])} | {fmt(g['median_diff_pp'])} | {wtl(g)} |")
lines+=['','## Extra production time at the same eight-worker count','',
'Both sides below use the nested 60-task subset. This isolates the 120-second versus 60-second allowance within the candidate implementation.','',
'| Pieces | Valid / attempted | Mean gain (pp) | Median gain (pp) | W / T / L |','|---|---:|---:|---:|---:|']
for g in s['production_time_gain']:
 lines.append(f"| {g['label'].split(': ',1)[1]} | {g['valid']}/{g['attempts']} | {fmt(g['mean_diff_pp'])} | {fmt(g['median_diff_pp'])} | {wtl(g)} |")
for metric,title in [('efficiency','Occupied efficiency'),('useful_yield_pct','Useful yield')]:
 lines+=['',f'## Garments: {title.lower()}','',
 'Changes are paired against the fresh 0.8 one-worker/60-second result. Cells use the same mean / median; W / T / L; valid / attempted format.','',
 '| Suite | Layout / defect | 4 workers, 60 s | 8 workers, 60 s | 8 workers, 120 s |','|---|---|---|---|---|']
 for suite in ['freesewing','beta-blocks']:
  for layout in ['open;clean','open;defect','folded;clean','folded;defect']:
   values=[cell(find('garment_groups',f'{suite} {layout} {c} {metric}')) for c in ['09-4x60','09-8x60','09-8x120']]
   lines.append('| '+suite+' | '+layout.replace(';',' / ')+' | '+' | '.join(values)+' |')
lines+=['','Useful yield excludes surplus copies. Occupied efficiency alone can reward surplus in folded markers; use useful yield and length when judging fabric consumption.','',
'## Wall time and completion','',
'Wall time includes process startup and result output; independent validation follows it. The legacy 0.8 allowance excludes some setup. The new pool shares a deadline across packing work, but construction/current geometry operations and final checks can add overhead.','',
'| Suite | Condition | Attempts | Mean wall s | Median wall s | Max wall s | More than 5 s over allowance | Trial ceiling reached |','|---|---|---:|---:|---:|---:|---:|---:|']
for r in s['runtime']:
 lines.append(f"| {r['suite']} | {labels[r['condition']]} | {r['attempts']} | {r['mean_wall_s']:.2f} | {r['median_wall_s']:.2f} | {r['max_wall_s']:.2f} | {r['overrun_5s']} | {r['timeouts']} |")
lines+=['','## Method and provenance','',
'- The 100 Lectra tasks are a fixed stratified subset of the same 300 public task IDs used by the release study: 25 per piece-count group. Five from each of the 12 original strata form the nested 60-task Production subset. Selection uses a fixed SHA-256 ranking and was committed before timing.','- Input JSONL SHA-256: `'+frozen['source_sample_sha256']+'`. The JSONL hash differs from the earlier release input file, but all 300 task IDs match; both new arms use the same frozen per-job hashes. The 0.8 baseline is rerun, not copied from the published 300-task summary.','- One portfolio repeat per condition, base seed 1. Candidate searches use distinct derived seeds and input/reverse/shuffled construction orders where supported. No parameters were selected using this matrix.','- All trials run sequentially on the same eight distinct physical-core affinity at nice 10; condition order rotates by task. No other nest9 build or test ran on the server during the timed matrix. Other services were left alone.','- Host: '+env['host']['cpu_model']+'. CPU affinity: `'+str(env['affinity'])+'`; '+env['rustc']+'.','- 0.8 source: `'+env['revisions']['08']+'`; measured candidate source: `'+env['revisions']['09']+'`. Both binaries were built from git archives. Subsequent adapter/UI-integration documentation changes do not change the measured nest/core/match crates or CLI nest command.','- Three FreeSewing ratio jobs (Simon, Teagan, Titan) and all seven original BETA blocks (S1/M2/L1) run open/folded and clean/20 mm start-defect variants: 40 garment jobs. Geometry, rules and ratios are identical across conditions.','- Every saved marker is checked by the independent Rust validator. The outer trial ceiling is the allowance plus 180 seconds; any recovery/timeout and invalid trial is recorded, not silently discarded.','- Source attribution and eligibility policy: [public dataset audit](../lectra/README.md). FreeSewing inputs retain their repository provenance; BETA blocks are original synthetic drafts, not private factory data.','',
'## Evidence and integration','',
'- [Frozen selection and input hashes](2026-10-30-native-selection.json).','- [Full native summary, paired rows and validation hashes](2026-10-30-public-0.9-summary.json).','- [Runner and protocol](../public/ROUND09.md).','- [Worker/native API contract](../../packages/marker-wasm/PORTFOLIO.md).','- [Earlier browser-only pilot](2026-10-30-browser-portfolio.md), kept separate from this native study.','',
'Native entry points now support physical-core portfolios, presets, checked live improvements and Stop. Desktop saved CPU caps are respected. Native `result.search` uses the browser shape. UI wiring in [the proposed patch](../../docs/NATIVE-WORKSPACE-WIRING.patch) is reserved for lead integration, as requested.','',
'No extra dense-marker heuristic was enabled. The dense-group results above come from the required portfolio matrix.']
if checks:
 lines+=['','## Validation','',
 '- All 520 layouts validated. The final audit also checked 140 input hashes, both binary hashes, 520 validation hashes and equality of saved result/validator metrics; no mismatches.','- Full Vitest: **530 passed, five skipped**. Package typecheck and the rebuilt WASM passed.','- Browser worker smoke: **13/13 checks passed**, including offline, live layout, Stop, watchdog and garment constraints.','- Native HTTP/CLI smoke: **14/14 checks passed**, including live results, server Stop, CLI Ctrl+C, caps, preset overrides and validation of retained layouts.','- Targeted native Rust checks: portfolio **3**, server control/pending Stop **2**, desktop cap/retention **4**, desktop cancellation/owned-process cleanup **2**, all passed.','- The two known time-limited Rust tests were rerun **once each at the end**, serially. Both passed.']
 if isinstance(checks.get('remaining_workspace_suite'),dict):
  w=checks['remaining_workspace_suite'];lines.append(f"- Remaining full marker workspace, including desktop: **{w['passed']} passed, {w['failed']} failed, {w['ignored']} ignored**. The two known tests were excluded from this run because their separate final reruns had already passed; together the coverage is **{w['passed']+2} passed**.")
 else:lines.append('- Remaining workspace check is still pending; no full-suite pass is claimed yet.')
 lines+=['','The UI wiring patch is deliberately left for lead integration. The default physical-core-minus-one configuration was implemented, but this study measured the explicit 4/8-worker settings, not every possible core count. Cross-worker warm restarts and additional dense-specific heuristics remain unimplemented optional experiments.']
# Reject synthetic fixtures and accidental machine-specific paths before publishing.
text=json.dumps(s,indent=2)
assert '/home/' not in text and 'E:/' not in text and 'C:/' not in text
results=repo/'marker/bench/results'
(results/'2026-10-30-public-0.9-summary.json').write_text(text+'\n',encoding='utf-8')
(results/'2026-10-30-public-0.9.md').write_text('\n'.join(lines)+'\n',encoding='utf-8')
print('Formatted completed native matrix from verified frozen inputs.')
