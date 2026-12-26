#!/bin/bash
# House 07: continuity of one lead's private memory across a cold start.
umask 077
exec /usr/bin/env -i PATH=/usr/bin:/bin LC_ALL=C.UTF-8 LANG=C.UTF-8 \
    M1_PROGRAM="${M1_PROGRAM-}" M1_CONFIG=/dev/null GIT_CONFIG_NOSYSTEM=1 GIT_ALLOW_PROTOCOL=file \
    /usr/bin/python3 -I - "$@" <<'CHECK'
import os
from pathlib import Path
import re
import signal
import subprocess
import sys
import tempfile

PROGRAM = Path(os.environ["M1_PROGRAM"])
MOVE = "m3-resident-moves-in-by-one-command"
CLOCK = "m3-clock-one-claude-turn-by-kit"
ROW = "m3-house-07-memory-reopens"
PROBE = Path("tools/m3/resident_moves_in.sh")
SOURCE = Path("hosts/node/tests/clock_kit_turn.rs")
BAD = re.compile(rb"\b(red|skips?|skipp(?:ed|ing)|unrun|not\s+measured|lacks|real\s+run\s+owed|carrier\s+only)\b", re.I)


def fail(reason, owner):
    print("house 07 memory LACKS", reason, owner)
    sys.exit(2)


def executable(path):
    return path.is_file() and os.access(path, os.X_OK)


def run(owner, command):
    with tempfile.TemporaryDirectory(prefix="memory.", dir="/tmp") as home:
        if owner == ROW:
            originals = make_house(Path(home))
        child = subprocess.Popen(command, env=dict(os.environ, HOME=home, TMPDIR=home),
                                 stdin=subprocess.DEVNULL, stdout=subprocess.PIPE,
                                 stderr=subprocess.PIPE, start_new_session=True)
        try:
            out, err = child.communicate(timeout=90)
        except subprocess.TimeoutExpired:
            os.killpg(child.pid, signal.SIGKILL)
            child.wait()
            fail("unrun", owner)
        if child.returncode in (124, 126, 127):
            fail("unrun", owner)
        if owner == ROW:
            if child.returncode or out != b"reopened\n":
                fail("wrong join", ROW)
            assert all(path.read_bytes() == expected for path, expected in originals.items())
            return
        for stream in (out, err):
            if re.search(rb"\b(?:TALK-N10|OUTSIDE)\b", stream, re.I):
                fail("disclosure", owner)
            if BAD.search(stream):
                fail("failed", owner)
        if child.returncode:
            fail("failed", owner)
        return out.removesuffix(b"\n").split(b"\n")


def probe():
    if not PROBE.is_file():
        fail("missing", MOVE)
    if PROBE.resolve() != Path.cwd() / PROBE:
        fail("unrun", MOVE)
    lines = run(MOVE, ["bash", PROBE])
    if not lines[-1].startswith(b"resident move-in: green:"):
        fail("wrong end", MOVE)
    for prefix in (b"3 held: green (", b"6 again: green ("):
        if not any(line.startswith(prefix) for line in lines[:-1]):
            fail("lost evidence", MOVE)


def clock():
    if not SOURCE.exists() and not SOURCE.is_symlink():
        print("house 07 memory LACKS", CLOCK)
        sys.exit(1)
    target = PROGRAM.parent / "house-tests" / SOURCE.stem
    if not SOURCE.is_file() or not executable(target):
        fail("unrun", CLOCK)
    lines = run(CLOCK, [target, "--exact", SOURCE.stem])
    if lines.count(b"test clock_kit_turn ... ok") != 1:
        fail("lost case", CLOCK)
    summary = [line for line in lines if line.startswith(b"test result:")]
    runs = [line for line in lines if line.startswith(b"running ")]
    if runs != [b"running 1 test"] or len(summary) != 1 or not re.fullmatch(
        rb"test result: ok\. 1 passed; 0 failed; 0 ignored; 0 measured; \d+ filtered out; finished in \d+(?:\.\d+)?s",
        summary[0],
    ):
        fail("incomplete", CLOCK)


def make_house(home):
    # The spokes belong to the same hub, but --memory roots must be
    # outside the resident's own seat. The charter names north alone:
    # south stands on no page, and --memory is enough to carry it.
    hub = home / "hub" / "desk"
    memory = hub / "memory"
    memory.mkdir(parents=True)
    north, south = (hub.parent / "spokes" / name for name in ("north", "south"))
    north.mkdir(parents=True)
    south.mkdir()
    neighbor = home / "neighbor"
    neighbor.mkdir()
    (neighbor / "HANDOVER.md").write_text("Private orchard count: twelve apple trees.\n")
    (hub / "CHARTER.md").write_text(f"Keep the gauge log in metres.\nmemory folder: {north}\n")
    (hub / "HANDOVER.md").write_text("Plan: survey both gauges.\n")
    (hub / "STATE.md").write_text("Done: north gauge.\nUnfinished: south survey\nNext: measure the south sill\n")
    (hub / "ORDER-FROM-OWNER-20261216.md").write_text("2026-12-16: Record both depths before closing.\n")
    (north / "ruling.md").write_text('2026-12-15 — Owner: “Keep  two decimals.”\n  No rounding up.\n')
    (south / "levels.md").write_text("Low water: 0.71 m.\n")

    # This small house states its own board budget and shape, not a pack limit.
    index = memory / "MEMORY.md"
    board = memory / "board.md"
    links = "- [Board](board.md)\n- [Ruling](../../spokes/north/ruling.md)\n- [Log](../../spokes/south/levels.md)\n"
    good = "# Gauge board (budget: 128 bytes)\nTask: south survey\nNext: measure the south sill\n"

    def fault():
        for line in index.read_text().splitlines():
            link = re.fullmatch(r"- \[[^]]+\]\(([^)]+)\)", line)
            if not link or not (memory / link[1]).is_file():
                return "link"
        body = board.read_bytes()
        shape = re.fullmatch(rb"# Gauge board \(budget: (\d+) bytes\)\nTask: [^\n]+\nNext: [^\n]+\n", body)
        if not shape:
            return "shape"
        if len(body) > int(shape[1]):
            return "budget"

    index.write_text(links.replace("levels.md", "absent.md"))
    board.write_text(good)
    assert fault() == "link"
    index.write_text(links)
    board.write_text(good.replace("south survey", "x" * 128))
    assert fault() == "budget"
    board.write_text(good.replace("Next:", "Task:"))
    assert fault() == "shape"
    board.write_text(good)
    assert fault() is None
    # Keep the oracle outside the client processes. The move only reads
    # these files: none is changed for it, the charter included.
    return {path: path.read_bytes() for path in home.rglob("*.md")}


# move_resident_in is sourced, never pointed at a standing vault. The two
# local hosts are needed for attachment. Only A runs during recovery.
JOIN = r"""
exec 4>&1 >/dev/null
. tools/m3/move_resident_in.sh || exit 127
. tools/m2/seat.sh || exit 127
m1_config
T=$HOME/vault
mkdir "$T" || exit 127
trap m1_cleanup EXIT
need_a && need_pack notes && need_pack talk && need_pack tasks && need_b || exit 1
PA=$M1_PROGRAM; DOOR_A=$T/a.keys/door; FA=$T; SEAT_A=$T/a.seat
PB=$TB/o; DOOR_B=$TB/b.keys/door; SEAT_B=$TB/b.seat
move_resident_in neighbor "$HOME/neighbor" || exit 1
hub=$HOME/hub/desk
MEMORY_DIRS=("$HOME/hub/spokes/north" "$HOME/hub/spokes/south")
move_resident_in hub "$hub" > "$T/moved" || exit 1
[[ $BEFORE == 0 && $OVER == 0 ]] || exit 1
# The charter names north and not south. Both are carried, and the move
# says which was which.
! grep -q memory_not_on_page "$T/moved" || exit 1
grep -qF "the memory folder ${MEMORY_DIRS[0]}: named on the resident's page (CHARTER.md), taken" "$T/moved" || exit 1
grep -qF "the memory folder ${MEMORY_DIRS[1]}: given by --memory directly, not named on the resident's page, taken" "$T/moved" || exit 1
[[ $CARRIED == *" ${MEMORY_DIRS[1]}/levels.md"$'\n'* ]] || exit 1
grep -qxF "memory_folder=${MEMORY_DIRS[1]}" "$FA/lead-hub.made" || exit 1

# Each step is a new client process. No live session, plan id or pin is
# passed across the stop. Keep a snapshot only for the re-import comparison.
client=$1
step() { python3 -I -c "$client" "$1" "$OWNER"; }
step save || exit $?
stop_b; stop_a
start_a || exit 1
step reopen || exit $?
start_b --peer "$A_MACHINE=$(peer_door_of_a)" || exit 1
step snapshot > "$T/before" || exit $?
move_resident_in hub "$hub" || exit 1
[[ -z $CARRIED && $BEFORE == 5 && $CHARTER_SAID == "carried before"* ]] || exit 1
step reimport || exit $?
step snapshot > "$T/after" || exit $?
cmp -s "$T/before" "$T/after" || exit 1
echo reopened >&4
"""


CLIENT = r"""
import json
import os
from pathlib import Path
import shlex
import subprocess
import sys

step, owner = sys.argv[1:]
home = Path(os.environ["HOME"])
vault = home / "vault"
hub = home / "hub" / "desk"
program = os.environ["M1_PROGRAM"]


class Seat:
    def __init__(self, name, folder):
        self.kit = (folder / ".oneiron/kit.txt").read_text()
        line, = [s for s in self.kit.splitlines() if s.startswith("export ONEIRON_DOOR=")]
        variables = dict(arg.split("=", 1) for arg in shlex.split(line)[1:])
        self.record = (vault / f"lead-{name}.made").read_text()
        made = dict(s.split("=", 1) for s in self.record.splitlines() if "=" in s)
        self.person, self.place, self.room = made["person"], made["place"], made["room"]
        expected = {"ONEIRON_DOOR": str(vault / "a.seat"), "ONEIRON_AS": str(vault / f"lead-{name}"),
                    "ONEIRON_PLACE": self.place, "ONEIRON_ROOM": self.room}
        if "ONEIRON_HARNESS" in variables:
            expected.update(ONEIRON_HARNESS="claude-code", ONEIRON_MODEL="unknown")
        assert variables == expected
        self.env = dict(os.environ, **variables, ONEIRON_REPLY_VIEW="whole", ONEIRON_SESSION=f"{name}-{step}")

    def run(self, *args, data=b""):
        try:
            return subprocess.run([program, *args], cwd=home, env=self.env, input=data, capture_output=True, timeout=60)
        except (OSError, subprocess.TimeoutExpired):
            sys.exit(124)

    def call(self, verb, args):
        result = self.run("call", verb, "--place", self.place, json.dumps(args))
        result.check_returncode()
        reply = json.loads(result.stdout)
        assert reply["answer"] == "done" and reply["receipt"]["actor"] == {"kind": "Person", "id": self.person}
        return reply["output"]

    def notes(self):
        rows = self.call("notes.list", {"kind": None, "tag": None, "about": None, "count": None})
        by_title = {n["title"]: n for n in rows}
        assert len(by_title) == len(rows)
        # A move that acknowledges historic turns also leaves one Owner
        # receipt. It is not a lead note; match it to the move record.
        receipt = by_title.pop("history carried at the move", None)
        if receipt:
            assert receipt["writer"] == owner and "wake-taken" in receipt["tags"]
            assert f"held={receipt['note']} resident-taken 1" in self.record.splitlines()
        assert all(n["writer"] == self.person for n in by_title.values())
        return by_title

    def write(self, kind, title, text, about):
        return self.call("notes.create", {
            "kind": kind, "title": title, "text": text, "tags": [], "about": about,
            "overrides": {"extraction": None, "level": "writer_only", "retention": None, "archive_after_days": None},
            "source": "Observed", "written_from": [], "origin": None,
        })["note"]

    def tasks(self):
        page = self.call("tasks.list", {"asked": None, "origin": None, "role": None, "live_only": False,
                                        "count": 0, "after": None, "ready_only": False})
        assert not page["more"] and not page["unreadable"]
        return [task for _, task in page["tasks"]]

    def read(self, note, pin=None):
        return self.call("memory.read_document_at", document(note, pin))

    def start(self):
        result = self.run("hook", "start", "--query", "resume the work")
        result.check_returncode()
        recall = result.stdout.decode()
        assert f"the vault recalls for {self.person} " in recall
        return recall

    def end(self, said):
        result = self.run("hook", "end", data=f"asked: resume the work\ndone and said: {said}\n".encode())
        result.check_returncode()
        assert result.stdout.startswith(b"kept turn ")

    def denied(self, place, verb, args):
        result = self.run("call", verb, "--place", place, json.dumps(args))
        reply = json.loads(result.stdout)
        if result.returncode == 0:
            # At a supplied pin a hidden version can also read as absent.
            assert verb == "memory.read_document_at" and args["at"] is not None
            assert reply["answer"] == "done" and reply["output"] is None
            assert reply["receipt"]["actor"] == {"kind": "Person", "id": self.person}
            return
        assert result.returncode == 1
        reason = reply["data"]["word"]
        assert reason == ("memory.not_shown" if place == self.place else "grant.missing_power")


def document(note, pin=None):
    return {"document": {"entity": note, "fork": None}, "at": pin, "offset": 0, "count": 200000}


def room(seat):
    return {"room": seat.room, "after": None, "rows": None}


handover = "carried HANDOVER.md"
plan_title = "Plan: gauge survey"
charter = "charter: CHARTER.md, carried in at the move"
decision = "Decision: resume at the south gauge"
lead = Seat("hub", hub)


# The move carries the board as a note. Its one open item becomes a real
# task under the lead's key, with the same caller key on re-import.
def carry_task(notes, again):
    source = notes["carried memory/board.md"]
    board = lead.read(source["note"])["text"]
    _, task, action = board.splitlines()
    brief = {"objective": task.removeprefix("Task: "), "intent": action, "limits": [], "read_first": [],
             "done_means": ["both gauges measured"], "ask_when": []}
    made = lead.call("tasks.create", {
        "line": "south-gauge", "role": "Task", "brief": brief, "parent": None, "waits_on": [],
        "due": None, "type_ref": None, "assignee": None, "open_to_take": False, "watch": False,
        "origin": None, "written_from": [source["key"]], "caller_key": list(b"board/south-gauge"),
    })
    assert made["already_stood"] is again and made["state"] == "Open"
    assert [item["task"] for item in lead.tasks()] == [made["task"]]
    return action


def save():
    lead.start()
    notes = lead.notes()
    # Save a working plan derived from the imported handover. Keep the
    # import unchanged: a fresh move synchronizes it with the source file.
    original = notes[handover]["note"]
    text = lead.read(original)["text"]
    assert text.encode() == (hub / "HANDOVER.md").read_bytes()
    plan = lead.write("plan", plan_title, text, [original])
    first = lead.read(plan)
    assert first["text"] == text and first["version"]
    action = carry_task(notes, False)
    lead.write("decision", decision, "Finish the survey first.\nPlan pin: " + json.dumps(first["version"]), [plan])
    updated = "North complete. " + action
    lead.call("memory.edit_document", {"entity": plan, "offset": 0, "remove": len(first["text"]), "insert": updated,
                                      "source": "Observed", "written_from": []})
    assert lead.read(plan)["text"] == updated
    lead.end("Saved progress and the unfinished survey.")


def reopen():
    recall = lead.start()
    notes = lead.notes()
    files = {handover: ("plan", "HANDOVER.md"),
             "carried STATE.md": ("observation", "STATE.md"),
             "carried memory/board.md": ("memory", "memory/board.md"),
             "carried memory of north/ruling.md": ("memory", "../spokes/north/ruling.md"),
             "carried memory of south/levels.md": ("memory", "../spokes/south/levels.md")}
    assert notes.keys() == files.keys() | {plan_title, charter, decision}
    for title, (kind, path) in files.items():
        assert notes[title]["kind"] == kind
        assert lead.read(notes[title]["note"])["text"].encode() == (hub / path).read_bytes()
    assert notes[charter]["kind"] == "plan" and "charter" in notes[charter]["tags"]
    assert f"Your own note (yours to change; not a rule), note {notes[charter]['note']}" in recall and "Keep the gauge log in metres." in recall
    assert lead.read(notes[charter]["note"])["text"].endswith((hub / "CHARTER.md").read_text())
    turns = lead.call("talk.read.room", room(lead))["turns"]
    order, = [t for t in turns if t["row"]["author"] == owner]
    heading, words = order["messages"][0]["text"].split("\n\n", 1)
    assert order["end"] == "Complete" and "dated 2026-12-16" in heading
    assert words.encode() == (hub / "ORDER-FROM-OWNER-20261216.md").read_bytes()

    plan = notes[plan_title]["note"]
    assert notes[plan_title]["kind"] == "plan" and notes[plan_title]["about"] == [notes[handover]["note"]]
    assert notes[decision]["kind"] == "decision" and notes[decision]["about"] == [plan]
    text = lead.read(notes[decision]["note"])["text"]
    choice, saved = text.split("\nPlan pin: ")
    assert choice == "Finish the survey first."
    pin = json.loads(saved)
    first, current = lead.read(plan, pin), lead.read(plan)
    assert pin and first["version"] == pin != current["version"]
    assert first["text"].encode() == (hub / "HANDOVER.md").read_bytes()
    assert current["text"] == "North complete. Next: measure the south sill"
    assert any(f"- note {plan}" in line and "your newest plan" in line and current["text"] in line
               for line in recall.splitlines())
    task, = lead.tasks()
    ref = {"task": task["task"]}
    task = lead.call("tasks.get", ref)
    assert task["state"] == "Open" and task["owner"] == lead.person and task["line"] == "south-gauge"
    assert task["brief"]["objective"] == "south survey" and task["brief"]["intent"] == "Next: measure the south sill"
    lead.end("Read back the survey; it is still open.")

    other = Seat("neighbor", home / "neighbor")
    assert other.person != lead.person and other.place != lead.place and other.room != lead.room
    own = other.notes()[handover]["note"]
    assert other.read(own)["text"].encode() == (home / "neighbor/HANDOVER.md").read_bytes()
    assert "orchard count" not in recall
    for place in (other.place, lead.place):
        for note in notes.values():
            other.denied(place, "memory.read_document_at", document(note["note"]))
        other.denied(place, "memory.read_document_at", document(plan, pin))
        lead.denied(place, "memory.read_document_at", document(own))
    other.denied(lead.place, "tasks.get", ref)
    other.denied(lead.place, "talk.read.room", room(lead))


if step == "save":
    save()
elif step == "reopen":
    reopen()
elif step == "reimport":
    carry_task(lead.notes(), True)
elif step == "snapshot":
    print(json.dumps([lead.record, lead.kit, lead.notes(), lead.tasks(), lead.call("talk.read.room", room(lead))],
                     sort_keys=True))
"""


stage = "M1_PROGRAM"
try:
    if (len(sys.argv) != 1 or not PROGRAM.is_absolute() or PROGRAM.name != "oneiron" or
            not executable(PROGRAM) or not executable(PROGRAM.with_name("host-node"))):
        fail("unrun", stage)
    stage = MOVE
    probe()
    stage = CLOCK
    clock()
    stage = ROW
    for path in ("tools/m1/lib.sh", "tools/m2/attach.sh", "tools/m2/seat.sh", "tools/m3/move_resident_in.sh"):
        if not Path(path).is_file():
            fail("unrun", ROW)
    run(ROW, ["bash", "-c", JOIN, "house-memory", CLIENT])
except OSError:
    fail("unrun", stage)
except AssertionError:
    fail("wrong join", ROW)
print("house 07 memory green")
CHECK
