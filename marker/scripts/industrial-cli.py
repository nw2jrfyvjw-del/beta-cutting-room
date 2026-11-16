"""Run original synthetic fixtures against built CLIs; no geometry engine here.

Usage: python industrial-cli.py <beta-marker.exe> <beta-marker-floor.exe> <evidence>
Peak memory is sampled via Windows GetProcessMemoryInfo, not Python's own RSS.
"""
import ctypes
from ctypes import wintypes
import json
import os
from pathlib import Path
import subprocess
import sys
import time

marker, floor, out = sys.argv[1:]
out = Path(out)
out.mkdir(parents=True, exist_ok=True)
fixtures = Path(os.environ.get('BETA_QA_BASE_FIXTURES', str(out.parent/'browser')))
results = []


class Counters(ctypes.Structure):
    _fields_ = [('cb', wintypes.DWORD), ('PageFaultCount', wintypes.DWORD)] + [
        (n, ctypes.c_size_t) for n in ('PeakWorkingSetSize', 'WorkingSetSize',
        'QuotaPeakPagedPoolUsage', 'QuotaPagedPoolUsage', 'QuotaPeakNonPagedPoolUsage',
        'QuotaNonPagedPoolUsage', 'PagefileUsage', 'PeakPagefileUsage')]


def run(name, exe, args):
    start = time.perf_counter()
    with (out / (name + '.stdout')).open('wb') as stdout, (out / (name + '.stderr')).open('wb') as stderr:
        p = subprocess.Popen([exe, *map(str, args)], stdout=stdout, stderr=stderr,
                             creationflags=subprocess.CREATE_NO_WINDOW)
        peak = 0
        while p.poll() is None:
            c = Counters()
            c.cb = ctypes.sizeof(c)
            if ctypes.windll.psapi.GetProcessMemoryInfo(wintypes.HANDLE(p._handle), ctypes.byref(c), c.cb):
                peak = max(peak, c.PeakWorkingSetSize)
            if time.perf_counter() - start > float(os.environ.get('BETA_QA_TIMEOUT', '300')):
                p.kill()
                p.wait()
                results.append(dict(name=name, timeout=True, seconds=time.perf_counter()-start,
                                    sampled_peak_working_set_bytes=peak))
                (out/'cli-results.json').write_text(json.dumps(results,indent=2))
                raise RuntimeError(name + ' exceeded configured limit; process stopped')
            time.sleep(.05)
    result = dict(name=name, exit=p.returncode, seconds=time.perf_counter()-start,
                  sampled_peak_working_set_bytes=peak)
    results.append(result)
    (out / 'cli-results.json').write_text(json.dumps(results, indent=2))
    print(json.dumps(result), flush=True)
    if p.returncode:
        raise RuntimeError((out / (name + '.stderr')).read_text(errors='replace')[-3000:])


job = json.loads(Path(os.environ.get('BETA_QA_JOB', str(fixtures/'marker-500.job.json'))).read_text())
jobfile = out / '500.job.json'
jobfile.write_text(json.dumps(job))
if os.environ.get('BETA_QA_SKIP_NEST') != '1':
    run('nest500', marker, ['nest', jobfile, '--time', '2', '--seed', '42', '--workers', '1', '-o', out/'500.result.json'])
    run('validate500', marker, ['validate', jobfile, out/'500.result.json'])
if os.environ.get('BETA_QA_SINGLE') == '1':
    sys.exit(0)
register = json.loads((fixtures/'rolls-30.json').read_text())
register['rolls'] = [dict(register['rolls'][0], id=f'R{i}') for i in range(200)]
rollfile = out / 'rolls200.json'
rollfile.write_text(json.dumps(register))
run('rolls200', marker, ['roll', 'inspect', rollfile, '-o', out/'inspection.json'])
run('bundles5000', marker, ['cutroom', 'bundle', fixtures/'lay-5000.json', '--pieces-per-bundle', '1', '-o', out/'bundles.json'])
assert len(json.loads((out/'bundles.json').read_text())) == 5000
dxf = ('0\nSECTION\n2\nENTITIES\n0\nLWPOLYLINE\n8\n1\n90\n4\n70\n1\n10\n0\n20\n0\n10\n100\n20\n0\n10\n100\n20\n100\n10\n0\n20\n100\n0\nENDSEC\n'
       + ('999\n' + 'x'*94 + '\n')*105920 + '0\nEOF\n')
(out/'large.dxf').write_text(dxf, newline='\n')
run('dxf10mb', marker, ['import', out/'large.dxf', '--width', '1500', '-o', out/'import.job.json'])
header = 'schema_version,external_id,purchase_order,buyer,style,colour,size,quantity,due_date\n'
csv = header+'\n'.join(f'1,O{i},PO-{i},synthetic,Style-{i%3},navy,M,60,2026-11-30' for i in range(50))
(out/'orders50.request.json').write_text(json.dumps(dict(op='import', data=dict(kind='orders',format='csv',bytes=list(csv.encode())))))
if floor != '-':
    run('orders50', floor, [out/'orders50.request.json'])
    assert len(json.loads((out/'orders50.stdout').read_text())['state']['orders']) == 50
if os.environ.get('BETA_QA_SKIP_PIPELINES') == '1':
    sys.exit(0)
# Files remain separate at baseline: 3 styles x 3 colours x 2 fabric jobs.
# Original simple shapes isolate production arithmetic from garment fit.
for s in range(3):
    for c in range(3):
        for fabric in ('shell', 'lining'):
            key=f'S{s+1}-C{c+1}-{fabric}'
            sizes=['S','M','L','XL','XXL']
            j=dict(job, name=key, order=None, pieces=[dict(job['pieces'][0],id='panel-'+size,size=size,quantity=1,material=fabric) for size in sizes])
            order=dict(format='beta-marker.cutorder/v2',name=key,job=j,quantities=dict(zip(sizes,[40,60,100,80,54 if c==2 else 53])),max_plies=50,max_garments_per_marker=5,overcut_pct=0)
            orderfile=out/(key+'.json');orderfile.write_text(json.dumps(order))
            run(key,marker,['pipeline',orderfile,'--rolls',fixtures/'rolls-30.json','--time-per-marker','.01','--final-time','.02','--max-markers','5','--search-nodes','1000','--colour',['navy','red','white'][c],'-o',out/key])
            plan=json.loads((out/key/'cutplan.json').read_text())
            assert plan['complete'] and plan['ordered']==order['quantities']==plan['planned']
            for size, quantity in order['quantities'].items():
                assert sum(lay['ratio'].get(size, 0)*lay['passes'] for lay in plan['lays']) == quantity
            assert abs(sum(lay['marker_length_mm']*lay['passes']/1000 for lay in plan['lays'])-plan['total_fabric_m']) < 1e-7
