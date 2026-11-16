"""Check actual before/after CLI ticket data, independently of the Rust helper."""
import json
from pathlib import Path
import sys

before, after, order_file, report_file = map(Path,sys.argv[1:])
expected=json.loads(order_file.read_text())['quantities']
old=json.loads(before.read_text());new=json.loads(after.read_text())
report=[]
for size,quantity in expected.items():
    a=[s['number'] for b in old if b['size']==size for s in b['stickers']]
    b=[s['number'] for bundle in new if bundle['size']==size for s in bundle['stickers']]
    assert len(a)==quantity and len(b)==quantity
    assert sorted(b)==list(range(1,quantity+1)), (size,b)
    report.append(dict(size=size,quantity=quantity,before_repeated=len(a)-len(set(a)),after_repeated=len(b)-len(set(b))))
assert any(r['before_repeated'] for r in report)
assert len({b['number'] for b in new})==len(new)
report_file.write_text(json.dumps(report,indent=2));print(json.dumps(report))
