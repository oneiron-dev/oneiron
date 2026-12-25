# Store-side replies needed by a no-write turn end. The meter keeps counts and lengths, not note texts.
import importlib.util, json, socket, socketserver, subprocess, threading, unittest
from pathlib import Path
spec=importlib.util.spec_from_file_location('builder',Path(__file__).with_name('test_m2_builder.py'));m=importlib.util.module_from_spec(spec);spec.loader.exec_module(m)
class End(unittest.TestCase):
    setUp=m.Builder.setUp;cli=m.Builder.cli;call=m.Builder.call;note_args=m.Builder.note_args
    def test_no_write_turn_end_does_not_retrieve_the_preexisting_note_catalogue(self):
        for p in ['notes','talk']:self.cli('install',p)
        old={self.call('notes.create',dict(self.note_args(f'completed historical task {i}'),title=f'Preexisting result {i}'))['note'] for i in range(32)};self.assertEqual(len(old),32)
        room=self.call('scope.make_room',None);args=['--place',self.place,'--room',room,'--session','meter'];start=self.cli('hook','start','--query','new task',*args);self.assertFalse(start.stderr)
        stats=[];real=self.env['ONEIRON_DOOR']
        class Meter(socketserver.StreamRequestHandler):
            def handle(self):
                with socket.socket(socket.AF_UNIX) as upstream:
                    upstream.connect(real);f=upstream.makefile('rb')
                    while line:=self.rfile.readline():
                        upstream.sendall(line);answer=f.readline();req=json.loads(line)
                        if req.get('params',{}).get('verb')=='notes.list':
                            notes=json.loads(answer)['result']['output'];stats.append((sum(n['note'] in old for n in notes),len(answer)))
                        self.wfile.write(answer)
        with socketserver.ThreadingUnixStreamServer(str(self.d/'meter'),Meter) as srv:
            th=threading.Thread(target=srv.serve_forever,daemon=True);th.start()
            try:
                done=subprocess.run([m.trees_program(),'hook','end',*args],cwd=self.d,env=dict(self.env,ONEIRON_DOOR=str(self.d/'meter')),input='asked: new task\ndone and said: read only',text=True,capture_output=True,timeout=60);self.assertEqual(done.returncode,0);self.assertFalse(done.stderr);self.assertIn('kept turn',done.stdout)
            finally:srv.shutdown();th.join()
        t,=self.call('talk.read.room',dict(room=room,after=None,rows=2))['turns'];self.assertEqual(t['end'],'Complete');self.assertNotIn('wrote: ',t['messages'][-1]['text']);print('old notes returned to end, response bytes:',stats,'; no note written this turn')
        self.assertFalse(any(n for n,size in stats),'a no-write turn end retrieved preexisting notes to report no writes')
if __name__=='__main__':unittest.main()
