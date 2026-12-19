#!/bin/bash
# Run at the candidate root. The host denies networking; the pair is local.
umask 077
exec /usr/bin/env -i PATH=/usr/bin:/bin LC_ALL=C.UTF-8 /usr/bin/python3 -I - "${M1_PROGRAM-}" "$@" <<'PY'
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile


LABEL = 'house 10 wakes'
ROW = 'm3-house-10-bounded-wakes'
PROBE = 'm3-wake-read-by-mark-and-since'
DIGEST_SINK = 'm3-exception-digest-sink'
PROGRAM = Path(sys.argv[1])
# In packet order. Use the directory of the supplied link, not its destination.
TARGETS = [
    ('m3-relay-seat-reads-only-his-mail',
     'packs/pack-talk/tests/m3_relay_seat_reads_only_his_mail.rs',
     ['delegate_alone_or_wrong_binding_reads_nothing',
      'relay_read_shows_only_lead_words_to_bind_giver',
      'relay_read_pages_without_repeat_or_loss',
      'relay_read_rechecks_open_asks_from_saved_mark',
      'relay_read_answers_paused_with_no_items',
      'relay_read_fails_at_once_when_grant_taken_back']),
    ('m3-relayed-words-wake-and-stop-one-place',
     'packs/pack-talk/tests/m3_relayed_words_wake_and_stop_one_place.rs',
     ['relay_words_and_stop_refuse_wrong_binding',
      'relay_word_is_literal_data_with_relay_source',
      'relay_words_wake_once_and_replay_same_turn',
      'relay_stop_pauses_place_until_owner_resume',
      'relay_permissions_separate_and_end_on_withdrawal',
      'two_relay_word_ids_read_in_order_same_text']),
    ('m3-phone-press-closes-one-room-ask',
     'packs/pack-talk/tests/m3_phone_press_closes_one_room_ask.rs',
     ['choice_rejects_bad_options_and_bad_recommendation',
      'relay_press_posts_one_carried_answer_to_lead',
      'relay_press_replay_returns_first_answer_only',
      'two_presses_one_winner_one_closed_refusal',
      'phone_press_cannot_answer_tasks_or_held_act',
      'press_on_other_owners_card_leaves_it_open']),
    ('m3-clock-place-limits-and-stop',
     'packs/pack-talk/tests/clock_controls.rs',
     ['clock_controls']),
    ('m3-clock-one-claude-turn-by-kit',
     'hosts/node/tests/clock_kit_turn.rs',
     ['clock_kit_turn']),
    ('m3-clock-stops-and-reaps-the-whole-turn',
     'hosts/node/tests/clock_turn_guard.rs',
     ['clock_turn_guard']),
    ('m3-clock-one-attempt-and-refusals',
     'hosts/node/tests/clock_attempts.rs',
     ['clock_attempts']),
    ('m3-house-clock-wakes-and-obeys-pause',
     'hosts/node/tests/house_clock_one.rs',
     ['house_clock_one']),
    ('m3-place-asks-name-their-handler',
     'packs/pack-talk/tests/m3_place_asks_name_their_handler.rs',
     ['place_asks_projects_open_items_once_oldest_first',
      'place_asks_omits_closed_foreign_and_writer_only_items',
      'place_asks_shows_only_matched_route_and_revision',
      'place_asks_unrouted_item_stays_with_reason',
      'place_asks_reroute_applies_without_restart']),
    ('m3-clock-hands-open-item-to-one-handler',
     'hosts/home/tests/m3_clock_hands_open_item_to_one_handler.rs',
     ['clock_hands_two_tickets_to_two_orders_once',
      'three_receiver_receipts_are_scoped',
      'owner_ask_stays_for_relay_read',
      'reopen_preserves_acceptances',
      'pause_then_resume_once',
      'removed_carrier_cannot_handoff']),
    ('m3-carried-outcome-reaches-next-opening',
     'hosts/home/tests/m3_carried_outcome_reaches_next_opening.rs',
     ['job_outcome_returns_once_by_named_h7_call',
      'carried_answers_return_once_each_to_entry_lead',
      'relay_answer_is_not_mirrored',
      'owed_returns_delivered_once_after_resume',
      'answer_reappears_until_complete_lead_turn_ends']),
    ('seat-lead-receives-once-and-can-see-why',
     'hosts/home/tests/seat_lead_receives_once_and_can_see_why.rs',
     ['waiting_reads_show_machine_reason_time_and_reservation',
      'result_readable_by_order_after_reopen',
      'one_counted_wake_and_one_unread_until_intake',
      'keyed_ack_clears_unread_to_zero',
      'pages_newest_first_with_id_tiebreak',
      'other_seat_sees_no_ids_amounts_or_handles']),
    ('seat-one-account-lease-before-the-harness',
     'hosts/home/tests/seat_one_account_lease_before_the_harness.rs',
     ['slot_blocks_second_place_on_same_account',
      'other_account_runs_while_first_holds_slot',
      'measured_occupancy_charges_rounded_up_seconds_and_returns_rest',
      'end_replay_does_not_charge_again',
      'short_time_cap_refuses_and_keeps_wake_due',
      'default_entry_uses_its_account']),
]
HOLD = [
    'm3-take-owner-words-first',
    'm3-opening-puts-owner-words-first',
    'm3-phone-words-get-owner-priority',
]


def fail(reason, owner):
    print(LABEL, 'LACKS', reason, owner)
    sys.exit(2)


def executable(path):
    return path.is_file() and os.access(path, os.X_OK)


def run(owner, *command, cwd=None):
    try:
        with tempfile.TemporaryDirectory(dir='/tmp') as home:
            env = dict(PATH='/usr/bin:/bin', HOME=home, TMPDIR=home,
                       LC_ALL='C.UTF-8', LANG='C.UTF-8', M1_PROGRAM=str(PROGRAM),
                       M1_CONFIG='/dev/null', GIT_CONFIG_NOSYSTEM='1',
                       GIT_CONFIG_GLOBAL='/dev/null', GIT_ALLOW_PROTOCOL='file')
            # Bound the process group, including any fixture hosts.
            p = subprocess.run(['/usr/bin/timeout', '-k', '30', '1800', *command],
                               stdin=subprocess.DEVNULL, capture_output=True, env=env,
                               cwd=cwd, text=True, errors='replace')
    except OSError:
        fail('unrun', owner)
    if p.returncode in (124, 125, 126, 127, 137, -9):
        fail('unrun', owner)
    for stream in (p.stdout, p.stderr):
        if re.search(r'\bTALK-N10\b', stream, re.I):
            fail('disclosure', owner)
        if re.search(r'\b(?:red|skip(?:s|ped|ping)?|unrun|not\s+measured|lacks|'
                     r'real\s+run\s+owed|carrier\s+only)\b', stream, re.I):
            fail('failed', owner)
    if p.returncode:
        fail('wrong join' if owner == ROW else 'failed', owner)
    return p.stdout.splitlines()


def check_probe():
    path = Path('tools/m3/wake_since.sh')
    if not path.is_file():
        fail('missing', PROBE)
    lines = run(PROBE, '/bin/bash', path)
    if not lines or not lines[-1].startswith('wake since: green:'):
        fail('wrong end', PROBE)
    for prefix in ('taken: green (', 'kept: green ('):
        if not any(line.startswith(prefix) for line in lines[:-1]):
            fail('lost evidence', PROBE)


def check_target(owner, source, cases):
    test = PROGRAM.parent / 'house-tests' / source.stem
    if not executable(test):
        fail('unrun', owner)
    # Match Cargo's working directory, not the directory of the prepared link.
    lines = run(owner, test, '--exact', *cases, cwd=source.parents[1])
    for case in cases:
        if lines.count(f'test {case} ... ok') != 1:
            fail('lost case', owner)
    # Unrelated cases may be filtered out, never a required case.
    summaries = [line for line in lines if line.startswith('test result:')]
    summary = (rf'test result: ok\. {len(cases)} passed; 0 failed; 0 ignored; '
               r'0 measured; [0-9]+ filtered out; finished in [0-9]+(?:\.[0-9]+)?s')
    if len(summaries) != 1 or not re.fullmatch(summary, summaries[0]):
        fail('incomplete', owner)
    reported = [line for line in lines if re.match(r'test .* \.\.\. ', line)]
    if len(reported) != len(cases):
        fail('incomplete', owner)


# The shared-room queue is an independent observation, not J5's bound job
# intake. Exercise the landed carried-answer path for attributed words, and
# probe the live Gate as the fixture lead for the full digest-delivery surface.
# When present, wire a local stand-in sink to talk.digest.deliver and
# talk.digest.audit to verify quiet traffic, batched two-exception delivery,
# durable intent before effect, and unknown-outcome no-resend across reopen.
# It is not a phone word, proof of priority, an opening, or a live bridge.
QUEUE = r"""
. tools/m3/carrier.sh || exit 126
. tools/m2/seat.sh || exit 126
m1_config
T=$HOME/vault
mkdir -p "$T/folder" || exit 126
trap m1_cleanup EXIT
need_a && need_pack notes && need_pack talk && need_b || exit 1
PA=$M1_PROGRAM; PB=$TB/o; FA=$T
DOOR_A=$T/a.keys/door; DOOR_B=$TB/b.keys/door; SEAT_A=$T/a.seat; SEAT_B=$TB/b.seat
move_company_in ledger "$T/folder" && carrier_make ledger || exit 1

stage() {
    python3 -I - "$1" "$T" "$COMPANY" "$ROOM" "$OWNER" "$LEAD" "$CARRIER" <<'ROOM_CHECK'
import json, os, subprocess, sys
from pathlib import Path

stage, folder, place, room, owner, lead, carrier = sys.argv[1:]
keys = {lead: 'lead-ledger', carrier: 'carrier-ledger'}
record = Path(folder, 'queued')

def call(who, verb, args):
    door = 'a.keys/door' if who == owner else 'a.seat'
    cmd = [os.environ['M1_PROGRAM']]
    if who != owner:
        cmd += ['--as', keys[who]]
    result = subprocess.check_output(cmd + ['call', verb, '--place', place, json.dumps(args)],
        cwd=folder, stdin=subprocess.DEVNULL, env=dict(os.environ, ONEIRON_DOOR=f'{folder}/{door}'))
    answer = json.loads(result)
    assert answer['answer'] == 'done' and answer['receipt']['actor']['id'] == who
    if verb == 'talk.wake.take':
        changed = [row['table'] for row in answer['receipt']['changed']]
        marks = changed.count('talk.wake.mark')
        assert marks == (1 if answer['output']['taken'] else 0)
    return answer['output']

def control(who, tag, title, text):
    args = dict(kind='observation', title=title, text=text, tags=[tag], about=[],
                overrides=dict(extraction=None, level=None, retention=None, archive_after_days=None),
                source='Observed', written_from=[], origin=None)
    return call(who, 'notes.create', args)['note']

# Enrol just the fixture's place. The carrier must see these bounds and the
# Owner's actual resume revision on the read and on the winning take.
limits = dict(gap_s=73, per_hour=9, deadline_s=4181)

def arm_paused():
    fields = {key: {'Int': value} for key, value in limits.items()}
    worlds = {json.loads(place)['world']: {'Map': fields}}
    call(owner, 'setting.set', dict(key='talk.wake.clock', place='Vault', value={'Map': worlds}))
    control(owner, 'wake-pause', 'paused', 'the Owner paused the lead')
    control(lead, 'wake', 'wake not before 1', "the next wake's reason: check the ledger")

def wake(action, count, line=None):
    out = call(carrier, 'talk.wake.' + action, dict(room=room, lead=lead, page=64))
    assert out['takes'] == count and out['taken'] == bool(line and line.startswith('taken: '))
    if line:
        assert out['line'] == line
    return out

def paused():
    for action in ('read', 'take'):
        assert wake(action, 0, 'paused')['clock'] is None

def post(who, text, head=None, addressed=None):
    placing = dict(room=room, thread=None, head=head, answers=None, addressed=addressed or [],
                   once_for=None, continues=None, regenerates=None, started_session=None)
    verb = 'talk.turn.job_end' if who == carrier else 'talk.turn.post'
    return call(who, verb, dict(placing=placing, parts=[dict(text=text, quote=None)], end='Complete'))['turn']

direct_words = 'Check the margin notes first.\nKeep both pages.'
carried_words = 'The orchard ledger.\nUse the second column.'

def queue():
    ask = post(lead, 'Which ledger?', addressed=[{'Person': owner}])
    direct = post(owner, direct_words, ask)
    carried = call(carrier, 'talk.turn.carry_answer',
                   dict(room=room, ask=ask, text=carried_words))['turn']
    ends = [post(carrier, f'ledger entry {n}') for n in range(65)]
    ids = [ask, direct, carried, *ends]
    assert len(set(ids)) == len(ids)
    record.write_text(json.dumps(ids))

def audit():
    # A mark stores at most 64 ids. Read the actual room across the page
    # boundary; neither an aggregate count nor text like "job end" suffices.
    expected = json.loads(record.read_text())
    turns, after = [], None
    while True:
        page = call(lead, 'talk.read.room', dict(room=room, after=after, rows=64))
        turns.extend(page['turns'])
        after = page['next_after']
        if not after:
            break
        assert page['turns'] and len(turns) < len(expected)
    assert [t['turn'] for t in turns] == expected
    assert all(t['end'] == 'Complete' for t in turns)
    assert [t['row']['author'] for t in turns] == [lead, owner, carrier] + [carrier] * 65
    assert [t['row']['mark'] for t in turns] == [None, None, 'Carried'] + ['JobEnd'] * 65
    assert turns[1]['messages'][0]['text'] == direct_words
    attribution, words = turns[2]['messages'][0]['text'].split('\n\n', 1)
    assert expected[0] in attribution and 'carried, not signed by the Owner' in attribution
    assert words == carried_words
    for n, end in enumerate(turns[3:]):
        assert end['messages'][0]['text'] == f'ledger entry {n}'

def resume():
    revision = control(owner, 'wake-pause', 'resumed', 'the Owner resumed the lead')
    predicted = wake('read', 0)
    reason = predicted['line'].removeprefix('due now: ')
    assert reason and reason != predicted['line']
    clock = predicted['clock']
    assert clock['stop_revision'] == revision and clock['due_token']
    assert all(clock[key] == value for key, value in limits.items())
    winner = wake('take', 1, 'taken: ' + reason)
    assert winner['clock'] == clock

def drained():
    for action in ('take', 'read'):
        assert wake(action, 1, 'nothing due')['clock']['due_token'] is None

sink_log = Path(folder, 'digest_sink.jsonl')
sink_lock = Path(folder, 'digest_sink.lock')
sink_script = Path(folder, 'digest_sink.py')
digest_state = Path(folder, 'digest_state.json')
digest_probe = Path(folder, 'digest_probe')
REQUIRED_DIGEST_VERBS = ('notes.create', 'talk.digest.deliver', 'talk.digest.audit')

SINK_BODY = '''#!/usr/bin/python3 -I
import fcntl, json, os, subprocess, sys
from pathlib import Path

program, folder, door, key_dir, place, room, log_path, lock_path, mode = sys.argv[1:10]
raw = sys.stdin.read()
entry = dict(stdin_ok=False, cwd=os.getcwd())
try:
    payload = json.loads(raw)
    if (isinstance(payload, dict)
            and isinstance(payload.get("digest"), str) and payload["digest"]
            and isinstance(payload.get("intent"), str) and payload["intent"]
            and isinstance(payload.get("exceptions"), list)
            and all(isinstance(x, str) and x for x in payload["exceptions"])):
        entry.update(stdin_ok=True, digest=payload["digest"],
                     intent=payload["intent"], exceptions=payload["exceptions"])
        env = dict(os.environ, PATH=os.environ.get("PATH") or "/usr/bin:/bin",
                   LC_ALL="C.UTF-8", LANG="C.UTF-8",
                   HOME=os.environ.get("HOME") or str(Path(folder).parent),
                   TMPDIR=os.environ.get("TMPDIR") or str(Path(folder).parent),
                   M1_CONFIG="/dev/null", ONEIRON_DOOR=door)
        proc = subprocess.run(
            [program, "--as", key_dir, "call", "talk.digest.audit",
             "--place", place, json.dumps(dict(room=room, digest=payload["digest"]))],
            cwd=folder, stdin=subprocess.DEVNULL, capture_output=True,
            env=env, text=True, timeout=60)
        entry["audit_rc"] = proc.returncode
        if proc.returncode == 0:
            try:
                ans = json.loads(proc.stdout)
                entry["audit_answer"] = ans.get("answer")
                entry["audit_actor"] = ans.get("receipt", {}).get("actor", {}).get("id")
                entry["audit_output"] = ans.get("output")
            except Exception as exc:
                entry["audit_error"] = type(exc).__name__
except Exception as exc:
    entry["stdin_error"] = type(exc).__name__

with open(lock_path, "a+") as lock_file:
    fcntl.flock(lock_file.fileno(), fcntl.LOCK_EX)
    with open(log_path, "a", encoding="utf-8") as out_file:
        out_file.write(json.dumps(entry) + chr(10))
        out_file.flush()
        os.fsync(out_file.fileno())
sys.exit(0 if mode == "ack" else 1)
'''

def room_turns():
    turns, head, after = [], None, None
    while True:
        page = call(lead, 'talk.read.room', dict(room=room, after=after, rows=64))
        if head is None:
            head = page.get('head')
        turns.extend(page['turns'])
        after = page['next_after']
        if not after:
            return turns, head

def list_notes(tag):
    out = call(lead, 'notes.list', dict(kind=None, tag=tag, about=None, count=None))
    rows = out['notes'] if isinstance(out, dict) and 'notes' in out else out
    return [n for n in rows if 'tags' not in n or tag in n['tags']]

def sink_read():
    if not sink_log.is_file():
        return []
    return [json.loads(line) for line in sink_log.read_text(encoding='utf-8').splitlines() if line]

def install_sink():
    sink_script.write_text(SINK_BODY, encoding='utf-8')
    os.chmod(sink_script, 0o700)

def sink_argv(mode):
    return [
        sys.executable, '-I', str(sink_script),
        os.environ['M1_PROGRAM'], folder, f'{folder}/a.seat',
        keys[lead], place, room, str(sink_log), str(sink_lock), mode,
    ]

def probe_digest_surface():
    raw = call(lead, 'pack.list_verbs', None)
    verbs = raw['verbs'] if isinstance(raw, dict) and 'verbs' in raw else raw
    assert isinstance(verbs, list)
    available = set()
    for item in verbs:
        if (isinstance(item, dict)
                and isinstance(item.get('name'), str)
                and item.get('granted') is True
                and item.get('not_here') is None):
            available.add(item['name'])
    present = all(name in available for name in REQUIRED_DIGEST_VERBS)
    digest_probe.write_text('present' if present else 'absent')
    return present

def assert_exceptions(actual, expected_ids):
    assert isinstance(actual, list)
    assert all(isinstance(item, str) for item in actual)
    assert len(actual) == len(expected_ids)
    assert set(actual) == set(expected_ids)

ANY_INTENT = object()

def assert_digest_state(out, expected_intent, expected_ids, expected_outcome):
    assert isinstance(out, dict)
    intent = out.get('intent')
    if expected_intent is None:
        assert intent is None
    elif expected_intent is ANY_INTENT:
        assert isinstance(intent, str) and intent
    else:
        assert intent == expected_intent
    assert_exceptions(out.get('exceptions'), expected_ids)
    assert out.get('outcome') == expected_outcome
    return intent

def digest_send():
    if not probe_digest_surface():
        print('digest linked-delivery absent')
        return
    install_sink()
    # 1. Quiet traffic sends nothing to the local stand-in sink (0 deliveries).
    assert wake('read', 1, 'nothing due')['clock']['due_token'] is None
    expected = json.loads(record.read_text())
    _, head = room_turns()
    quiet_turn = post(lead, 'routine ledger check complete', head=head or expected[-1])
    turns, _ = room_turns()
    assert quiet_turn in [t['turn'] for t in turns]
    assert len(list_notes('digest-exception')) == 0
    assert len(sink_read()) == 0
    quiet_out = call(lead, 'talk.digest.deliver',
                     dict(room=room, digest='digest-quiet', sink=sink_argv('ack')))
    assert_digest_state(quiet_out, None, [], 'quiet')
    assert len(sink_read()) == 0
    # 2. Fixture lead selects two exceptions grouped into one batched delivery.
    exc_a = control(lead, 'digest-exception', 'exception 1: overdue invoice', 'invoice 104 overdue')
    exc_b = control(lead, 'digest-exception', 'exception 2: crate shortage', 'south barn short by 3')
    assert exc_a != exc_b
    selected = list_notes('digest-exception')
    assert len(selected) == 2 and {n['note'] for n in selected} == {exc_a, exc_b}
    assert len(sink_read()) == 0
    # 3. Durable intent before sink effect; lost sink reply leaves outcome unknown.
    out = call(lead, 'talk.digest.deliver',
               dict(room=room, digest='digest-batch-1', sink=sink_argv('lose')))
    intent_id = assert_digest_state(out, ANY_INTENT, [exc_a, exc_b], 'unknown')
    deliveries = sink_read()
    assert len(deliveries) == 1
    first = deliveries[0]
    assert first.get('stdin_ok') is True
    assert first.get('digest') == 'digest-batch-1'
    assert first.get('intent') == intent_id
    assert_exceptions(first.get('exceptions'), [exc_a, exc_b])
    assert first.get('audit_rc') == 0
    assert first.get('audit_answer') == 'done'
    assert first.get('audit_actor') == lead
    assert_digest_state(first.get('audit_output'), intent_id, [exc_a, exc_b], 'pending')
    after = call(lead, 'talk.digest.audit', dict(room=room, digest='digest-batch-1'))
    assert_digest_state(after, intent_id, [exc_a, exc_b], 'unknown')
    assert len(sink_read()) == 1
    digest_state.write_text(json.dumps(dict(exceptions=[exc_a, exc_b], intent=intent_id)))

def digest_reopen():
    saved = json.loads(digest_state.read_text())
    expected_ids = saved['exceptions']
    intent_id = saved['intent']
    selected = list_notes('digest-exception')
    assert len(selected) == 2 and {n['note'] for n in selected} == set(expected_ids)
    # No automatic resend during restart/reopen.
    assert len(sink_read()) == 1
    reopened = call(lead, 'talk.digest.audit', dict(room=room, digest='digest-batch-1'))
    assert_digest_state(reopened, intent_id, expected_ids, 'unknown')
    assert len(sink_read()) == 1
    # Re-running with the same key after reopen preserves unknown and makes 0 resends.
    replay = call(lead, 'talk.digest.deliver',
                  dict(room=room, digest='digest-batch-1', sink=sink_argv('lose')))
    assert_digest_state(replay, intent_id, expected_ids, 'unknown')
    deliveries = sink_read()
    assert len(deliveries) == 1
    assert deliveries[0].get('intent') == intent_id
    assert_exceptions(deliveries[0].get('exceptions'), expected_ids)
    final = call(lead, 'talk.digest.audit', dict(room=room, digest='digest-batch-1'))
    assert_digest_state(final, intent_id, expected_ids, 'unknown')
    print('digest linked-delivery verified')

if stage == 'queue':
    arm_paused()
    queue()
    paused()
elif stage == 'reopen':
    paused()
    resume()
    drained()
elif stage == 'verify':
    drained()
    audit()
elif stage == 'digest_send':
    digest_send()
else:
    digest_reopen()
ROOM_CHECK
}

# Reopen the same vault on both sides of the one allowed take, then probe and
# verify the real linked digest/local-sink flow across another reopen when present.
stage queue || exit 1
stop_a
m1_start_a "${A_FLAGS[@]}" && stage reopen || exit 1
stop_a
m1_start_a "${A_FLAGS[@]}" && stage verify || exit 1
stage digest_send || exit 1
if [ "$(cat "$T/digest_probe" 2>/dev/null)" = present ]; then
    stop_a
    m1_start_a "${A_FLAGS[@]}" && stage digest_reopen || exit 1
fi
echo 'queue checked'
"""


def check_queue():
    for path in ('tools/m1/lib.sh', 'tools/m2/attach.sh', 'tools/m2/seat.sh',
                 'tools/m3/move_company_in.sh', 'tools/m3/carrier.sh'):
        if not Path(path).is_file():
            fail('unrun', ROW)
    lines = run(ROW, '/bin/bash', '-c', QUEUE)
    if 'queue checked' not in lines:
        fail('wrong join', ROW)
    verified = 'digest linked-delivery verified' in lines
    absent = 'digest linked-delivery absent' in lines
    if verified and not absent:
        return []
    if absent and not verified:
        return [DIGEST_SINK]
    fail('wrong join', ROW)


def main():
    if (len(sys.argv) != 2 or not PROGRAM.is_absolute() or PROGRAM.name != 'oneiron'
            or not executable(PROGRAM) or not executable(PROGRAM.with_name('host-node'))):
        fail('unrun', 'M1_PROGRAM')
    check_probe()
    missing = []
    for owner, source, cases in TARGETS:
        path = Path(source)
        if not path.is_file():
            missing.append(owner)
        else:
            check_target(owner, path, cases)
    if not missing:
        missing.extend(check_queue())
    # Neither the bound intake nor a room mark proves whose words opened the
    # turn. The three debts remain even with every target and the queue green.
    missing.extend(HOLD)
    if missing:
        print(LABEL, 'LACKS', *missing)
        sys.exit(1)
    print(LABEL, 'green')


main()
PY
