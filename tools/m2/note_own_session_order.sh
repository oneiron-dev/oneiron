#!/usr/bin/env bash
# note_own_session_order.sh: part 2 of tools/m2/note_own_session_turn.sh. The same ordinary enrolled seat, room and door
# as tools/m2/team_hook_writes.sh (the booked check of TEAM-06), in a vault of its own; the ends in the OTHER order:
# alpha starts and writes its note, beta starts and writes its own, alpha ends FIRST, then beta. Each turn is Complete
# with its own answer and its `wrote:` line credits its own session's note alone. Needs M1_PROGRAM.
set -uo pipefail
here=$(cd "$(dirname "$0")" && pwd)
eval "$(sed '/^turn_sessions() {/,$d' "$here/turn_sessions.sh")"
need_a && need_pack notes && need_pack talk && make_person >/dev/null || { echo "setup failed: ${WHY:-}"; exit 2; }
python3 -IB - "$M1_PROGRAM" "$KA" "$T/a.seat" "$ROOM" "$PLACE" <<'PY'
import json, subprocess, sys
p, key, door, room, place = sys.argv[1:]
env = dict(PATH='/usr/bin:/bin', ONEIRON_DOOR=door, ONEIRON_AS=key, ONEIRON_ROOM=room, ONEIRON_PLACE=place)
def cli(*args, data=None, session=None):
    e = dict(env, ONEIRON_SESSION=session) if session else env
    r = subprocess.run([p, '--as', key, *args], env=e, input=data, capture_output=True, text=True, timeout=90)
    assert not r.returncode and not r.stderr, f'failed at {args[0]} (status={r.returncode}): {r.stderr[:200]}'
    return r.stdout
def call(verb, a, session=None):
    x = json.loads(cli('call', verb, '--place', place, json.dumps(a), session=session)); assert x['answer'] == 'done', x
    return x['output']
def note(s):
    a = dict(kind='observation', title=f'Reading {s}', text=f'What the {s} workspace measured on its own page', tags=[], about=[], source='Observed', written_from=[], origin=None, overrides=dict(extraction=None, level=None, retention=None, archive_after_days=None))
    return call('notes.create', a, session=s)['note']
notes = {}
for s in ('alpha', 'beta'):
    cli('hook', 'start', '--query', f'Read the page of {s}', session=s)
    notes[s] = note(s)
for s in ('alpha', 'beta'):
    cli('hook', 'end', session=s, data=json.dumps(dict(asked=f'Read the page of {s}', said=f'Read {s}')))
turns = call('talk.read.room', dict(room=room, after=None, rows=8))['turns']
assert len(turns) == 2, f'the room holds {len(turns)} turns, not 2'
out = []
for t in turns:
    first, last = (t['messages'][n]['text'] for n in (0, -1)); s = next(s for s in notes if f'session: {s}' in first)
    assert t['end'] == 'Complete' and f'Read {s}' in last and notes[s] in last, f"{s}: {t['end']}, its last message: {last[:300]}"
    named = [k for k, v in notes.items() if v in last]
    assert named == [s], f'{s} credits {named}'
    out.append(f'{s} credits {named}')
print('ends alpha first, then beta: ' + ', '.join(out), flush=True)
PY
