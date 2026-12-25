"""Public CLI, scratch host only. Never print the output of make or inspect key material."""
import json, subprocess, sys, tempfile, time, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / 'm1'))
from trees_program import trees_program

class Builder(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory(); self.addCleanup(tmp.cleanup)
        self.d = Path(tmp.name)
        self.env = dict(PATH='/usr/bin:/bin', HOME=str(self.d), ONEIRON_DOOR=str(self.d/'keys/door'))
        self.cli('make', 'data', 'keys', '--first-person', 'Alice', '--recovery-kit', 'fixture.recovery')
        host = subprocess.Popen([trees_program(), 'run', 'data', 'keys'], cwd=self.d, env=self.env,
                                stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        def close():
            host.terminate(); host.wait(timeout=10)
        self.addCleanup(close)
        for _ in range(300):
            if (self.d/'keys/door').is_socket(): break
            self.assertIsNone(host.poll()); time.sleep(.05)
        self.place = self.cli('id').stdout.strip()

    def cli(self, *args, check=True):
        p = subprocess.run([trees_program(), *args], cwd=self.d, env=self.env, capture_output=True, text=True, timeout=60)
        if check: self.assertEqual(p.returncode, 0, '%s: %s' % (args[0], p.stderr[:300]))
        return p

    def call(self, verb, args):
        p = self.cli('call', verb, '--place', self.place, json.dumps(args))
        ans = json.loads(p.stdout); self.assertEqual(ans['answer'], 'done', verb)
        return ans['output']

    def note_args(self, text):
        return dict(kind='observation',title='one ordinary result',text=text,tags=[],about=[],
                    overrides={'extraction':None,'level':None,'retention':None,'archive_after_days':None},source='Observed',written_from=[],origin=None)

    def mcp(self, name, arguments, request_id):
        request=dict(jsonrpc='2.0',id=request_id,method='tools/call',params=dict(name=name,arguments=arguments))
        p=subprocess.run([trees_program(),'mcp','--place',self.place],cwd=self.d,env=self.env,input=json.dumps(request)+'\n',capture_output=True,text=True,timeout=60)
        self.assertEqual(p.returncode,0,p.stderr[:160]);reply=json.loads(p.stdout)
        self.assertEqual(reply['id'],request_id);self.assertFalse(reply['result'].get('isError',False),'fixture tool call refused')
        return reply['result']

    def test_mcp_retry_names_the_same_write_after_reconnect(self):
        self.cli('install','notes'); args={'args':self.note_args('first measured result'),'call':'test-one-result'}
        a=self.mcp('notes_create',args,11); b=self.mcp('notes_create',args,12)
        def note(r): return r['structuredContent']['output']['note']
        self.assertEqual(note(a),note(b),'two connections retried one caller-named write and produced two notes')

    def test_long_document_reply_fits_default_inline_budget(self):
        self.cli('install','notes'); plan='領収書\n'*4600
        out=self.call('notes.create',self.note_args(plan)); args={'args':{'document':{'entity':out['note'],'fork':None},'at':out['pin']}}
        r=self.mcp('memory_read_document_at',args,1)
        text_size=sum(len(c.get('text','').encode()) for c in r['content']);sc=r.get('structuredContent',{})
        doc=sc.get('output') or {}; structured_size=len(doc.get('text','').encode()) if isinstance(doc,dict) else 0
        self.assertLessEqual(max(text_size,structured_size),12000, f'MCP text content={text_size} bytes; plan text in structuredContent={structured_size} bytes; inline default=12000')

    def test_two_company_places_can_each_register_the_plan_kind(self):
        self.cli('install', 'notes')
        kind = dict(kind='plan', name='Plan', extraction='allowed', level='vault', retention='durable', archive_after_days=None)
        self.call('notes.kind.register', kind)
        first = self.place
        self.place = self.cli('id').stdout.strip()
        self.assertNotEqual(first, self.place)
        self.call('notes.kind.register', kind)
        for self.place in (self.place, first):
            self.assertIn('plan', json.dumps(self.call('notes.kind.list', None)))

    def test_ready_board_returns_a_cursor_for_other_ready_work(self):
        self.cli('install', 'tasks')
        for name in ('draw','measure'):
            self.call('tasks.create', dict(line=name,role='Task',brief=dict(objective=name,intent='',limits=[],read_first=[],done_means=['true',''],ask_when=[]),parent=None,waits_on=[],due=None,type_ref=None,assignee=None,open_to_take=True,watch=False,origin=None,written_from=[]))
        args=dict(asked=None,origin=None,role=None,live_only=True,count=8,after=None,ready_only=True)
        all_ready=self.call('tasks.list',args)
        self.assertEqual(len(all_ready['tasks']),2)
        page=self.call('tasks.list',dict(args,count=1))
        self.assertEqual(len(page['tasks']),1)
        self.assertTrue(page['more'] and page['next'], 'two ready rows: one returned, more=false or no next')

    def test_start_recalls_recent_work_when_filename_only_matches_old_work(self):
        for pack in ('notes','talk'): self.cli('install',pack)
        for kind in ('plan','decision','result'):
            self.call('notes.kind.register',dict(kind=kind,name=kind.title(),extraction='allowed',level='vault',retention='durable',archive_after_days=None))
        note=lambda kind,title,text:self.call('notes.create',dict(self.note_args(text),title=title,kind=kind))['note']
        old=note('decision','ORDER-BATCH-RUN','ORDER-BATCH-RUN: start from the trial instructions')
        recent=[note(k,t,m) for k,t,m in [('plan','receipt inspection','check only the totals line'),('decision','latest decision','read the batch with the new language model'),('result','latest tally','recall rose by three points')]]
        room=self.call('scope.make_room',None)
        res=self.cli('hook','start','--query','ORDER-BATCH-RUN','--place',self.place,'--room',room)
        self.assertFalse(res.stderr,res.stderr[:120]);ids=[i for i in recent if i in res.stdout]
        self.assertEqual(len(ids),3,f'old filename-matching note recalled={old in res.stdout}, current plan/newest decision/result recalled={len(ids)}/3')

    def test_complete_turn_keeps_the_tail_of_a_long_task(self):
        for pack in ('notes','talk'): self.cli('install',pack)
        room=self.call('scope.make_room',None)
        asked='guide '*375+'final requirement: preserve all page numbers'; said='kept 19 pages'
        h=self.cli('hook','start','--query',asked,'--place',self.place,'--room',room)
        self.assertFalse(h.stderr, h.stderr[:180]); self.assertGreater(len(asked),2000)
        end=subprocess.run([trees_program(),'hook','end','--place',self.place,'--room',room],input=json.dumps(dict(asked=asked,said=said)),cwd=self.d,env=self.env,capture_output=True,text=True,timeout=60)
        self.assertIn('kept turn',end.stdout); self.assertEqual(end.returncode,0)
        page=self.call('talk.read.room',dict(room=room,after=None,rows=8))
        self.assertEqual(len(page['turns']),1); t=page['turns'][0];self.assertEqual(t['end'],'Complete')
        messages=[m['text'] for m in t['messages']];self.assertTrue(any(said in m for m in messages))
        self.assertTrue(any('final requirement: preserve all page numbers' in m for m in messages), 'Complete kept the answer, but neither message contains the end of the task')

    def test_turn_names_an_existing_plan_revised_inside_it(self):
        for pack in ('notes','talk'): self.cli('install',pack)
        self.call('notes.kind.register',dict(kind='plan',name='Plan',extraction='allowed',level='vault',retention='durable',archive_after_days=None))
        room=self.call('scope.make_room',None)
        made=self.call('notes.create',dict(self.note_args('scan the first ten pages'),kind='plan')); note=made['note']
        start=self.cli('hook','start','--query','revise the sample','--room',room,'--place',self.place); self.assertFalse(start.stderr)
        changed=self.call('memory.edit_document',dict(entity=note,offset=0,remove=4,insert='rescan',source='Observed',written_from=[]))
        self.assertNotEqual(changed['pin'],made['pin']); self.assertEqual(self.call('memory.read_document_at',dict(document=dict(entity=note,fork=None),at=changed['pin']))['text'],'rescan the first ten pages')
        end=subprocess.run([trees_program(),'hook','end','--room',room,'--place',self.place],input='asked: revise the sample\ndone and said: revised',cwd=self.d,env=self.env,capture_output=True,text=True,timeout=60);self.assertIn('kept turn',end.stdout)
        t,=self.call('talk.read.room',dict(room=room,after=None,rows=2))['turns'];self.assertEqual(t['end'],'Complete')
        self.assertIn('wrote: plan '+note,t['messages'][-1]['text'],'the turn does not name the plan it revised')

    def test_anti_stop_does_not_silently_certify_an_unreadable_transcript(self):
        for pack in ('notes','talk'): self.cli('install',pack)
        room=self.call('scope.make_room',None); ask='read the four panels'
        self.cli('hook','start','--query',ask,'--place',self.place,'--room',room)
        env=dict(self.env,ONEIRON_ROOM=room,ONEIRON_PLACE=self.place)
        src=Path(__file__).resolve().parents[2]/'tools/m2/attach.sh'
        # Retrieve the exact adapter printed by the kit, without executing its attach operation.
        adapter=subprocess.run(['bash','-c','. "$1"; printf %s "$M2_ANTIGRAVITY_HOOK"','fixture',str(src)],env=env,capture_output=True,text=True,check=True).stdout
        payload=dict(lastUserInput=ask,transcriptPath=str(self.d/'unavailable.jsonl'))
        end=subprocess.run(['python3','-I','-c',adapter,'end',trees_program()],input=json.dumps(payload),cwd=self.d,env=env,capture_output=True,text=True,timeout=30)
        self.assertEqual(end.returncode,0,'a hook must not stop the harness')
        page=self.call('talk.read.room',dict(room=room,rows=2,after=None));t,=page['turns'];
        self.assertFalse(t['end']=='Complete' and 'transcript' not in end.stderr.lower(),'unavailable transcript: adapter marked the turn Complete with no read-error diagnostic')

    def ended(self, command):
        self.cli('install', 'program')
        args = dict(work='fixture-row', worktree=str(self.d), command=command, expect='green', env=[])
        self.call('program.run', args)
        for _ in range(240):
            r = self.call('program.read', 'fixture-row')
            if r['state'] == 'Ended': return args,r
            time.sleep(.10)
        self.fail('no ended row')

    def test_done_command_requires_success(self):
        _, r = self.ended('echo green; exit 7')
        self.assertEqual(r['exit'], 7)
        self.assertEqual(r['last_lines'], ['green'])
        self.assertNotEqual(r['reads'], 'done command passed', 'exit 7 with matching stdout was recorded as passed')

    def test_next_try_can_test_the_same_task_after_fix(self):
        args, r = self.ended('echo red; exit 1')
        self.assertEqual(r['exit'], 1)
        self.call('program.run', dict(args, command='echo green'))

if __name__ == '__main__': unittest.main()
