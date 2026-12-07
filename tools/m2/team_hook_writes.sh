#!/usr/bin/env bash
# Same ordinary enrolled seat as turn_sessions.sh. The host and all paths are throwaways.
set -uo pipefail
here=$(cd "$(dirname "$0")" && pwd)
eval "$(sed '/^turn_sessions() {/,$d' "$here/turn_sessions.sh")"
need_a && need_pack notes && need_pack talk && make_person >/dev/null || { echo 'setup failed'; exit 2; }
python3 -IB - "$M1_PROGRAM" "$KA" "$T/a.seat" "$ROOM" "$PLACE" <<'PY'
import json, os, subprocess, sys
p,key,door,room,place=sys.argv[1:]
env=dict(PATH='/usr/bin:/bin',ONEIRON_DOOR=door,ONEIRON_AS=key,ONEIRON_ROOM=room,ONEIRON_PLACE=place)
def cli(*args,data=None,session=None):
    e=dict(env,ONEIRON_SESSION=session) if session else env
    r=subprocess.run([p,'--as',key,*args],env=e,input=data,capture_output=True,text=True,timeout=90)
    assert not r.returncode and not r.stderr, f'failed at {args[0]} (status={r.returncode})';return r.stdout
def call(verb,a,session=None):
    x=json.loads(cli('call',verb,'--place',place,json.dumps(a),session=session)); assert x['answer']=='done'; return x['output']
def note(s):
    a=dict(kind='observation',title=f'Experiment {s}',text=f'Measured result in the separate {s} workspace',tags=[],about=[],source='Observed',written_from=[],origin=None,overrides=dict(extraction=None,level=None,retention=None,archive_after_days=None))
    return call('notes.create',a,session=s)['note']
notes={}
for s in ('alpha','beta'):
    cli('hook','start','--query',f'Measure row {s}',session=s)
    notes[s]=note(s)
for s in ('beta','alpha'):
    cli('hook','end',session=s,data=json.dumps(dict(asked=f'Measure row {s}',said=f'Tested {s}')))
turns=call('talk.read.room',dict(room=room,after=None,rows=8))['turns']; assert len(turns)==2
for t in turns:
    first,last=(t['messages'][n]['text'] for n in (0,-1));s=next(s for s in notes if f'session: {s}' in first)
    assert t['end']=='Complete' and f'Tested {s}' in last and notes[s] in last
    named=[k for k,v in notes.items() if v in last];print(f'{s}: Complete, correct answer; wrote line credits {named}',flush=True)
    assert named==[s], f'{s} also credited for the other session’s note'
PY
