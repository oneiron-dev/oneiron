#!/usr/bin/env bash
# Check models by role for house need 13, using only the supplied program.
set -euo pipefail
export PATH=/usr/bin:/bin LC_ALL=C.UTF-8 LANG=C.UTF-8
unset CDPATH BASH_ENV ENV LC_CTYPE LC_MESSAGES LC_NUMERIC LC_TIME LC_COLLATE LC_MONETARY
umask 077

lacks() {
    printf 'house 13 models LACKS %s %s\n' "$1" "$2"
    exit 2
}

program=${M1_PROGRAM-}
[[ $# == 0 && $program == /* && $program != *$'\n'* && -f $program && -x $program ]] || lacks unrun M1_PROGRAM

row=m3-house-13-swap-one-lead
root=$(CDPATH= cd -- "$(dirname -- "$0")/../../.." && pwd) || lacks unrun "$row"

work=$(/usr/bin/mktemp -d /tmp/house13.XXXXXXXX) || lacks unrun "$row"
cleanup() {
    find "$work" -type d -exec chmod u+rwx -- {} + 2>/dev/null || true
    rm -rf -- "$work" 2>/dev/null || true
}
trap cleanup EXIT

cat > "$work/check.py" <<'PY'
import os
import re
import shutil
import signal
import subprocess
import sys
import tempfile
from pathlib import Path

LABEL = "house 13 models"
ROW_ID = "m3-house-13-swap-one-lead"
PROBE_ID = "m3-resident-carries-over"
PROBE_REL = "tools/m3/resident_carries_over.sh"
PROBE_PREFIX = "resident carries over: green:"
PROBE_EVIDENCE = ("4 harness: green (", "5 other: green (")

TARGETS = (
    (
        "m3-clock-place-limits-and-stop",
        "packs/pack-talk/tests/clock_controls.rs",
        "clock_controls",
        ("clock_controls",),
    ),
    (
        "m3-clock-one-claude-turn-by-kit",
        "hosts/node/tests/clock_kit_turn.rs",
        "clock_kit_turn",
        ("clock_kit_turn",),
    ),
    (
        "m3-clock-stops-and-reaps-the-whole-turn",
        "hosts/node/tests/clock_turn_guard.rs",
        "clock_turn_guard",
        ("clock_turn_guard",),
    ),
    (
        "m3-clock-one-attempt-and-refusals",
        "hosts/node/tests/clock_attempts.rs",
        "clock_attempts",
        ("clock_attempts",),
    ),
    (
        "m3-house-clock-wakes-and-obeys-pause",
        "hosts/node/tests/house_clock_one.rs",
        "house_clock_one",
        ("house_clock_one",),
    ),
    (
        "m3-wake-names-its-model-entry",
        "packs/pack-talk/tests/wake_entry_compat.rs",
        "wake_entry_compat",
        ("wake_entry_compat",),
    ),
    (
        "seat-difficulty-picks-an-offer",
        "packs/pack-model-routing/tests/seat_difficulty_picks_an_offer.rs",
        "seat_difficulty_picks_an_offer",
        ("settings_drive_order", "explicit_and_auto", "planned_and_reported"),
    ),
    (
        "seat-one-account-lease-before-the-harness",
        "hosts/home/tests/seat_one_account_lease_before_the_harness.rs",
        "seat_one_account_lease_before_the_harness",
        (
            "slot_blocks_second_place_on_same_account",
            "other_account_runs_while_first_holds_slot",
            "measured_occupancy_charges_rounded_up_seconds_and_returns_rest",
            "end_replay_does_not_charge_again",
            "short_time_cap_refuses_and_keeps_wake_due",
            "default_entry_uses_its_account",
        ),
    ),
)

HOLD = ()

DISCLOSURE_RE = re.compile(r"TALK-N10", re.IGNORECASE)
BAD_DIAG_RE = re.compile(
    r"\b(?:red|skip(?:s|ped|ping)?|unrun|not\s+measured|lacks|real\s+run\s+owed|carrier\s+only)\b",
    re.IGNORECASE,
)
SUMMARY_RE = re.compile(
    r"^test result: ok\. (\d+) passed; (\d+) failed; (\d+) ignored; (\d+) measured; (\d+) filtered out; finished in [0-9]+(?:\.[0-9]+)?s$"
)
FAILED_SUMMARY_RE = re.compile(r"^test result: FAILED\.", re.MULTILINE)

JOIN_SCRIPT = r"""#!/usr/bin/env bash
set -uo pipefail
umask 077
T="$HOME/vault"
mkdir -p "$T/OLD" "$T/NEW" "$T/isolation"
printf '# Charter\nKeep every ruling dated and verified.\n' > "$T/OLD/CHARTER.md"
printf '# Handover\nNEXT: verify model swap.\n' > "$T/OLD/HANDOVER.md"

[ -f tools/m3/carrier.sh ] && [ -f tools/m3/move_resident_in.sh ] && [ -f tools/m3/company_wake.sh ] || exit 9

. tools/m1/lib.sh || exit 10
if [ -f tools/m2/seat.sh ]; then
    . tools/m2/seat.sh || exit 10
fi
m1_config
trap 'stop_b; stop_a' EXIT

{ need_a && need_pack notes && need_pack talk && need_pack model && need_b; } > "$T/setup.log" 2>&1 || exit 10

. tools/m3/carrier.sh || exit 11
. tools/m3/move_resident_in.sh || exit 11

PA=$M1_PROGRAM
DOOR_A=$T/a.keys/door
PB=$TB/o
DOOR_B=$TB/b.keys/door
FA=$T
SEAT_A=$T/a.seat
SEAT_B=$TB/b.seat

INTO="$T/NEW" HARNESS=claude-code move_resident_in P "$T/OLD" > "$T/move_p.log" 2>&1 || exit 11
carrier_make P > "$T/carrier_p.log" 2>&1 || exit 12
move_company_in Q "$T/isolation" > "$T/move_q.log" 2>&1 || exit 13

PLACE_P=$(sed -n 's/^place=//p' "$FA/lead-P.made" | head -1)
ROOM_P=$(sed -n 's/^room=//p' "$FA/lead-P.made" | head -1)
LEAD_P=$(sed -n 's/^person=//p' "$FA/lead-P.made" | head -1)
KEY_P=$FA/lead-P
CKEY_P=$FA/carrier-P
PLACE_Q=$(sed -n 's/^place=//p' "$FA/lead-Q.made" | head -1)
ROOM_Q=$(sed -n 's/^room=//p' "$FA/lead-Q.made" | head -1)
LEAD_Q=$(sed -n 's/^person=//p' "$FA/lead-Q.made" | head -1)
KEY_Q=$FA/lead-Q
[ -n "$PLACE_P" ] && [ -n "$ROOM_P" ] && [ -n "$LEAD_P" ] && [ -d "$KEY_P" ] && [ -d "$CKEY_P" ] \
    && [ -n "$PLACE_Q" ] && [ -n "$ROOM_Q" ] && [ -n "$LEAD_Q" ] && [ -d "$KEY_Q" ] || exit 14

/usr/bin/python3 -I - \
    "$T" "$PA" "$DOOR_A" "$SEAT_A" \
    "$PLACE_P" "$ROOM_P" "$LEAD_P" "$KEY_P" "$CKEY_P" \
    "$PLACE_Q" "$ROOM_Q" "$LEAD_Q" "$KEY_Q" <<'JOIN_PY' || exit 15
import json
import os
import re
import subprocess
import sys
import time
from pathlib import Path

(
    vault_dir,
    program,
    door_a,
    seat_a,
    place_p,
    room_p,
    lead_p,
    key_p,
    ckey_p,
    place_q,
    room_q,
    lead_q,
    key_q,
) = sys.argv[1:]

T = Path(vault_dir)
HARNESS = "claude-code"
MODEL_A = "model-a"
MODEL_B = "model-b"
UNLISTED_ENTRY = "model-unlisted"
INVALID_ENTRY = "invalid@entry"
RESUME_HANDLE = "house13-resume-handle"
RULING = "2026-12-19: ruling-house-13-preserve"
POISON_FILE = T / "p"

BAD_REFUSAL_RE = re.compile(
    r"(?:usage:|traceback|syntax\s+error|command\s+not\s+found|no\s+such\s+file|"
    r"permission\s+denied|missing_pack|pack\.missing|pack\.not_installed|"
    r"no_such_verb|grant\.missing_power|host\.door)",
    re.IGNORECASE,
)
ROOM_ONLY_REFUSAL_RE = re.compile(
    r"^company wake:\s*wake\.entry_requires_time(?::\s*\S.*)?$"
)

TRACE_PATH = T / "standin_launches.jsonl"
STANDIN_PATH = T / "standin_harness.py"
STANDIN_PATH.write_text(
    "#!/usr/bin/python3 -I\n"
    "import json, os, sys\n"
    f"TRACE_PATH = {str(TRACE_PATH)!r}\n"
    "stdin_text = sys.stdin.read()\n"
    "record = {\n"
    "    'argv': sys.argv[1:],\n"
    "    'stdin': stdin_text,\n"
    "    'env_model': os.environ.get('ONEIRON_MODEL'),\n"
    "    'has_env_model': 'ONEIRON_MODEL' in os.environ,\n"
    "    'env_harness': os.environ.get('ONEIRON_HARNESS'),\n"
    "    'env_session': os.environ.get('ONEIRON_SESSION'),\n"
    "    'env_place': os.environ.get('ONEIRON_PLACE'),\n"
    "    'env_room': os.environ.get('ONEIRON_ROOM'),\n"
    "    'env_door': os.environ.get('ONEIRON_DOOR'),\n"
    "    'env_as': os.environ.get('ONEIRON_AS'),\n"
    "    'env_lease': os.environ.get('ONEIRON_LEASE'),\n"
    "    'has_env_lease': 'ONEIRON_LEASE' in os.environ,\n"
    "    'env_home': os.environ.get('HOME'),\n"
    "    'env_path': os.environ.get('PATH'),\n"
    "}\n"
    "with open(TRACE_PATH, 'a', encoding='utf-8') as fh:\n"
    "    fh.write(json.dumps(record, ensure_ascii=False) + '\\n')\n"
    "print('standin ok')\n",
    encoding="utf-8",
)
os.chmod(STANDIN_PATH, 0o700)


def abort(msg: str) -> None:
    print(msg, file=sys.stderr)
    raise SystemExit(1)


def door_call_raw(door: str, key: str | None, verb: str, place: str | None, args_obj):
    env = dict(os.environ)
    env["ONEIRON_DOOR"] = door
    cmd = [program]
    if key is not None:
        env["ONEIRON_AS"] = key
        cmd.extend(["--as", key])
    else:
        env.pop("ONEIRON_AS", None)
    cmd.extend(["call", verb])
    if place is not None:
        cmd.extend(["--place", place])
    cmd.append(json.dumps(args_obj))
    proc = subprocess.run(
        cmd,
        stdin=subprocess.DEVNULL,
        capture_output=True,
        text=True,
        env=env,
        timeout=60,
    )
    try:
        data = json.loads(proc.stdout)
    except ValueError:
        data = None
    return proc.returncode, data, proc.stdout, proc.stderr


def door_call(door: str, key: str | None, verb: str, place: str | None, args_obj):
    rc, data, out, err = door_call_raw(door, key, verb, place, args_obj)
    if rc != 0 or not isinstance(data, dict) or data.get("answer") != "done" or "output" not in data:
        abort(f"{verb} failed: rc={rc} out={out[:200]!r} err={err[:200]!r}")
    return data["output"], data


def verify_identity(key: str, place: str, expected_person: str) -> None:
    _, data = door_call(seat_a, key, "people.read", place, None)
    receipt = data.get("receipt")
    if isinstance(receipt, dict):
        actor = receipt.get("actor")
        if isinstance(actor, dict) and actor.get("id") != expected_person:
            abort("actor mismatch on people.read")
        rplace = receipt.get("place")
        if rplace is not None and rplace != json.loads(place):
            abort("place mismatch on people.read")


def read_room_all(key: str, place: str, room: str) -> list[dict]:
    turns: list[dict] = []
    after = None
    seen_after: set[str] = set()
    while True:
        out, _ = door_call(
            seat_a,
            key,
            "talk.read.room",
            place,
            {"room": room, "after": after, "rows": 64},
        )
        if not isinstance(out, dict) or not isinstance(out.get("turns"), list):
            abort("talk.read.room returned no turns list")
        turns.extend(out["turns"])
        nxt = out.get("next_after")
        if not nxt:
            break
        key_nxt = json.dumps(nxt, sort_keys=True)
        if key_nxt in seen_after:
            abort("talk.read.room pagination loop")
        seen_after.add(key_nxt)
        after = nxt
    return turns


def snapshot_peer_q():
    verify_identity(key_q, place_q, lead_q)
    made = (T / "lead-Q.made").read_text(encoding="utf-8")
    turns = read_room_all(key_q, place_q, room_q)
    notes, _ = door_call(
        seat_a,
        key_q,
        "notes.list",
        place_q,
        {"kind": None, "tag": None, "about": None, "count": None},
    )
    return made, turns, notes


def verify_ruling(note_id: str) -> None:
    out, _ = door_call(seat_a, key_p, "notes.brief.view", place_p, {"note": note_id})
    if not isinstance(out, dict) or out.get("text") != RULING:
        abort("dated ruling content changed or missing on notes.brief.view")
    meta = out.get("note")
    if isinstance(meta, dict):
        if "note" in meta and meta["note"] != note_id:
            abort("dated ruling note id mismatch")
        if "kind" in meta and meta["kind"] != "decision":
            abort("dated ruling kind mismatch")
        if "writer" in meta and meta["writer"] != lead_p:
            abort("dated ruling writer mismatch")


def verify_peer_q_cannot_read_ruling(note_id: str) -> None:
    rc, data, out, err = door_call_raw(
        seat_a, key_q, "notes.brief.view", place_q, {"note": note_id}
    )
    if RULING in out or RULING in err:
        abort("resident P dated ruling leaked to peer Q")
    if rc != 1:
        abort(f"peer Q notes.brief.view returned unexpected exit status {rc}")
    if not out.strip() or not isinstance(data, dict):
        abort("peer Q notes.brief.view did not return a JSON refusal object")
    if "answer" in data:
        abort("peer Q notes.brief.view unexpectedly returned an answer key")
    code = data.get("code")
    msg = data.get("message")
    detail = data.get("data")
    if (
        code is None
        or isinstance(code, bool)
        or not isinstance(code, (int, str))
        or (isinstance(code, str) and not code.strip())
    ):
        abort("peer Q notes.brief.view refusal missing code")
    if not isinstance(msg, str) or not msg.strip():
        abort("peer Q notes.brief.view refusal missing message")
    if not isinstance(detail, dict):
        abort("peer Q notes.brief.view refusal missing data object")
    word = detail.get("word")
    why = detail.get("why")
    receipt = detail.get("receipt")
    if word != "notes.no_such_note":
        abort(f"peer Q notes.brief.view returned unexpected refusal word: {word!r}")
    if not isinstance(why, str) or not why.strip():
        abort("peer Q notes.brief.view refusal missing data.why")
    if not isinstance(receipt, dict) or receipt.get("end") != "Refused":
        abort("peer Q notes.brief.view refusal missing Refused receipt")
    if "word" in receipt and receipt["word"] != "notes.no_such_note":
        abort("peer Q notes.brief.view receipt word mismatch")
    if "verb" in receipt and receipt["verb"] != "notes.brief.view":
        abort("peer Q notes.brief.view receipt verb mismatch")
    actor = receipt.get("actor")
    if isinstance(actor, dict) and "id" in actor and actor["id"] != lead_q:
        abort("peer Q notes.brief.view receipt actor mismatch")
    rplace = receipt.get("place")
    if rplace is not None and rplace != json.loads(place_q):
        abort("peer Q notes.brief.view receipt place mismatch")


def set_wake(time_arg: str, reason: str, entry: str):
    env = dict(os.environ)
    env["ONEIRON_DOOR"] = seat_a
    env["ONEIRON_AS"] = key_p
    env["ONEIRON_PROGRAM"] = program
    proc = subprocess.run(
        ["/bin/bash", "tools/m3/company_wake.sh", "set", place_p, time_arg, reason, entry],
        stdin=subprocess.DEVNULL,
        capture_output=True,
        text=True,
        env=env,
        timeout=60,
    )
    return proc.returncode, proc.stdout, proc.stderr


def wake_call(verb: str) -> dict:
    out, _ = door_call(
        seat_a,
        ckey_p,
        verb,
        place_p,
        {"room": room_p, "lead": lead_p, "page": 64},
    )
    if not isinstance(out, dict):
        abort(f"{verb} returned non-object output")
    return out


def extract_raw_selectors(out: dict) -> list[str]:
    clock = out.get("clock") if isinstance(out.get("clock"), dict) else {}
    found: list[str] = []
    for container in (out, clock):
        for field in ("entry", "selector"):
            if field in container and container[field] is not None:
                val = container[field]
                if not isinstance(val, str) or not val:
                    abort(f"invalid {field} value")
                found.append(val)
    return found


def extract_resolved_selectors(out: dict) -> list[str]:
    clock = out.get("clock") if isinstance(out.get("clock"), dict) else {}
    found: list[str] = []
    for container in (clock, out):
        if "resolved_entry" in container and container["resolved_entry"] is not None:
            val = container["resolved_entry"]
            if not isinstance(val, str) or not val:
                abort("invalid resolved_entry value")
            found.append(val)
    return found


def extract_default_reason(out: dict) -> str | None:
    clock = out.get("clock") if isinstance(out.get("clock"), dict) else {}
    found: list[str] = []
    for container in (clock, out):
        for field in ("default_reason", "fallback_reason", "explanation"):
            val = container.get(field)
            if val is not None and val != "":
                if not isinstance(val, str):
                    abort(f"non-string {field}")
                found.append(val)
    if not found:
        return None
    if len(set(found)) != 1:
        abort("conflicting default_reason values")
    return found[0]


def read_standin_launches() -> list[dict]:
    if not TRACE_PATH.is_file():
        return []
    records: list[dict] = []
    for raw_line in TRACE_PATH.read_text(encoding="utf-8").splitlines():
        if not raw_line.strip():
            continue
        try:
            obj = json.loads(raw_line)
        except ValueError:
            abort("stand-in launch trace contained malformed JSON")
        if not isinstance(obj, dict):
            abort("stand-in launch trace entry was not a JSON object")
        records.append(obj)
    return records


def extract_take_hints(out: dict) -> tuple[object | None, str | None]:
    clock = out.get("clock") if isinstance(out.get("clock"), dict) else {}
    acct_vals: list[object] = []
    lease_vals: list[str] = []
    for container in (clock, out):
        if "account" in container and container["account"] is not None:
            val = container["account"]
            if val == "" or isinstance(val, bool) or (isinstance(val, str) and not val.strip()):
                abort("invalid account hint value")
            acct_vals.append(val)
        if "lease" in container and container["lease"] is not None:
            val = container["lease"]
            if not isinstance(val, str) or not val.strip():
                abort("invalid lease hint value")
            lease_vals.append(val)
    if len(set(acct_vals)) > 1:
        abort("conflicting account hints on wake take")
    if len(set(lease_vals)) > 1:
        abort("conflicting lease hints on wake take")
    return (acct_vals[0] if acct_vals else None), (lease_vals[0] if lease_vals else None)


def parse_launched_turn_opening(turn: dict) -> tuple[str, str, str]:
    if turn.get("end") != "Complete":
        abort(f"launched turn did not end Complete: {turn.get('end')!r}")
    row = turn.get("row")
    if isinstance(row, dict) and "author" in row and row["author"] != lead_p:
        abort("launched turn author mismatch")
    msgs = turn.get("messages")
    if not isinstance(msgs, list) or not msgs:
        abort("launched turn has no messages")
    first_msg = msgs[0]
    if not isinstance(first_msg, dict) or not isinstance(first_msg.get("text"), str):
        abort("launched turn opening message missing text")
    header = first_msg["text"].partition("\nasked: ")[0]
    opening_sessions: list[str] = []
    opening_pairs: list[tuple[str, str]] = []
    for ln in header.splitlines():
        if ln.startswith("session: "):
            val = ln[len("session: "):].strip()
            if not val:
                abort("empty session line in launched turn opening")
            opening_sessions.append(val)
        elif ln.startswith("seat start: "):
            pair = ln[len("seat start: "):]
            if " / " not in pair:
                abort("malformed seat start line in launched turn opening")
            h, m = pair.split(" / ", 1)
            if not h.strip() or not m.strip():
                abort("empty harness or model in seat start line")
            opening_pairs.append((h, m))
    if len(opening_sessions) != 1:
        abort(f"expected 1 session line in launched turn opening, found {len(opening_sessions)}")
    if len(opening_pairs) != 1:
        abort(f"expected 1 seat start line in launched turn opening, found {len(opening_pairs)}")
    return opening_pairs[0][0], opening_pairs[0][1], opening_sessions[0]


def verify_drained_poll(verb: str, expected_takes: int, step_tag: str, phase: str) -> None:
    out = wake_call(verb)
    if out.get("taken") is not False or out.get("line") != "nothing due":
        abort(f"wake remained due or re-taken on {verb} ({phase}) for {step_tag}")
    if "takes" in out and out["takes"] is not None and out["takes"] != expected_takes:
        abort(f"take count changed on {verb} ({phase}) for {step_tag}")
    if extract_default_reason(out) is not None:
        abort(f"default_reason reappeared on drained {verb} ({phase}) for {step_tag}")
    if extract_raw_selectors(out):
        abort(f"entry/selector reappeared on drained {verb} ({phase}) for {step_tag}")


# 1. Baseline snapshots for resident P and peer Q before any switch.
made_p_before = (T / "lead-P.made").read_text(encoding="utf-8")
verify_identity(key_p, place_p, lead_p)
q_before = snapshot_peer_q()

# 2. Enable talk.wake.clock for resident P's world alone and resume as Owner.
world_p = json.loads(place_p)["world"]
door_call(
    door_a,
    None,
    "setting.set",
    place_p,
    {
        "key": "talk.wake.clock",
        "place": "Vault",
        "value": {
            "Map": {
                world_p: {
                    "Map": {
                        "gap_s": {"Int": 5},
                        "per_hour": {"Int": 60},
                        "deadline_s": {"Int": 120},
                    }
                }
            }
        },
    },
)
resume_out, _ = door_call(
    door_a,
    None,
    "notes.create",
    place_p,
    {
        "kind": "observation",
        "title": "resumed",
        "text": "the Owner resumed the lead",
        "tags": ["wake-pause"],
        "about": [],
        "overrides": {
            "extraction": None,
            "level": None,
            "retention": None,
            "archive_after_days": None,
        },
        "source": "Observed",
        "written_from": [],
        "origin": None,
    },
)
resume_note_id = resume_out.get("note")
if not isinstance(resume_note_id, str) or not resume_note_id:
    abort("resume note id missing")

init_read = wake_call("talk.wake.read")
if (
    init_read.get("taken") is not False
    or init_read.get("line") != "nothing due"
    or extract_raw_selectors(init_read)
    or extract_default_reason(init_read) is not None
):
    abort("unexpected initial wake state before setting wakes")
init_clock = init_read.get("clock")
if not isinstance(init_clock, dict):
    abort("initial clock object missing after enabling talk.wake.clock")
if "stop_revision" in init_clock and init_clock["stop_revision"] != resume_note_id:
    abort("initial clock stop_revision mismatch")

# 3. Record a dated ruling for P before any model switch.
ruling_out, _ = door_call(
    seat_a,
    key_p,
    "notes.create",
    place_p,
    {
        "kind": "decision",
        "title": "dated ruling 2026-12-19",
        "text": RULING,
        "tags": [],
        "about": [],
        "overrides": {
            "extraction": None,
            "level": "writer_only",
            "retention": None,
            "archive_after_days": None,
        },
        "source": "Observed",
        "written_from": [],
        "origin": None,
    },
)
ruling_note_id = ruling_out.get("note")
if not isinstance(ruling_note_id, str) or not ruling_note_id:
    abort("dated ruling notes.create returned no note id")

# 4. A named room-only wake must be refused at set with exact status 1 and wake.entry_requires_time.
ro_rc, ro_out, ro_err = set_wake("-", "room only named", MODEL_A)
ro_err_lines = ro_err.splitlines()
if (
    ro_rc != 1
    or ro_out != ""
    or len(ro_err_lines) != 1
    or BAD_REFUSAL_RE.search(ro_err)
    or not ROOM_ONLY_REFUSAL_RE.fullmatch(ro_err_lines[0].strip())
):
    abort("named room-only wake did not refuse with exact wake.entry_requires_time diagnostic")
after_ro = wake_call("talk.wake.read")
if (
    after_ro.get("taken") is not False
    or after_ro.get("line") != "nothing due"
    or extract_raw_selectors(after_ro)
    or extract_default_reason(after_ro) is not None
):
    abort("refused room-only wake unexpectedly became due or left wake state")

# Detect whether the seat.lease.read lease interface is installed before launching turns.
verbs_out, _ = door_call(door_a, None, "pack.list_verbs", None, None)
if not isinstance(verbs_out, list):
    abort("pack.list_verbs returned unexpected shape")
verb_names: set[str] = set()
for verb_entry in verbs_out:
    if (
        not isinstance(verb_entry, dict)
        or not isinstance(verb_entry.get("name"), str)
        or not verb_entry["name"]
    ):
        abort("pack.list_verbs entry missing string name")
    verb_names.add(verb_entry["name"])
lease_installed = "seat.lease.read" in verb_names

take_account_hints: dict[str, object] = {}
take_lease_hints: dict[str, str] = {}
launched_turns: list[dict] = []
place_p_obj = json.loads(place_p)


def run_wake_turn(
    named_entry: str,
    expected_resolved: str,
    reason: str,
    expected_default_reason: str | None,
    expected_takes: int,
    step_tag: str,
) -> tuple[str, str | None]:
    expect_default = expected_default_reason is not None
    session_id = f"house13-session-{step_tag}"
    time.sleep(0.02)
    set_rc, _set_out, _set_err = set_wake("1", reason, named_entry)
    if set_rc != 0:
        abort(f"company_wake.sh set failed on {step_tag}")
    if POISON_FILE.exists():
        abort("wake reason was shell-parsed during set")

    read_out = wake_call("talk.wake.read")
    if read_out.get("taken") is not False:
        abort(f"talk.wake.read unexpectedly took wake on {step_tag}")
    read_line = read_out.get("line")
    if not isinstance(read_line, str) or not read_line.startswith("due now: ") or reason not in read_line:
        abort(f"talk.wake.read line mismatch on {step_tag}")
    if POISON_FILE.exists():
        abort("wake reason was shell-parsed during read")

    raw_r = extract_raw_selectors(read_out)
    res_r = extract_resolved_selectors(read_out)
    if not expect_default:
        if not raw_r:
            abort(f"talk.wake.read omitted entry/selector on {step_tag}")
        if any(val != expected_resolved for val in raw_r):
            abort(f"talk.wake.read selector did not match {expected_resolved} on {step_tag}")
        if any(val != expected_resolved for val in res_r):
            abort(f"talk.wake.read resolved_entry did not match {expected_resolved} on {step_tag}")
    else:
        if not raw_r or any(val not in (named_entry, expected_resolved) for val in raw_r):
            abort(f"talk.wake.read unexpected selector on {step_tag}")
        if any(val != expected_resolved for val in res_r):
            abort(f"talk.wake.read resolved_entry did not default to {expected_resolved} on {step_tag}")

    take_out = wake_call("talk.wake.take")
    if take_out.get("taken") is not True:
        abort(f"talk.wake.take did not take wake on {step_tag}")
    take_line = take_out.get("line")
    if not isinstance(take_line, str) or not take_line.startswith("taken: ") or reason not in take_line:
        abort(f"talk.wake.take line mismatch on {step_tag}")
    if "takes" in take_out and take_out["takes"] is not None and take_out["takes"] != expected_takes:
        abort(f"talk.wake.take count mismatch on {step_tag}")
    if POISON_FILE.exists():
        abort("wake reason was shell-parsed during take")
    if not isinstance(take_out.get("clock"), dict):
        abort(f"talk.wake.take omitted clock object on {step_tag}")

    raw_t = extract_raw_selectors(take_out)
    res_t = extract_resolved_selectors(take_out)
    def_reason = extract_default_reason(take_out)
    if not expect_default:
        if not raw_t or any(val != expected_resolved for val in raw_t):
            abort(f"talk.wake.take selector mismatch on {step_tag}")
        if not res_t or any(val != expected_resolved for val in res_t):
            abort(f"talk.wake.take resolved_entry mismatch on {step_tag}")
        if def_reason is not None:
            abort(f"in-pair entry unexpectedly reported default_reason on {step_tag}")
        winning_selector = res_t[0]
    else:
        if not raw_t or any(val not in (named_entry, expected_resolved) for val in raw_t):
            abort(f"C5 talk.wake.take unexpected entry on {step_tag}")
        if not res_t or any(val != expected_resolved for val in res_t):
            abort(f"C5 resolved_entry did not default to first entry on {step_tag}")
        if def_reason != expected_default_reason:
            abort(
                f"C5 default_reason mismatch on {step_tag}: expected {expected_default_reason!r}, got {def_reason!r}"
            )
        winning_selector = res_t[0]

    hint_acct, hint_lease = extract_take_hints(take_out)
    if hint_acct is not None:
        if expected_resolved not in take_account_hints:
            take_account_hints[expected_resolved] = hint_acct
        elif take_account_hints[expected_resolved] != hint_acct:
            abort(f"wake take account hint changed for {expected_resolved} on {step_tag}")
    if hint_lease is not None:
        if expected_resolved not in take_lease_hints:
            take_lease_hints[expected_resolved] = hint_lease
        elif take_lease_hints[expected_resolved] != hint_lease:
            abort(f"wake take lease hint changed for {expected_resolved} on {step_tag}")

    # Verify the wake was taken once and drained polls do not re-emit default_reason or entry.
    verify_drained_poll("talk.wake.read", expected_takes, step_tag, "after_take")
    if expect_default:
        verify_drained_poll("talk.wake.take", expected_takes, step_tag, "after_take")

    # Launch the taken wake through the product launch path without supplying expected model/lease/reason.
    turns_before = read_room_all(key_p, place_p, room_p)
    if any(isinstance(t, dict) and t.get("end") == "Incomplete" for t in turns_before):
        abort(f"room had an Incomplete turn before launch on {step_tag}")
    before_turn_ids = {t.get("turn") for t in turns_before if isinstance(t, dict)}
    before_launches = read_standin_launches()

    run_env = dict(os.environ)
    for leaked_var in (
        "ONEIRON_MODEL",
        "ONEIRON_LEASE",
        "ONEIRON_SESSION",
        "ONEIRON_PLACE",
        "ONEIRON_ROOM",
    ):
        run_env.pop(leaked_var, None)
    run_env["ONEIRON_PROGRAM"] = program
    run_env["ONEIRON_DOOR"] = seat_a
    run_env["ONEIRON_AS"] = key_p
    run_env["ONEIRON_HARNESS"] = HARNESS

    run_proc = subprocess.run(
        [
            "/bin/bash",
            "tools/m3/company_wake.sh",
            "run",
            place_p,
            room_p,
            lead_p,
            session_id,
            RESUME_HANDLE,
            str(STANDIN_PATH),
        ],
        stdin=subprocess.DEVNULL,
        capture_output=True,
        text=True,
        env=run_env,
        timeout=60,
    )
    if run_proc.returncode != 0 or run_proc.stdout.strip() != "standin ok":
        abort(
            f"company_wake.sh run failed on {step_tag}: rc={run_proc.returncode} "
            f"out={run_proc.stdout[:200]!r} err={run_proc.stderr[:200]!r}"
        )
    if POISON_FILE.exists():
        abort("wake reason was shell-parsed during company_wake.sh run")

    after_launches = read_standin_launches()
    if len(after_launches) != len(before_launches) + 1:
        abort(
            f"expected 1 stand-in launch on {step_tag}, recorded {len(after_launches) - len(before_launches)}"
        )
    cap = after_launches[-1]

    if cap.get("argv") != ["-p", "--resume", RESUME_HANDLE]:
        abort(f"stand-in launch argv mismatch on {step_tag}: {cap.get('argv')!r}")
    if cap.get("has_env_model") is not True or cap.get("env_model") != expected_resolved or cap.get("env_model") != winning_selector:
        abort(f"stand-in launch ONEIRON_MODEL mismatch on {step_tag}: {cap.get('env_model')!r}")
    if cap.get("env_harness") != HARNESS:
        abort(f"stand-in launch ONEIRON_HARNESS mismatch on {step_tag}: {cap.get('env_harness')!r}")
    if cap.get("env_session") != session_id:
        abort(f"stand-in launch ONEIRON_SESSION mismatch on {step_tag}: {cap.get('env_session')!r}")
    if cap.get("env_room") != room_p:
        abort(f"stand-in launch ONEIRON_ROOM mismatch on {step_tag}")
    try:
        cap_place_obj = json.loads(cap.get("env_place") or "")
    except ValueError:
        abort(f"stand-in launch ONEIRON_PLACE invalid JSON on {step_tag}")
    if cap_place_obj != place_p_obj:
        abort(f"stand-in launch ONEIRON_PLACE mismatch on {step_tag}")
    if (
        not isinstance(cap.get("env_door"), str)
        or not cap["env_door"]
        or os.path.realpath(cap["env_door"]) != os.path.realpath(seat_a)
    ):
        abort(f"stand-in launch ONEIRON_DOOR mismatch on {step_tag}")
    if (
        not isinstance(cap.get("env_as"), str)
        or not cap["env_as"]
        or os.path.realpath(cap["env_as"]) != os.path.realpath(key_p)
    ):
        abort(f"stand-in launch ONEIRON_AS mismatch on {step_tag}")
    if not isinstance(cap.get("env_home"), str) or not cap["env_home"]:
        abort(f"stand-in launch missing HOME on {step_tag}")
    if not isinstance(cap.get("env_path"), str) or not cap["env_path"]:
        abort(f"stand-in launch missing PATH on {step_tag}")

    stdin_text = cap.get("stdin")
    if not isinstance(stdin_text, str):
        abort(f"stand-in launch missing stdin on {step_tag}")
    expected_reasons = {
        reason,
        reason + "\n",
        f"the wake the lead set: {reason}",
        f"the wake the lead set: {reason}\n",
    }
    if stdin_text in expected_reasons:
        pass
    elif "\n\n" in stdin_text:
        recall_part, _sep, reason_part = stdin_text.rpartition("\n\n")
        if not recall_part.strip() or reason_part not in expected_reasons:
            abort(f"stand-in launch stdin wake reason mismatch on {step_tag}")
    else:
        abort(f"stand-in launch stdin missing wake reason on {step_tag}")

    if lease_installed:
        if (
            cap.get("has_env_lease") is not True
            or not isinstance(cap.get("env_lease"), str)
            or not cap["env_lease"].strip()
        ):
            abort(f"stand-in launch ran without ONEIRON_LEASE while lease interface is installed on {step_tag}")
    else:
        if cap.get("has_env_lease") is not False:
            abort(f"stand-in launch unexpectedly received ONEIRON_LEASE with no lease interface on {step_tag}")

    turns_after = read_room_all(key_p, place_p, room_p)
    if any(isinstance(t, dict) and t.get("end") == "Incomplete" for t in turns_after):
        abort(f"opening turn remained Incomplete after company_wake.sh run on {step_tag}")
    new_turns = [t for t in turns_after if isinstance(t, dict) and t.get("turn") not in before_turn_ids]
    if len(new_turns) != 1:
        abort(f"expected 1 new turn after launch on {step_tag}, found {len(new_turns)}")
    opening_harness, opening_model, opening_session = parse_launched_turn_opening(new_turns[0])
    if opening_harness != HARNESS or opening_harness != cap.get("env_harness"):
        abort(f"launched turn opening harness mismatch on {step_tag}")
    if opening_model != expected_resolved or opening_model != winning_selector or opening_model != cap.get("env_model"):
        abort(f"launched turn opening model mismatch on {step_tag}")
    if opening_session != session_id or opening_session != cap.get("env_session"):
        abort(f"launched turn opening session mismatch on {step_tag}")

    verify_drained_poll("talk.wake.read", expected_takes, step_tag, "after_launch")
    if expect_default:
        verify_drained_poll("talk.wake.take", expected_takes, step_tag, "after_launch")

    launched_turns.append(
        {
            "step": step_tag,
            "session": session_id,
            "entry": expected_resolved,
            "env_lease": cap.get("env_lease"),
        }
    )
    return winning_selector, def_reason


# 5. Baseline wake on first entry (model-a), switch to second entry (model-b) with shell metachars, and switch back.
run_wake_turn(MODEL_A, MODEL_A, "baseline wake on model-a", None, 1, "base_a")

reason_b = f"$(touch {POISON_FILE}) ; 'quoted' $HOME"
run_wake_turn(MODEL_B, MODEL_B, reason_b, None, 2, "swap_b")
verify_ruling(ruling_note_id)
verify_identity(key_p, place_p, lead_p)

run_wake_turn(MODEL_A, MODEL_A, "return wake on model-a", None, 3, "back_a")
verify_ruling(ruling_note_id)
verify_identity(key_p, place_p, lead_p)

# 6. C5: unlisted entry defaults to first entry (exact "unlisted"), invalid selector defaults with exact "invalid".
_, unlisted_reason = run_wake_turn(
    UNLISTED_ENTRY, MODEL_A, "unlisted entry fallback check", "unlisted", 4, "c5_unlisted"
)
_, invalid_reason = run_wake_turn(
    INVALID_ENTRY, MODEL_A, "invalid selector fallback check", "invalid", 5, "c5_invalid"
)
if unlisted_reason != "unlisted" or invalid_reason != "invalid":
    abort(f"C5 default reasons mismatch: unlisted={unlisted_reason!r} invalid={invalid_reason!r}")

# 7. When a lease interface (seat.lease.read) is installed, verify real lease and account assignments across turns.
if lease_installed:
    lease_out, _ = door_call(door_a, None, "seat.lease.read", place_p, {})
    if not isinstance(lease_out, dict) or not isinstance(lease_out.get("leases"), list):
        abort("seat.lease.read did not return output.leases list")
    leases = lease_out["leases"]
    if len(leases) != len(launched_turns):
        abort(
            f"seat.lease.read returned {len(leases)} lease entries for {len(launched_turns)} launched turns"
        )
    lease_by_entry: dict[str, str] = {}
    acct_by_entry: dict[str, object] = {}
    for rec, turn_info in zip(leases, launched_turns):
        if not isinstance(rec, dict):
            abort("seat.lease.read entry was not a JSON object")
        r_lease = rec.get("lease")
        r_acct = rec.get("account")
        r_entry = rec.get("entry")
        r_session = rec.get("session")
        if not isinstance(r_lease, str) or not r_lease.strip():
            abort(f"seat.lease.read missing lease id on {turn_info['step']}")
        if (
            r_acct is None
            or r_acct == ""
            or isinstance(r_acct, bool)
            or (isinstance(r_acct, str) and not r_acct.strip())
        ):
            abort(f"seat.lease.read missing account on {turn_info['step']}")
        if r_session != turn_info["session"]:
            abort(f"seat.lease.read session mismatch on {turn_info['step']}")
        if r_entry != turn_info["entry"]:
            abort(f"seat.lease.read entry mismatch on {turn_info['step']}")
        if r_lease != turn_info["env_lease"]:
            abort(f"seat.lease.read lease disagreed with harness ONEIRON_LEASE on {turn_info['step']}")
        if r_entry not in lease_by_entry:
            lease_by_entry[r_entry] = r_lease
            acct_by_entry[r_entry] = r_acct
        else:
            if lease_by_entry[r_entry] != r_lease:
                abort(f"inconsistent lease for {r_entry} on {turn_info['step']}")
            if acct_by_entry[r_entry] != r_acct:
                abort(f"inconsistent account for {r_entry} on {turn_info['step']}")
    if MODEL_A not in lease_by_entry or MODEL_B not in lease_by_entry:
        abort("seat.lease.read did not record leases for both model-a and model-b")
    if lease_by_entry[MODEL_A] == lease_by_entry[MODEL_B]:
        abort("model-b turn reused model-a lease")
    if acct_by_entry[MODEL_A] == acct_by_entry[MODEL_B]:
        abort("model-b turn reused model-a account")
    for entry_name, hint_acct in take_account_hints.items():
        if entry_name in acct_by_entry and hint_acct != acct_by_entry[entry_name]:
            abort(f"wake take account hint disagreed with seat.lease.read on {entry_name}")
    for entry_name, hint_lease in take_lease_hints.items():
        if entry_name in lease_by_entry and hint_lease != lease_by_entry[entry_name]:
            abort(f"wake take lease hint disagreed with seat.lease.read on {entry_name}")
else:
    if (
        MODEL_A in take_account_hints
        and MODEL_B in take_account_hints
        and take_account_hints[MODEL_A] == take_account_hints[MODEL_B]
    ):
        abort("model-b wake take account hint reused model-a account")
    if (
        MODEL_A in take_lease_hints
        and MODEL_B in take_lease_hints
        and take_lease_hints[MODEL_A] == take_lease_hints[MODEL_B]
    ):
        abort("model-b wake take lease hint reused model-a lease")

# 8. Final preservation checks: resident P identity, place, resume handle, ruling, room turns, and unchanged peer Q.
verify_ruling(ruling_note_id)
verify_identity(key_p, place_p, lead_p)
if (T / "lead-P.made").read_text(encoding="utf-8") != made_p_before:
    abort("resident P record changed during model switches")

final_turns_p = read_room_all(key_p, place_p, room_p)
if len(final_turns_p) < 5 or any(t.get("end") != "Complete" for t in final_turns_p):
    abort("resident P room turns incomplete after switches")

if snapshot_peer_q() != q_before:
    abort("peer Q changed during resident P model switches")
verify_peer_q_cannot_read_ruling(ruling_note_id)

if POISON_FILE.exists():
    abort("shell metacharacter poison file appeared")

print("joined ok")
JOIN_PY
"""


def fail(reason: str, owner_id: str) -> None:
    print(f"{LABEL} LACKS {reason} {owner_id}")
    raise SystemExit(2)


def rmtree_force(path: Path) -> None:
    if not path.exists() and not path.is_symlink():
        return
    if path.is_symlink():
        path.unlink(missing_ok=True)
        return
    try:
        os.chmod(path, 0o700)
    except OSError:
        pass
    for dirpath, dirnames, _filenames in os.walk(path, topdown=True, followlinks=False):
        for name in dirnames:
            sub = os.path.join(dirpath, name)
            if not os.path.islink(sub):
                try:
                    os.chmod(sub, 0o700)
                except OSError:
                    pass
    shutil.rmtree(path, ignore_errors=True)


def run_clean(cmd: list[str], cwd: Path, program: str, work: Path, timeout_s: int):
    home = Path(tempfile.mkdtemp(prefix="home.", dir=work))
    env = {
        "PATH": "/usr/bin:/bin",
        "LC_ALL": "C.UTF-8",
        "LANG": "C.UTF-8",
        "HOME": str(home),
        "TMPDIR": str(home),
        "M1_PROGRAM": program,
        "M1_CONFIG": "/dev/null",
        "GIT_CONFIG_NOSYSTEM": "1",
        "GIT_ALLOW_PROTOCOL": "file",
    }
    proc = None
    try:
        proc = subprocess.Popen(
            cmd,
            cwd=str(cwd),
            env=env,
            stdin=subprocess.DEVNULL,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            start_new_session=True,
        )
        raw_out, raw_err = proc.communicate(timeout=timeout_s)
        return (
            "ok",
            proc.returncode,
            raw_out.decode("utf-8", errors="replace"),
            raw_err.decode("utf-8", errors="replace"),
        )
    except subprocess.TimeoutExpired:
        if proc is not None:
            try:
                os.killpg(proc.pid, signal.SIGKILL)
            except OSError:
                pass
            try:
                proc.communicate(timeout=5)
            except Exception:
                pass
        return ("timeout", -1, "", "")
    except OSError:
        return ("oserror", -1, "", "")
    finally:
        rmtree_force(home)


def check_probe(root: Path, program: str, work: Path) -> None:
    probe = root / PROBE_REL
    if not probe.is_file():
        fail("missing", PROBE_ID)
    if not os.access(probe, os.R_OK):
        fail("unrun", PROBE_ID)
    status, rc, out, err = run_clean(["/bin/bash", str(probe)], root, program, work, 240)
    if status != "ok":
        fail("unrun", PROBE_ID)
    if rc != 0:
        fail("failed", PROBE_ID)
    if DISCLOSURE_RE.search(out) or DISCLOSURE_RE.search(err):
        fail("disclosure", PROBE_ID)
    if BAD_DIAG_RE.search(out) or BAD_DIAG_RE.search(err):
        fail("failed", PROBE_ID)
    if not out:
        fail("wrong end", PROBE_ID)
    last = out.removesuffix("\n").rpartition("\n")[2]
    if not last.startswith(PROBE_PREFIX):
        fail("wrong end", PROBE_ID)
    for evidence in PROBE_EVIDENCE:
        if evidence not in out:
            fail("lost evidence", PROBE_ID)


def check_target(
    root: Path, program: str, work: Path, target_id: str, target_name: str, cases: tuple[str, ...]
) -> None:
    prog_dir = Path(os.path.dirname(program))
    tests_dir = prog_dir / "house-tests"
    binary = tests_dir / target_name
    if not (
        tests_dir.is_dir()
        and not tests_dir.is_symlink()
        and binary.is_file()
        and os.access(binary, os.X_OK)
    ):
        fail("unrun", target_id)

    for case in cases:
        status, rc, out, err = run_clean(
            [str(binary), "--exact", "--test-threads=1", case], root, program, work, 240
        )
        if status != "ok":
            fail("unrun", target_id)
        if rc != 0:
            fail("failed", target_id)
        if DISCLOSURE_RE.search(out) or DISCLOSURE_RE.search(err):
            fail("disclosure", target_id)
        if BAD_DIAG_RE.search(out) or BAD_DIAG_RE.search(err):
            fail("failed", target_id)

        lines = out.splitlines()
        if FAILED_SUMMARY_RE.search(out) or any(
            ln == f"test {case} ... FAILED" or ln.endswith(" ... FAILED") for ln in lines
        ):
            fail("failed", target_id)

        ok_line = f"test {case} ... ok"
        ok_indices = [i for i, ln in enumerate(lines) if ln == ok_line]
        if not ok_indices:
            fail("lost case", target_id)
        if len(ok_indices) != 1:
            fail("incomplete", target_id)

        nonempty = [(i, ln) for i, ln in enumerate(lines) if ln.strip()]
        if not nonempty:
            fail("incomplete", target_id)
        sum_idx, sum_line = nonempty[-1]
        match = SUMMARY_RE.match(sum_line)
        if not match:
            fail("incomplete", target_id)
        passed, failed, ignored, measured, _filtered = map(int, match.groups())
        if passed != 1 or failed != 0 or ignored != 0 or measured != 0:
            fail("incomplete", target_id)

        run_indices = [i for i, ln in enumerate(lines) if ln == "running 1 test"]
        if len(run_indices) != 1 or not (run_indices[0] < ok_indices[0] < sum_idx):
            fail("incomplete", target_id)
        if any(ln.startswith("test ") and ln.endswith(" ... ignored") for ln in lines):
            fail("incomplete", target_id)


def run_joined(root: Path, program: str, work: Path) -> None:
    if not (root / "tools/m1/lib.sh").is_file():
        fail("unrun", ROW_ID)
    join_sh = work / "join.sh"
    join_sh.write_text(JOIN_SCRIPT, encoding="utf-8")
    os.chmod(join_sh, 0o700)
    status, rc, out, err = run_clean(["/bin/bash", str(join_sh)], root, program, work, 360)
    if status != "ok" or rc == 9:
        fail("unrun", ROW_ID)
    if rc != 0:
        fail("wrong join", ROW_ID)
    if DISCLOSURE_RE.search(out) or DISCLOSURE_RE.search(err):
        fail("disclosure", ROW_ID)
    if BAD_DIAG_RE.search(out) or BAD_DIAG_RE.search(err):
        fail("wrong join", ROW_ID)
    if "joined ok" not in out.splitlines():
        fail("wrong join", ROW_ID)


def main() -> int:
    if len(sys.argv) != 4:
        fail("unrun", "M1_PROGRAM")
    root = Path(sys.argv[1])
    program = sys.argv[2]
    work = Path(sys.argv[3])

    check_probe(root, program, work)

    gaps: list[str] = []
    for target_id, source_rel, target_name, cases in TARGETS:
        if not (root / source_rel).is_file():
            gaps.append(target_id)
            continue
        check_target(root, program, work, target_id, target_name, cases)

    gaps.extend(HOLD)
    if gaps:
        print(f"{LABEL} LACKS {' '.join(gaps)}")
        return 1

    run_joined(root, program, work)
    print(f"{LABEL} green")
    return 0


if __name__ == "__main__":
    try:
        raise SystemExit(main())
    except SystemExit:
        raise
    except Exception:
        print(f"{LABEL} LACKS unrun {ROW_ID}")
        raise SystemExit(2)
PY

rc=0
env -i PATH=/usr/bin:/bin LC_ALL=C.UTF-8 LANG=C.UTF-8 HOME="$work" TMPDIR="$work" \
    /usr/bin/python3 -I "$work/check.py" "$root" "$program" "$work" </dev/null || rc=$?
exit "$rc"
