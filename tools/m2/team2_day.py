"""Public calls. Each MCP client is used only by its own worker. The Owner separately verifies counts."""
import concurrent.futures as cf, json, os, pathlib, re, statistics, subprocess, sys, threading, time
from contextlib import ExitStack
root,program,table=pathlib.Path(sys.argv[1]),sys.argv[2],json.loads(sys.argv[3]); people=[json.loads(l) for l in (root/'seats.jsonl').read_text().splitlines()]; assert len(people)==8
step_goals=[int(v) for v in os.environ.get('TEAM_STEPS','5,25,100,250').split(',')]
clock=time.perf_counter
# a client whose answers are held to whole ids; one that is timed or measured reads as a seat does
WHOLE=('--reply-view','whole')

import socket
def rows_read():
    with socket.socket(socket.AF_UNIX) as s:
        s.connect(str(root/'a.keys/door'))
        with s.makefile('rw') as f:
            f.write(json.dumps({'jsonrpc':'2.0','id':1,'method':'rows_read','params':{}})+'\n'); f.flush()
            return json.loads(f.readline())['result']['rows_read']

def failword(text):
    return next(iter(re.findall(r'(?:gate|talk|pack|tasks|notes|host|model|program)\.[a-z_]+',text)), 'no refusal word')
class Kit:
    def __init__(self,owner=None,budget="0",view=()):
        self.o=owner;self.head=None;self.pos=0;self.notes=0;self.receipts=0
        self.env=dict(PATH='/usr/bin:/bin',HOME=str(root),ONEIRON_REPLY_BUDGET=budget,ONEIRON_DOOR=str(root/('a.seat' if owner else 'a.keys/door')))
        self.place=json.loads(owner['place']) if owner else table;self.key= ['--as',owner['key']] if owner else []
        self.p=subprocess.Popen([program,*self.key,'mcp','--place',json.dumps(self.place),*view],env=self.env,cwd=root,stdin=subprocess.PIPE,stdout=subprocess.PIPE,stderr=subprocess.DEVNULL,text=True);self.id=0
    def close(self):
        self.p.stdin.close();self.p.wait(timeout=10)
    def call(self,verb,args,place=None,allow=False):
        self.id+=1; msg=dict(jsonrpc='2.0',id=self.id,method='tools/call',params=dict(name=verb.replace('.','_'),arguments={'args':args,'place':self.place if place is None else place}));self.p.stdin.write(json.dumps(msg)+'\n');self.p.stdin.flush();r=json.loads(self.p.stdout.readline());body=r.get('result',{}); ok=not body.get('isError') and body.get('structuredContent',{}).get('answer')=='done'
        if not ok:
            word=failword(str(body.get('content') or r.get('error')));
            if allow:return False,word
            raise ValueError(f'{verb} refused: {word}')
        return (True,body['structuredContent']['output']) if allow else body['structuredContent']['output']
    def seed(self,i,goal):
        for n in range(self.pos+1,goal+1):
            a={'placing':dict(room=self.o['room'],thread=None,head=self.head,answers=None,addressed=[],once_for=None,continues=None,regenerates=None,started_session=None),'parts':[dict(text=f'Builder {i} measured sample {n}: the check returned the expected count',quote=None)],'end':'Complete'}
            self.head=self.call('talk.turn.post',a)['turn'];self.pos=n
            if (n-1)%10==0:
                self.call('notes.create',dict(kind='observation',title=f'Sample {n} from seat {i}',text='Recorded the measured count for this sample',tags=[],about=[],source='Observed',written_from=[],origin=None,overrides=dict(extraction=None,level=None,retention=None,archive_after_days=None)));self.notes+=1
            if (n-1)%50==0:
                # One actual short program; no git, push or landing. Check its receipt instead of counting timer ticks.
                name=f'bench-seat-{i}-sample-{n}';self.call('program.run',dict(work=name,worktree=str(root),command='true',expect='',env=[]),table)
                for _ in range(120):
                    ans=self.call('program.read',name,table)
                    if ans['state']=='Ended':break
                    time.sleep(.1)
                assert ans['reads']=='done command passed' and ans['receipt'];self.receipts+=1
    def hook(self):
        e=dict(self.env,ONEIRON_PLACE=json.dumps(self.place),ONEIRON_ROOM=self.o['room'],ONEIRON_SESSION='measure-hook')
        start=clock();a=subprocess.run([program,*self.key,'hook','start','--query','sample count check'],env=e,cwd=root,capture_output=True,text=True,timeout=120);dt=(clock()-start)*1000
        assert a.returncode==0 and not a.stderr, f'hook start: rc={a.returncode} {failword(a.stderr)}';return round(dt,2),len(a.stdout.encode())

def read_full_page(k,ready):
    def send(name,args):
        k.id+=1;msg=dict(jsonrpc='2.0',id=k.id,method='tools/call',params=dict(name=name,arguments=args));k.p.stdin.write(json.dumps(msg)+'\n');k.p.stdin.flush();result=json.loads(k.p.stdout.readline())['result'];assert not result.get('isError');return result['content'][0]['text']
    parts=[];begin=clock();first=send('tasks_list',dict(args=dict(ready,count=0),place=table));part=first
    while part.startswith('[reply_more: '):
        header,_,payload=part.partition('\n');parts.append(payload);cursor=re.search(r', cursor ([^:]+):',header).group(1)
        if cursor=='none':break
        part=send('reply_more',{'cursor':cursor})
    if not parts:parts.append(first)
    data=''.join(parts);n=len(json.loads(data)['output']['tasks']);assert n==149
    return dict(ready_default_rows=n,ready_default_parts=len(parts),ready_default_bytes=len(data.encode()),ready_default_ms=round((clock()-begin)*1000,2))

with ExitStack() as stack,cf.ThreadPoolExecutor(max_workers=8) as pool:
    admin=Kit(view=WHOLE);stack.callback(admin.close); kits=[Kit(p) for p in people]
    for k in kits:stack.callback(k.close)
    pager=Kit(people[0],budget=os.environ.get('TEAM_PAGE_BUDGET','12000')) if os.environ.get('TEAM_MEASURE_PAGE')=='1' else None
    if pager:stack.callback(pager.close)
    rows=[];t0=clock()
    for j in range(150):
        rows.append(admin.call('tasks.create',dict(line=f'row-{j:03d}',role='Task',brief=dict(objective=f'measure row {j}',intent='',limits=[],read_first=[],done_means=['true',''],ask_when=[]),parent=None,waits_on=[],due=None,type_ref=None,assignee=None,open_to_take=True,watch=False,origin=None,written_from=[]))['task'])
    assert len(set(rows))==150;print(f'created 150 shared tasks in {clock()-t0:.2f}s',flush=True)
    barrier=threading.Barrier(8)
    def take(k):
        barrier.wait();return k.call('tasks.take',dict(task=rows[0]),table,allow=True)
    taken=list(pool.map(take,kits));winners=[i for i,(ok,r) in enumerate(taken) if ok];losers=[r for ok,r in taken if not ok]
    view=admin.call('tasks.get',dict(task=rows[0]),table);tries=admin.call('tasks.tries',dict(task=rows[0]),table)['tries'];print(f'take race: {len(winners)} won, refusals={losers}, owner state={view["state"]} tries={len(tries)}',flush=True);assert len(winners)==1 and losers==['tasks.not_holder']*7 and view['holder']==people[winners[0]]['person'] and len(tries)==1
    ready=dict(asked=None,origin=None,role=None,live_only=True,count=1,after=None,ready_only=True)
    def measure():
        ready_ms=[];hook_ms=[];size=[];ready_rows=[];hook_rows=[]
        for _ in range(3):
            before=rows_read(); start=clock();pg=kits[0].call('tasks.list',ready,table);ready_ms.append(round((clock()-start)*1000,2));assert pg['more'] and pg['next'] and len(pg['tasks'])==1
            between=rows_read(); ready_rows.append(between-before)
            ms,output=kits[0].hook();hook_ms.append(ms);size.append(output);hook_rows.append(rows_read()-between)
        # Our three measurements opened turns. Seed from the real head. Do not count measurement turns as load.
        kits[0].head=kits[0].call('talk.read.room',dict(room=people[0]['room'],after=None,rows=1,order='NewestFirst'))['head']
        data=root/'a.data';data_size=sum(f.stat().st_size for f in data.rglob('*') if f.is_file());print(json.dumps(dict(turns_seeded=sum(k.pos for k in kits),notes_seeded=sum(k.notes for k in kits),program_receipts=sum(k.receipts for k in kits),tasks=150,**(read_full_page(pager,ready) if pager else {}),ready_read_rows=ready_rows,hook_read_rows=hook_rows,ready_count1_ms=ready_ms,start_ms=hook_ms,hook_output_bytes=size,data_file_bytes=data_size)),flush=True)
    measure()
    for goal in step_goals:
        now=clock();list(pool.map(lambda pair:pair[1].seed(pair[0],goal),enumerate(kits)));print(f'completed {goal} seed turns/seat, last block {clock()-now:.2f}s',flush=True);measure()
    page=admin.call('tasks.list',dict(ready,count=256),table);assert len(page['tasks'])==149 and not page['more'];print('owner ready list: 149; one holder still on the raced row')
    barrier=threading.Barrier(8)
    def all_hooks(k):
        barrier.wait(); return k.hook()[0]
    started=clock(); waits=list(pool.map(all_hooks,kits));print('8 simultaneous starts after load, individual wall ms:',waits, 'batch wall ms',round((clock()-started)*1000,2))
