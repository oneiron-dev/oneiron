#!/usr/bin/env bash
# [M1_PROGRAM=<oneiron>] bash tools/m3/check_house_room.sh
# Row-local offline check for house-room-at-the-root in one disposable local vault.
set -euo pipefail
umask 077

red() { echo "house room red: $1" >&2; exit 1; }

unset CDPATH ONEIRON_DOOR ONEIRON_AS ONEIRON_PLACE ONEIRON_ROOM ONEIRON_SESSION ONEIRON_TABLE ONEIRON_MODEL ONEIRON_HARNESS

HERE=$(cd "$(dirname "$0")" && pwd)
ROOT=$(cd "$HERE/../.." && pwd)
export CARGO_NET_OFFLINE=true CARGO_TERM_COLOR=never

PA=${M1_PROGRAM:-}
if [[ -z "$PA" ]]; then
  ( cd "$ROOT" && cargo build --offline --locked -q -j 2 -p host-home ) || red "could not build oneiron"
  PA="${CARGO_TARGET_DIR:-$ROOT/target}/debug/oneiron"
elif [[ "$PA" != /* ]]; then
  PA="$PWD/$PA"
fi
[[ -x "$PA" ]] || red "program is not executable: $PA"

T=$(mktemp -d "${TMPDIR:-/tmp}/m3-house-room.XXXXXX") || red "could not create scratch dir"
DAEMON_PID=""
cleanup() {
  if [[ -n "$DAEMON_PID" ]]; then
    kill "$DAEMON_PID" 2>/dev/null || true
    wait "$DAEMON_PID" 2>/dev/null || true
  fi
  rm -rf "$T"
}
trap cleanup EXIT

DATA="$T/data"
KEYS="$T/keys"
OWNER_DOOR="$KEYS/door"
SEAT_DOOR="$T/seats.door"

"$PA" make "$DATA" "$KEYS" --first-person owner > "$T/make.out" 2> "$T/make.err" \
  || red "oneiron make failed: $(cat "$T/make.err" "$T/make.out" | head -n 3)"

"$PA" run "$DATA" "$KEYS" --seats "$SEAT_DOOR" --code-fence none > "$T/run.log" 2>&1 &
DAEMON_PID=$!

for _ in $(seq 1 120); do
  if [[ -S "$OWNER_DOOR" && -S "$SEAT_DOOR" ]]; then
    if ONEIRON_DOOR="$OWNER_DOOR" "$PA" status > "$T/status.json" 2>/dev/null; then
      break
    fi
  fi
  kill -0 "$DAEMON_PID" 2>/dev/null || red "vault daemon exited early: $(tail -n 20 "$T/run.log")"
  sleep 0.25
done
[[ -s "$T/status.json" ]] || red "vault door did not become ready: $(tail -n 20 "$T/run.log")"

for pack in talk notes; do
  ONEIRON_DOOR="$OWNER_DOOR" "$PA" install "$pack" > "$T/install.$pack.out" 2> "$T/install.$pack.err" \
    || red "install $pack failed: $(cat "$T/install.$pack.err" "$T/install.$pack.out" | head -n 3)"
done

HR_ROOT="$ROOT" HR_T="$T" HR_PA="$PA" HR_OWNER_DOOR="$OWNER_DOOR" HR_SEAT_DOOR="$SEAT_DOOR" \
python3 -I - <<'PY'
import json
import os
import secrets
import subprocess
import sys
import time

ROOT = os.environ["HR_ROOT"]
T = os.environ["HR_T"]
PA = os.environ["HR_PA"]
OWNER_DOOR = os.environ["HR_OWNER_DOOR"]
SEAT_DOOR = os.environ["HR_SEAT_DOOR"]

sys.path.insert(0, os.path.join(ROOT, "kits", "resident"))
import house_room  # noqa: E402


def fail(msg: str) -> None:
    print(f"house room red: {msg}", file=sys.stderr)
    raise SystemExit(1)


def expect(cond: bool, msg: str) -> None:
    if not cond:
        fail(msg)


def clean_env(door: str) -> dict[str, str]:
    env = {k: v for k, v in os.environ.items() if not k.startswith("ONEIRON_")}
    env["ONEIRON_DOOR"] = door
    return env


def run_cmd(args: list[str], door: str) -> subprocess.CompletedProcess:
    return subprocess.run(
        args,
        env=clean_env(door),
        capture_output=True,
        text=True,
        timeout=60,
        check=False,
    )


def new_world_place() -> dict:
    res = run_cmd([PA, "id"], OWNER_DOOR)
    expect(res.returncode == 0, f"oneiron id failed: {res.stderr.strip()}")
    return json.loads(res.stdout.splitlines()[0])


status = json.loads(open(os.path.join(T, "status.json"), encoding="utf-8").read())
owner = house_room.owner_id_from_door(PA, OWNER_DOOR)
machine = status.get("machine")
expect(isinstance(machine, str) and bool(machine), f"status missing machine: {status}")

owner_call = house_room.make_door_call(PA, OWNER_DOOR, owner)


def confirm_ask(ask_id: str, context: str = "") -> None:
    asks = owner_call(owner, "checkin.open_asks", None, None)
    matches = [a["effect"] for a in asks if isinstance(a, dict) and a.get("ask") == ask_id]
    expect(len(matches) == 1, f"{context}: expected one open ask {ask_id}, got {asks!r}")
    owner_call(
        owner,
        "checkin.answer",
        None,
        {
            "ask": ask_id,
            "reply": "ApproveOnce",
            "proof": "ConfirmByHand",
            "effect": matches[0],
        },
    )


def call_with_confirm(adapter, who: str, verb: str, place, args, *, once: str):
    """Run `adapter` as `who` with stable `once`; if Check-in holds it, Owner confirms and `who` retries."""
    saw_hold = False
    try:
        out = adapter(who, verb, place, args, once=once)
        return out, saw_hold
    except house_room.DoorHeldError as held:
        saw_hold = True
        expect(bool(held.ask_id), f"{verb} held without checkin.ask receipt: {held.envelope}")
        confirm_ask(held.ask_id, context=f"{verb} as {who[:12]} env={held.envelope}")
        for _ in range(30):
            try:
                out = adapter(who, verb, place, args, once=once)
                return out, saw_hold
            except house_room.DoorHeldError:
                time.sleep(0.2)
        fail(f"{verb} stayed held after Owner confirm")


def expect_refused(adapter, who: str, verb: str, place, args, expected_word: str, *, once: str | None = None) -> None:
    try:
        if once is not None:
            out, _ = call_with_confirm(adapter, who, verb, place, args, once=once)
        else:
            out = adapter(who, verb, place, args)
        fail(f"expected {verb} as {who[:12]} to be refused {expected_word}, got done: {out!r}")
    except house_room.DoorRefusedError as err:
        expect(
            err.word == expected_word,
            f"expected {verb} refusal {expected_word}, got {err.word}: {err.why}",
        )


def enrol_key_for(person: str, key_dir: str, call_name: str) -> None:
    res = run_cmd([PA, "key", "new", key_dir, "--person", person], OWNER_DOOR)
    expect(res.returncode == 0, f"key new failed: {res.stderr.strip()}")
    os.chmod(key_dir, 0o700)
    key_info = json.loads(res.stdout)
    args_raw = key_info["args_raw"]
    res = run_cmd(
        [PA, "call", "people.enrol_key", "--call", call_name, "--args-raw", args_raw],
        OWNER_DOOR,
    )
    expect(res.returncode == 0, f"enrol_key failed: {res.stderr.strip()} {res.stdout.strip()}")
    env = json.loads(res.stdout)
    if env.get("answer") == "held":
        ask_id = house_room._extract_held_ask_id(env)
        expect(bool(ask_id), f"enrol_key held with no ask id: {env}")
        confirm_ask(ask_id)
        for _ in range(30):
            res = run_cmd(
                [PA, "call", "people.enrol_key", "--call", call_name, "--args-raw", args_raw],
                OWNER_DOOR,
            )
            expect(res.returncode == 0, f"enrol_key retry failed: {res.stderr.strip()}")
            env = json.loads(res.stdout)
            if env.get("answer") == "done":
                return
            time.sleep(0.2)
        fail("people.enrol_key stayed held after confirm")
    expect(env.get("answer") == "done", f"enrol_key unexpected answer: {env}")


def make_agent(label: str, *, company_place: dict | None = None) -> tuple[str, str]:
    inv = owner_call(
        owner,
        "people.invite",
        None,
        {
            "kind": "Agent",
            "label": label,
            "lasts": 86400000,
            "by_link": False,
            "asks_account": False,
        },
    )
    owner_call(owner, "people.accept", None, {"invitation": inv["invitation"]})
    person = inv["person"]
    owner_call(
        owner,
        "machine.name_agent",
        None,
        {"agent": person, "machine": machine, "moved_from": None},
    )
    key_dir = os.path.join(T, f"key-{label}")
    enrol_key_for(person, key_dir, f"enrol-{label}-{person[:12]}")
    if company_place is not None:
        owner_call(
            owner,
            "grant.give_role",
            None,
            {
                "holder": {"kind": "Person", "id": person},
                "role": "member",
                "reach": {"At": company_place},
            },
        )
    return person, key_dir


def new_id() -> str:
    return "01" + secrets.token_hex(32)


# 1. Discover actual default Place JSON (`root`) and create the existing house room there.
existing_house_room = owner_call(owner, "scope.make_room", None, None)
default_rooms = owner_call(owner, "scope.read_rooms", None, None)
expect(len(default_rooms) == 1 and default_rooms[0]["room"] == existing_house_room, f"unexpected default rooms: {default_rooms}")
root = default_rooms[0]["place"]

# 2. Verify missing-root-room creation never picks an existing child room (on an isolated world).
alt_root = new_world_place()
alt_child_place = {
    "world": alt_root["world"],
    "facet": "Whole",
    "relationship": {"One": new_id()},
    "project": "Whole",
}
alt_child_room = owner_call(owner, "scope.make_room", alt_child_place, None)
alt_before = owner_call(owner, "scope.read_rooms", alt_root, None)
expect(
    len(alt_before) == 1 and alt_before[0]["room"] == alt_child_room,
    f"expected child room first in alt_root: {alt_before}",
)
alt_created_room = house_room.join(owner_call, owner, alt_root, [])
expect(alt_created_room != alt_child_room, "house_room.join picked the child room instead of making a root room")
alt_after = owner_call(owner, "scope.read_rooms", alt_root, None)
expect(
    any(r["room"] == alt_created_room and r["place"] == alt_root for r in alt_after),
    f"created room not at exact alt_root: {alt_after}",
)

# 3. Create another room at a real narrower place inside the default world (a named relationship).
other_place = {
    "world": root["world"],
    "facet": "Whole",
    "relationship": {"One": new_id()},
    "project": "Whole",
}
other_room = owner_call(owner, "scope.make_room", other_place, None)

# Separate company place for lead_a to prove its company role stays intact.
company_a_place = new_world_place()

orch, orch_key = make_agent("orchestrator")
lead_a, lead_a_key = make_agent("lead-a", company_place=company_a_place)
other_lead, other_lead_key = make_agent("other-lead")

verbs_early = owner_call(owner, "pack.list_verbs", None, None)
by_verb_early = {v["name"]: v["power"] for v in verbs_early}
owner_call(
    owner,
    "grant.give",
    None,
    {
        "holder": {"kind": "Person", "id": other_lead},
        "role": None,
        "powers": [by_verb_early["talk.read.room"], by_verb_early["talk.turn.post"]],
        "reach": {"At": other_place},
        "kind": "Ordinary",
        "line_maxima": {},
        "widens": None,
    },
)

owner_call(
    owner,
    "scope.add_to_room",
    other_place,
    {"room": other_room, "who": other_lead, "history": "Full", "role": None},
)

SECRET_WORDS = "other-company-confidential-alpha-918273"
other_posted = owner_call(
    owner,
    "talk.turn.post",
    other_place,
    {
        "placing": {
            "room": other_room,
            "thread": None,
            "head": None,
            "answers": None,
            "addressed": [],
            "once_for": None,
            "continues": None,
            "regenerates": None,
            "started_session": None,
        },
        "parts": [{"text": SECRET_WORDS, "quote": None}],
        "end": "Complete",
    },
)
other_turn = other_posted["turn"]

call = house_room.make_door_call(
    PA,
    OWNER_DOOR,
    owner,
    seat_door=SEAT_DOOR,
    keys={orch: orch_key, lead_a: lead_a_key, other_lead: other_lead_key},
)

# Adapter must never borrow Owner identity for an unknown writer.
try:
    call(new_id(), "talk.read.room", root, {"room": existing_house_room, "after": None, "rows": None})
    fail("adapter borrowed Owner identity for an unknown writer")
except ValueError:
    pass

# 4. Seat Orchestrator and lead_a in the existing house room beside other_room.
joined_room = house_room.join(call, owner, root, [orch, lead_a])
expect(
    joined_room == existing_house_room,
    f"expected existing house room {existing_house_room}, got {joined_room}",
)

# Check roster includes the Owner and every admitted agent (orch, lead_a, other_lead).
roster = call(
    owner,
    "scope.read_roster",
    root,
    {"of": joined_room, "within": {"from": None, "until": None}, "labels": False},
)
members_in = {m["who"] for m in roster["members"] if m.get("in_now")}
expect(
    members_in == {owner, orch, lead_a, other_lead},
    f"expected roster {{owner, orch, lead_a, other_lead}}, got {members_in}",
)

# Check Grants: role-free, exact live Talk read+post powers from pack.list_verbs, reach At(root).
verbs = call(owner, "pack.list_verbs", None, None)
by_verb = {v["name"]: v["power"] for v in verbs}
expected_powers = {by_verb["talk.read.room"], by_verb["talk.turn.post"]}

shown = call(owner, "grant.show", None, None)
standing_grants = [g for g, st in shown["grants"] if st == "Standing"]

for agent in (orch, lead_a):
    root_grants = [
        g
        for g in standing_grants
        if g["holder"] == {"kind": "Person", "id": agent}
        and (g["reach"] == "Vault" or (isinstance(g["reach"], dict) and g["reach"].get("At") == root))
    ]
    expect(len(root_grants) == 1, f"expected 1 standing root grant for {agent}, got {root_grants}")
    g = root_grants[0]
    expect(g["role"] is None, f"expected role=None at root for {agent}, got {g['role']!r}")
    expect(g["reach"] == {"At": root}, f"expected reach At(root), got {g['reach']!r}")
    expect(
        set(g["powers"]) == expected_powers,
        f"expected powers {expected_powers}, got {set(g['powers'])}",
    )

# Separate company role of lead_a remains intact.
lead_company_grants = [
    g
    for g in standing_grants
    if g["holder"] == {"kind": "Person", "id": lead_a}
    and g["role"] == "member"
    and g["reach"] == {"At": company_a_place}
]
expect(len(lead_company_grants) == 1, f"lead_a lost its separate company role: {lead_company_grants}")

# 5. Repeat join via Python callable AND CLI must not duplicate standing rights.
before_count = len(standing_grants)
joined_again = house_room.join(call, owner, root, [orch, lead_a])
expect(joined_again == joined_room, "repeat join changed room id")
shown_repeat = call(owner, "grant.show", None, None)
after_repeat = [g for g, st in shown_repeat["grants"] if st == "Standing"]
expect(
    len(after_repeat) == before_count,
    f"repeat join duplicated standing rights: {before_count} -> {len(after_repeat)}",
)

cli_env = {
    "PATH": os.environ.get("PATH", "/usr/bin:/bin"),
    "ONEIRON_PROGRAM": PA,
    "ONEIRON_DOOR": OWNER_DOOR,
}
cli_res = subprocess.run(
    [
        sys.executable,
        "-I",
        os.path.join(ROOT, "kits", "resident", "house_room.py"),
        json.dumps(root, separators=(",", ":")),
        orch,
        lead_a,
    ],
    env=cli_env,
    capture_output=True,
    text=True,
    timeout=60,
    check=False,
)
expect(
    cli_res.returncode == 0 and cli_res.stdout.strip() == joined_room,
    f"CLI house_room.py failed: rc={cli_res.returncode} out={cli_res.stdout!r} err={cli_res.stderr!r}",
)
shown_cli = call(owner, "grant.show", None, None)
after_cli = [g for g, st in shown_cli["grants"] if st == "Standing"]
expect(
    len(after_cli) == before_count,
    f"CLI repeat duplicated standing rights: {before_count} -> {len(after_cli)}",
)

# 6. Named agent (lead_a) posts an ordinary unaddressed turn with its own key and reads its words back.
LEAD_WORDS = "lead-a speaking as itself in the house room"
lead_post_args = {
    "placing": {
        "room": joined_room,
        "thread": None,
        "head": None,
        "answers": None,
        "addressed": [],
        "once_for": None,
        "continues": None,
        "regenerates": None,
        "started_session": None,
    },
    "parts": [{"text": LEAD_WORDS, "quote": None}],
    "end": "Complete",
}
lead_posted, saw_hold = call_with_confirm(
    call,
    lead_a,
    "talk.turn.post",
    root,
    lead_post_args,
    once="house-room-lead-post-1",
)
expect(saw_hold, "expected existing Check-in hold semantics for agent write")
lead_turn = lead_posted["turn"]

lead_page = call(
    lead_a,
    "talk.read.room",
    root,
    {"room": joined_room, "after": None, "rows": None},
)
lead_texts = [
    m["text"]
    for t in lead_page["turns"]
    for m in t.get("messages", [])
]
expect(LEAD_WORDS in lead_texts, f"lead_a did not read its own words back: {lead_page}")
expect(
    any(t["turn"] == lead_turn and t["row"]["author"] == lead_a for t in lead_page["turns"]),
    f"posted turn author mismatch: {lead_page}",
)

lead_by_id = call(
    lead_a,
    "talk.read.turn",
    root,
    {"room": joined_room, "turn": lead_turn},
)
expect(
    lead_by_id.get("turn") is not None and lead_by_id["turn"]["turn"] == lead_turn,
    f"lead_a could not read its own turn by id: {lead_by_id}",
)

orch_page = call(
    orch,
    "talk.read.room",
    root,
    {"room": joined_room, "after": None, "rows": None},
)
orch_texts = [m["text"] for t in orch_page["turns"] for m in t.get("messages", [])]
expect(LEAD_WORDS in orch_texts, f"orchestrator did not read lead_a's words: {orch_page}")

# 7. Effective access and room isolation checks (not just Grant names).
missing_room = new_id()
for agent_label, agent in (("orch", orch), ("lead_a", lead_a)):
    for place_label, place in (("other_place", other_place), ("root", root)):
        other_page = call(
            agent,
            "talk.read.room",
            place,
            {"room": other_room, "after": None, "rows": None},
        )
        expect(
            other_page["turns"] == [] and other_page.get("head") is None,
            f"{agent_label} saw turns/head of other_room at {place_label}: {other_page}",
        )
        expect(
            SECRET_WORDS not in json.dumps(other_page),
            f"{agent_label} leaked other_room words at {place_label}",
        )
        expect_refused(
            call,
            agent,
            "talk.read.turn",
            place,
            {"room": other_room, "turn": other_turn},
            "talk.not_in_room",
        )
        expect_refused(
            call,
            agent,
            "talk.read.thread",
            place,
            {"room": other_room, "thread": other_turn, "after": None, "rows": None},
            "talk.not_in_room",
        )
        expect_refused(
            call,
            agent,
            "talk.turn.post",
            place,
            {
                "placing": {
                    "room": other_room,
                    "thread": None,
                    "head": None,
                    "answers": None,
                    "addressed": [],
                    "once_for": None,
                    "continues": None,
                    "regenerates": None,
                    "started_session": None,
                },
                "parts": [{"text": f"intrusion by {agent_label}", "quote": None}],
                "end": "Complete",
            },
            "talk.not_in_room",
            once=f"intrusion-{agent_label}-{place_label}",
        )
        expect_refused(
            call,
            agent,
            "notes.list",
            place,
            {"kind": None, "tag": None, "about": None, "count": None},
            "grant.missing_power",
        )
        expect_refused(
            call,
            agent,
            "scope.read_rooms",
            place,
            None,
            "grant.missing_power",
        )
        expect_refused(
            call,
            agent,
            "scope.read_roster",
            place,
            {"of": joined_room, "within": {"from": None, "until": None}, "labels": False},
            "grant.missing_power",
        )
        expect_refused(
            call,
            agent,
            "grant.show",
            place,
            None,
            "grant.missing_power",
        )

    # Posting to house_room at other_place or to a missing room at root is also refused.
    expect_refused(
        call,
        agent,
        "talk.turn.post",
        other_place,
        {**lead_post_args, "parts": [{"text": "wrong place", "quote": None}]},
        "talk.not_in_room",
        once=f"wrong-place-{agent_label}",
    )
    expect_refused(
        call,
        agent,
        "talk.turn.post",
        root,
        {
            "placing": {**lead_post_args["placing"], "room": missing_room},
            "parts": [{"text": "missing room", "quote": None}],
            "end": "Complete",
        },
        "talk.not_in_room",
        once=f"missing-room-{agent_label}",
    )
    # No agent self-join into other_room.
    expect_refused(
        call,
        agent,
        "scope.add_to_room",
        other_place,
        {"room": other_room, "who": agent, "history": "Full", "role": None},
        "grant.missing_power",
    )

# Confirm other_room still contains ONLY Owner's original turn, and other_lead
# retains full read + write access to other_room!
other_check = call(
    other_lead,
    "talk.read.room",
    other_place,
    {"room": other_room, "after": None, "rows": None},
)
other_texts = [m["text"] for t in other_check["turns"] for m in t.get("messages", [])]
expect(
    other_texts == [SECRET_WORDS],
    f"other_lead did not read intact other_room: {other_check}",
)
other_reply, _ = call_with_confirm(
    call,
    other_lead,
    "talk.turn.post",
    other_place,
    {
        "placing": {
            "room": other_room,
            "thread": None,
            "head": other_turn,
            "answers": None,
            "addressed": [],
            "once_for": None,
            "continues": None,
            "regenerates": None,
            "started_session": None,
        },
        "parts": [{"text": "other-lead own reply", "quote": None}],
        "end": "Complete",
    },
    once="other-lead-reply-1",
)
expect(bool(other_reply.get("turn")), f"other_lead could not post in other_room: {other_reply}")

# Confirm lead_a's separate company role still works at company_a_place.
company_notes = call(
    lead_a,
    "notes.list",
    company_a_place,
    {"kind": None, "tag": None, "about": None, "count": None},
)
expect(isinstance(company_notes, list), f"lead_a could not use separate company role: {company_notes!r}")

print("house room green")
PY
