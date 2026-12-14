#!/usr/bin/env bash
# From the workspace root, with M1_PROGRAM pointing to a build of oneiron.
# The base host alone doesn't link notes. Exercise its door with the real pack.
set -eu -o pipefail
. tools/m1/lib.sh
unset ONEIRON_AS ONEIRON_TURN_TRACE M1_MODEL_SERVER
export ONEIRON_STEP_PROFILE=1
T=$(mktemp -d /tmp/step-profile.XXXXXXXX)
trap 'set +e; stop_a; rm -rf -- "$T"' EXIT
need_a && need_pack notes || { echo "$WHY" >&2; exit 1; }

python3 -I - "$T" "$PLACE" "$M1_NOTE" "$M1_FIND" <<'PY'
import json, socket, sys
from pathlib import Path

root, place, note, find = sys.argv[1:]
word = 'greengage'
create = dict(verb='notes.create', place=json.loads(place), call='write once',
              args=json.loads(note.replace('@TITLE@', word).replace('@TEXT@', word)))
query = dict(verb='notes.find', place=json.loads(place),
             args=json.loads(find.replace('@WORDS@', word)))

def connect():
    s = socket.socket(socket.AF_UNIX)
    s.settimeout(20)
    s.connect(root + '/a.keys/door')
    return s

def send(s, method, params, ident=1):
    msg = dict(jsonrpc='2.0', id=ident, method=method, params=params)
    s.sendall((json.dumps(msg) + '\n').encode())

def ask(s, method, params=None):
    send(s, method, params or {})
    with s.makefile('rb') as reply:
        answer = json.loads(reply.readline())
    assert answer['id'] == 1
    return answer

def call(s, params):
    result = ask(s, 'call', params)['result']
    assert result['answer'] == 'done'
    return result['output']

def partial_reply(s):
    # Force a partial write with the echoed id, without changing the call.
    send(s, 'call', query, 'x' * (4 * s.getsockopt(socket.SOL_SOCKET, socket.SO_SNDBUF)))
    assert s.recv(1, socket.MSG_PEEK) == b'{'

with connect() as a, connect() as b, connect() as blocked:
    first = call(a, create)
    assert call(a, create) == first
    assert 'error' in ask(a, 'call', dict(query, args_raw='not hex'))
    with connect() as failed:
        partial_reply(failed)  # peer closes mid-write
    partial_reply(blocked)     # peer never drains this answer
    for _ in range(2):
        found = call(a, query)
        assert [item['note']['note'] for item in found] == [first['note']]
    assert ask(b, 'stop')['result']['stopping'] is True
    assert a.recv(1) == b''  # host exits with a idle and blocked still open

lines = (Path(root) / 'a.run.log').read_text().splitlines()
assert sum(' call notes.find read' in line for line in lines) == 4, lines
records = [line.split() for line in lines if line.startswith('host.steps: notes.')]
assert [r[1] for r in records] == ['notes.create', 'notes.find', 'notes.find'], records
for _, verb, *fields in records:
    values = {k: int(v) for k, v in (field.split('=') for field in fields)}
    whole, reads = values.pop('whole'), values.pop('reads')
    assert len(values) == 12 and sum(values.values()) == whole
    assert reads > 0
    print(verb, 'whole_us', whole, 'sum_us', sum(values.values()), 'reads', reads)
PY
wait "$A_PID"
A_PID=''
