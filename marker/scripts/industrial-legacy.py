"""Open an unchanged historical public BETA job with the supplied newer CLI."""
import hashlib
import json
from pathlib import Path
import subprocess
import sys

exe, directory = sys.argv[1:3]
commit = sys.argv[3] if len(sys.argv)>3 else 'bd2a230'
root=Path(directory);root.mkdir(parents=True,exist_ok=True)
source=subprocess.run(['git','show',commit+':marker/examples/jobs/shirts-sml.json'],capture_output=True,check=True).stdout
job=root/'legacy.job.json';job.write_bytes(source)
result=root/'legacy.result.json'
subprocess.run([exe,'nest',str(job),'--time','0.1','--seed','42','--workers','1','-o',str(result)],capture_output=True,check=True,timeout=60)
validation=subprocess.run([exe,'validate',str(job),str(result),'--json'],capture_output=True,check=True,timeout=60)
(root/'validation.json').write_bytes(validation.stdout)
j=json.loads(source);actual=json.loads(result.read_text());ratios=(j.get('order') or {}).get('sizes')
expected=sum((p.get('quantity',1)+p.get('mirror_quantity',0))*(ratios.get(p.get('size'),0) if ratios is not None else 1) for p in j['pieces'])
assert len(actual['placements'])==expected
report=dict(source_commit=commit,source_path='marker/examples/jobs/shirts-sml.json',input_sha256=hashlib.sha256(source).hexdigest(),format=j['format'],expected_copies=expected,placements=len(actual['placements']),valid=json.loads(validation.stdout)['ok'])
(root/'legacy.json').write_text(json.dumps(report,indent=2));print(json.dumps(report))
