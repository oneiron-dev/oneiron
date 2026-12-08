#!/usr/bin/env python3
"""fill_history.py <door> <table place> <places file> <rooms file> <rows> [<tasks file>] (row m3-readback-and-census-in-a-minute): fills a
check's OWN throwaway vault, as its Owner at A's door through `calls`, with what a night of landings leaves: <rows> tasks at
the table's place (the table's rows), a place and its room for each fortieth row (the seats), notes at each place (plans and
results) and turns in each room (the seats' talk). It adds the places and the rooms to the two files beside the vault that
an upgrade's readback reads; with <tasks file>, it writes there "<line> <task>" a row (tools/m3/fill_lane_acts.py reads it).
Prints one line: what it made. Exit 1 with the first refusal."""
import json, socket, sys


def ask(door, method, params):
    s = socket.socket(socket.AF_UNIX)
    s.settimeout(600)
    s.connect(door)
    s.sendall((json.dumps({"jsonrpc": "2.0", "id": 1, "method": method, "params": params}) + "\n").encode())
    line = s.makefile("rb").readline()
    s.close()
    return json.loads(line)


def found(d, key):
    """The first value under `key` anywhere in d (as jget reads), else None."""
    if isinstance(d, dict):
        if isinstance(d.get(key), str):
            return d[key]
        d = list(d.values())
    if isinstance(d, list):
        for x in d:
            v = found(x, key)
            if v:
                return v
    return None


def calls(door, items):
    out = []
    for i in range(0, len(items), 50):
        got = ask(door, "calls", {"calls": items[i:i + 50]})
        for a in (got.get("result") or {}).get("answers") or []:
            if "error" in a:
                e = a["error"] if isinstance(a["error"], dict) else {}
                sys.exit(f"fill_history: {items[0]['verb']} refused: {e.get('message')} ({json.dumps((e.get('data') or {}).get('word'))})")
            out.append(a["result"])
        if len(out) < i + len(items[i:i + 50]):
            sys.exit(f"fill_history: the door did not answer each call: {json.dumps(got)[:300]}")
    return out


door, table, places_file, rooms_file, rows = sys.argv[1], json.loads(sys.argv[2]), sys.argv[3], sys.argv[4], int(sys.argv[5])
seats = [json.loads(p) for p in open(places_file).read().split("\n") if p.strip() and json.loads(p) != table]
note = lambda title, text: {"kind": "observation", "title": title, "text": text, "tags": [], "about": [],
                            "overrides": {"extraction": None, "level": None, "retention": None, "archive_after_days": None},
                            "source": "UserStated", "written_from": [], "origin": None}
tasks = calls(door, [{"verb": "tasks.create", "place": table, "args": {
    "line": f"row-{i:03d}", "role": "Task",
    "brief": {"objective": f"the piece of row {i}", "intent": "unblocks step 1", "limits": [], "read_first": [],
              "done_means": [f"bash tools/m3/row_{i}.sh", "exit 0"], "ask_when": []},
    "parent": None, "waits_on": [], "due": None, "type_ref": None, "assignee": None, "open_to_take": True,
    "watch": False, "origin": None, "written_from": [], "caller_key": list(f"lane row row-{i:03d}".encode())}} for i in range(rows)])
if len(sys.argv) > 6:
    with open(sys.argv[6], "w") as f:
        for i, t in enumerate(tasks):
            f.write(f"row-{i:03d} {found(t.get('output'), 'task')}\n")
rooms = calls(door, [{"verb": "scope.make_room", "place": p, "args": None} for p in seats])
room_ids = [r["output"] for r in rooms]
notes = calls(door, [{"verb": "notes.create", "place": p, "args": note(f"{kind} of seat {k} night {n}", f"the {kind} of the seat {k}: row-{(k * 7 + n) % max(rows, 1):03d}, " + "words " * 40)}
                     for k, p in enumerate(seats) for n in range(3) for kind in ("plan", "result")])
# each room's talk: a first turn, then replies in its thread, each on the room's newest (one round a turn, all rooms at once)
turns, last, first = [], [None] * len(seats), [None] * len(seats)
for n in range(8):
    posted = calls(door, [{"verb": "talk.turn.post", "place": p, "args": {
        "placing": {"room": r, "thread": first[k], "head": last[k], "answers": None, "addressed": [], "once_for": None, "continues": None,
                    "regenerates": None, "started_session": None},
        "parts": [{"text": f"turn {n} of the seat {k}: claimed, built, handed in, landed row-{(k * 7 + n) % max(rows, 1):03d}", "quote": None}],
        "end": "Complete"}} for k, (p, r) in enumerate(zip(seats, room_ids))])
    for k, t in enumerate(posted):
        tid = found(t.get("output"), "turn")
        if not tid:
            sys.exit(f"fill_history: talk.turn.post answered no turn: {json.dumps(t)[:300]}")
        first[k] = first[k] or tid
        last[k] = tid
    turns += posted
with open(rooms_file, "a") as f:
    for p, r in zip(seats, room_ids):
        f.write(f"{r} {json.dumps(p, separators=(',', ':'))}\n")
print(f"{len(tasks)} tasks at the table's place, {len(seats)} places with a room each, {len(notes)} notes, {len(turns)} turns")
