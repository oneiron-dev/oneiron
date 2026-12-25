# Measure a bounded display of a single live plan; no company data or key material logged by the meter.
import importlib.util, json, os, socket, socketserver, subprocess, threading, unittest
from pathlib import Path
spec=importlib.util.spec_from_file_location('builder',Path(__file__).with_name('test_m2_builder.py'));m=importlib.util.module_from_spec(spec);spec.loader.exec_module(m)
class Plan(unittest.TestCase):
    setUp=m.Builder.setUp;cli=m.Builder.cli;call=m.Builder.call;note_args=m.Builder.note_args
    def test_start_does_not_request_the_undisplayed_plan_tail(self):
        self.cli('install','notes');kind=dict(kind='plan',name='Plan',extraction='allowed',level='vault',retention='durable',archive_after_days=None);self.call('notes.kind.register',kind)
        totals=[];reply_has_tail=[];visible=[];marker=b'measurement-tail-3941';real=self.env['ONEIRON_DOOR'];counts=[]
        class Meter(socketserver.StreamRequestHandler):
            def handle(self):
                with socket.socket(socket.AF_UNIX) as upstream:
                    upstream.connect(real);f=upstream.makefile('rb')
                    while line:=self.rfile.readline():
                        upstream.sendall(line);answer=f.readline();counts.append((len(answer),marker in answer));self.wfile.write(answer)
        with socketserver.ThreadingUnixStreamServer(str(self.d/'meter'),Meter) as srv:
            th=threading.Thread(target=srv.serve_forever,daemon=True);th.start()
            try:
                for n in (2048,48*1024):
                    txt=('mile '*(n//5+1))[:n]+marker.decode();a=self.note_args(txt);a.update(kind='plan',title='Today');self.call('notes.create',a)
                    counts.clear();res=subprocess.run([m.trees_program(),'hook','start','--query','next test','--place',self.place],cwd=self.d,env=dict(self.env,ONEIRON_DOOR=str(self.d/'meter')),capture_output=True,timeout=60)
                    self.assertEqual(res.returncode,0);self.assertFalse(res.stderr,res.stderr[:180]);self.assertIn(b'mile '*230,res.stdout);self.assertNotIn(marker,res.stdout)
                    totals.append(sum(size for size,_ in counts));reply_has_tail.append(any(yes for _,yes in counts));visible.append(len(res.stdout))
            finally:srv.shutdown();th.join()
        print('plan lengths 2048 and 49152 plus identical tail marker; hook stdout bytes',visible,'door response bytes',totals,'unshown tail on wire',reply_has_tail)
        self.assertFalse(any(reply_has_tail),'hook retrieved the unshown suffix instead of the rendered prefix')
if __name__=='__main__':unittest.main()
