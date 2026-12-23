"""Normal keyed steps at the shared table. Each client lands from its own folder and its own wrapper process."""
from pathlib import Path
src=Path(__file__).with_name('team2_day.py').read_text();exec(compile(src[:src.index('with ExitStack() as stack,')], 'mixed workload helpers', 'exec'))
engine=Path(__file__).resolve().parents[2]; repo=root/'landing-repo'; dest=root/'outside-copy'; repo.mkdir()
def git(cwd,*args):
    z=subprocess.run(['/usr/bin/git','-c','commit.gpgsign=false','-c','user.name=Fixture','-c','user.email=fixture@invalid',*args],cwd=cwd,capture_output=True,text=True); assert not z.returncode, z.stderr[:160]; return z.stdout.strip()
git(repo,'init','-q','-b','main');git(repo,'commit','--allow-empty','-qm','base')
with ExitStack() as stack,cf.ThreadPoolExecutor(max_workers=8) as pool:
    admin=Kit(view=WHOLE);stack.callback(admin.close); kits=[Kit(person,view=WHOLE) for person in people]
    for k in kits:stack.callback(k.close)
    ready=dict(asked=None,origin=None,role=None,live_only=True,count=8,after=None,ready_only=True)
    tasks=[row for _,row in admin.call('tasks.list',ready,table)['tasks']];assert len(tasks)==8
    for i in range(8):
        wt=root/f'wt-{i}';br=f'row/size-{i}'
        git(repo,'worktree','add','-qb',br,str(wt),'main');(wt/f'sample-{i}.txt').write_text('one row\n');git(wt,'add','.');git(wt,'commit','-qm',br)
    def submit(i):
        k=kits[i];work=tasks[i]['task'];wt=root/f'wt-{i}';br=f'row/size-{i}';head=git(wt,'rev-parse','HEAD')
        k.call('tasks.take',dict(task=work),table);k.call('program.run',dict(work=work,worktree=str(wt),command='true',expect='',env=[]),table)
        for _ in range(180):
            run=k.call('program.read',work,table)
            if run['state']=='Ended': break
            time.sleep(.2)
        assert run['passed'] and run['commit']==head and run['receipt'];k.call('program.hand_in',dict(work=work,repo=str(repo),branch=br,head=head),table);return run['receipt']
    receipts=list(pool.map(submit,range(8)));assert len(set(receipts))==8
    def land(i):
        env=dict(PATH='/usr/bin:/bin',HOME=str(root),M1_CONFIG='/dev/null',P=program,ONEIRON_DOOR=str(root/'a.seat'),ONEIRON_AS=people[i]['key'],TABLE=json.dumps(table),M2_TABLE_EXPORT=str(dest),GIT_ALLOW_PROTOCOL='file');started=clock()
        z=subprocess.run(['bash','tools/m2/lane.sh','land',f'b{i}',tasks[i]['task'],'main',str(root/'transport-disabled'),''],cwd=engine,env=env,text=True,capture_output=True,timeout=900)
        assert z.returncode==0 and 'table exported whole' in z.stdout and '(150 rows)' in z.stdout,(i,z.returncode,z.stdout[-300:]);return round(clock()-started,2)
    start=clock();times=list(pool.map(land,range(8)));duration=clock()-start
    files=list(dest.glob('table-*.json')); rows=json.loads((dest/'table.json').read_text());assert len(files)==8 and all(len(json.loads(f.read_text()))==150 for f in files)
    landed={r['id']:r for r in rows if r['state']=='landed'}
    assert len(landed)==8,(len(landed),'latest copy lost a landed task')
    for i,t in enumerate(tasks):
        r=admin.call('program.landing',t['task'],table);assert r['reads']=='landed' and r['receipt']==receipts[i] and r['commit']==landed[t['line']]['landed_commit']
        assert admin.call('tasks.get',dict(task=t['task']),table)['state']=='Done'
    assert len((root/'acks').read_text().splitlines())==8 and len(list(repo.glob('sample-*.txt')))==8
    print('8 genuine inside landing wrappers at day size: wall seconds',round(duration,2),'; individual seconds',times)
    print('8 transport acknowledgements only; 8 files on local target, 8 distinct passed receipts matched; 8 dated 150-row copies; latest landed/claimed/open:',[sum(r['state']==s for r in rows) for s in ['landed','claimed','open']])
    if 'TEAM_TABLE_COPY' in os.environ:
        saved=Path(os.environ['TEAM_TABLE_COPY']);saved.write_bytes((dest/'table.json').read_bytes())
        row,=[s for s in rows if s['state']=='claimed']; pool_of_ids={p['person']:f'b{i}' for i,p in enumerate(people)}
        all_tasks=admin.call('tasks.list',dict(ready,count=0,live_only=False,ready_only=False),table)['tasks']; claimed,=[t for _,t in all_tasks if t['line']==row['id']];assert claimed['state']=='Taken'
        saved.with_suffix('.holder').write_text(pool_of_ids[claimed['holder']]); print('saved exactly the latest dated export for fresh restore; claimed name resolves to this attachment:',row['claimed_by']==pool_of_ids[claimed['holder']])

