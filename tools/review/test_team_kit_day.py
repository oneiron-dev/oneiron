# Product CLI in the scratch harness of the M2 read. No live company attachment.
import importlib.util, json, subprocess, tempfile, unittest
from pathlib import Path
here=Path(__file__).resolve().parent
spec=importlib.util.spec_from_file_location('m2builder',here/'test_m2_builder.py')
m=importlib.util.module_from_spec(spec);spec.loader.exec_module(m)

class Team(unittest.TestCase):
    setUp=m.Builder.setUp;cli=m.Builder.cli;call=m.Builder.call;note_args=m.Builder.note_args

    def test_a_session_start_without_prompt_opens_a_turn(self):
        for pack in ('notes','talk'):self.cli('install',pack)
        room=self.call('scope.make_room',None)
        r=subprocess.run([m.trees_program(),'hook','start','--place',self.place,'--room',room],cwd=self.d,env=self.env,input=json.dumps({'hook_event_name':'SessionStart','session_id':'new-run'}),capture_output=True,text=True,timeout=60)
        self.assertEqual(r.returncode,0);self.assertFalse(r.stderr,r.stderr[:180]);page=self.call('talk.read.room',dict(room=room,after=None,rows=8));self.assertEqual(len(page['turns']),1,'start returned 0 with no diagnostic; room has no open turn for new-run')
        self.assertEqual(page['turns'][0]['end'],'Incomplete')

    def test_read_the_page_using_the_builder_kit(self):
        self.cli('install','notes'); table=self.place; personal=self.cli('id').stdout.strip();self.assertNotEqual(table,personal)
        a=self.note_args('This is the shared piece.'); a['title']='PAGE.md synthetic'; n=self.call('notes.create',a)['note']
        doc=(here.parent/'m2/BUILDER.md').read_text(); step=doc.split('\n4. ',1)[1].split('\n5. ',1)[0]
        # `tcall` = table, `call` = own place as BUILDER.md defines them. Follow the kit, not a hard-coded wrong command.
        import re
        op=re.search(r'\b(tcall|call) notes\.brief\.view',step).group(1)
        found=self.call('notes.list',dict(kind=None,tag=None,about=None,count=None));self.assertTrue(any(v['note']==n for v in found))
        control=self.call('notes.brief.view',{'note':n});self.assertIn('synthetic',json.dumps(control))
        self.place=table if op=='tcall' else personal
        r=self.cli('call','notes.brief.view','--place',self.place,json.dumps({'note':n}),check=False)
        self.assertEqual(r.returncode,0,'step 4 listed PAGE at the table, but its brief-view command was refused: '+r.stderr[:180]);self.assertEqual(json.loads(r.stdout)['output'],control)

if __name__=='__main__':unittest.main()
