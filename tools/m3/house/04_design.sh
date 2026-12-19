#!/usr/bin/env bash
# House 04 (design only): small fetch routing, room access, private wakes, isolated drafts, merged list.
umask 077
if (( $# )) || [[ ${M1_PROGRAM:-} != /* || ! -f $M1_PROGRAM || ! -x $M1_PROGRAM ]]; then
    printf "house 04 design LACKS unrun M1_PROGRAM\n"
    exit 2
fi
exec /usr/bin/env -i \
    PATH=/usr/bin:/bin \
    LC_ALL=C.UTF-8 \
    LANG=C.UTF-8 \
    M1_PROGRAM="$M1_PROGRAM" \
    M1_CONFIG=/dev/null \
    GIT_CONFIG_NOSYSTEM=1 \
    GIT_CONFIG_GLOBAL=/dev/null \
    GIT_ALLOW_PROTOCOL=file \
    /usr/bin/python3 -I - <<'PY'
import os
from pathlib import Path
import re
import signal
import subprocess
import sys
import tempfile

LABEL = "house 04 design"
ROW = "m3-house-04-design-only"
PROBE = "m3-asks-and-requests-read-out"
PROBE_PATH = Path("tools/m3/asks_and_requests.sh")
PROGRAM_RAW = os.environ["M1_PROGRAM"]
PROGRAM = Path(PROGRAM_RAW)

# Packet order from ROW.md CHECK ALSO / TARGETS.md.
TARGETS = [
    (
        "m3-clock-place-limits-and-stop",
        "packs/pack-talk/tests/clock_controls.rs",
        ("clock_controls",),
    ),
    (
        "m3-clock-one-claude-turn-by-kit",
        "hosts/node/tests/clock_kit_turn.rs",
        ("clock_kit_turn",),
    ),
    (
        "m3-clock-stops-and-reaps-the-whole-turn",
        "hosts/node/tests/clock_turn_guard.rs",
        ("clock_turn_guard",),
    ),
    (
        "m3-clock-one-attempt-and-refusals",
        "hosts/node/tests/clock_attempts.rs",
        ("clock_attempts",),
    ),
    (
        "m3-house-clock-wakes-and-obeys-pause",
        "hosts/node/tests/house_clock_one.rs",
        ("house_clock_one",),
    ),
    (
        "m3-relay-seat-reads-only-his-mail",
        "packs/pack-talk/tests/m3_relay_seat_reads_only_his_mail.rs",
        (
            "delegate_alone_or_wrong_binding_reads_nothing",
            "relay_read_shows_only_lead_words_to_bind_giver",
            "relay_read_pages_without_repeat_or_loss",
            "relay_read_rechecks_open_asks_from_saved_mark",
            "relay_read_answers_paused_with_no_items",
            "relay_read_fails_at_once_when_grant_taken_back",
        ),
    ),
    (
        "m3-relayed-words-wake-and-stop-one-place",
        "packs/pack-talk/tests/m3_relayed_words_wake_and_stop_one_place.rs",
        (
            "relay_words_and_stop_refuse_wrong_binding",
            "relay_word_is_literal_data_with_relay_source",
            "relay_words_wake_once_and_replay_same_turn",
            "relay_stop_pauses_place_until_owner_resume",
            "relay_permissions_separate_and_end_on_withdrawal",
            "two_relay_word_ids_read_in_order_same_text",
        ),
    ),
    (
        "m3-place-asks-name-their-handler",
        "packs/pack-talk/tests/m3_place_asks_name_their_handler.rs",
        (
            "place_asks_projects_open_items_once_oldest_first",
            "place_asks_omits_closed_foreign_and_writer_only_items",
            "place_asks_shows_only_matched_route_and_revision",
            "place_asks_unrouted_item_stays_with_reason",
            "place_asks_reroute_applies_without_restart",
        ),
    ),
    (
        "m3-clock-hands-open-item-to-one-handler",
        "hosts/home/tests/m3_clock_hands_open_item_to_one_handler.rs",
        (
            "clock_hands_two_tickets_to_two_orders_once",
            "three_receiver_receipts_are_scoped",
            "owner_ask_stays_for_relay_read",
            "reopen_preserves_acceptances",
            "pause_then_resume_once",
            "removed_carrier_cannot_handoff",
        ),
    ),
    (
        "m3-carried-outcome-reaches-next-opening",
        "hosts/home/tests/m3_carried_outcome_reaches_next_opening.rs",
        (
            "job_outcome_returns_once_by_named_h7_call",
            "carried_answers_return_once_each_to_entry_lead",
            "relay_answer_is_not_mirrored",
            "owed_returns_delivered_once_after_resume",
            "answer_reappears_until_complete_lead_turn_ends",
        ),
    ),
]

DISCLOSURE_CI = re.compile(rb"\b(?:TALK-N\d+|disclosure)\b", re.I)
DISCLOSURE_CS = re.compile(rb"\b(?:JOINT|OUTSIDE)\b")
BAD_CI = re.compile(
    rb"\b(?:red|skip(?:s|ped|ping)?|unrun|not\s+measured|lacks|real\s+run\s+owed|carrier\s+only)\b",
    re.I,
)
BAD_CS = re.compile(rb"\bCARRIER\b")


def fail(reason, owner):
    print(f"{LABEL} LACKS {reason} {owner}")
    sys.exit(2)


def executable(path):
    return path.is_file() and os.access(path, os.X_OK)


def clean_env(home):
    return {
        "PATH": "/usr/bin:/bin",
        "LC_ALL": "C.UTF-8",
        "LANG": "C.UTF-8",
        "HOME": home,
        "TMPDIR": home,
        "M1_PROGRAM": PROGRAM_RAW,
        "M1_CONFIG": "/dev/null",
        "GIT_CONFIG_NOSYSTEM": "1",
        "GIT_CONFIG_GLOBAL": "/dev/null",
        "GIT_ALLOW_PROTOCOL": "file",
    }


def check_streams(owner, out, err, *, check_bad=True):
    for stream in (out, err):
        if DISCLOSURE_CI.search(stream) or DISCLOSURE_CS.search(stream):
            fail("disclosure", owner)
        if check_bad and (BAD_CI.search(stream) or BAD_CS.search(stream)):
            fail("failed", owner)


def run(owner, command, *, cwd=None, timeout=100):
    failure = None
    out = b""
    err = b""
    rc = 0
    with tempfile.TemporaryDirectory(prefix="h04.", dir="/tmp") as home:
        try:
            proc = subprocess.Popen(
                command,
                cwd=cwd,
                env=clean_env(home),
                stdin=subprocess.DEVNULL,
                stdout=subprocess.PIPE,
                stderr=subprocess.PIPE,
                start_new_session=True,
            )
        except OSError:
            failure = "unrun"
        else:
            try:
                out, err = proc.communicate(timeout=timeout)
                rc = proc.returncode
            except subprocess.TimeoutExpired:
                failure = "unrun"
            finally:
                try:
                    os.killpg(proc.pid, signal.SIGKILL)
                except OSError:
                    pass
                proc.wait()
    if failure is not None:
        fail(failure, owner)
    if rc in (124, 125, 126, 127):
        fail("unrun", owner)
    if owner == ROW:
        check_streams(owner, out, err, check_bad=False)
        if rc != 0:
            fail("wrong join", owner)
        return out
    check_streams(owner, out, err, check_bad=True)
    if rc != 0:
        fail("failed", owner)
    return out.splitlines()


def check_probe():
    if not PROBE_PATH.is_file():
        fail("missing", PROBE)
    lines = run(PROBE, ["/bin/bash", str(PROBE_PATH)], timeout=100)
    if not lines or not lines[-1].startswith(b"asks and requests: green:"):
        fail("wrong end", PROBE)
    for prefix in (b"refused: green (", b"apart: green ("):
        if not any(line.startswith(prefix) for line in lines[:-1]):
            fail("lost evidence", PROBE)


def check_target(owner, source, cases):
    binary = PROGRAM.parent / "house-tests" / source.stem
    if not executable(binary):
        fail("unrun", owner)
    lines = run(owner, [str(binary), "--exact", *cases], cwd=source.parents[1], timeout=100)
    for case in cases:
        if lines.count(b"test " + case.encode("ascii") + b" ... ok") != 1:
            fail("lost case", owner)
    n = len(cases)
    runs = [line for line in lines if line.startswith(b"running ")]
    case_lines = [line for line in lines if line.startswith(b"test ") and b" ... " in line]
    summaries = [line for line in lines if line.startswith(b"test result:")]
    summary = (
        rb"test result: ok\. %d passed; 0 failed; 0 ignored; 0 measured; "
        rb"\d+ filtered out; finished in \d+(?:\.\d+)?s"
    ) % n
    if (
        len(runs) != 1
        or not re.fullmatch(rb"running %d tests?" % n, runs[0])
        or len(case_lines) != n
        or len(summaries) != 1
        or not re.fullmatch(summary, summaries[0])
    ):
        fail("incomplete", owner)


# Joined scenario (one local A/B vault pair, fresh HOME=TMPDIR, no network, no models):
# 1. Small fetch titled "design" routes only to its configured person and closes there;
#    neither designer has a new turn or wake.
# 2. Unauthorized writers are refused in each designer room; no turn or wake lands.
# 3. Owner questions by placement in both private designer rooms produce one winning take each.
# 4. Each designer writes an isolated draft (cross-room/note access refused).
# 5. Zero Astra dispatches (no job requests, no Astra turns/wakes, no JobEnd marks).
# 6. Entry lead records one merged list combining both drafts with no classifier.
JOIN_BASH = r"""
set -uo pipefail
. tools/m1/lib.sh || exit 126
. tools/m3/carrier.sh || exit 126
. tools/m2/seat.sh || exit 126
m1_config
T=$HOME/vault
mkdir -p "$T" || exit 126
trap m1_cleanup EXIT
{
    need_a && need_pack notes && need_pack talk && need_b || exit 1
    PA=$M1_PROGRAM
    DOOR_A=$T/a.keys/door
    PB=$TB/o
    DOOR_B=$TB/b.keys/door
    FA=$T
    SEAT_A=$T/a.seat
    SEAT_B=$TB/b.seat
    for name in entry design-a design-b astra; do
        mkdir "$T/$name" && move_company_in "$name" "$T/$name" && carrier_make "$name" || exit 1
    done
    M3_CARRIER_VERBS='["talk.read.room", "talk.turn.post", "memory.read_document_at"]'
    ln -s lead-entry.made "$T/lead-fetcher.made" || exit 1
    carrier_make fetcher || exit 1
} >/dev/null 2>&1 || exit 1
/usr/bin/python3 -I - "$T" "$OWNER" <<'DESIGN_CHECK' || exit 1
import json
import os
from pathlib import Path
import subprocess
import sys

root = Path(sys.argv[1])
owner = sys.argv[2]
program = os.environ["M1_PROGRAM"]


def made(name):
    out = {}
    for line in (root / f"{name}.made").read_text(encoding="utf-8").splitlines():
        if "=" in line:
            k, v = line.split("=", 1)
            out[k] = v
    return out


entry = made("lead-entry")
design_a = made("lead-design-a")
design_b = made("lead-design-b")
astra = made("lead-astra")
c_entry = made("carrier-entry")
c_a = made("carrier-design-a")
c_b = made("carrier-design-b")
c_astra = made("carrier-astra")
fetcher = made("carrier-fetcher")

for field in ("place", "room", "person"):
    assert len({r[field] for r in (entry, design_a, design_b, astra)}) == 4
assert len({fetcher["person"], entry["person"], design_a["person"], design_b["person"], astra["person"], owner}) == 6


def raw_call(seat, place_json, verb, args):
    door = root / ("a.seat" if seat else "a.keys/door")
    cmd = [program]
    if seat:
        cmd += ["--as", str(root / seat)]
    cmd += ["call", verb, "--place", place_json, json.dumps(args, ensure_ascii=False)]
    env = dict(os.environ, ONEIRON_DOOR=str(door))
    p = subprocess.run(cmd, cwd=root, env=env, stdin=subprocess.DEVNULL, capture_output=True, text=True, timeout=60)
    reply = json.loads(p.stdout)
    return p.returncode, reply


def call(seat, place_json, verb, args, *, expected_actor=None):
    rc, reply = raw_call(seat, place_json, verb, args)
    assert rc == 0 and reply.get("answer") == "done", (verb, rc, reply)
    if expected_actor is not None:
        assert reply["receipt"]["actor"]["id"] == expected_actor
    return reply


def call_refused(seat, place_json, verb, args):
    rc, reply = raw_call(seat, place_json, verb, args)
    assert rc == 1 and reply.get("answer") != "done", (verb, rc, reply)
    word = (reply.get("data") or {}).get("word", "")
    assert word in ("grant.missing_power", "memory.not_shown", "talk.not_a_member", "scope.not_a_member"), (verb, reply)
    return word


def axis_key(axis):
    if axis == "Whole":
        return "*"
    if isinstance(axis, dict) and "One" in axis:
        return axis["One"]
    raise ValueError(axis)


def place_key(place_json):
    p = json.loads(place_json)
    return ":".join([
        p["world"],
        axis_key(p["facet"]),
        axis_key(p["relationship"]),
        axis_key(p["project"]),
    ])


def room_turns(seat, rec):
    turns, after = [], None
    while True:
        out = call(
            seat,
            rec["place"],
            "talk.read.room",
            {"room": rec["room"], "after": after, "rows": 64},
        )["output"]
        turns.extend(out["turns"])
        after = out["next_after"]
        if not after:
            break
    return turns


def turn_text(turn):
    return "".join(m["text"] for m in turn["messages"])


def post_turn(seat, rec, text, addressed=None, *, answers=None, expected_actor=None):
    head = call(
        seat,
        rec["place"],
        "talk.read.room",
        {"room": rec["room"], "after": None, "rows": 1, "order": "NewestFirst", "limit": 0},
    )["output"].get("head")
    placing = {
        "room": rec["room"],
        "thread": None,
        "head": head,
        "answers": answers,
        "addressed": [{"Person": p} for p in (addressed or [])],
        "once_for": None,
        "continues": None,
        "regenerates": None,
        "started_session": None,
    }
    return call(
        seat,
        rec["place"],
        "talk.turn.post",
        {"placing": placing, "parts": [{"text": text, "quote": None}], "end": "Complete"},
        expected_actor=expected_actor,
    )["output"]


def note_create(seat, place_json, *, kind, title, text, tags, level=None, expected_actor=None):
    args = {
        "kind": kind,
        "title": title,
        "text": text,
        "tags": tags,
        "about": [],
        "overrides": {"extraction": None, "level": level, "retention": None, "archive_after_days": None},
        "source": "Observed",
        "written_from": [],
        "origin": None,
    }
    return call(seat, place_json, "notes.create", args, expected_actor=expected_actor)["output"]["note"]


def wake(carrier_seat, carrier_id, rec, action):
    reply = call(
        carrier_seat,
        rec["place"],
        f"talk.wake.{action}",
        {"room": rec["room"], "lead": rec["person"], "page": 64},
        expected_actor=carrier_id,
    )
    if action == "take":
        marks = [row["table"] for row in reply["receipt"]["changed"]].count("talk.wake.mark")
        assert marks == (1 if reply["output"]["taken"] else 0)
    return reply["output"]


def place_asks(carrier_seat, carrier_id, rec):
    return call(
        carrier_seat,
        rec["place"],
        "talk.read.place_asks",
        {"room": rec["room"]},
        expected_actor=carrier_id,
    )["output"]


# 1. Configure Owner-signed talk.carry (entry fetch -> fetcher person, never a designer)
#    and talk.wake.clock (design-a, design-b, astra), then resume each clock.
carry_value = {
    "Map": {
        place_key(entry["place"]): {
            "Map": {
                "room": {"Text": entry["room"]},
                "lead": {"Text": entry["person"]},
                "handlers": {
                    "Map": {
                        "ask": {"Map": {"via": {"Text": "relay"}, "accepts": {"List": [{"Text": "ask"}]}}},
                        "job": {"Map": {"via": {"Text": "ticket"}, "accepts": {"List": [{"Text": "job"}]}}},
                        "fetch": {
                            "Map": {
                                "via": {"Text": "person"},
                                "accepts": {"List": [{"Text": "fetch"}]},
                                "to": {"Text": fetcher["person"]},
                            }
                        },
                    }
                },
            }
        }
    }
}
carry_reply = call(
    None,
    entry["place"],
    "setting.set",
    {"key": "talk.carry", "place": "Vault", "value": carry_value},
    expected_actor=owner,
)
assert carry_reply["output"]["signed"] is True
carry_acts = [bytes(k["key"]).hex() for k in carry_reply["receipt"]["changed"] if k["table"] == "vault.act"]
assert len(carry_acts) == 1
carry_rev = carry_acts[0]

def arm_clock(name, rec, cseat, crec):
    world = json.loads(rec["place"])["world"]
    clock_value = {
        "Map": {
            world: {
                "Map": {"gap_s": {"Int": 1}, "per_hour": {"Int": 5}, "deadline_s": {"Int": 60}}
            }
        }
    }
    call(
        None,
        entry["place"],
        "setting.set",
        {"key": "talk.wake.clock", "place": "Vault", "value": clock_value},
        expected_actor=owner,
    )
    assert wake(cseat, crec["person"], rec, "read")["line"] == "paused"
    rev = note_create(
        None,
        rec["place"],
        kind="plan",
        title="resumed",
        text=f"resume {name}",
        tags=["wake-pause"],
        expected_actor=owner,
    )
    w = wake(cseat, crec["person"], rec, "read")
    assert w["clock"]["stop_revision"] == rev
    return rev


rev_a = arm_clock("design-a", design_a, "carrier-design-a", c_a)
assert wake("carrier-design-a", c_a["person"], design_a, "read")["line"] == "nothing due"
assert wake("carrier-design-b", c_b["person"], design_b, "read")["line"] == "nothing due"
assert wake("carrier-astra", c_astra["person"], astra, "read")["line"] == "nothing due"

before_a = room_turns(None, design_a)
before_b = room_turns(None, design_b)
before_astra = room_turns(None, astra)

# 2. Small fetch titled "design" reaches only its configured person and closes there.
#    Neither designer has a new turn or wake.
fetch_id = note_create(
    "lead-entry",
    entry["place"],
    kind="observation",
    title="design",
    text="design: fetch current header spacing tokens",
    tags=["request", "request-fetch"],
    expected_actor=entry["person"],
)
routed = place_asks("carrier-entry", c_entry["person"], entry)
assert len(routed["items"]) == 1 and routed["items"][0]["id"] == fetch_id and routed["items"][0]["kind"] == "fetch"
assert len(routed["decisions"]) == 1
dec = routed["decisions"][0]
assert dec["id"] == fetch_id and dec["revision"] == carry_rev
assert dec["decision"] == {
    "Route": {"room": entry["room"], "lead": entry["person"], "handler": {"Person": fetcher["person"]}}
}

# An answer from someone other than the configured person does not close the fetch.
post_turn(
    None,
    entry,
    f"answer to request {fetch_id} (fetch): owner is not the configured fetch handler",
    addressed=[entry["person"]],
    expected_actor=owner,
)
still_open = place_asks("carrier-entry", c_entry["person"], entry)
assert [i["id"] for i in still_open["items"]] == [fetch_id]

# Neither designer (nor Astra) has any new turn, ask, or wake.
for rec, before, cseat, crec in (
    (design_a, before_a, "carrier-design-a", c_a),
    (design_b, before_b, "carrier-design-b", c_b),
    (astra, before_astra, "carrier-astra", c_astra),
):
    assert room_turns(None, rec) == before
    assert place_asks(cseat, crec["person"], rec)["items"] == []
    w = wake(cseat, crec["person"], rec, "read")
    assert w["line"] == "nothing due" and w["takes"] == 0

# The configured fetch person answers and closes the fetch at entry.
fetch_answer = "header spacing token is 16px"
post_turn(
    "carrier-fetcher",
    entry,
    f"answer to request {fetch_id} (fetch): {fetch_answer}",
    addressed=[entry["person"]],
    expected_actor=fetcher["person"],
)
closed = place_asks("carrier-entry", c_entry["person"], entry)
assert closed["items"] == [] and closed.get("decisions", []) == []

# Entry lead sees the fetched answer at its next opening.
hook = subprocess.run(
    [program, "--as", str(root / "lead-entry"), "hook", "start", "--query", "header spacing token"],
    cwd=root,
    env=dict(
        os.environ,
        ONEIRON_DOOR=str(root / "a.seat"),
        ONEIRON_PLACE=entry["place"],
        ONEIRON_ROOM=entry["room"],
    ),
    stdin=subprocess.DEVNULL,
    capture_output=True,
    text=True,
    timeout=60,
)
assert hook.returncode == 0 and fetch_answer in hook.stdout

# Neither designer (nor Astra) woke or gained a turn after the fetch closed.
for rec, before, cseat, crec in (
    (design_a, before_a, "carrier-design-a", c_a),
    (design_b, before_b, "carrier-design-b", c_b),
    (astra, before_astra, "carrier-astra", c_astra),
):
    assert room_turns(None, rec) == before
    w = wake(cseat, crec["person"], rec, "read")
    assert w["line"] == "nothing due" and w["takes"] == 0

# 3. Refuse writers without access in each designer's room.
bad_placing_a = {
    "room": design_a["room"],
    "thread": None,
    "head": None,
    "answers": None,
    "addressed": [{"Person": design_a["person"]}],
    "once_for": None,
    "continues": None,
    "regenerates": None,
    "started_session": None,
}
bad_args_a = {"placing": bad_placing_a, "parts": [{"text": "unpermitted write", "quote": None}], "end": "Complete"}
for seat in ("lead-entry", "carrier-fetcher", "lead-design-b"):
    call_refused(seat, design_a["place"], "talk.turn.post", bad_args_a)

bad_placing_b = dict(bad_placing_a, room=design_b["room"], addressed=[{"Person": design_b["person"]}])
bad_args_b = {"placing": bad_placing_b, "parts": [{"text": "unpermitted write", "quote": None}], "end": "Complete"}
call_refused("lead-design-a", design_b["place"], "talk.turn.post", bad_args_b)

assert room_turns(None, design_a) == before_a
assert room_turns(None, design_b) == before_b
assert wake("carrier-design-a", c_a["person"], design_a, "read")["line"] == "nothing due"
assert wake("carrier-design-b", c_b["person"], design_b, "read")["line"] == "nothing due"

# 4. Permitted Owner questions by placement (no keyword classifier) + winning take in each private room.
question = "How should the morning brief lay out its three sections?"
q_a = post_turn(None, design_a, question, addressed=[design_a["person"]], expected_actor=owner)
q_b = post_turn(None, design_b, question, addressed=[design_b["person"]], expected_actor=owner)
assert q_a["turn"] != q_b["turn"]

due_a = wake("carrier-design-a", c_a["person"], design_a, "read")
assert due_a["line"].startswith("due now:") and due_a["takes"] == 0
assert due_a["clock"]["due_token"] and due_a["clock"]["stop_revision"] == rev_a
won_a = wake("carrier-design-a", c_a["person"], design_a, "take")
assert won_a["taken"] is True and won_a["takes"] == 1 and won_a["line"].startswith("taken: ")
assert won_a["clock"] == due_a["clock"]
again_a = wake("carrier-design-a", c_a["person"], design_a, "take")
assert again_a["taken"] is False and again_a["takes"] == 1 and again_a["line"] == "nothing due"
assert again_a["clock"]["due_token"] is None

rev_b = arm_clock("design-b", design_b, "carrier-design-b", c_b)
due_b = wake("carrier-design-b", c_b["person"], design_b, "read")
assert due_b["line"].startswith("due now:") and due_b["takes"] == 0
assert due_b["clock"]["due_token"] and due_b["clock"]["stop_revision"] == rev_b
won_b = wake("carrier-design-b", c_b["person"], design_b, "take")
assert won_b["taken"] is True and won_b["takes"] == 1 and won_b["line"].startswith("taken: ")
assert won_b["clock"] == due_b["clock"]
again_b = wake("carrier-design-b", c_b["person"], design_b, "take")
assert again_b["taken"] is False and again_b["takes"] == 1 and again_b["line"] == "nothing due"
assert again_b["clock"]["due_token"] is None

# 5. Two isolated drafts in the two private rooms.
draft_alpha = "DRAFT-ALPHA-THREE-COLUMNS: lead summary left, metrics middle, risks right."
draft_beta = "DRAFT-BETA-STACKED-CARDS: headline card top, two comparison cards below."
post_turn(
    "lead-design-a",
    design_a,
    draft_alpha,
    addressed=[owner],
    answers=q_a["messages"][0],
    expected_actor=design_a["person"],
)
post_turn(
    "lead-design-b",
    design_b,
    draft_beta,
    addressed=[owner],
    answers=q_b["messages"][0],
    expected_actor=design_b["person"],
)
note_a = note_create(
    "lead-design-a",
    design_a["place"],
    kind="plan",
    title="private draft alpha",
    text=draft_alpha,
    tags=["draft"],
    level="writer_only",
    expected_actor=design_a["person"],
)
note_b = note_create(
    "lead-design-b",
    design_b["place"],
    kind="plan",
    title="private draft beta",
    text=draft_beta,
    tags=["draft"],
    level="writer_only",
    expected_actor=design_b["person"],
)

# Mutual isolation between the two designers (rooms and notes).
call_refused("lead-design-a", design_b["place"], "talk.read.room", {"room": design_b["room"], "after": None, "rows": 64})
call_refused("lead-design-b", design_a["place"], "talk.read.room", {"room": design_a["room"], "after": None, "rows": 64})
call_refused("lead-entry", design_a["place"], "talk.read.room", {"room": design_a["room"], "after": None, "rows": 64})
call_refused("lead-entry", design_b["place"], "talk.read.room", {"room": design_b["room"], "after": None, "rows": 64})
for reader, foreign_place, foreign_note in (
    ("lead-design-a", design_b["place"], note_b),
    ("lead-design-b", design_a["place"], note_a),
):
    call_refused(
        reader,
        foreign_place,
        "memory.read_document_at",
        {"document": {"entity": foreign_note, "fork": None}, "at": None, "offset": 0, "count": 4096},
    )

turns_a = room_turns("lead-design-a", design_a)
turns_b = room_turns("lead-design-b", design_b)
text_a = "\n".join(turn_text(t) for t in turns_a)
text_b = "\n".join(turn_text(t) for t in turns_b)
assert draft_alpha in text_a and draft_beta not in text_a
assert draft_beta in text_b and draft_alpha not in text_b

# 6. Owner gathers both private takes; entry lead produces ONE merged list; zero Astra dispatch.
audit_a = "\n".join(turn_text(t) for t in room_turns(None, design_a))
audit_b = "\n".join(turn_text(t) for t in room_turns(None, design_b))
assert draft_alpha in audit_a and draft_beta in audit_b
merge_in = post_turn(
    None,
    entry,
    f"Two private takes for merge:\n1. {draft_alpha}\n2. {draft_beta}",
    addressed=[entry["person"]],
    expected_actor=owner,
)
merged_text = f"Merged list:\n- Option A: {draft_alpha}\n- Option B: {draft_beta}"
merged_note = note_create(
    "lead-entry",
    entry["place"],
    kind="plan",
    title="merged design list",
    text=merged_text,
    tags=["merged-list"],
    expected_actor=entry["person"],
)
post_turn(
    "lead-entry",
    entry,
    merged_text,
    addressed=[owner],
    answers=merge_in["messages"][0],
    expected_actor=entry["person"],
)

merged_notes = call(
    "lead-entry",
    entry["place"],
    "notes.list",
    {"kind": None, "tag": "merged-list", "about": None, "count": None},
    expected_actor=entry["person"],
)["output"]
assert [n["note"] for n in merged_notes] == [merged_note]
merged_doc = call(
    "lead-entry",
    entry["place"],
    "memory.read_document_at",
    {"document": {"entity": merged_note, "fork": None}, "at": None, "offset": 0, "count": 4096},
    expected_actor=entry["person"],
)["output"]["text"]
assert draft_alpha in merged_doc and draft_beta in merged_doc

# Zero Astra dispatch across the entire run.
assert room_turns(None, astra) == before_astra
w_astra = wake("carrier-astra", c_astra["person"], astra, "read")
assert w_astra["line"] == "nothing due" and w_astra["takes"] == 0
for rec, cseat, crec in (
    (entry, "carrier-entry", c_entry),
    (design_a, "carrier-design-a", c_a),
    (design_b, "carrier-design-b", c_b),
    (astra, "carrier-astra", c_astra),
):
    jobs = call(
        None,
        rec["place"],
        "notes.list",
        {"kind": None, "tag": "request-job", "about": None, "count": None},
        expected_actor=owner,
    )["output"]
    assert jobs == []
    assert all(t["row"]["mark"] != "JobEnd" for t in room_turns(None, rec))
    assert place_asks(cseat, crec["person"], rec)["items"] == []

print("design checked")
DESIGN_CHECK
"""


def check_join():
    for path in (
        "tools/m1/lib.sh",
        "tools/m2/attach.sh",
        "tools/m2/seat.sh",
        "tools/m3/move_company_in.sh",
        "tools/m3/carrier.sh",
    ):
        if not Path(path).is_file():
            fail("unrun", ROW)
    out = run(ROW, ["/bin/bash", "-c", JOIN_BASH], timeout=100)
    if out != b"design checked\n":
        fail("wrong join", ROW)


def main():
    stage = PROBE
    try:
        check_probe()
        missing = []
        for owner, source_path, cases in TARGETS:
            stage = owner
            source = Path(source_path)
            if not source.exists() and not source.is_symlink():
                missing.append(owner)
                continue
            if not source.is_file():
                fail("unrun", owner)
            check_target(owner, source, cases)
        if missing:
            print(LABEL, "LACKS", *missing)
            sys.exit(1)
        stage = ROW
        check_join()
    except OSError:
        fail("unrun", stage)
    print(LABEL, "green")


main()
PY
