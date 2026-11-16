"""Loopback-only native portfolio integration check. Run in the assigned benchmark folder.
Usage: python native-portfolio-smoke.py PATH_TO_CLI OUTPUT_DIR
The fixture is the public FreeSewing Teagan ratio job in the archived source. Only its own server/CLI processes are stopped.
"""
import concurrent.futures,json,os,re,signal,subprocess,sys,time,urllib.request
from pathlib import Path
binary=Path(sys.argv[1]).resolve();out=Path(sys.argv[2]).resolve();out.mkdir(parents=True,exist_ok=True)
root=binary.parent.parent
source=root/(root/'source09-dir').read_text().strip()
job=json.loads((source/'marker/testdata/open/freesewing/teagan-ratio.job.json').read_text())
job['name']='Public native Stop fixture - Teagan'

job_path=out/'job.json';job_path.write_text(json.dumps(job))
env=dict(os.environ);env.pop('BETA_TOKEN',None)
report={"checks":[]}
def check(ok,name):
 if not ok:raise AssertionError(name)
 report['checks'].append(name)
def validate(result,path):
 path.write_text(json.dumps(result))
 r=subprocess.run([str(binary),'validate',str(job_path),str(path),'--json'],capture_output=True,text=True,check=True)
 v=json.loads(r.stdout);check(v['ok'],'independent validation: '+path.name)
server=None;child=None
try:
 log=(out/'serve-errors.log').open('w')
 server=subprocess.Popen([str(binary),'serve','--port','0','--web-dir',str(out)],stdout=subprocess.PIPE,stderr=log,text=True,env=env)
 line=server.stdout.readline();match=re.search(r'http://(127\.0\.0\.1:\d+)',line)
 if not match:raise RuntimeError('Own loopback server did not start; see serve-errors.log')
 base='http://'+match[1]
 def request(path,payload=None):
  data=None if payload is None else json.dumps(payload).encode()
  req=urllib.request.Request(base+path,data=data,headers={'Content-Type':'application/json'})
  with urllib.request.urlopen(req,timeout=30) as response:return json.load(response)
 with concurrent.futures.ThreadPoolExecutor(max_workers=1) as pool:
  pending=pool.submit(request,'/api/nest',{'job':job,'options':{'preset':'production','cores':4,'seed':1}})
  deadline=time.monotonic()+20
  while time.monotonic()<deadline:
   state=request('/api/nest/status')
   if state.get('result'):break
   time.sleep(.02)
  check(bool(state.get('result')),'live checked layout before completion')
  check(state['running'],'live status during search')
  began=time.monotonic();stopped=request('/api/nest/cancel',{})
  check(stopped['cancelled'],'server Stop acknowledged')
  result=pending.result(timeout=20)
  report['server_stop_s']=time.monotonic()-began
  check(result['search']=={'preset':'production','time_limit_s':120.0,'cores':4},'native preset and core metadata')
  check(result['length']<=state['result']['length']+1e-6,'Stop retains global best or a later improvement')
  validate(result,out/'server-result.json')
  following=request('/api/nest',{'job':job,'options':{'preset':'overnight','time_limit_s':.1,'cores':1,'seed':1}})
  check(following['search']=={'preset':'overnight','time_limit_s':.1,'cores':1},'explicit time override and core cap')
  check(not request('/api/nest/status')['cancelled'],'fresh job resets cancellation')
  validate(following,out/'following-result.json')
 result_path=out/'cli-result.json'
 child=subprocess.Popen([str(binary),'nest',str(job_path),'--preset','production','--cores','4','--seed','1','--progress-json','-o',str(result_path)],stdout=(out/'cli.log').open('w'),stderr=subprocess.PIPE,text=True,env=env)
 first=None
 for line in child.stderr:
  try:event=json.loads(line)
  except ValueError:continue
  if event.get('result'):first=event;break
 check(first is not None,'CLI streams checked layout JSON')
 began=time.monotonic();child.send_signal(signal.SIGINT);child.communicate(timeout=20)
 check(child.returncode==0,'Ctrl+C completes successfully with a retained result')
 report['cli_stop_s']=time.monotonic()-began
 result=json.loads(result_path.read_text());check(result['search']['cores']==4,'CLI reports actual pool count')
 check(result['length']<=first['result']['length']+1e-6,'CLI retains best on Ctrl+C')
 validate(result,out/'cli-replayed.json')
 report['passed']=True
finally:
 for process in [child,server]:
  if process is not None and process.poll() is None:
   process.terminate()
   try:process.wait(timeout=5)
   except subprocess.TimeoutExpired:process.kill();process.wait()
 (out/'report.json').write_text(json.dumps(report,indent=2))
print(json.dumps(report))
