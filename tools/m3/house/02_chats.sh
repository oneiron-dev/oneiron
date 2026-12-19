#!/usr/bin/env bash
# His chats. Run from the candidate root, against DONE's side-by-side binaries.
umask 077
if (( $# )) || [[ ${M1_PROGRAM:-} != /* || ! -f $M1_PROGRAM || ! -x $M1_PROGRAM ]]; then
    echo 'house 02 chats LACKS unrun M1_PROGRAM'
    exit 2
fi
exec /usr/bin/env -i PATH=/usr/bin:/bin LANG=C.UTF-8 LC_ALL=C.UTF-8 \
    M1_PROGRAM="$M1_PROGRAM" M1_CONFIG=/dev/null GIT_CONFIG_NOSYSTEM=1 GIT_ALLOW_PROTOCOL=file \
    /usr/bin/python3 -I - <<'PY'
import json
import os
from pathlib import Path
import re
import signal
import subprocess as sp
import sys
import tempfile
import time

BUDGET = 285
GAP_S = 1
DEADLINE = time.monotonic() + BUDGET
LABEL = 'house 02 chats'
ROW = 'm3-house-02-loom-chats'
PROBE = 'm3-wake-and-pause-held-in-the-vault'
PROGRAM = Path(os.environ['M1_PROGRAM'])
TARGETS = [
    ("m3-relay-seat-reads-only-his-mail",
     "packs/pack-talk/tests/m3_relay_seat_reads_only_his_mail.rs",
     "delegate_alone_or_wrong_binding_reads_nothing",
     "relay_read_shows_only_lead_words_to_bind_giver",
     "relay_read_pages_without_repeat_or_loss",
     "relay_read_rechecks_open_asks_from_saved_mark",
     "relay_read_answers_paused_with_no_items",
     "relay_read_fails_at_once_when_grant_taken_back"),
    ("m3-relayed-words-wake-and-stop-one-place",
     "packs/pack-talk/tests/m3_relayed_words_wake_and_stop_one_place.rs",
     "relay_words_and_stop_refuse_wrong_binding",
     "relay_word_is_literal_data_with_relay_source",
     "relay_words_wake_once_and_replay_same_turn",
     "relay_stop_pauses_place_until_owner_resume",
     "relay_permissions_separate_and_end_on_withdrawal",
     "two_relay_word_ids_read_in_order_same_text"),
    ("m3-phone-press-closes-one-room-ask",
     "packs/pack-talk/tests/m3_phone_press_closes_one_room_ask.rs",
     "choice_rejects_bad_options_and_bad_recommendation",
     "relay_press_posts_one_carried_answer_to_lead",
     "relay_press_replay_returns_first_answer_only",
     "two_presses_one_winner_one_closed_refusal",
     "phone_press_cannot_answer_tasks_or_held_act",
     "press_on_other_owners_card_leaves_it_open"),
    ("m3-clock-place-limits-and-stop",
     "packs/pack-talk/tests/clock_controls.rs",
     "clock_controls"),
    ("m3-clock-one-claude-turn-by-kit",
     "hosts/node/tests/clock_kit_turn.rs",
     "clock_kit_turn"),
    ("m3-clock-stops-and-reaps-the-whole-turn",
     "hosts/node/tests/clock_turn_guard.rs",
     "clock_turn_guard"),
    ("m3-clock-one-attempt-and-refusals",
     "hosts/node/tests/clock_attempts.rs",
     "clock_attempts"),
    ("m3-house-clock-wakes-and-obeys-pause",
     "hosts/node/tests/house_clock_one.rs",
     "house_clock_one"),
    ("project-read-root-lead-within-reach",
     "core/core-gate-tests/tests/project_read_root_lead_within_reach.rs",
     "a_reader_in_reach_reads_the_roots_own_lead_never_a_child_projects",
     "a_reader_beyond_reach_reads_none_with_the_very_bytes_of_no_lead"),
    ("private-threads-read-by-membership",
     "core/core-gate-tests/tests/threads_by_member.rs",
     "scope_and_visible_rows_match_a_scan_with_both_either_or_neither_index"),
]
BAD = re.compile(rb'\b(red|skip(?:s|ped|ping)?|unrun|not\s+measured|lacks|real\s+run\s+owed|carrier\s+only)\b', re.I)


def fail(reason, owner=ROW):
    print(LABEL, 'LACKS', reason, owner)
    sys.exit(2)


def executable(path):
    return path.is_file() and os.access(path, os.X_OK)


def environment(home):
    return dict(os.environ, HOME=str(home), TMPDIR=str(home))


def remaining(limit=BUDGET):
    # Leave time under the 300-second outer limit to reap and remove the home.
    return max(0, min(limit, DEADLINE - time.monotonic()))


def diagnose(out, err, owner):
    for stream in out, err:
        if b'TALK-N10' in stream.upper() or re.search(rb'\bOUTSIDE\b', stream):
            fail('disclosure', owner)
        if BAD.search(stream) or re.search(rb'\bCARRIER\b', stream):
            fail('failed', owner)


def run(owner, command):
    with tempfile.TemporaryDirectory(dir='/tmp') as home:
        with sp.Popen(command, env=environment(home), stdin=sp.DEVNULL, stdout=sp.PIPE,
                      stderr=sp.PIPE, start_new_session=True) as child:
            try:
                out, err = child.communicate(timeout=remaining())
            except BaseException:
                os.killpg(child.pid, signal.SIGKILL)
                raise
        diagnose(out, err, owner)
        if child.returncode:
            fail('failed', owner)
        return out.removesuffix(b'\n').split(b'\n')


def probe():
    script = Path('tools/m3/wake_and_pause.sh')
    if not script.is_file():
        fail('missing', PROBE)
    lines = run(PROBE, ['/bin/bash', script])
    if not lines[-1].startswith(b'wake and pause: green:'):
        fail('wrong end', PROBE)
    for prefix in b'restart: green (', b'apart: green (':
        if not any(line.startswith(prefix) for line in lines[:-1]):
            fail('lost evidence', PROBE)


def test(owner, source, cases):
    binary = PROGRAM.parent / 'house-tests' / source.stem
    if not executable(binary):
        fail('unrun', owner)
    lines = run(owner, [binary, '--exact', *cases, '--test-threads=1', '--color=never'])
    # libtest may filter other tests in this crate, never one of these names.
    for case in cases:
        if lines.count(b'test ' + case.encode() + b' ... ok') != 1:
            fail('lost case', owner)
    n = len(cases)
    runs = [line for line in lines if line.startswith(b'running ')]
    results = [line for line in lines if line.startswith(b'test ')]
    summary = (rb'test result: ok\. %d passed; 0 failed; 0 ignored; 0 measured; '
               rb'\d+ filtered out; finished in \d+(?:\.\d+)?s') % n
    if (len(runs) != 1 or not re.fullmatch(rb'running %d tests?' % n, runs[0]) or
            len(results) != n + 1 or not re.fullmatch(summary, results[-1])):
        fail('incomplete', owner)


# The owner sets up four ordinary rooms on one local pair. The two grants
# at the active place name separate keys. The phone gets no carrier powers.
VAULT = r"""
. tools/m1/lib.sh || exit 1
. tools/m3/carrier.sh || exit 1
. tools/m2/seat.sh || exit 1
m1_config
T=$HOME
trap 'stop_a; stop_b' EXIT
{
    need_a && need_pack notes && need_pack talk && need_b || exit 1
    PA=$M1_PROGRAM; DOOR_A=$T/a.keys/door; PB=$TB/o; DOOR_B=$TB/b.keys/door
    FA=$T; SEAT_A=$T/a.seat; SEAT_B=$TB/b.seat
    for name in orchestra direction left right; do
        mkdir "$T/$name" && move_company_in "$name" "$T/$name" || exit 1
    done
    carrier_make left || exit 1
} >/dev/null
echo ready
read -r M3_CARRIER_VERBS || exit 1
ln -s lead-left.made "$T/lead-phone.made" || exit 1
carrier_make phone >/dev/null || exit 1
echo ready
read -r finish
"""


def require(condition):
    if not condition:
        fail('wrong join')


def ready(vault):
    import select
    if not select.select([vault.stdout], [], [], remaining())[0] or vault.stdout.readline() != b'ready\n':
        fail('unrun')


class Loom:
    def __init__(self, home):
        self.home = home
        self.env = environment(home)
        self.rooms = [self.record('lead-' + name) for name in ('orchestra', 'direction', 'left', 'right')]
        for field in ('place', 'room', 'person'):
            require(len({record[field] for record in self.rooms}) == len(self.rooms))
        self.active = self.rooms[2]

    def record(self, key):
        lines = (self.home / (key + '.made')).read_text().splitlines()
        return dict(line.split('=', 1) for line in lines if '=' in line)

    def call(self, verb, args, seat=None, room=None, *, refuse=False):
        room = room or self.active
        door = self.home / ('a.seat' if seat else 'a.keys/door')
        by = ['--as', self.home / seat] if seat else []
        p = sp.run([PROGRAM, *by, 'call', verb, '--place', room['place'], json.dumps(args)],
                   env=dict(self.env, ONEIRON_DOOR=door), cwd=self.home,
                   stdin=sp.DEVNULL, capture_output=True, timeout=remaining(30))
        reply = json.loads(p.stdout)
        if refuse:
            require(p.returncode == 1 and reply['data']['word'] == 'grant.missing_power')
            return
        require(p.returncode == 0 and reply['answer'] == 'done')
        if seat:
            require(reply['receipt']['actor']['id'] == self.record(seat)['person'])
        return reply['output']

    def page(self, room, seat=None):
        page = self.call('talk.read.room', dict(room=room['room'], after=None, rows=64), seat, room)
        require(page['next_after'] is None)
        return page['turns']

    def post(self, room, text, thread=None, owner=False):
        seat = None if owner else 'lead-' + room['company']
        head = thread or self.call('talk.read.room', dict(room=room['room'], after=None, rows=1),
                                   seat, room)['head']
        placing = dict(room=room['room'], thread=thread, head=head, answers=None,
                       addressed=[{'Person': room['person']}] if owner else [],
                       once_for=None, continues=None, regenerates=None, started_session=None)
        posted = self.call('talk.turn.post', dict(placing=placing, parts=[dict(text=text, quote=None)],
                                                  end='Complete'), seat, room)
        return posted['turn']

    def path(self):
        orchestra, direction, left, right = self.rooms
        start = self.post(orchestra, 'open direction ' + direction['room'])
        root = self.post(direction, 'follow ' + start)
        fork = self.post(direction, 'divide: ' + left['room'] + ' ' + right['room'], root)
        thread = self.call('talk.read.thread', dict(room=direction['room'], thread=root,
                           after=None, rows=64), 'lead-direction', direction)
        require(any(t['turn'] == root and t['row']['thread'] is None for t in self.page(direction)))
        require([turn['turn'] for turn in thread['turns']] == [fork])
        require(thread['turns'][0]['row']['thread'] == root)
        for stream in left, right:
            turn = self.post(stream, 'working from ' + fork)
            seen = self.page(stream, 'lead-' + stream['company'])
            require(seen[-1]['turn'] == turn and seen[-1]['row']['author'] == stream['person'])
        return self.page(right)

    def resume(self, seat=None):
        # K1: a resume is a wake-pause note of the Owner, not a clock verb.
        note = dict(kind='plan', title='resumed', tags=['wake-pause'], about=[],
                    text='resume the left stream', overrides={}, source='Observed',
                    written_from=[], origin=None)
        answer = self.call('notes.create', note, seat, refuse=bool(seat))
        if not seat:
            require(self.wake()['clock']['stop_revision'] == answer['note'])

    def arm(self):
        world = json.loads(self.active['place'])['world']
        limits = dict(gap_s={'Int': GAP_S}, per_hour={'Int': 3}, deadline_s={'Int': 60})
        self.call('setting.set', dict(key='talk.wake.clock', place='Vault',
                                      value={'Map': {world: {'Map': limits}}}))
        require(self.wake()['line'] == 'paused')
        self.resume()

    def wake(self):
        return self.call('talk.wake.read', dict(room=self.active['room'], lead=self.active['person'],
                                               page=64), 'carrier-left')


# The harness can observe its own kit session and read its own room. No
# take, mark, end, relay response or decision is made by the stand-in.
BLOCKING = r"""#!/usr/bin/python3 -I
import json, os, signal, subprocess, sys
from pathlib import Path
server = json.loads(Path('.mcp.json').read_text())['mcpServers']['oneiron']
e = os.environ
assert server['args'] == ['--as', e['ONEIRON_AS'], 'mcp']
assert server['env']['ONEIRON_DOOR'] == e['ONEIRON_DOOR']
assert server['env']['ONEIRON_ROOM'] == e['ONEIRON_ROOM']
assert json.loads(server['env']['ONEIRON_PLACE']) == json.loads(e['ONEIRON_PLACE'])
sys.stdin.read()
read = subprocess.run([server['command'], *server['args'][:2], 'call', 'talk.read.room',
                       '--place', e['ONEIRON_PLACE'], json.dumps(dict(room=e['ONEIRON_ROOM'], rows=64, after=None))],
                      stdin=subprocess.DEVNULL, capture_output=True, check=True)
reply = json.loads(read.stdout)
assert reply['answer'] == 'done' and reply['output']['next_after'] is None
runs = Path('runs')
first = not runs.exists()
with runs.open('a') as f:
    print(json.dumps(dict(pid=str(os.getpid()), session=e['ONEIRON_SESSION'],
                          person=reply['receipt']['actor']['id'], page=reply['output'])), file=f)
if first:
    signal.pause()
print('room read complete')
"""


def clock_command(loom):
    # Only a one-step clock advertised by the local host. Never try a live
    # harness, a default profile or a different executable on an unknown CLI.
    usage = sp.run([PROGRAM], env=loom.env, stdin=sp.DEVNULL, capture_output=True, timeout=remaining(10))
    advertised = re.search(rb'\b((?:house[ -])?clock[ -]one) <[^>]+>', usage.stderr)
    if not advertised:
        fail('unrun')
    home = loom.home
    harness = home / 'claude'
    harness.write_text(BLOCKING)
    harness.chmod(0o700)
    folder = home / 'left'
    kit = folder / '.oneiron/kit.txt'
    # Install just the scoped stanza generated for this lead, as in K2.
    stanza = next((line for line in kit.read_text().splitlines() if line.startswith('{"mcpServers"')), None)
    require(stanza)
    server = json.loads(stanza)['mcpServers']['oneiron']
    require(PROGRAM.samefile(server['command']))
    require(server['args'] == ['--as', str(home / 'lead-left'), 'mcp'])
    (folder / '.mcp.json').write_text(stanza + '\n')
    config = dict(place=json.loads(loom.active['place']), room=loom.active['room'], lead=loom.active['person'],
                  door=str(home / 'a.seat'), carrier=str(home / 'carrier-left'),
                  cwd=str(folder), kit=str(kit), claude=str(harness))
    spec = home / 'clock.json'
    spec.write_text(json.dumps(config))
    return [PROGRAM, *advertised[1].decode().split(), spec]


def text(turn):
    return ''.join(m['text'] for m in turn['messages'])


class Clock:
    def __init__(self, loom):
        self.loom = loom
        self.command = clock_command(loom)
        self.log = loom.home / 'left/runs'

    def runs(self):
        return [json.loads(line) for line in self.log.read_text().splitlines()]

    def tick(self, during=None):
        with sp.Popen(self.command, cwd=self.loom.home, env=self.loom.env, stdin=sp.DEVNULL,
                      stdout=sp.PIPE, stderr=sp.PIPE, start_new_session=True) as host:
            try:
                if during:
                    until = time.monotonic() + remaining(30)
                    while not self.log.exists() or not self.log.stat().st_size:
                        require(host.poll() is None)
                        if time.monotonic() >= until:
                            fail('unrun')
                        time.sleep(0.02)
                    during(self.runs()[0])
                out, err = host.communicate(timeout=remaining(30))
            except BaseException:
                if host.poll() is None:
                    os.killpg(host.pid, signal.SIGKILL)
                raise
        diagnose(out, err, ROW)
        require(host.returncode == 0)


def exercise(loom, vault):
    sibling = loom.rooms[3]
    before = loom.path()
    # Resolve controls from this vault, not from the existence of test files.
    available = [v['name'] for v in loom.call('pack.list_verbs', None)
                 if v['name'].startswith('talk.') and v['granted'] and not v['not_here']]

    def verb(group, action):
        found = [v for v in available if {group, action} <= set(re.split('[._]', v))]
        if len(found) != 1:
            fail('unrun')
        return found[0]

    read, word, stop = [verb('relay', op) for op in ('read', 'word', 'stop')]
    vault.stdin.write(json.dumps([read, word, stop]).encode() + b'\n')
    vault.stdin.flush()
    ready(vault)
    phone = 'carrier-phone'
    relay = loom.record(phone)['person']
    scope = dict(room=loom.active['room'], lead=loom.active['person'])
    loom.call(verb('relay', 'bind'), dict(scope, relay=relay))
    loom.arm()
    clock = Clock(loom)
    require(loom.wake()['takes'] == 0)
    loom.post(loom.active, 'start the left stream', owner=True)
    due = loom.wake()
    require(due['line'].startswith('due now:') and due['clock']['due_token'])
    words = 'leave the margin intact'
    queued = []

    def interrupt(first):
        require(first['person'] == scope['lead'] and first['session'])
        require(loom.wake()['takes'] == 1)
        for delivery in ('one', 'two', 'one'):
            reply = loom.call(word, dict(scope, id=delivery, text=words), phone)
            queued.append(reply['turn'])
        redelivery = queued.pop()
        require(queued[0] == redelivery and queued[0] != queued[1])
        require(Path('/proc', first['pid']).exists())
        loom.call(stop, scope, phone)

    clock.tick(interrupt)
    first, = clock.runs()
    require(not Path('/proc', first['pid']).exists())
    stopped = [t for t in loom.page(loom.active) if t['row']['author'] == scope['lead']
               and 'session: ' + first['session'] in text(t).splitlines()]
    require(len(stopped) == 1 and stopped[0]['end'] == 'Complete'
            and re.search(r'\bstopped\b', text(stopped[0]), re.I))

    # Start a fresh clock on the same state. Let the start gap expire first,
    # so a rate limit cannot masquerade as a pause or an idle clock.
    time.sleep(GAP_S)
    clock.tick()
    mail = loom.call(read, scope, phone)
    require(mail['paused'] is True and mail['items'] == [])
    loom.resume(phone)
    wake = loom.wake()
    require(wake['line'] == 'paused' and wake['takes'] == 1 and clock.runs() == [first])
    loom.resume()
    pending = loom.wake()
    require(pending['line'].startswith('due now:') and pending['clock']['due_token']
            and pending['clock']['due_token'] != due['clock']['due_token'])
    clock.tick()
    old, new = clock.runs()
    require(old == first and new['person'] == scope['lead'] and new['session']
            and old['session'] != new['session'])
    require(loom.wake()['takes'] == 2)
    time.sleep(GAP_S)
    clock.tick()
    wake = loom.wake()
    require(clock.runs() == [old, new] and wake['takes'] == 2 and wake['line'] == 'nothing due')
    # Both the resumed kit and the owner's audit must see exactly the two
    # distinct, ordered, attributed turns, not just two copies of the text.
    sources = new['page']['word_sources']
    require([source['turn'] for source in sources if source['relayed']] == queued)
    audit = loom.page(loom.active)
    for transcript in new['page']['turns'], audit:
        received = [t for t in transcript if t['row']['author'] == relay]
        require([t['turn'] for t in received] == queued)
        for turn in received:
            require(text(turn) == words and turn['end'] == 'Complete'
                    and scope['lead'] in turn['row']['addressed_to'])
    require([t for t in audit if 'session: ' + first['session'] in text(t).splitlines()] == stopped)
    require(loom.page(sibling) == before)


def join(home):
    if not Path('tools/m1/lib.sh').is_file():
        fail('unrun')
    with sp.Popen(['/bin/bash', '-c', VAULT], env=environment(home), stdin=sp.PIPE,
                  stdout=sp.PIPE, stderr=sp.DEVNULL, start_new_session=True) as vault:
        try:
            ready(vault)
            exercise(Loom(home), vault)
            vault.stdin.write(b'finish\n')
        finally:
            vault.stdin.close()
            try:
                vault.wait(timeout=remaining(60))
            except sp.TimeoutExpired:
                os.killpg(vault.pid, signal.SIGKILL)
                raise
        require(vault.returncode == 0)


owner = 'M1_PROGRAM'
try:
    if not executable(PROGRAM.with_name('host-node')):
        fail('unrun', owner)
    owner = PROBE
    probe()
    gaps = []
    for owner, path, *cases in TARGETS:
        source = Path(path)
        if not source.is_file():
            gaps.append(owner)
            continue
        test(owner, source, cases)
    if gaps:
        print(LABEL, 'LACKS', *gaps)
        sys.exit(1)
    owner = ROW
    with tempfile.TemporaryDirectory(dir='/tmp') as home:
        join(Path(home))
    print(LABEL, 'green')
except (OSError, sp.TimeoutExpired):
    fail('unrun', owner)
except (KeyError, ValueError, TypeError, IndexError):
    fail('wrong join' if owner == ROW else 'unrun', owner)
PY
