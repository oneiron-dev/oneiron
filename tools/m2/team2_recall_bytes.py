"""Count only bytes and known synthetic marker occurrences, never keep a proof or a reply."""
import json,os,socket,socketserver,statistics,subprocess,sys,threading,time
from pathlib import Path
p,d,k,place,room=sys.argv[1:]; real=str(Path(d)/'a.seat'); prox=str(Path(d)/'meter'); env=dict(PATH='/usr/bin:/bin',ONEIRON_DOOR=real)
def call(verb,args):
    r=subprocess.run([p,'--as',k,'call',verb,'--place',place,json.dumps(args)],cwd=d,env=env,text=True,capture_output=True)
    assert r.returncode==0,(verb,r.stderr[:100]); x=json.loads(r.stdout);assert x['answer']=='done';return x['output']
marker='this-unshown-tail-427'; nbytes,ends=[],[]
class Meter(socketserver.StreamRequestHandler):
    def handle(self):
        with socket.socket(socket.AF_UNIX) as u:
            u.connect(real)
            with u.makefile('rb') as f:
                while line:=self.rfile.readline():
                    u.sendall(line); reply=f.readline(); nbytes.append(len(reply));ends.append(reply.count(marker.encode()));self.wfile.write(reply)
a=dict(kind='observation',title='current kilnday instruction',text='kilnday schedule',tags=[],about=[],source='Observed',written_from=[],origin=None,overrides=dict(extraction=None,level=None,retention=None,archive_after_days=None))
note=call('notes.create',a)['note']
placing=dict(room=room,thread=None,head=None,answers=None,addressed=[],once_for=None,continues=None,regenerates=None,started_session=None)
prefix="turn started with the vault's recall: 0 lines\nsession: older\nasked: "; first=prefix+'a'*(35000-len(prefix)); last='done and said: '+'x'*(35000-len('done and said: ')-len(marker))+marker
with socketserver.ThreadingUnixStreamServer(prox,Meter) as srv:
    t=threading.Thread(target=srv.serve_forever,daemon=True);t.start(); observations=[]; old=0
    try:
        for total in (0,8,64):
            for _ in range(total-old):
                placing['head']=call('talk.turn.post',dict(placing=placing,parts=[dict(text=first,quote=None),dict(text=last,quote=None)],end='Complete'))['turn']
            nbytes.clear();ends.clear();start=time.monotonic();r=subprocess.run([p,'--as',k,'hook','start','--session','meter','--place',place,'--room',room,'--query','kilnday'],cwd=d,env=dict(env,ONEIRON_DOOR=prox,ONEIRON_REPLY_VIEW='whole'),capture_output=True,timeout=120)
            elapsed=(time.monotonic()-start)*1000;assert r.returncode==0 and not r.stderr, r.stderr[:200];assert note.encode() in r.stdout and marker.encode() not in r.stdout and b'- turn ' not in r.stdout
            print(f'seeded_complete_turns={total}, bytes_per_seed=70000, old_tail_markers_on_wire={sum(ends)}, reply_bytes={sum(nbytes)}, shown={len(r.stdout)}, start_ms={elapsed:.1f}',flush=True)
            observations.append(sum(ends));old=total;placing['head']=call('talk.read.room',dict(room=room,after=None,rows=1,order='NewestFirst',limit=0))['head']
    finally:srv.shutdown();t.join()
assert observations[0]==0  # negative control: the meter did not invent a tail marker
print('same keyed note recalled each time; no prior turn rendered')
