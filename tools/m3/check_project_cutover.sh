#!/usr/bin/env bash
# check_project_cutover.sh: Verify one-command resident/company live address cutover and
# Orchestrator --root cutover on a single local rooted scratch vault (row resident-project-cutover).
#   [M1_PROGRAM=<oneiron>] bash tools/m3/check_project_cutover.sh
# Runs offline in a disposable temp vault, stops cleanly, and prints "resident cutover green"
# as its last line only on success.
set -euo pipefail
umask 077

HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
ROOT=$(cd "$HERE/../.." && pwd)
[ $# -eq 0 ] || { sed -n '2,/^[^#]/p' "$0" >&2; exit 2; }
exec < /dev/null

unset ONEIRON_DOOR ONEIRON_SEATS ONEIRON_AS ONEIRON_PLACE ONEIRON_ROOM ONEIRON_SESSION ONEIRON_TABLE ONEIRON_MODEL ONEIRON_HARNESS

export CARGO_NET_OFFLINE=true
export CARGO_TERM_COLOR=never
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$ROOT/target}"
if [[ $CARGO_TARGET_DIR != /* ]]; then
  export CARGO_TARGET_DIR="$ROOT/$CARGO_TARGET_DIR"
fi

if [ -n "${M1_PROGRAM:-}" ] && [ -x "$M1_PROGRAM" ]; then
  ONEIRON="$M1_PROGRAM"
else
  BUILD_LOG=$(mktemp "${TMPDIR:-/tmp}/project-cutover-build.XXXXXX")
  if ! ( cd "$ROOT" && cargo build --offline --locked -j 2 -q -p host-home --bin oneiron ) >"$BUILD_LOG" 2>&1; then
    cat "$BUILD_LOG" >&2
    rm -f "$BUILD_LOG"
    exit 1
  fi
  rm -f "$BUILD_LOG"
  ONEIRON="$CARGO_TARGET_DIR/debug/oneiron"
fi
[ -x "$ONEIRON" ] || { echo "resident cutover red: missing oneiron binary at $ONEIRON" >&2; exit 1; }

T=$(mktemp -d "${TMPDIR:-/tmp}/project-cutover.XXXXXX")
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
  echo "resident cutover red: door did not come up: $(head -c 400 "$T/door.log" 2>/dev/null || true)" >&2
  exit 1
}

oa() {
  ( cd "$T" && env -i PATH="$PATH" ONEIRON_DOOR="$OWNER_SOCK" timeout 60 "$ONEIRON" "$@" )
}

# 1. Make and start a single local rooted scratch vault with both Owner and Seats sockets.
( cd "$T" && "$ONEIRON" make "$T/data" "$T/keys" --first-person Owner --recovery-kit "$T/kit.txt" > "$T/make.out" 2>&1 )
grep -q "^made vault " "$T/make.out" || { echo "resident cutover red: make failed: $(cat "$T/make.out")" >&2; exit 1; }
start_door

# 2. Install notes and talk packs and wait until both are active.
for pack in notes talk; do
  oa install "$pack" > "$T/install.$pack"
done
ready=0
for _ in $(seq 1 60); do
  if oa call pack.list_verbs null > "$T/verbs.json" 2>/dev/null \
     && python3 -I -c '
import json, sys
out = json.load(open(sys.argv[1]))
verbs = {v["name"] for v in (out.get("output") or []) if isinstance(v, dict)}
need = {"notes.list", "notes.create", "notes.brief.view", "notes.archived.view", "talk.read.room", "talk.turn.post", "talk.wake.read", "talk.wake.take"}
sys.exit(0 if need <= verbs else 1)
' "$T/verbs.json"; then
    ready=1
    break
  fi
  sleep 0.5
done
[ "$ready" = 1 ] || { echo "resident cutover red: notes/talk packs did not become active" >&2; exit 1; }

# 3. Run the public cutover acceptance checks and all builder tests in Python.
python3 -I - "$ROOT" "$ONEIRON" "$T" "$OWNER_SOCK" "$SEATS_SOCK" <<'PY'
import json
import os
from pathlib import Path
import secrets
import shutil
import stat
import subprocess
import sys
import time

ROOT, ONEIRON, WORK, OWNER_SOCK, SEATS_SOCK = sys.argv[1:6]
ROOT_PATH = Path(ROOT)
WORK_PATH = Path(WORK)
FA = WORK_PATH / "attach"
FA.mkdir(mode=0o700, parents=True, exist_ok=True)

sys.path.insert(0, str(ROOT_PATH / "kits" / "resident"))
sys.path.insert(0, str(ROOT_PATH / "kits" / "claude"))
sys.path.insert(0, str(ROOT_PATH / "tools" / "m3"))

import address  # noqa: E402
import install as claude_install  # noqa: E402
import rehome_resident  # noqa: E402


def clean_env(door_sock: str) -> dict[str, str]:
    return {"PATH": os.environ.get("PATH", "/usr/bin:/bin"), "ONEIRON_DOOR": door_sock}


def run_cli(door_sock: str, args: list[str], *, stdin_text: str | None = None, expect_ok: bool = True):
    proc = subprocess.run(
        [ONEIRON, *args],
        input=stdin_text,
        cwd=WORK,
        env=clean_env(door_sock),
        capture_output=True,
        text=True,
        timeout=90,
        check=False,
    )
    if expect_ok and proc.returncode != 0:
        raise AssertionError(
            f"CLI {args!r} failed (rc={proc.returncode}): out={proc.stdout!r} err={proc.stderr!r}"
        )
    if not expect_ok and proc.returncode == 0:
        raise AssertionError(f"CLI {args!r} unexpectedly succeeded: out={proc.stdout!r}")
    data = json.loads(proc.stdout) if proc.stdout.strip() else {}
    return proc.returncode, data, proc.stderr


def owner_call(verb: str, args=None, *, place=None, args_raw=None, call_name=None, expect_done=True):
    cmd = ["call", verb]
    if place is not None:
        cmd.extend(["--place", address.canonical_place_json(place)])
    if call_name is not None:
        cmd.extend(["--call", call_name])
    stdin_text = None
    if args_raw is not None:
        cmd.extend(["--args-raw", args_raw])
    else:
        cmd.append("--args-stdin")
        stdin_text = json.dumps(args, separators=(",", ":"))
    rc, data, stderr = run_cli(OWNER_SOCK, cmd, stdin_text=stdin_text, expect_ok=expect_done)
    if expect_done:
        assert data.get("answer") == "done", f"{verb} did not answer done: {data!r}"
        return data["output"]
    return rc, data, stderr


def seat_call(key_dir: Path, verb: str, args=None, *, place=None, call_name=None, confirm_if_held=False, expect_done=True):
    cmd = ["--as", str(key_dir), "call", verb]
    if place is not None:
        cmd.extend(["--place", address.canonical_place_json(place)])
    if call_name is not None:
        cmd.extend(["--call", call_name])
    cmd.append("--args-stdin")
    stdin_text = json.dumps(args, separators=(",", ":"))
    rc, data, stderr = run_cli(SEATS_SOCK, cmd, stdin_text=stdin_text, expect_ok=expect_done)
    if confirm_if_held and data.get("answer") == "held":
        confirm_held(data)
        for _ in range(30):
            rc, data, stderr = run_cli(SEATS_SOCK, cmd, stdin_text=stdin_text, expect_ok=expect_done)
            if data.get("answer") == "done":
                break
            time.sleep(0.2)
    if expect_done:
        assert data.get("answer") == "done", f"seat {verb} did not answer done: {data!r}"
        return data["output"]
    return rc, data, stderr


def confirm_held(envelope: dict) -> None:
    ask_id = None
    for entry in (envelope.get("receipt") or {}).get("changed") or []:
        if isinstance(entry, dict) and entry.get("table") == "checkin.ask" and isinstance(entry.get("key"), list):
            ask_id = bytes(entry["key"]).hex()
            break
    assert ask_id, f"held envelope lacked checkin.ask id: {envelope!r}"
    asks = owner_call("checkin.open_asks", None)
    effect = None
    for item in asks:
        if isinstance(item, dict) and item.get("ask") == ask_id:
            effect = item.get("effect")
            break
    assert effect, f"open ask {ask_id} not found in {asks!r}"
    owner_call(
        "checkin.answer",
        {"ask": ask_id, "reply": "ApproveOnce", "proof": "ConfirmByHand", "effect": effect},
    )


def new_world_place() -> dict:
    _, out, _ = run_cli(OWNER_SOCK, ["id"])
    return address.normalize_place(out)


_, status0, _ = run_cli(OWNER_SOCK, ["status"])
assert status0["rooted"] is True
OWNER = status0["first_person"]
VAULT_SHORT = status0["vault"][:12]
MACHINE = status0["machine"]
_, root_frame, _ = run_cli(OWNER_SOCK, ["project-frame", "{}"])
ROOT_ID = root_frame["project"]
ROOT_PLACE = address.normalize_place(root_frame["place"])


def admit_with_key(label: str, key_dir: Path | None) -> str:
    inv = owner_call(
        "people.invite",
        {"kind": "Agent", "label": label, "lasts": 86400000, "by_link": False, "asks_account": False},
    )
    person = inv["person"]
    owner_call("people.accept", {"invitation": inv["invitation"]})
    owner_call("machine.name_agent", {"agent": person, "machine": MACHINE, "moved_from": None})
    if key_dir is not None:
        _, kout, _ = run_cli(OWNER_SOCK, ["key", "new", str(key_dir), "--person", person])
        os.chmod(key_dir, 0o700)
        call_name = f"enrol-{label}-{person[:12]}"
        _, env_doc, _ = run_cli(
            OWNER_SOCK,
            ["call", "people.enrol_key", "--call", call_name, "--args-raw", kout["args_raw"]],
        )
        if env_doc.get("answer") == "held":
            confirm_held(env_doc)
            for _ in range(30):
                _, env_doc, _ = run_cli(
                    OWNER_SOCK,
                    ["call", "people.enrol_key", "--call", call_name, "--args-raw", kout["args_raw"]],
                )
                if env_doc.get("answer") == "done":
                    break
                time.sleep(0.2)
        assert env_doc.get("answer") == "done", f"enrol_key failed for {label}: {env_doc!r}"
    return person


def give_member(person: str, place: dict) -> str:
    _, data, _ = run_cli(
        OWNER_SOCK,
        ["call", "grant.give_role", "--args-stdin"],
        stdin_text=json.dumps({"holder": {"kind": "Person", "id": person}, "role": "member", "reach": {"At": place}}),
    )
    assert data.get("answer") == "done", f"grant.give_role failed: {data!r}"
    for entry in data["receipt"]["changed"]:
        if entry["table"] == "grant.grant":
            return bytes(entry["key"]).hex()
    raise AssertionError(f"no grant id in receipt: {data!r}")


def give_powers(person: str, place: dict, powers: list[str], *, line_maxima: dict | None = None) -> str:
    _, data, _ = run_cli(
        OWNER_SOCK,
        ["call", "grant.give", "--args-stdin"],
        stdin_text=json.dumps(
            {
                "holder": {"kind": "Person", "id": person},
                "role": None,
                "powers": powers,
                "reach": {"At": place},
                "kind": "Ordinary",
                "line_maxima": line_maxima or {},
                "widens": None,
            }
        ),
    )
    assert data.get("answer") == "done", f"grant.give failed: {data!r}"
    for entry in data["receipt"]["changed"]:
        if entry["table"] == "grant.grant":
            return bytes(entry["key"]).hex()
    raise AssertionError(f"no grant id in receipt: {data!r}")


def register_kind(place: dict, kind: str, level: str = "vault") -> None:
    owner_call(
        "notes.kind.register",
        {
            "kind": kind,
            "name": kind.title(),
            "extraction": "allowed",
            "level": level,
            "retention": "durable",
            "archive_after_days": None,
        },
        place=place,
    )


def create_note(key_dir: Path | None, place: dict, kind: str, title: str, text: str, *, tags=(), overrides=None) -> str:
    ov = {"extraction": None, "level": None, "retention": None, "archive_after_days": None}
    if overrides:
        ov.update(overrides)
    args = {
        "kind": kind,
        "title": title,
        "text": text,
        "tags": list(tags),
        "about": [],
        "overrides": ov,
        "source": "Observed",
        "written_from": [],
        "origin": None,
    }
    out = owner_call("notes.create", args, place=place) if key_dir is None else seat_call(key_dir, "notes.create", args, place=place)
    return out["note"]


_AUTO_HEAD = object()


def post_turn(key_dir: Path | None, place: dict, room: str, text: str, *, verb: str = "talk.turn.post", head=_AUTO_HEAD, confirm_if_held: bool = False) -> str:
    if head is _AUTO_HEAD:
        if verb == "talk.turn.post":
            head = owner_call("talk.read.room", {"room": room, "after": None, "rows": 1}, place=place)["head"]
        else:
            head = None
    args = {
        "placing": {
            "room": room,
            "thread": None,
            "head": head,
            "answers": None,
            "addressed": [],
            "once_for": None,
            "continues": None,
            "regenerates": None,
            "started_session": None,
        },
        "parts": [{"text": text, "quote": None}],
        "end": "Complete",
    }
    if key_dir is None:
        out = owner_call(verb, args, place=place)
    else:
        cname = f"post-{secrets.token_hex(8)}" if confirm_if_held else None
        out = seat_call(key_dir, verb, args, place=place, call_name=cname, confirm_if_held=confirm_if_held)
    return out["turn"]


def run_cutover_cli(record_path: Path, *, root: bool = False, expect_ok: bool = True):
    cmd = ["python3", "-I", str(ROOT_PATH / "tools" / "m3" / "rehome_resident.py"), "--record", str(record_path)]
    if root:
        cmd.append("--root")
    env = {
        "PATH": os.environ.get("PATH", "/usr/bin:/bin"),
        "ONEIRON_PROGRAM": ONEIRON,
        "ONEIRON_DOOR": OWNER_SOCK,
        "ONEIRON_SEATS": SEATS_SOCK,
    }
    proc = subprocess.run(cmd, cwd=ROOT, env=env, capture_output=True, text=True, timeout=180, check=False)
    if expect_ok and proc.returncode != 0:
        raise AssertionError(
            f"rehome_resident.py failed (rc={proc.returncode}): out={proc.stdout!r} err={proc.stderr!r}"
        )
    if not expect_ok and proc.returncode == 0:
        raise AssertionError(f"rehome_resident.py unexpectedly succeeded: out={proc.stdout!r}")
    if expect_ok:
        lines = [l for l in proc.stdout.splitlines() if l.strip()]
        assert len(lines) == 1, f"expected exactly 1 JSON line on stdout, got {lines!r}"
        return json.loads(lines[0])
    return proc.returncode, proc.stdout, proc.stderr


def run_wake(verb: str, place: dict, *rest: str, door_sock: str = OWNER_SOCK, as_key: Path | None = None, expect_ok: bool = True):
    env = {
        "PATH": os.environ.get("PATH", "/usr/bin:/bin"),
        "ONEIRON_PROGRAM": ONEIRON,
        "ONEIRON_DOOR": door_sock,
    }
    if as_key is not None:
        env["ONEIRON_AS"] = str(as_key)
    proc = subprocess.run(
        ["bash", str(ROOT_PATH / "tools" / "m3" / "company_wake.sh"), verb, address.canonical_place_json(place), *rest],
        cwd=ROOT,
        env=env,
        capture_output=True,
        text=True,
        timeout=60,
        check=False,
    )
    if expect_ok and proc.returncode != 0:
        raise AssertionError(f"company_wake.sh {verb} failed: out={proc.stdout!r} err={proc.stderr!r}")
    return proc.returncode, proc.stdout.strip(), proc.stderr.strip()


def people_count() -> int:
    return len(owner_call("people.read", None)["people"])


# Pre-populate the house room at root_place with pre-existing Owner content so we prove
# pre-existing house rows are never counted in moved material.
HOUSE_ROOM = owner_call("scope.make_room", None, place=ROOT_PLACE)
PRE_HOUSE_NOTE = create_note(None, ROOT_PLACE, "observation", "House bulletin", "Pre-existing house bulletin at root.")
PRE_HOUSE_TURN = post_turn(None, ROOT_PLACE, HOUSE_ROOM, "Welcome to the house room (pre-existing).")


# ==============================================================================
# CASE 1: Public MUST PROVE — Legacy resident cutover + archived note + wake-taken
#         + pause + Owner default read + kit/indexes + completed repeat
# ==============================================================================
atelier_key = FA / "lead-atelier"
atelier = admit_with_key("atelier", atelier_key)
old_place_1 = new_world_place()
old_room_1 = owner_call("scope.make_room", None, place=old_place_1)
owner_call(
    "scope.add_to_room",
    {"room": old_room_1, "who": atelier, "history": "Full", "role": None},
    place=old_place_1,
)
g1_member = give_member(atelier, old_place_1)
g1_extra = give_powers(atelier, old_place_1, ["notes.seal"], line_maxima={"01" + secrets.token_hex(32): 500})
table_place_1 = new_world_place()
give_member(atelier, table_place_1)

for k, lvl in (("plan", "vault"), ("decision", "vault"), ("result", "vault"), ("memory", "writer_only"), ("aside", "explicit_only")):
    register_kind(old_place_1, k, lvl)

n1_a = create_note(atelier_key, old_place_1, "observation", "Daily count", "Twelve crates of quince in north shed.", tags=["orchard"])
n1_b = create_note(atelier_key, old_place_1, "observation", "Daily count", "Draft count before revision.", tags=["orchard"])
v_b = seat_call(atelier_key, "notes.brief.view", {"note": n1_b}, place=old_place_1)
seat_call(
    atelier_key,
    "memory.edit_document",
    {"entity": n1_b, "at": v_b["note"]["pin"], "replace": "Nine crates of medlar after Tuesday recount.", "source": "Observed", "written_from": []},
    place=old_place_1,
)
n1_priv = create_note(atelier_key, old_place_1, "memory", "Private ledger", "Resident writer-only private memo.")
n1_aside = create_note(atelier_key, old_place_1, "aside", "Named kind note", "Only returned when kind=aside is asked.")
n1_plan = create_note(atelier_key, old_place_1, "plan", "handover: HANDOVER.md, carried in at the move", "Continue orchard audit on child project.")
n1_arch = create_note(atelier_key, old_place_1, "observation", "Archived autumn note", "Laid by before cutover, must stay archived.")
seat_call(atelier_key, "notes.archive", {"note": n1_arch}, place=old_place_1)

t1_hist = post_turn(None, old_place_1, old_room_1, "ORDER-001.md: historic carried letter from Owner.")
t1_lead = post_turn(atelier_key, old_place_1, old_room_1, "Atelier acknowledged historic letter and prepared cutover.")

n1_taken = create_note(None, old_place_1, "observation", "history carried at the move", t1_hist, tags=["wake-taken"])
n1_pause = create_note(None, old_place_1, "observation", "paused", "the Owner paused the lead", tags=["wake-pause"])

old_seat_1 = WORK_PATH / "seats" / "atelier-old"
new_seat_1 = WORK_PATH / "seats" / "atelier-new"
mem_dir_1 = WORK_PATH / "seats" / "atelier-mem"
for d in (old_seat_1, new_seat_1 / ".oneiron", mem_dir_1):
    d.mkdir(mode=0o700, parents=True, exist_ok=True)

initial_kit_1 = address.render_kit(
    name="atelier",
    program=ONEIRON,
    key=str(atelier_key),
    seat_door=SEATS_SOCK,
    place=old_place_1,
    room=old_room_1,
    lead=atelier,
    owner=OWNER,
    vault_short=VAULT_SHORT,
    harness="claude-code",
    model="test-model-alpha",
    table=address.canonical_place_json(table_place_1),
)
(new_seat_1 / ".oneiron" / "kit.txt").write_text(initial_kit_1, encoding="utf-8")
os.chmod(new_seat_1 / ".oneiron" / "kit.txt", 0o600)

rec1_path = FA / "lead-atelier.made"
rec1_path.write_text(
    "\n".join(
        [
            "company=atelier",
            f"person={atelier}",
            f"place={address.canonical_place_json(old_place_1)}",
            f"room={old_room_1}",
            "made_at=2026-12-01 09:00:00",
            f"table={address.canonical_place_json(table_place_1)}",
            f"old_seat={old_seat_1}",
            f"new_seat={new_seat_1}",
            f"memory_folder={mem_dir_1}",
            "moved_at=1700000000000",
            f"handover={n1_plan} HANDOVER.md",
            f"carried={t1_hist} ORDER-001.md:0123456789abcdef",
            f"carried={n1_arch} ARCHIVED.md:fedcba9876543210",
            f"held={n1_taken} resident-taken 1",
            f"held={n1_pause} pause paused",
        ]
    )
    + "\n",
    encoding="utf-8",
)
os.chmod(rec1_path, 0o600)
(FA / "places").write_text(address.canonical_place_json(old_place_1) + "\n", encoding="utf-8")
(FA / "rooms").write_text(f"{old_room_1} {address.canonical_place_json(old_place_1)}\n", encoding="utf-8")

people_before_1 = people_count()
counts_1 = run_cutover_cli(rec1_path)
assert people_count() == people_before_1, "cutover must not invite any fresh person"
assert counts_1 == {"before": {"notes": 7, "turns": 2, "grants": 2}, "after": {"notes": 7, "turns": 2, "grants": 2}}, (
    f"unexpected Case 1 counts: {counts_1!r}"
)

rec1_after = address.parse_made(rec1_path)
assert rec1_after.company == "atelier" and rec1_after.person == atelier
assert rec1_after.project and rec1_after.project != ROOT_ID
assert rec1_after.place["world"] == ROOT_PLACE["world"]
assert rec1_after.place["project"] == {"One": rec1_after.project}
assert rec1_after.table == address.canonical_place_json(table_place_1)
assert rec1_after.old_seat == str(old_seat_1) and rec1_after.new_seat == str(new_seat_1)
assert rec1_after.memory_folders == [str(mem_dir_1)] and rec1_after.moved_at == "1700000000000"
assert not (FA / ".stages" / "atelier.stages").exists(), "company_home stages file should be cleaned after publication"

# Verify child project seats: same Person on child lead seat, root parent, Owner on board.
child_seats_1 = owner_call("project.read_seats", rec1_after.project)
assert child_seats_1["lead"] == atelier
assert ROOT_ID in child_seats_1["parents"]
assert OWNER in child_seats_1["board"]

# Verify private move record holds old & new addresses and all id maps.
move1_path = address.move_record_path(rec1_path)
assert stat.S_IMODE(move1_path.stat().st_mode) == 0o600
move1 = json.loads(move1_path.read_text(encoding="utf-8"))
assert move1["stage"] == "published"
assert address.same_place(move1["old"]["place"], old_place_1) and move1["old"]["room"] == old_room_1
assert address.same_place(move1["new"]["place"], rec1_after.place) and move1["new"]["room"] == rec1_after.room
assert len(move1["maps"]["notes"]) == 7
assert set(move1["maps"]["archived_notes"].keys()) == {n1_arch}
assert len(move1["maps"]["turns"]) == 2
assert set(move1["maps"]["grants"].keys()) == {g1_member, g1_extra}

# Verify translated ids in lead-atelier.made.
made1_text = rec1_path.read_text(encoding="utf-8")
assert f"handover={move1['maps']['notes'][n1_plan]} HANDOVER.md" in made1_text
assert f"carried={move1['maps']['turns'][t1_hist]} ORDER-001.md:0123456789abcdef" in made1_text
assert f"carried={move1['maps']['archived_notes'][n1_arch]} ARCHIVED.md:fedcba9876543210" in made1_text
assert f"held={move1['maps']['notes'][n1_taken]} resident-taken 1" in made1_text
assert f"held={move1['maps']['notes'][n1_pause]} pause paused" in made1_text
assert made1_text.count("\nplace=") + (1 if made1_text.startswith("place=") else 0) == 1
assert made1_text.count("\nroom=") + (1 if made1_text.startswith("room=") else 0) == 1
assert made1_text.count("\nproject=") + (1 if made1_text.startswith("project=") else 0) == 1

# Verify regenerated active kit points to project room, preserves harness/model/table, never names Owner door,
# and parses cleanly via kits/claude/install.py.
kit1_path = new_seat_1 / ".oneiron" / "kit.txt"
kit1_text = kit1_path.read_text(encoding="utf-8")
assert OWNER_SOCK not in kit1_text, "seat kit must never name Owner socket"
prog_k, hooks_k, _, _ = claude_install.read_kit(kit1_path)
assert prog_k == ONEIRON
assert address.same_place(hooks_k["ONEIRON_PLACE"], rec1_after.place)
assert hooks_k["ONEIRON_ROOM"] == rec1_after.room
assert hooks_k["ONEIRON_HARNESS"] == "claude-code"
assert hooks_k["ONEIRON_MODEL"] == "test-model-alpha"
assert address.same_place(hooks_k["ONEIRON_TABLE"], table_place_1)

# Verify places & rooms indexes keep old and include new.
places_lines = (FA / "places").read_text(encoding="utf-8").splitlines()
rooms_lines = (FA / "rooms").read_text(encoding="utf-8").splitlines()
assert address.canonical_place_json(old_place_1) in places_lines
assert address.canonical_place_json(rec1_after.place) in places_lines
assert f"{old_room_1} {address.canonical_place_json(old_place_1)}" in rooms_lines
assert f"{rec1_after.room} {address.canonical_place_json(rec1_after.place)}" in rooms_lines

# Independent reads at both addresses: words survive at both, archived note stays archived,
# Owner sees new note and room by default (no --place), old grants not revoked, member given once.
for old_nid, expected_words in (
    (n1_a, "Twelve crates of quince in north shed."),
    (n1_b, "Nine crates of medlar after Tuesday recount."),
    (n1_priv, "Resident writer-only private memo."),
    (n1_aside, "Only returned when kind=aside is asked."),
):
    new_nid = move1["maps"]["notes"][old_nid]
    old_v = seat_call(atelier_key, "notes.brief.view", {"note": old_nid}, place=old_place_1)
    new_v = seat_call(atelier_key, "notes.brief.view", {"note": new_nid}, place=rec1_after.place)
    assert old_v["text"] == expected_words and new_v["text"] == expected_words

new_arch_id = move1["maps"]["archived_notes"][n1_arch]
assert seat_call(atelier_key, "notes.archived.view", {"note": n1_arch}, place=old_place_1)["text"] == "Laid by before cutover, must stay archived."
assert seat_call(atelier_key, "notes.archived.view", {"note": new_arch_id}, place=rec1_after.place)["text"] == "Laid by before cutover, must stay archived."
live_new_ids = {n["note"] for n in seat_call(atelier_key, "notes.list", {}, place=rec1_after.place)}
assert new_arch_id not in live_new_ids, "archived note must never appear in live list"

default_owner_notes = {n["note"] for n in owner_call("notes.list", {"kind": None, "tag": None, "about": None, "count": None})}
assert move1["maps"]["notes"][n1_a] in default_owner_notes
assert move1["maps"]["notes"][n1_b] in default_owner_notes
assert n1_a not in default_owner_notes, "old world note should not appear in default root reads"
default_owner_rooms = {r["room"] for r in owner_call("scope.read_rooms", None)}
assert rec1_after.room in default_owner_rooms

# Verify old grants still standing and new member role was given once (not duplicated).
all_grants_after_1 = owner_call("grant.show", None)["grants"]
standing_old_1 = [g for g, s in all_grants_after_1 if s == "Standing" and g.get("reach") == {"At": old_place_1}]
standing_new_1 = [g for g, s in all_grants_after_1 if s == "Standing" and g.get("reach") == {"At": rec1_after.place}]
assert {g["id"] for g in standing_old_1} == {g1_member, g1_extra}
assert len(standing_new_1) == 2
assert sum(1 for g in standing_new_1 if g.get("role") == "member") == 1

# Verify pause stays effective at destination, translated wake-taken suppresses migrated history before
# first poll, and a new live arrival wakes immediately.
_, wline_paused, _ = run_wake("read", rec1_after.place, rec1_after.room, atelier)
assert wline_paused == "paused", f"expected paused at new address, got {wline_paused!r}"
run_wake("resume", rec1_after.place)
_, wline_after_resume, _ = run_wake("read", rec1_after.place, rec1_after.room, atelier)
assert wline_after_resume == "nothing due", (
    f"migrated carried turn should be suppressed by translated wake-taken, got {wline_after_resume!r}"
)
post_turn(None, rec1_after.place, rec1_after.room, "Fresh post-cutover live arrival from Owner.")
_, wline_live, _ = run_wake("read", rec1_after.place, rec1_after.room, atelier)
assert wline_live == "due now: an answer in the room", f"new live arrival should wake immediately, got {wline_live!r}"

# Completed repeat finds the exact same target and makes no duplicate project/rows.
counts_1_repeat = run_cutover_cli(rec1_path)
assert counts_1_repeat == counts_1, f"repeat counts differed: {counts_1_repeat} != {counts_1}"
rec1_repeat = address.parse_made(rec1_path)
assert rec1_repeat.project == rec1_after.project and rec1_repeat.room == rec1_after.room
assert address.same_place(rec1_repeat.place, rec1_after.place)
print("passed: case 1 legacy resident cutover, archived note, wake/pause, default Owner reads, and completed repeat")


# ==============================================================================
# CASE 2: Public --root on second named agent (no private history -> root directly)
# ==============================================================================
orch_clean_key = FA / "lead-orch_clean"
orch_clean = admit_with_key("orch_clean", orch_clean_key)
old_place_2 = new_world_place()
old_room_2 = owner_call("scope.make_room", None, place=old_place_2)
owner_call(
    "scope.add_to_room",
    {"room": old_room_2, "who": orch_clean, "history": "Full", "role": None},
    place=old_place_2,
)
new_seat_2 = WORK_PATH / "seats" / "orch-clean-new"
(new_seat_2 / ".oneiron").mkdir(mode=0o700, parents=True, exist_ok=True)
(new_seat_2 / ".oneiron" / "kit.txt").write_text(
    address.render_kit(
        name="orch_clean",
        program=ONEIRON,
        key=str(orch_clean_key),
        seat_door=SEATS_SOCK,
        place=old_place_2,
        room=old_room_2,
        lead=orch_clean,
        owner=OWNER,
        vault_short=VAULT_SHORT,
        harness="antigravity",
        model="test-orch-model",
    ),
    encoding="utf-8",
)
rec2_path = FA / "lead-orch_clean.made"
rec2_path.write_text(
    "\n".join(
        [
            "company=orch_clean",
            f"person={orch_clean}",
            f"place={address.canonical_place_json(old_place_2)}",
            f"room={old_room_2}",
            "made_at=2026-12-01 09:30:00",
            f"new_seat={new_seat_2}",
        ]
    )
    + "\n",
    encoding="utf-8",
)
os.chmod(rec2_path, 0o600)

rooms_before_2 = {r["room"] for r in owner_call("scope.read_rooms", None)}
counts_2 = run_cutover_cli(rec2_path, root=True)
assert counts_2 == {"before": {"notes": 0, "turns": 0, "grants": 0}, "after": {"notes": 0, "turns": 0, "grants": 0}}, (
    f"unexpected Case 2 counts (pre-existing house rows must not be counted): {counts_2!r}"
)
assert owner_call("project.read_root_lead", None) == orch_clean
root_seats_2 = owner_call("project.read_seats", ROOT_ID)
assert root_seats_2["lead"] == orch_clean and OWNER in root_seats_2["board"]
rooms_after_2 = {r["room"] for r in owner_call("scope.read_rooms", None)}
assert rooms_after_2 == rooms_before_2, f"clean --root must use root directly without extra rooms: {rooms_after_2 - rooms_before_2}"

rec2_after = address.parse_made(rec2_path)
assert rec2_after.project == ROOT_ID and address.same_place(rec2_after.place, ROOT_PLACE) and rec2_after.room == HOUSE_ROOM
assert rec2_after.work_place is None and rec2_after.work_room is None

# Read back lasting root place/room and preserved harness/model from active kit.
kit2_text = (new_seat_2 / ".oneiron" / "kit.txt").read_text(encoding="utf-8")
assert address.canonical_place_json(ROOT_PLACE) in kit2_text
assert HOUSE_ROOM in kit2_text
assert "test-orch-model" in kit2_text and "antigravity" in kit2_text
assert OWNER_SOCK not in kit2_text

# Verify orch_clean can read and speak in house room, is refused member access to atelier's child company,
# and atelier was NOT added to house_room automatically.
assert len(seat_call(orch_clean_key, "talk.read.room", {"room": HOUSE_ROOM, "after": None, "rows": None}, place=ROOT_PLACE)["turns"]) >= 1
post_turn(orch_clean_key, ROOT_PLACE, HOUSE_ROOM, "Orchestrator reporting from the root house room.", confirm_if_held=True)
rc_deny, _, _ = seat_call(orch_clean_key, "notes.list", {}, place=rec1_after.place, expect_done=False)
assert rc_deny != 0, "root orchestrator must NOT hold a member Grant over child companies"
house_roster = owner_call("scope.read_roster", {"of": HOUSE_ROOM, "within": {"from": None, "until": None}, "labels": False}, place=ROOT_PLACE)
house_in = {m["who"] for m in house_roster["members"] if m["in_now"]}
assert orch_clean in house_in and atelier not in house_in, "other leads join the house only when named by Owner"
print("passed: case 2 --root clean Orchestrator lands directly at root, kit reads back root place/room, no child company")


# ==============================================================================
# CASE 3: Builder's own — Orchestrator moving from a private room with history & helper
# ==============================================================================
orch_priv_key = FA / "lead-orch_priv"
orch_priv = admit_with_key("orch_priv", orch_priv_key)
helper_key = FA / "helper-orch_priv"
helper = admit_with_key("helper-orch_priv", helper_key)
old_place_3 = new_world_place()
old_room_3 = owner_call("scope.make_room", None, place=old_place_3)
for who in (orch_priv, helper):
    owner_call("scope.add_to_room", {"room": old_room_3, "who": who, "history": "Full", "role": None}, place=old_place_3)
    give_member(who, old_place_3)
register_kind(old_place_3, "memory", "writer_only")

n3_pub = create_note(orch_priv_key, old_place_3, "observation", "Private room plan", "Orchestrator private workspace roadmap.")
n3_priv = create_note(orch_priv_key, old_place_3, "memory", "Orch private note", "Only orch_priv reads this writer_only note.")
n3_helper = create_note(helper_key, old_place_3, "memory", "Helper private note", "Only helper reads this writer_only note.")
t3_owner = post_turn(None, old_place_3, old_room_3, "Owner private instruction for orchestrator.")
t3_orch = post_turn(orch_priv_key, old_place_3, old_room_3, "Orchestrator private reply before root cutover.")
t3_helper = post_turn(helper_key, old_place_3, old_room_3, "Helper private analysis before root cutover.")

new_seat_3 = WORK_PATH / "seats" / "orch-priv-new"
(new_seat_3 / ".oneiron").mkdir(mode=0o700, parents=True, exist_ok=True)
(new_seat_3 / ".oneiron" / "kit.txt").write_text(
    address.render_kit(
        name="orch_priv",
        program=ONEIRON,
        key=str(orch_priv_key),
        seat_door=SEATS_SOCK,
        place=old_place_3,
        room=old_room_3,
        lead=orch_priv,
        owner=OWNER,
        vault_short=VAULT_SHORT,
        harness="claude-code",
        model="test-orch-priv-model",
    ),
    encoding="utf-8",
)
rec3_path = FA / "lead-orch_priv.made"
rec3_path.write_text(
    "\n".join(
        [
            "company=orch_priv",
            f"person={orch_priv}",
            f"place={address.canonical_place_json(old_place_3)}",
            f"room={old_room_3}",
            "made_at=2026-12-01 10:00:00",
            f"new_seat={new_seat_3}",
        ]
    )
    + "\n",
    encoding="utf-8",
)
os.chmod(rec3_path, 0o600)

house_turns_before_3 = len(
    rehome_resident.read_all_turns(
        rehome_resident.VaultDoor(ONEIRON, OWNER_SOCK, SEATS_SOCK).call, OWNER, ROOT_PLACE, HOUSE_ROOM
    )
)
counts_3 = run_cutover_cli(rec3_path, root=True)
assert counts_3 == {"before": {"notes": 3, "turns": 3, "grants": 2}, "after": {"notes": 3, "turns": 3, "grants": 2}}, (
    f"unexpected Case 3 counts: {counts_3!r}"
)
assert owner_call("project.read_root_lead", None) == orch_priv
rec3_after = address.parse_made(rec3_path)
assert rec3_after.project == ROOT_ID
assert address.same_place(rec3_after.place, ROOT_PLACE) and rec3_after.room == HOUSE_ROOM
assert rec3_after.work_place is not None and rec3_after.work_room is not None
assert rec3_after.work_place["world"] == ROOT_PLACE["world"]
assert rec3_after.work_place["project"] == "Whole"
assert isinstance(rec3_after.work_place["relationship"], dict) and "One" in rec3_after.work_place["relationship"]

# Private turns did NOT leak into public house room!
house_turns_after_3 = len(
    rehome_resident.read_all_turns(
        rehome_resident.VaultDoor(ONEIRON, OWNER_SOCK, SEATS_SOCK).call, OWNER, ROOT_PLACE, HOUSE_ROOM
    )
)
assert house_turns_after_3 == house_turns_before_3, "private turns must not land in the public house feed"

# Former audience preserved in work_room; helper NOT in house_room; orch_priv has NO member Grant over atelier!
work_roster_3 = owner_call("scope.read_roster", {"of": rec3_after.work_room, "within": {"from": None, "until": None}, "labels": False}, place=rec3_after.work_place)
work_in_3 = {m["who"] for m in work_roster_3["members"] if m["in_now"]}
assert work_in_3 == {OWNER, orch_priv, helper}
house_roster_3 = owner_call("scope.read_roster", {"of": HOUSE_ROOM, "within": {"from": None, "until": None}, "labels": False}, place=ROOT_PLACE)
assert helper not in {m["who"] for m in house_roster_3["members"] if m["in_now"]}
rc_deny_3, _, _ = seat_call(orch_priv_key, "notes.list", {}, place=rec1_after.place, expect_done=False)
assert rc_deny_3 != 0, "orch_priv must NOT get a member Grant over child companies"
# orch_priv CAN read/write its private slice and read/post in house_room!
assert len(seat_call(orch_priv_key, "notes.list", {}, place=rec3_after.work_place)) >= 1
assert len(seat_call(orch_priv_key, "talk.read.room", {"room": HOUSE_ROOM, "after": None, "rows": None}, place=ROOT_PLACE)["turns"]) >= 1
post_turn(orch_priv_key, ROOT_PLACE, HOUSE_ROOM, "Private-history orchestrator now speaking in house room.", confirm_if_held=True)

# Default kit points to root & retains limited work address alongside it; companion work-kit exists.
kit3_path = new_seat_3 / ".oneiron" / "kit.txt"
kit3_text = kit3_path.read_text(encoding="utf-8")
_, hooks3, _, _ = claude_install.read_kit(kit3_path)
assert address.same_place(hooks3["ONEIRON_PLACE"], ROOT_PLACE) and hooks3["ONEIRON_ROOM"] == HOUSE_ROOM
assert address.canonical_place_json(rec3_after.work_place) in kit3_text
assert rec3_after.work_room in kit3_text
assert (new_seat_3 / ".oneiron" / "work-kit.txt").is_file()
print("passed: case 3 Orchestrator moving from private room keeps audience in relationship slice under root")


# ==============================================================================
# CASE 4: Builder's own — Restart between copies and publication + Interrupted publication recovery
# ==============================================================================
restart_key = FA / "lead-restart_co"
restart_co = admit_with_key("restart_co", restart_key)
old_place_4 = new_world_place()
old_room_4 = owner_call("scope.make_room", None, place=old_place_4)
owner_call("scope.add_to_room", {"room": old_room_4, "who": restart_co, "history": "Full", "role": None}, place=old_place_4)
give_member(restart_co, old_place_4)
n4_1 = create_note(restart_key, old_place_4, "observation", "Restart memo", "Survives crash between copy and publish.")
t4_1 = post_turn(restart_key, old_place_4, old_room_4, "Turn before simulated restart.")

new_seat_4 = WORK_PATH / "seats" / "restart-new"
(new_seat_4 / ".oneiron").mkdir(mode=0o700, parents=True, exist_ok=True)
old_kit_4 = address.render_kit(
    name="restart_co",
    program=ONEIRON,
    key=str(restart_key),
    seat_door=SEATS_SOCK,
    place=old_place_4,
    room=old_room_4,
    lead=restart_co,
    owner=OWNER,
    vault_short=VAULT_SHORT,
)
(new_seat_4 / ".oneiron" / "kit.txt").write_text(old_kit_4, encoding="utf-8")
rec4_path = FA / "lead-restart_co.made"
rec4_orig = "\n".join(
    [
        "company=restart_co",
        f"person={restart_co}",
        f"place={address.canonical_place_json(old_place_4)}",
        f"room={old_room_4}",
        "made_at=2026-12-01 11:00:00",
        f"new_seat={new_seat_4}",
    ]
) + "\n"
rec4_path.write_text(rec4_orig, encoding="utf-8")
os.chmod(rec4_path, 0o600)


class SimulatedCrash(RuntimeError):
    pass


def crash_after_copies(info):
    raise SimulatedCrash("simulated crash between copies and publication")


try:
    rehome_resident.rehome_resident(
        rec4_path,
        program=ONEIRON,
        owner_door=OWNER_SOCK,
        seats_door=SEATS_SOCK,
        after_copy_hook=crash_after_copies,
    )
    raise AssertionError("expected SimulatedCrash")
except SimulatedCrash:
    pass

# Old record and kit MUST remain untouched after crash before publication!
assert rec4_path.read_text(encoding="utf-8") == rec4_orig
assert (new_seat_4 / ".oneiron" / "kit.txt").read_text(encoding="utf-8") == old_kit_4
move4_mid = json.loads(address.move_record_path(rec4_path).read_text(encoding="utf-8"))
assert move4_mid["stage"] != "published"
journaled_proj_4 = move4_mid["new"]["project"]
journaled_room_4 = move4_mid["new"]["room"]

# Retry via CLI: reuses EXACT journaled destination, zero duplicates!
counts_4 = run_cutover_cli(rec4_path)
assert counts_4 == {"before": {"notes": 1, "turns": 1, "grants": 1}, "after": {"notes": 1, "turns": 1, "grants": 1}}
rec4_after = address.parse_made(rec4_path)
assert rec4_after.project == journaled_proj_4 and rec4_after.room == journaled_room_4

# Also test interrupted publication recovery (`phase: "committing"` with one staged file not yet moved).
kit4_path = new_seat_4 / ".oneiron" / "kit.txt"
kit4_expected = kit4_path.read_text(encoding="utf-8")
kit4_staged = kit4_path.parent / ".kit.txt.rehome-stage-0"
kit4_staged.write_text(kit4_expected, encoding="utf-8")
os.chmod(kit4_staged, 0o600)
kit4_path.write_text(old_kit_4, encoding="utf-8")  # revert target as if crash happened mid-commit
import hashlib
address.save_json_file(
    address.publish_manifest_path(rec4_path),
    {
        "version": 1,
        "phase": "committing",
        "files": [
            {
                "target": str(kit4_path),
                "staged": str(kit4_staged),
                "sha256": hashlib.sha256(kit4_expected.encode("utf-8")).hexdigest(),
                "mode": 0o600,
            }
        ],
        "cleanup_after": [],
    },
)
counts_4_rec = run_cutover_cli(rec4_path)
assert counts_4_rec == counts_4
assert kit4_path.read_text(encoding="utf-8") == kit4_expected
assert not kit4_staged.exists() and not address.publish_manifest_path(rec4_path).exists()
print("passed: case 4 restart between copies and publication + interrupted publication recovery")


# ==============================================================================
# CASE 5: Builder's own — Source changed mid-copy + Unreconcilable missing writer
# ==============================================================================
mut_key = FA / "lead-mut_co"
mut_co = admit_with_key("mut_co", mut_key)
old_place_5 = new_world_place()
old_room_5 = owner_call("scope.make_room", None, place=old_place_5)
owner_call("scope.add_to_room", {"room": old_room_5, "who": mut_co, "history": "Full", "role": None}, place=old_place_5)
give_member(mut_co, old_place_5)
n5_orig = create_note(mut_key, old_place_5, "observation", "Living doc", "Version 1 before mid-copy edit.")
t5_orig = post_turn(mut_key, old_place_5, old_room_5, "Initial turn before mid-copy mutation.")
rec5_path = FA / "lead-mut_co.made"
rec5_path.write_text(
    "\n".join(
        [
            "company=mut_co",
            f"person={mut_co}",
            f"place={address.canonical_place_json(old_place_5)}",
            f"room={old_room_5}",
            "made_at=2026-12-01 12:00:00",
        ]
    )
    + "\n",
    encoding="utf-8",
)
os.chmod(rec5_path, 0o600)

mutated = {"done": False, "n_mid": None, "t_mid": None}


def mutate_source_once(info):
    if info["pass"] == 1 and not mutated["done"]:
        mutated["done"] = True
        v = seat_call(mut_key, "notes.brief.view", {"note": n5_orig}, place=old_place_5)
        seat_call(
            mut_key,
            "memory.edit_document",
            {
                "entity": n5_orig,
                "at": v["note"]["pin"],
                "replace": "Version 2 edited mid-copy at source.",
                "source": "Observed",
                "written_from": [],
            },
            place=old_place_5,
        )
        mutated["n_mid"] = create_note(mut_key, old_place_5, "observation", "Mid-copy arrival", "Note written mid-copy.")
        mutated["t_mid"] = post_turn(None, old_place_5, old_room_5, "Turn posted mid-copy.")


counts_5 = rehome_resident.rehome_resident(
    rec5_path,
    program=ONEIRON,
    owner_door=OWNER_SOCK,
    seats_door=SEATS_SOCK,
    after_copy_hook=mutate_source_once,
)
assert mutated["done"] is True
assert counts_5 == {"before": {"notes": 2, "turns": 2, "grants": 1}, "after": {"notes": 2, "turns": 2, "grants": 1}}, (
    f"unexpected mid-copy counts: {counts_5!r}"
)
rec5_after = address.parse_made(rec5_path)
move5 = json.loads(address.move_record_path(rec5_path).read_text(encoding="utf-8"))
assert seat_call(mut_key, "notes.brief.view", {"note": move5["maps"]["notes"][n5_orig]}, place=rec5_after.place)["text"] == "Version 2 edited mid-copy at source."
assert seat_call(mut_key, "notes.brief.view", {"note": move5["maps"]["notes"][mutated["n_mid"]]}, place=rec5_after.place)["text"] == "Note written mid-copy."

# Unreconcilable missing writer: note written by a third writer whose key is NOT beside the record.
miss_key = FA / "lead-miss_co"
miss_co = admit_with_key("miss_co", miss_key)
stranger_tmp_key = WORK_PATH / "outside-key-stranger"
stranger = admit_with_key("stranger_writer", stranger_tmp_key)
old_place_5b = new_world_place()
old_room_5b = owner_call("scope.make_room", None, place=old_place_5b)
for who in (miss_co, stranger):
    owner_call("scope.add_to_room", {"room": old_room_5b, "who": who, "history": "Full", "role": None}, place=old_place_5b)
    give_member(who, old_place_5b)
create_note(stranger_tmp_key, old_place_5b, "observation", "Stranger note", "Written by a person whose key is absent.")
rec5b_path = FA / "lead-miss_co.made"
rec5b_orig = "\n".join(
    [
        "company=miss_co",
        f"person={miss_co}",
        f"place={address.canonical_place_json(old_place_5b)}",
        f"room={old_room_5b}",
        "made_at=2026-12-01 12:30:00",
    ]
) + "\n"
rec5b_path.write_text(rec5b_orig, encoding="utf-8")
os.chmod(rec5b_path, 0o600)
rc5b, out5b, err5b = run_cutover_cli(rec5b_path, expect_ok=False)
assert rc5b != 0 and not out5b.strip() and stranger in err5b
assert rec5b_path.read_text(encoding="utf-8") == rec5b_orig, "failed reconciliation must retain working old address"
print("passed: case 5 source changed mid-copy converged cleanly; missing writer retained working old address")


# ==============================================================================
# CASE 6: Builder's own — Carrier record + FromNow helper window + codex kit + later way-back
# ==============================================================================
carried_key = FA / "lead-carried_co"
carried_co = admit_with_key("carried_co", carried_key)
carrier_key = FA / "carrier-carried_co"
carrier = admit_with_key("carrier-carried_co", carrier_key)
late_helper_key = FA / "helper-late"
late_helper = admit_with_key("helper-late", late_helper_key)

old_place_6 = new_world_place()
old_room_6 = owner_call("scope.make_room", None, place=old_place_6)
owner_call("scope.add_to_room", {"room": old_room_6, "who": carried_co, "history": "Full", "role": None}, place=old_place_6)
owner_call("scope.add_to_room", {"room": old_room_6, "who": carrier, "history": "Full", "role": None}, place=old_place_6)
g6_lead = give_member(carried_co, old_place_6)
g6_helper = give_member(late_helper, old_place_6)

# Carrier's exact 5-verb Grant + Vault NeverAsk mode row (matching tools/m3/carrier.sh).
verbs_map = {v["name"]: v["power"] for v in owner_call("pack.list_verbs", None)}
carrier_powers = sorted(
    {
        verbs_map[v]
        for v in ("talk.wake.read", "talk.wake.take", "talk.read.place_asks", "talk.turn.job_end", "talk.turn.carry_answer")
    }
)
g6_carrier = give_powers(carrier, old_place_6, carrier_powers)
owner_call(
    "checkin.write_mode_row",
    {
        "Put": {
            "id": "01" + secrets.token_hex(32),
            "about": {"Class": "checkin.class.reversible_work"},
            "at": "Vault",
            "whom": {"Person": carrier},
            "mode": "NeverAsk",
            "author": {"PolicyHolder": OWNER},
        }
    },
)

register_kind(old_place_6, "plan", "vault")
n6_carried_file = create_note(carried_key, old_place_6, "observation", "carried NOTES.md", "Imported file carried in at original move.")
n6_own_pre = create_note(carried_key, old_place_6, "plan", "Pre-cutover plan", "Plan written by resident before cutover.")
t6_carried_letter = post_turn(carried_key, old_place_6, old_room_6, "ANSWER-TO-OWNER.md: historic resident letter carried in at move.")
t6_job_end = post_turn(carrier_key, old_place_6, old_room_6, "Job 42 completed cleanly by carrier.", verb="talk.turn.job_end")
time.sleep(0.02)
# Add late_helper with History::FromNow AFTER all existing turns -> sees 0 turns in old_room_6!
owner_call("scope.add_to_room", {"room": old_room_6, "who": late_helper, "history": "FromNow", "role": None}, place=old_place_6)
assert len(seat_call(late_helper_key, "talk.read.room", {"room": old_room_6, "after": None, "rows": None}, place=old_place_6)["turns"]) == 0

old_seat_6 = WORK_PATH / "seats" / "carried-old"
new_seat_6 = WORK_PATH / "seats" / "carried-new"
mem_dir_6 = WORK_PATH / "seats" / "carried-mem"
for d in (old_seat_6, new_seat_6 / ".oneiron", mem_dir_6):
    d.mkdir(mode=0o700, parents=True, exist_ok=True)
(new_seat_6 / ".oneiron" / "kit.txt").write_text(
    address.render_kit(
        name="carried_co",
        program=ONEIRON,
        key=str(carried_key),
        seat_door=SEATS_SOCK,
        place=old_place_6,
        room=old_room_6,
        lead=carried_co,
        owner=OWNER,
        vault_short=VAULT_SHORT,
        harness="codex",
        model="test-codex-model",
    ),
    encoding="utf-8",
)
rec6_path = FA / "lead-carried_co.made"
rec6_path.write_text(
    "\n".join(
        [
            "company=carried_co",
            f"person={carried_co}",
            f"place={address.canonical_place_json(old_place_6)}",
            f"room={old_room_6}",
            "made_at=2026-12-01 13:00:00",
            f"old_seat={old_seat_6}",
            f"new_seat={new_seat_6}",
            f"memory_folder={mem_dir_6}",
            "moved_at=1700000000000",
            f"handover={n6_own_pre} HANDOVER.md",
            f"carried={t6_carried_letter} ANSWER-TO-OWNER.md:1122334455667788",
        ]
    )
    + "\n",
    encoding="utf-8",
)
os.chmod(rec6_path, 0o600)
carrier_pub = (carrier_key / "key.public").read_text(encoding="utf-8").strip()
carrier6_path = FA / "carrier-carried_co.made"
carrier6_path.write_text(
    "\n".join(
        [
            "company=carried_co",
            f"person={carrier}",
            f"grant={g6_carrier}",
            f"place={address.canonical_place_json(old_place_6)}",
            f"room={old_room_6}",
            f"key={carrier_pub}",
            f"key_b={carrier_pub}",
            "made_at=2026-12-01 13:05:00",
        ]
    )
    + "\n",
    encoding="utf-8",
)
os.chmod(carrier6_path, 0o600)

counts_6 = run_cutover_cli(rec6_path)
assert counts_6 == {"before": {"notes": 2, "turns": 2, "grants": 3}, "after": {"notes": 2, "turns": 2, "grants": 3}}, (
    f"unexpected Case 6 counts: {counts_6!r}"
)
rec6_after = address.parse_made(rec6_path)
carrier6_after = address.parse_made(carrier6_path)
move6 = json.loads(address.move_record_path(rec6_path).read_text(encoding="utf-8"))

# Verify carrier record coordinates & new grant updated cleanly; old carrier grant still standing!
assert address.same_place(carrier6_after.place, rec6_after.place)
assert carrier6_after.room == rec6_after.room
assert carrier6_after.person == carrier
assert carrier6_after.grant == move6["maps"]["grants"][g6_carrier] and carrier6_after.grant != g6_carrier
assert carrier6_after.key == carrier_pub and carrier6_after.key_b == carrier_pub

# Verify carrier's JobEnd turn survived with mark == JobEnd and carrier can read wake at new address!
new_turns_6 = rehome_resident.read_all_turns(
    rehome_resident.VaultDoor(ONEIRON, OWNER_SOCK, SEATS_SOCK).call, OWNER, rec6_after.place, rec6_after.room
)
copied_job_end = new_turns_6[move6["maps"]["turns"][t6_job_end]]
assert copied_job_end["row"]["author"] == carrier and copied_job_end["row"]["mark"] == "JobEnd"
_, carrier_wake, _ = run_wake("read", rec6_after.place, rec6_after.room, carried_co, door_sock=SEATS_SOCK, as_key=carrier_key)
assert carrier_wake == "due now: a job's end in the room", f"unexpected carrier wake line: {carrier_wake!r}"

# Verify FromNow helper sees 0 migrated turns (no broadened access!) and DOES see a post-cutover turn!
# Per Talk's History::FromNow audience narrowing law (keeper.rs), a post after a FromNow member joins
# omits head (head=None) to go on from the room's hidden head.
assert len(seat_call(late_helper_key, "talk.read.room", {"room": rec6_after.room, "after": None, "rows": None}, place=rec6_after.place)["turns"]) == 0
t6_post = post_turn(carried_key, rec6_after.place, rec6_after.room, "Post-cutover live turn from carried_co.", head=None)
late_seen = seat_call(late_helper_key, "talk.read.room", {"room": rec6_after.room, "after": None, "rows": None}, place=rec6_after.place)["turns"]
assert [t["turn"] for t in late_seen] == [t6_post], f"FromNow helper should see only post-cutover turn, got {late_seen!r}"
carried_seen = seat_call(carried_key, "talk.read.room", {"room": rec6_after.room, "after": None, "rows": None}, place=rec6_after.place)["turns"]
assert len(carried_seen) == 3 and t6_post in [t["turn"] for t in carried_seen], f"carried_co should see all 3 turns, got {carried_seen!r}"

# Verify codex kit preserved harness and model.
kit6_text = (new_seat_6 / ".oneiron" / "kit.txt").read_text(encoding="utf-8")
assert '"ONEIRON_HARNESS": "codex"' in kit6_text or 'ONEIRON_HARNESS = "codex"' in kit6_text
assert "test-codex-model" in kit6_text and rec6_after.room in kit6_text

# Verify later way-back (`tools/m3/move_resident_back.sh`) at the new project address!
n6_post = create_note(carried_key, rec6_after.place, "plan", "Post-cutover plan update", "Plan updated after moving to project home.")
wayback_out = WORK_PATH / "wayback-out"
wb_script = f"""
set -euo pipefail
source "{ROOT}/tools/m3/move_resident_back.sh"
T="{WORK}/wb.tmp"; mkdir -p "$T"
TB="$T/tb"; mkdir -p "$TB"
FA="{FA}"
PA="{ONEIRON}"
SEAT_A="{SEATS_SOCK}"
DOOR_A="{OWNER_SOCK}"
OWNER="{OWNER}"
# First verify old_seat guard still refuses writing into old_seat
WHY=""
if move_resident_back carried_co "{old_seat_6}"; then
  echo "expected refusal for old_seat" >&2; exit 1
fi
[[ "$WHY" == *resident.out_the_old_seat* ]] || {{ echo "wrong refusal: $WHY" >&2; exit 1; }}
WHY=""
move_resident_back carried_co "{wayback_out}" || {{ echo "way back failed: $WHY" >&2; exit 1; }}
"""
wb_proc = subprocess.run(["bash", "-c", wb_script], cwd=ROOT, capture_output=True, text=True, timeout=90, check=False)
assert wb_proc.returncode == 0, f"later way-back failed: out={wb_proc.stdout!r} err={wb_proc.stderr!r}"

wb_notes = sorted(p.name for p in (wayback_out / "notes").glob("*.md"))
wb_turns = sorted(p.name for p in (wayback_out / "turns").glob("*.txt"))
assert f"plan-{n6_post}.md" in wb_notes, f"post-cutover note missing from way-back: {wb_notes}"
assert f"plan-{move6['maps']['notes'][n6_own_pre]}.md" in wb_notes, f"pre-cutover own plan missing from way-back: {wb_notes}"
assert not any(move6["maps"]["notes"][n6_carried_file] in f for f in wb_notes), "carried file note must stay excluded from way-back"
assert wb_turns == [f"{t6_post}.txt"], f"translated carried turn must stay excluded from way-back turns; got {wb_turns}"
print("passed: case 6 carrier record, FromNow helper window, codex kit, and later way-back")
PY

stop_door
echo "resident cutover green"
