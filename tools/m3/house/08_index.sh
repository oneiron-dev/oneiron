#!/usr/bin/env bash
# House 08: one shared research index and one addressed fetch proposal.
umask 077
exec </dev/null 2>/dev/null
unset TMPDIR
if (( $# )) || [[ ${M1_PROGRAM-} != /* || ${M1_PROGRAM-} == *$'\n'* || ! -f $M1_PROGRAM || ! -x $M1_PROGRAM ]]; then
    printf 'house 08 index LACKS unrun M1_PROGRAM\n'
    exit 2
fi
exec /usr/bin/env -i \
    PATH=/usr/bin:/bin \
    LC_ALL=C.UTF-8 \
    LANG=C.UTF-8 \
    /usr/bin/python3 -I - "$M1_PROGRAM" <<'PY'
import os
from pathlib import Path
import re
import signal
import subprocess
import sys
import tempfile

LABEL = "house 08 index"
ROW_ID = "m3-house-08-one-index"
PROBE_ID = "m3-notes-find-flat-in-old-vault"
PROBE_REL = "tools/m3/notes_find_flat.sh"
PROBE_PREFIX = b"notes find flat: green:"
PROBE_EVIDENCE = b"move n1: green in "
# Leave time for both fixtures to stop inside the 900-second budget.
PROBE_TIMEOUT_S = 750
JOIN_TIMEOUT_S = 120

OUTSIDE_CS = re.compile(rb"\bOUTSIDE\b")
BAD_DIAG_CI = re.compile(
    rb"\b(?:red|skip(?:s|ped|ping)?|unrun|not[\s-]+measured|lacks|real[\s-]+run[\s-]+owed|carrier[\s-]+only)\b"
    rb"|^(?:GROWS|SIZE DIFFERS):",
    re.I | re.M,
)

JOIN_SCRIPT = r"""set -uo pipefail
join_index() {
    source tools/m1/lib.sh || exit 9
    source tools/m2/seat.sh || exit 9
    m1_config
    T=$HOME
    trap m1_cleanup EXIT
    M1_TURN_SECS=0
    need_a && need_pack notes && need_pack talk || exit 2
    python3 -I - "$T" "$PLACE" "$OWNER" "$A_MACHINE" <<'JOIN_PY'
from collections import Counter
import json
import os
from pathlib import Path
import secrets
import subprocess
import sys
import time

home = Path(sys.argv[1])
shared, owner, machine = sys.argv[2:]
program = os.environ['M1_PROGRAM']
north, south, assistant, carrier = 'lead-north', 'lead-south', 'assistant', 'carrier-north'
readers = (north, south, assistant)
seats = {}
people = {None: owner}


def run(who, *args, text='', refused=None):
    env = dict(os.environ, ONEIRON_DOOR=str(home / 'a.keys/door'), ONEIRON_REPLY_VIEW='whole')
    if who:
        env.update(ONEIRON_DOOR=str(home / 'a.seat'), ONEIRON_AS=str(home / who),
                   ONEIRON_PLACE=seats[who]['place'], ONEIRON_ROOM=seats[who]['room'])
    try:
        p = subprocess.run([program, *args], cwd=home, env=env, input=text,
                           text=True, capture_output=True, timeout=30)
    except (OSError, subprocess.TimeoutExpired):
        sys.exit(9)
    if refused is not None:
        assert p.returncode and (not refused or refused in p.stderr + p.stdout)
        return
    if p.returncode or 'oneiron hook:' in p.stderr:
        sys.exit(2)
    return p.stdout


def call(who, verb, place, **args):
    result = json.loads(run(who, 'call', verb, '--place', place, json.dumps(args)))
    assert result['answer'] == 'done'
    receipt = result['receipt']
    assert receipt['actor'] == {'kind': 'Person', 'id': people[who]} and receipt['verb'] == verb
    return result['output']


def setup(verb, args=None, place=None):
    where = ['--place', place] if place else []
    result = json.loads(run(None, 'call', verb, *where, json.dumps(args)))
    assert result['answer'] == 'done'
    return result['output']


def wait_packs():
    need = {'notes.create', 'notes.find', 'notes.list', 'notes.brief.view',
            'talk.read.place_asks', 'talk.turn.carry_answer', 'talk.read.room'}
    deadline = time.monotonic() + 15.0
    while True:
        powers = {v['name']: v['power'] for v in setup('pack.list_verbs')}
        if need <= powers.keys():
            return powers
        assert time.monotonic() < deadline
        time.sleep(0.1)


def enrol(name):
    person = people[name]
    setup('machine.name_agent', dict(agent=person, machine=machine, moved_from=None))
    key = json.loads(run(None, 'key', 'new', str(home / name), '--person', person))
    cmd = ('call', 'people.enrol_key', '--call', 'index-' + name, '--args-raw', key['args_raw'])
    result = json.loads(run(None, *cmd))
    if result['answer'] == 'held':
        # Approve only the ask opened by this enrolment; read its end by the same call id.
        receipt = result['receipt']
        assert receipt['verb'] == 'people.enrol_key' and receipt['end'] == 'Held'
        ask, = [bytes(k['key']).hex() for k in receipt['changed'] if k['table'] == 'checkin.ask']
        effect, = [a['effect'] for a in setup('checkin.open_asks') if a['ask'] == ask]
        setup('checkin.answer', dict(ask=ask, reply='ApproveOnce', proof='ConfirmByHand', effect=effect))
        deadline = time.monotonic() + 15.0
        while True:
            result = json.loads(run(None, *cmd))
            if result['answer'] != 'held' or time.monotonic() >= deadline:
                break
            time.sleep(0.2)
    assert result['answer'] == 'done'


powers = wait_packs()

# One local host. Each reader is a member here and at a separate room's place.
# The carrier can only read requests and carry answers at the requesting lead's place.
for name in (*readers, carrier):
    invite = setup('people.invite', dict(kind='Agent', label=name, lasts=86400000,
                                        by_link=False, asks_account=False))
    setup('people.accept', dict(invitation=invite['invitation']))
    person = people[name] = invite['person']
    holder = dict(kind='Person', id=person)
    if name == carrier:
        place, room = seats[north]['place'], seats[north]['room']
        setup('grant.give', dict(holder=holder, role=None, reach={'At': json.loads(place)},
                                 powers=[powers['talk.read.place_asks'], powers['talk.turn.carry_answer']],
                                 kind='Ordinary', line_maxima={}, widens=None))
        setup('checkin.write_mode_row', {'Put': dict(id='01' + secrets.token_hex(32),
              about={'Class': 'checkin.class.reversible_work'}, at='Vault', whom={'Person': person},
              mode='NeverAsk', author={'PolicyHolder': owner})})
    else:
        place = run(None, 'id').splitlines()[0]
        for p in (shared, place):
            setup('grant.give_role', dict(holder=holder, role='member', reach={'At': json.loads(p)}))
        room = setup('scope.make_room', None, place)
    enrol(name)
    setup('scope.add_to_room', dict(room=room, who=person, history='Full', role=None), place)
    seats[name] = dict(place=place, room=room)

assert len(set(people.values())) == 5
assert len({seats[s]['room'] for s in readers}) == 3
assert len({shared, *(seats[s]['place'] for s in readers)}) == 4


def receipts():
    # Include the whole audit even when setup and the hooks span more than one page.
    by_id = {}
    cursor = None
    while True:
        page = call(None, 'vault.receipts', shared, **{'from': 0, 'to': 2**63 - 1, 'after': cursor})
        rows = page['receipts']
        next_cursor = page['next']
        if not rows:
            assert next_cursor is None
            return by_id
        for receipt in rows:
            rid = receipt['receipt']
            assert rid not in by_id
            by_id[rid] = receipt
        if next_cursor is None:
            return by_id
        assert next_cursor['receipt'] == rid
        cursor = next_cursor


def write(who, place, title, text, kind='research', level=None, tags=()):
    return call(who, 'notes.create', place, kind=kind, title=title, text=text, tags=tags,
                about=[], source='Observed', written_from=[], origin=None,
                overrides=dict(extraction=None, level=level, retention=None, archive_after_days=None))


def find(who, word):
    return [hit['note'] for hit in call(who, 'notes.find', shared, words=word, kind=None, count=None)]


def notes(who, place):
    return call(who, 'notes.list', place, kind=None, tag=None, about=None, count=None)


before = receipts()
old = 'The orchid census found seven colonies.'
new = 'The orchid census found nine colonies.'
study = write(north, shared, 'Orchid census', old)
note, first = study['note'], study['pin']
secret = 'Orchid census: the sheltered site is at bracken.'
control = write(None, shared, 'Orchid census control', secret, level='writer_only')
hidden = control['note']
assert note and first and hidden and hidden != note
assert {n['note'] for n in find(None, 'orchid')} == {note, hidden}
assert call(None, 'notes.brief.view', shared, note=hidden)['text'] == secret
assert [n['note'] for n in find(None, 'bracken')] == [hidden]


def check_revision(pin, text, present, absent):
    for who in readers:
        hit, = find(who, 'orchid')
        assert hit['note'] == note and hit['pin'] == pin and hit['version'] == {'heads': [pin]}
        assert find(who, present) == [hit] and not find(who, absent)
        assert notes(who, shared) == [hit] and not find(who, 'bracken')
        view = call(who, 'notes.brief.view', shared, note=note)
        assert view['note'] == hit and view['text'] == text and view['version'] == hit['version']
        run(who, 'call', 'notes.brief.view', '--place', shared, json.dumps({'note': hidden}),
            refused='notes.no_such_note')


check_revision(first, old, 'seven', 'nine')
edit = call(north, 'memory.edit_document', shared, entity=note, at=first, replace=new,
            source='Observed', written_from=[])
last = edit['pin']
assert last and last != first and edit['base'] == first and not edit['stale']
assert edit['version'] == {'heads': [last]}
check_revision(last, new, 'nine', 'seven')
for who in readers:
    past = call(who, 'memory.read_document_at', shared, document=dict(entity=note, fork=None),
                at=first, offset=0, count=1000)
    assert past['pin'] == first and past['text'] == old and past['next_offset'] is None

# The request is the lead's note at its company. The outside source supplies words only.
place, room = seats[north]['place'], seats[north]['room']
query = f'Fetch field records for study {note} at {last}'
request = write(north, place, f'request fetch: {query}', query, 'observation',
                tags=['request', 'request-fetch'])['note']
proposal = f'External proposal: dispatch a survey, run a count and queue an order for study {note} at {last}.'


def open_requests():
    return call(carrier, 'talk.read.place_asks', place, room=room)['items']


def turns(who):
    s = seats[who]
    page = call(None, 'talk.read.room', s['place'], room=s['room'], after=None, rows=20, order='OldestFirst')
    assert not page['more']
    return page['turns']


def inventory():
    return [notes(None, p) for p in (shared, *(seats[s]['place'] for s in readers))]


item, = open_requests()
assert (item['id'], item['kind'], item['asker'], item['text']) == (request, 'fetch', people[north], query)
assert all(not turns(who) for who in readers)
original = inventory()
assert {n['note'] for n in original[0]} == {note, hidden}
assert [n['note'] for n in original[1]] == [request] and not any(original[2:])
turn = call(carrier, 'talk.turn.carry_answer', place, room=room, ask=request, text=proposal)['turn']
answer, = turns(north)
row = answer['row']
assert turn and answer['turn'] == turn and answer['end'] == 'Complete'
assert row['room'] == room and row['author'] == people[carrier] and row['mark'] == 'Carried'
assert row['addressed_to'] == [people[north]]
message, = answer['messages']
assert message['text'].startswith(f'answer to request {request} (fetch, carried, not signed by the Owner): ')
assert message['text'].partition('\n\n')[2] == proposal
assert not open_requests() and inventory() == original
assert not turns(south) and not turns(assistant)


# Read the actual openings, including the first one after completing the addressed turn.
def opening(who, expect=False):
    words = 'quillwort tamarisk'
    session = f'index-{who}-answer' if expect else f'index-{who}-control'
    start = run(who, 'hook', 'start', '--session', session, '--query', words)
    assert not start.startswith('partial:')
    block = 'the answers to your asks and requests ('
    if expect:
        assert start.startswith(block + '1)') and start.count(block) == 1
        assert start.count(f'- the answer to your request {request}: turn {turn} in room {room}, '
                           f'by {people[carrier]} (carried, not signed by the Owner)') == 1
        assert start.count(proposal) == 1 and '  | ' + proposal in start.splitlines()
    else:
        # No query matches or plans in these rooms: nothing else to recall.
        assert not start
    run(who, 'hook', 'end', '--session', session, text=f'asked: {words}\ndone and said: read the census\n')


opening(south)
opening(assistant)
opening(north, expect=True)
opening(north)
assert inventory() == original
for who in readers:
    history = turns(who)
    if who == north:
        assert history.pop(0) == answer
    assert len(history) == (2 if who == north else 1)
    assert all(t['row']['author'] == people[who] and t['end'] == 'Complete' for t in history)
    assert 'External proposal:' not in json.dumps(history)

# Owner's complete act list, including nested calls. No task dispatch, run, order or other act.
after = receipts()
assert before.keys() <= after.keys()
new_receipts = [r for rid, r in after.items() if rid not in before]
# Match nested names such as gpu.order.place as well as dispatch.seat.run.
forbidden = {'task', 'tasks', 'order', 'run', 'job', 'clock', 'wake', 'dispatch'}
assert all(forbidden.isdisjoint(r['verb'].split('.')) for r in new_receipts)
acts = Counter((r['verb'], r['actor']['id']) for r in new_receipts if r['did'] == 'act')
assert acts == Counter({
    ('notes.create', owner): 1,
    ('notes.create', people[north]): 2,
    ('memory.edit_document', people[north]): 1,
    ('talk.turn.carry_answer', people[carrier]): 1,
    ('talk.turn.post', people[north]): 4,
    ('talk.turn.post', people[south]): 2,
    ('talk.turn.post', people[assistant]): 2,
})
JOIN_PY
}
join_index </dev/null
"""

class Cancelled(Exception):
    pass


cancelled = False
communicating = False


def fail(reason: str, owner: str) -> None:
    print(f"{LABEL} LACKS {reason} {owner}", flush=True)
    raise SystemExit(2)


def interrupt(_signum, _frame):
    # Only interrupt the wait, never the creation or removal of a fixture.
    global cancelled
    if not cancelled:
        cancelled = True
        if communicating:
            raise Cancelled


def signal_group(proc, sig):
    try:
        os.killpg(proc.pid, sig)
    except ProcessLookupError:
        pass


def clean_env(program_raw: str, home: str) -> dict[str, str]:
    return {
        "PATH": "/usr/bin:/bin",
        "HOME": home,
        "TMPDIR": home,
        "LC_ALL": "C.UTF-8",
        "LANG": "C.UTF-8",
        "M1_PROGRAM": program_raw,
        "M1_CONFIG": "/dev/null",
        "GIT_CONFIG_NOSYSTEM": "1",
        "GIT_CONFIG_SYSTEM": "/dev/null",
        "GIT_CONFIG_GLOBAL": "/dev/null",
        "GIT_ALLOW_PROTOCOL": "file",
    }


def run_boxed(
    owner: str,
    cmd: list[str],
    cwd: Path,
    program_raw: str,
    timeout_s: int,
    *,
    input_bytes: bytes | None = None,
) -> tuple[int, bytes, bytes]:
    global communicating
    try:
        with tempfile.TemporaryDirectory(prefix="h08.", dir="/tmp") as home:
            if cancelled:
                raise Cancelled
            proc = subprocess.Popen(
                cmd, cwd=cwd, env=clean_env(program_raw, home), start_new_session=True,
                stdin=subprocess.PIPE if input_bytes is not None else subprocess.DEVNULL,
                stdout=subprocess.PIPE, stderr=subprocess.PIPE,
            )
            try:
                communicating = True
                if cancelled:
                    raise Cancelled
                out, err = proc.communicate(input=input_bytes, timeout=timeout_s)
            finally:
                communicating = False
                if proc.poll() is None:
                    # Give the Bash EXIT trap a chance to remove the probe's own vaults.
                    signal_group(proc, signal.SIGTERM)
                    try:
                        proc.wait(timeout=10)
                    except subprocess.TimeoutExpired:
                        pass
                signal_group(proc, signal.SIGKILL)
                proc.wait()
    except (Cancelled, OSError, subprocess.TimeoutExpired):
        fail("unrun", owner)
    if cancelled:
        fail("unrun", owner)
    return proc.returncode, out, err


def check_probe(root: Path, program_raw: str) -> None:
    probe = root / PROBE_REL
    if not probe.is_file():
        fail("missing", PROBE_ID)
    if not os.access(probe, os.R_OK):
        fail("unrun", PROBE_ID)
    rc, out, err = run_boxed(PROBE_ID, ["/bin/bash", PROBE_REL], root, program_raw, PROBE_TIMEOUT_S)
    for stream in (out, err):
        if b"TALK-N10" in stream.upper() or OUTSIDE_CS.search(stream):
            fail("disclosure", PROBE_ID)
    for stream in (out, err):
        if BAD_DIAG_CI.search(stream):
            fail("failed", PROBE_ID)
    if rc != 0:
        fail("failed", PROBE_ID)
    if not out:
        fail("wrong end", PROBE_ID)
    last = out.removesuffix(b"\n").rpartition(b"\n")[2].removesuffix(b"\r")
    if not last.startswith(PROBE_PREFIX):
        fail("wrong end", PROBE_ID)
    if PROBE_EVIDENCE not in out:
        fail("lost evidence", PROBE_ID)


def check_join(root: Path, program_raw: str) -> None:
    for rel in ("tools/m1/lib.sh", "tools/m2/seat.sh"):
        helper = root / rel
        if not (helper.is_file() and os.access(helper, os.R_OK)):
            fail("unrun", ROW_ID)
    rc, _out, _err = run_boxed(
        ROW_ID,
        ["/bin/bash", "-s"],
        root,
        program_raw,
        JOIN_TIMEOUT_S,
        input_bytes=JOIN_SCRIPT.encode("utf-8"),
    )
    if rc == 0:
        return
    if rc == 9:
        fail("unrun", ROW_ID)
    if rc == 2:
        fail("failed", ROW_ID)
    fail("wrong join", ROW_ID)


for sig in (signal.SIGHUP, signal.SIGINT, signal.SIGTERM):
    signal.signal(sig, interrupt)

# Exercise the supplied program and keyed calls first. A broken program is a
# join failure, not a diagnostic from the old-vault measurement.
root = Path.cwd()
program = sys.argv[1]
check_join(root, program)
check_probe(root, program)
print(f"{LABEL} green", flush=True)
PY
