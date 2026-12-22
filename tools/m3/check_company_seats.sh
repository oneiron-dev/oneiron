#!/usr/bin/env bash
# check_company_seats.sh: Verify Owner-signed child company birth with real Scope home room and
# Owner-signed root lead revision on a rooted scratch door (row company-signed-seat-and-home).
#   bash tools/m3/check_company_seats.sh
# Runs offline in a disposable temp vault, stops cleanly, and prints "company seats green" as its
# last line only on success.
set -euo pipefail
umask 077

HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
ROOT=$(cd "$HERE/../.." && pwd)
[ $# -eq 0 ] || { sed -n "2,/^[^#]/p" "$0" >&2; exit 2; }
exec < /dev/null

export CARGO_NET_OFFLINE=true
export CARGO_TERM_COLOR=never
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$ROOT/target}"
if [[ $CARGO_TARGET_DIR != /* ]]; then
  export CARGO_TARGET_DIR="$ROOT/$CARGO_TARGET_DIR"
fi

if [ -n "${M1_PROGRAM:-}" ] && [ -x "$M1_PROGRAM" ]; then
  ONEIRON="$M1_PROGRAM"
else
  BUILD_LOG=$(mktemp "${TMPDIR:-/tmp}/company-seats-build.XXXXXX")
  if ! ( cd "$ROOT" && cargo build --offline --locked -q -p host-home --bin oneiron ) >"$BUILD_LOG" 2>&1; then
    cat "$BUILD_LOG" >&2
    rm -f "$BUILD_LOG"
    exit 1
  fi
  rm -f "$BUILD_LOG" 
  ONEIRON="$CARGO_TARGET_DIR/debug/oneiron"
fi
[ -x "$ONEIRON" ] || { echo "company seats red: missing oneiron binary at $ONEIRON" >&2; exit 1; }

T=$(mktemp -d "${TMPDIR:-/tmp}/company-seats.XXXXXX")
DOOR_PID=""
OWNER_SOCK="$T/keys/door"
SEATS_SOCK="$T/seats.sock"

stop_door() {
  if [ -n "$DOOR_PID" ]; then
    ONEIRON_DOOR="$OWNER_SOCK" timeout 15 "$ONEIRON" stop >/dev/null 2>&1 || true
    local i
    for i in $(seq 1 40); do
      kill -0 "$DOOR_PID" 2>/dev/null || break
      sleep 0.25
    done
    kill "$DOOR_PID" 2>/dev/null || true
    wait "$DOOR_PID" 2>/dev/null || true
    DOOR_PID=""
  fi
}

cleanup() {
  stop_door
  rm -rf "$T"
}
trap cleanup EXIT

start_door() {
  ( cd "$T" && exec "$ONEIRON" run "$T/data" "$T/keys" --seats "$SEATS_SOCK" ) >> "$T/door.log" 2>&1 &
  DOOR_PID=$!
  local i
  for i in $(seq 1 120); do
    if [ -S "$OWNER_SOCK" ] && [ -S "$SEATS_SOCK" ] && ONEIRON_DOOR="$OWNER_SOCK" timeout 15 "$ONEIRON" status > "$T/status.json" 2>/dev/null; then
      return 0
    fi
    kill -0 "$DOOR_PID" 2>/dev/null || break
    sleep 0.25
  done
  echo "company seats red: door did not come up: $(head -c 400 "$T/door.log" 2>/dev/null || true)" >&2
  exit 1
}

oa() {
  ( cd "$T" && ONEIRON_DOOR="$OWNER_SOCK" timeout 60 "$ONEIRON" "$@" )
}

# 1. Make and start a rooted scratch vault with both Owner and Seats sockets.
( cd "$T" && "$ONEIRON" make "$T/data" "$T/keys" --first-person Owner --recovery-kit "$T/kit.txt" > "$T/make.out" 2>&1 )
grep -q "^made vault " "$T/make.out" || { echo "company seats red: make failed: $(cat "$T/make.out")" >&2; exit 1; }
start_door

# 2. Install notes pack and wait until notes.list is active.
oa install notes > "$T/install.notes"
notes_ready=0
for _ in $(seq 1 60); do
  if oa call notes.list "{\"kind\":null,\"tag\":null,\"about\":null,\"count\":null}" > "$T/notes.ready" 2>/dev/null \
     && python3 -I -c "import json, sys; d = json.load(open(sys.argv[1])); sys.exit(0 if d.get(\"answer\") == \"done\" else 1)" "$T/notes.ready"; then
    notes_ready=1
    break
  fi
  sleep 0.5
done
[ "$notes_ready" = 1 ] || { echo "company seats red: notes pack did not become active" >&2; exit 1; }

# 3. Run the end-to-end assertions in Python driving the real `oneiron` CLI.
python3 -I - "$ONEIRON" "$T" "$OWNER_SOCK" "$SEATS_SOCK" <<'PY'
import json
import os
import subprocess
import sys

oneiron, workdir, owner_sock, seats_sock = sys.argv[1:5]


def run_cli(sock, args, expect_ok=True):
    env = os.environ.copy()
    env["ONEIRON_DOOR"] = sock
    proc = subprocess.run(
        [oneiron, *args],
        cwd=workdir,
        env=env,
        capture_output=True,
        text=True,
        timeout=60,
    )
    if expect_ok and proc.returncode != 0:
        raise AssertionError(
            f"command {args!r} failed (rc={proc.returncode}): stdout={proc.stdout!r} stderr={proc.stderr!r}"
        )
    if not expect_ok and proc.returncode == 0:
        raise AssertionError(f"command {args!r} unexpectedly succeeded: stdout={proc.stdout!r}")
    data = json.loads(proc.stdout) if proc.stdout.strip() else {}
    return proc.returncode, data, proc.stderr


def owner_call(verb, call_args=None, place=None, args_raw=None, call_name=None, expect_done=True):
    cmd = ["call", verb]
    if call_args is not None:
        cmd.append(json.dumps(call_args, separators=(",", ":")))
    if place is not None:
        cmd.extend(["--place", json.dumps(place, separators=(",", ":"))])
    if args_raw is not None:
        cmd.extend(["--args-raw", args_raw])
    if call_name is not None:
        cmd.extend(["--call", call_name])
    rc, data, stderr = run_cli(owner_sock, cmd, expect_ok=expect_done)
    if expect_done:
        assert data.get("answer") == "done", f"{verb} did not answer done: {data!r}"
        return data["output"]
    return rc, data, stderr


def error_word(data):
    return (data.get("data") or {}).get("word")


# Verify vault is rooted and capture owner person id & commit seq.
_, status0, _ = run_cli(owner_sock, ["status"])
assert status0["rooted"] is True, f"vault is not rooted: {status0}"
owner_id = status0["first_person"]
assert isinstance(owner_id, str) and len(owner_id) == 66, f"bad owner id: {owner_id!r}"
commit0 = status0["commit"]

# A. `oneiron project-frame {}` -> root id & default place, no writes, no args_raw.
_, root_frame, _ = run_cli(owner_sock, ["project-frame", "{}"])
assert set(root_frame.keys()) == {"project", "place"}, f"unexpected keys in root frame: {root_frame}"
root_id = root_frame["project"]
root_place = root_frame["place"]
assert isinstance(root_id, str) and len(root_id) == 66
assert root_place["project"] == "Whole", f"root place must have Whole project axis: {root_place}"
_, status1, _ = run_cli(owner_sock, ["status"])
assert status1["commit"] == commit0, "project-frame {} must not write"

# Seat-side `project-frame` is refused.
_, seat_err, _ = run_cli(seats_sock, ["project-frame", "{}"], expect_ok=False)
assert error_word(seat_err) == "host.door_not_the_owners_side", f"unexpected seat error: {seat_err}"

# B. Admit two agents using real people.invite + people.accept.
def admit_agent(label):
    inv = owner_call(
        "people.invite",
        {"kind": "Agent", "label": label, "lasts": 86400000, "by_link": False, "asks_account": False},
    )
    owner_call("people.accept", {"invitation": inv["invitation"]})
    return inv["person"]


agent1 = admit_agent("child-lead-agent")
agent2 = admit_agent("root-lead-agent")
assert agent1 != agent2 and agent1 != owner_id and agent2 != owner_id

# C. Propose child project card under root in root's world, led by agent1.
card_id = owner_call(
    "project.propose",
    {
        "card": {
            "name": "atelier",
            "goal": {"goal": "build the craft", "why": None},
            "lead": agent1,
            "board": [owner_id],
            "members": [owner_id, agent1],
            "parents": [root_id],
            "world": root_place["world"],
            "slice": {"places": None, "powers": None},
        },
        "shown_to": owner_id,
    },
)

# D. `oneiron project-frame {card:ID}` -> child project, projected child place, signed args_raw.
_, card_frame, _ = run_cli(owner_sock, ["project-frame", json.dumps({"card": card_id})])
assert set(card_frame.keys()) == {"project", "place", "args_raw"}, f"unexpected card frame: {card_frame}"
child_id = card_frame["project"]
child_place = card_frame["place"]
start_args_raw = card_frame["args_raw"]
expected_child_place = dict(root_place)
expected_child_place["project"] = {"One": child_id}
assert child_place == expected_child_place, f"child place mismatch: {child_place} != {expected_child_place}"
assert owner_call("project.read_seats", child_id) is None, "project-frame card must not start child"
assert owner_call("scope.read_rooms") == [], "project-frame card must not create a room"

# Seat-side card frame request is refused.
_, seat_card_err, _ = run_cli(
    seats_sock, ["project-frame", json.dumps({"card": card_id})], expect_ok=False
)
assert error_word(seat_card_err) == "host.door_not_the_owners_side", f"unexpected seat card error: {seat_card_err}"

# No client can make a room at an unstarted project place.
_, pre_room_err, _ = owner_call("scope.make_room", None, place=child_place, expect_done=False)
assert error_word(pre_room_err) == "project.unknown_project", f"expected unknown_project: {pre_room_err}"

# E. Start child via `call project.start --args-raw HEX`.
started = owner_call("project.start", args_raw=start_args_raw, call_name="start-child-1")
assert started["project"] == child_id, f"started project mismatch: {started}"
home_room = started["home_room"]
assert isinstance(home_room, str) and len(home_room) == 66

# Repeated confirmation reports the same home room and keeps one room per place.
started_again = owner_call("project.start", args_raw=start_args_raw, call_name="start-child-2")
assert started_again == started, f"repeated start mismatch: {started_again} != {started}"

# A second room at the child place is refused.
_, dup_room_err, _ = owner_call("scope.make_room", None, place=child_place, expect_done=False)
assert error_word(dup_room_err) == "scope.place_has_a_room", f"expected place_has_a_room: {dup_room_err}"

# read_seats shows agent1 as lead and root as parent.
child_seats = owner_call("project.read_seats", child_id)
assert child_seats["lead"] == agent1, f"child lead mismatch: {child_seats}"
assert child_seats["parents"] == [root_id], f"child parents mismatch: {child_seats}"
assert owner_id in child_seats["board"], f"owner missing from child board: {child_seats}"

# F. Link the real home room to the child project and create a note at child_place.
linked = owner_call(
    "scope.link_room_project",
    {"room": home_room, "project": child_id},
    place=child_place,
)
assert linked == {"room": home_room, "project": child_id}, f"unexpected link output: {linked}"

note_created = owner_call(
    "notes.create",
    {
        "kind": "observation",
        "title": "atelier kickoff",
        "text": "child company note visible from default owner reads",
        "tags": ["company"],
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
    place=child_place,
)
note_id = note_created["note"]

# G. Owner default reads WITH NO --place list the real home room and its note (and no extra root room).
rooms = owner_call("scope.read_rooms")
assert len(rooms) == 1, f"expected exactly 1 room at default place, got {rooms}"
assert rooms[0]["room"] == home_room, f"listed room mismatch: {rooms}"
assert rooms[0]["place"] == child_place, f"listed room place mismatch: {rooms}"

notes = owner_call("notes.list", {"kind": None, "tag": None, "about": None, "count": None})
note_ids = [n["note"] for n in notes]
assert note_id in note_ids, f"created note {note_id} not in default notes.list: {notes}"

# H. Name agent2 root lead; verify project.read_root_lead, board preservation, and stale head rejection.
assert owner_call("project.read_root_lead") is None, "initial root lead should be null"

_, lead_frame, _ = run_cli(owner_sock, ["project-frame", json.dumps({"lead": agent2})])
assert set(lead_frame.keys()) == {"project", "place", "args_raw"}, f"unexpected lead frame: {lead_frame}"
assert lead_frame["project"] == root_id
assert lead_frame["place"] == root_place

# Draft a concurrent frame against the same old root head before applying agent2.
_, stale_frame, _ = run_cli(owner_sock, ["project-frame", json.dumps({"lead": agent1})])
assert owner_call("project.read_root_lead") is None, "project-frame lead must not mutate root"

owner_call(
    "project.revise",
    place=root_place,
    args_raw=lead_frame["args_raw"],
    call_name="revise-root-lead-agent2",
)
assert owner_call("project.read_root_lead") == agent2, "read_root_lead did not return agent2"
root_seats = owner_call("project.read_seats", root_id)
assert root_seats["lead"] == agent2, f"root lead mismatch: {root_seats}"
assert owner_id in root_seats["board"], f"owner not kept on root board: {root_seats}"

# Stale root head is refused and agent2 remains respected.
_, stale_err, _ = owner_call(
    "project.revise",
    place=root_place,
    args_raw=stale_frame["args_raw"],
    call_name="revise-root-lead-stale",
    expect_done=False,
)
assert error_word(stale_err) == "project.not_on_head", f"expected not_on_head for stale head: {stale_err}"
assert owner_call("project.read_root_lead") == agent2, "already named root lead must stay intact"

# Root revision created no extra house room.
rooms_after_root = owner_call("scope.read_rooms")
assert len(rooms_after_root) == 1 and rooms_after_root[0]["room"] == home_room

# Persist ids for the reopen check.
with open(os.path.join(workdir, "state.json"), "w") as f:
    json.dump(
        {
            "owner_id": owner_id,
            "root_id": root_id,
            "child_id": child_id,
            "child_place": child_place,
            "home_room": home_room,
            "note_id": note_id,
            "agent1": agent1,
            "agent2": agent2,
        },
        f,
    )
PY

# 4. Reopen the door and verify replay preserves the real room, note, child seats, and root lead.
stop_door
start_door

python3 -I - "$ONEIRON" "$T" "$OWNER_SOCK" <<'PY'
import json
import os
import subprocess
import sys

oneiron, workdir, owner_sock = sys.argv[1:4]
with open(os.path.join(workdir, "state.json")) as f:
    st = json.load(f)


def owner_call(verb, call_args=None):
    cmd = [oneiron, "call", verb]
    if call_args is not None:
        cmd.append(json.dumps(call_args, separators=(",", ":")))
    env = os.environ.copy()
    env["ONEIRON_DOOR"] = owner_sock
    proc = subprocess.run(cmd, cwd=workdir, env=env, capture_output=True, text=True, timeout=60)
    assert proc.returncode == 0, f"{verb} after reopen failed: {proc.stdout} {proc.stderr}"
    data = json.loads(proc.stdout)
    assert data.get("answer") == "done", f"{verb} after reopen not done: {data}"
    return data["output"]


assert owner_call("project.read_root_lead") == st["agent2"]
root_seats = owner_call("project.read_seats", st["root_id"])
assert root_seats["lead"] == st["agent2"]
assert st["owner_id"] in root_seats["board"]

child_seats = owner_call("project.read_seats", st["child_id"])
assert child_seats["lead"] == st["agent1"]
assert child_seats["parents"] == [st["root_id"]]

rooms = owner_call("scope.read_rooms")
assert len(rooms) == 1, f"expected 1 room after reopen, got {rooms}"
assert rooms[0]["room"] == st["home_room"]
assert rooms[0]["place"] == st["child_place"]

notes = owner_call("notes.list", {"kind": None, "tag": None, "about": None, "count": None})
assert st["note_id"] in [n["note"] for n in notes], f"note missing after reopen: {notes}"
PY

stop_door
echo "company seats green"
