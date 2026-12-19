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
    r"company\s+wake:\s*[^\n]*(?:"
    r"(?:wake|talk)\.[a-z0-9_.-]*(?:entry|selector|model|time|room)[a-z0-9_.-]*"
    r"|(?:entry|selector|model)[a-z0-9_.-]*(?:requires?|needs?|forbids?|time|room)[a-z0-9_.-]*"
    r"|(?:room[-_ ]?only|without[-_ ]?time)[^\n]*(?:entry|selector|model)"
    r")",
    re.IGNORECASE,
)

STANDIN_PATH = T / "standin_harness.py"
STANDIN_PATH.write_text(
    "import json, os, sys\n"
    "args = sys.argv[1:]\n"
    "def arg_after(flag):\n"
    "    idx = args.index(flag)\n"
    "    return args[idx + 1]\n"
    "record = {\n"
    "    'argv': args,\n"
    "    'model': arg_after('--model'),\n"
    "    'resume': arg_after('--resume'),\n"
    "    'prompt': arg_after('--prompt'),\n"
    "    'env_model': os.environ.get('ONEIRON_MODEL', ''),\n"
    "    'env_harness': os.environ.get('ONEIRON_HARNESS', ''),\n"
    "    'env_session': os.environ.get('ONEIRON_SESSION', ''),\n"
    "}\n"
    "with open(arg_after('--out'), 'w', encoding='utf-8') as fh:\n"
    "    json.dump(record, fh)\n"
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
        data = {}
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
    _rc, data, out, err = door_call_raw(
        seat_a, key_q, "notes.brief.view", place_q, {"note": note_id}
    )
    if isinstance(data, dict) and data.get("answer") == "done":
        abort("peer Q unexpectedly read resident P dated ruling")
    if RULING in out or RULING in err:
        abort("resident P dated ruling leaked to peer Q")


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


def extract_account_hint(out: dict):
    clock = out.get("clock") if isinstance(out.get("clock"), dict) else {}
    for container in (clock, out):
        for field in ("account", "lease"):
            val = container.get(field)
            if val is not None:
                if val == "":
                    abort(f"empty {field} value")
                return val
    return None


def parse_opening_turn(turns: list[dict]) -> tuple[str, str, str]:
    open_turns = [t for t in turns if isinstance(t, dict) and t.get("end") == "Incomplete"]
    if len(open_turns) != 1:
        abort(f"expected 1 Incomplete opening turn, found {len(open_turns)}")
    turn = open_turns[0]
    row = turn.get("row")
    if isinstance(row, dict) and "author" in row and row["author"] != lead_p:
        abort("opening turn author mismatch")
    msgs = turn.get("messages")
    if not isinstance(msgs, list) or not msgs:
        abort("opening turn has no messages")
    lines: list[str] = []
    for msg in msgs:
        if isinstance(msg, dict) and isinstance(msg.get("text"), str):
            lines.extend(msg["text"].splitlines())
    opening_session = None
    opening_harness = None
    opening_model = None
    for ln in lines:
        if ln.startswith("session: "):
            opening_session = ln[len("session: "):].strip()
        elif ln.startswith("seat start: "):
            pair = ln[len("seat start: "):]
            if " / " not in pair:
                abort("malformed seat start line")
            opening_harness, opening_model = pair.split(" / ", 1)
    if not opening_harness or not opening_model:
        abort("missing seat start line in opening turn")
    if not opening_session:
        abort("missing session line in opening turn")
    return opening_harness, opening_model, opening_session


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
if init_read.get("taken") is not False or init_read.get("line") != "nothing due":
    abort("unexpected initial wake state before setting wakes")
init_clock = init_read.get("clock")
if isinstance(init_clock, dict) and "stop_revision" in init_clock:
    if init_clock["stop_revision"] != resume_note_id:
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

# 4. A named room-only wake must be refused at set with its specific refusal status and word.
ro_rc, ro_out, ro_err = set_wake("-", "room only named", MODEL_A)
if ro_rc != 1 or ro_out.strip() != "" or not ro_err.strip():
    abort("named room-only wake did not exit 1 with stderr diagnostic")
if BAD_REFUSAL_RE.search(ro_err) or not ROOM_ONLY_REFUSAL_RE.search(ro_err):
    abort("named room-only wake stderr lacked specific room-only refusal word")
after_ro = wake_call("talk.wake.read")
if after_ro.get("taken") is not False or after_ro.get("line") != "nothing due":
    abort("refused room-only wake unexpectedly became due")

account_by_entry: dict[str, object] = {}


def run_wake_turn(
    named_entry: str,
    expected_resolved: str,
    reason: str,
    expect_default: bool,
    expected_takes: int,
    step_tag: str,
) -> tuple[str, str | None]:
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
        if any(val not in (named_entry, expected_resolved) for val in raw_r):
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

    raw_t = extract_raw_selectors(take_out)
    res_t = extract_resolved_selectors(take_out)
    def_reason = extract_default_reason(take_out)
    if not expect_default:
        if not (raw_t or res_t):
            abort(f"talk.wake.take omitted selector on {step_tag}")
        if any(val != expected_resolved for val in raw_t):
            abort(f"talk.wake.take selector mismatch on {step_tag}")
        if any(val != expected_resolved for val in res_t):
            abort(f"talk.wake.take resolved_entry mismatch on {step_tag}")
        if def_reason is not None:
            abort(f"in-pair entry unexpectedly reported default_reason on {step_tag}")
        winning_selector = res_t[0] if res_t else raw_t[0]
    else:
        if res_t:
            if any(val != expected_resolved for val in res_t):
                abort(f"C5 resolved_entry did not default to first entry on {step_tag}")
            winning_selector = res_t[0]
        else:
            if not raw_t or any(val != expected_resolved for val in raw_t):
                abort(f"C5 take did not default to first entry on {step_tag}")
            winning_selector = raw_t[0]
        if def_reason is None:
            abort(f"C5 default did not supply a default_reason explanation on {step_tag}")

    acct = extract_account_hint(take_out)
    if acct is not None:
        if expected_resolved not in account_by_entry:
            account_by_entry[expected_resolved] = acct
        elif expect_default and account_by_entry[expected_resolved] != acct:
            abort(f"C5 defaulted account mismatch on {step_tag}")

    # Verify the wake was taken once (drained, not left due for per-poll refusal).
    drained_read = wake_call("talk.wake.read")
    if drained_read.get("taken") is not False or drained_read.get("line") != "nothing due":
        abort(f"wake remained due after take on {step_tag}")
    if "takes" in drained_read and drained_read["takes"] is not None and drained_read["takes"] != expected_takes:
        abort(f"take count changed on read after take on {step_tag}")
    if expect_default:
        drained_take = wake_call("talk.wake.take")
        if drained_take.get("taken") is not False or drained_take.get("line") != "nothing due":
            abort(f"C5 wake was re-taken or remained due on {step_tag}")
        if "takes" in drained_take and drained_take["takes"] is not None and drained_take["takes"] != expected_takes:
            abort(f"C5 second take mutated take count on {step_tag}")

    # Run hook start with the winning selector and verify live opening turn and stand-in argv match.
    start_model = winning_selector
    hook_env = dict(os.environ)
    hook_env.update(
        {
            "ONEIRON_DOOR": seat_a,
            "ONEIRON_AS": key_p,
            "ONEIRON_PLACE": place_p,
            "ONEIRON_ROOM": room_p,
            "ONEIRON_SESSION": RESUME_HANDLE,
            "ONEIRON_HARNESS": HARNESS,
            "ONEIRON_MODEL": start_model,
        }
    )
    hs = subprocess.run(
        [program, "--as", key_p, "hook", "start", "--query", reason, "--session", RESUME_HANDLE],
        stdin=subprocess.DEVNULL,
        capture_output=True,
        text=True,
        env=hook_env,
        timeout=60,
    )
    if hs.returncode != 0 or not hs.stdout.startswith(f"the vault recalls for {lead_p} "):
        abort(f"hook start failed on {step_tag}")
    if POISON_FILE.exists():
        abort("wake reason was shell-parsed during hook start")

    turns_open = read_room_all(key_p, place_p, room_p)
    opening_harness, opening_model, opening_session = parse_opening_turn(turns_open)
    if opening_harness != HARNESS:
        abort(f"opening harness mismatch on {step_tag}")
    if opening_model != winning_selector or opening_model != start_model:
        abort(f"opening model did not match winning selector and start on {step_tag}")
    if opening_session != RESUME_HANDLE:
        abort(f"opening resume session mismatch on {step_tag}")

    cap_path = T / f"standin_{step_tag}.json"
    sh = subprocess.run(
        [
            "/usr/bin/python3",
            "-I",
            str(STANDIN_PATH),
            "--model",
            winning_selector,
            "--resume",
            RESUME_HANDLE,
            "--prompt",
            reason,
            "--out",
            str(cap_path),
        ],
        stdin=subprocess.DEVNULL,
        capture_output=True,
        text=True,
        env=hook_env,
        timeout=30,
    )
    if sh.returncode != 0 or not cap_path.is_file() or POISON_FILE.exists():
        abort(f"stand-in harness run failed on {step_tag}")
    cap = json.loads(cap_path.read_text(encoding="utf-8"))
    if (
        cap.get("model") != winning_selector
        or cap.get("model") != opening_model
        or cap.get("model") != start_model
        or cap.get("env_model") != winning_selector
        or cap.get("env_harness") != opening_harness
        or cap.get("resume") != RESUME_HANDLE
        or cap.get("env_session") != RESUME_HANDLE
        or cap.get("prompt") != reason
    ):
        abort(f"stand-in harness argv disagreed with winning selector, opening or start on {step_tag}")

    end_input = f"asked: {reason}\ndone and said: completed {step_tag} on {winning_selector}\n"
    he = subprocess.run(
        [program, "--as", key_p, "hook", "end", "--session", RESUME_HANDLE],
        input=end_input,
        capture_output=True,
        text=True,
        env=hook_env,
        timeout=60,
    )
    if he.returncode != 0 or POISON_FILE.exists():
        abort(f"hook end failed on {step_tag}")
    turns_closed = read_room_all(key_p, place_p, room_p)
    if any(isinstance(t, dict) and t.get("end") == "Incomplete" for t in turns_closed):
        abort(f"opening turn remained Incomplete after hook end on {step_tag}")

    return winning_selector, def_reason


# 5. Baseline wake on first entry (model-a), switch to second entry (model-b) with shell metachars, and switch back.
run_wake_turn(MODEL_A, MODEL_A, "baseline wake on model-a", False, 1, "base_a")

reason_b = f"$(touch {POISON_FILE}) ; 'quoted' $HOME"
run_wake_turn(MODEL_B, MODEL_B, reason_b, False, 2, "swap_b")
verify_ruling(ruling_note_id)
verify_identity(key_p, place_p, lead_p)

run_wake_turn(MODEL_A, MODEL_A, "return wake on model-a", False, 3, "back_a")
verify_ruling(ruling_note_id)
verify_identity(key_p, place_p, lead_p)

# 6. C5: unlisted entry defaults to first entry (taken once with explanation), invalid selector has distinct reason.
_, unlisted_reason = run_wake_turn(
    UNLISTED_ENTRY, MODEL_A, "unlisted entry fallback check", True, 4, "c5_unlisted"
)
_, invalid_reason = run_wake_turn(
    INVALID_ENTRY, MODEL_A, "invalid selector fallback check", True, 5, "c5_invalid"
)
if (
    not unlisted_reason
    or not invalid_reason
    or unlisted_reason == invalid_reason
    or unlisted_reason.lower() == "invalid"
    or invalid_reason.lower() == "unlisted"
):
    abort("C5 unlisted and invalid default reasons were missing, identical or swapped")

# 7. Inspect installed verbs for any optional account-lease read interface without failing when absent.
verbs_out, _ = door_call(door_a, None, "pack.list_verbs", None, None)
if not isinstance(verbs_out, list):
    abort("pack.list_verbs returned unexpected shape")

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
