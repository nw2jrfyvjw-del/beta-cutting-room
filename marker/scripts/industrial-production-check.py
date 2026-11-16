"""Independent count and fabric arithmetic over industrial-cli.py output."""
import json
from pathlib import Path
import sys

root = Path(sys.argv[1])
checks = 0
jobs = []
for path in sorted(root.glob('S[1-3]-C[1-3]-*.json')):
    order = json.loads(path.read_text())
    if 'quantities' not in order:
        continue
    plan = json.loads((root/path.stem/'cutplan.json').read_text())
    bundles = json.loads((root/path.stem/'bundles.json').read_text())
    for size, quantity in order['quantities'].items():
        assert sum(lay['ratio'].get(size, 0)*lay['passes'] for lay in plan['lays']) == quantity
        checks += 1
        # Original fixture has exactly one physical panel per garment for each fabric.
        assert sum(len(b['stickers']) for b in bundles if b['size'] == size) == quantity
        checks += 1
    expected = 0
    for lay in plan['lays']:
        fabric = lay['marker_length_mm']*lay['passes']/1000
        assert abs(fabric-lay['fabric_m']) < 1e-8
        expected += fabric
        checks += 1
    assert abs(expected-plan['total_fabric_m']) < 1e-7
    checks += 1
    jobs.append(dict(job=path.stem,garments=sum(order['quantities'].values()),fabric_m=expected,lays=len(plan['lays'])))
assert len(jobs) == 18
assert sum(j['garments'] for j in jobs if j['job'].endswith('-shell')) == 3000
assert sum(j['garments'] for j in jobs if j['job'].endswith('-lining')) == 3000
result=dict(checks=checks+3,jobs=jobs)
(root/'independent-production.json').write_text(json.dumps(result,indent=2))
print(json.dumps(dict(checks=result['checks'],jobs=len(jobs),fabric_m=sum(j['fabric_m'] for j in jobs))))
