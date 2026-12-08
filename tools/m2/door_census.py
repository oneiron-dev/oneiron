#!/usr/bin/env python3
"""door_census.py <vault> [<call seconds>]: WHAT A STANDING VAULT HOLDS, IN A FEW REQUESTS (row
m3-readback-and-census-in-a-minute). The same census as the lane's vault_census.py, which an upgrade ships to host A as
`python3 -I - <vault> 120 < vault_census.py` before and after it moves a vault: the same reads at the vault's Owner's door
(keys/door; notes.list and tasks.list at each place, talk.read.room at each room, every page) and the same ONE JSON object
on stdout, field for field. Only the asking differs: that census starts one `oneiron call` a read, and each waits a turn
of the host's loop (3.5 to 6.5 s on the lane's vault on 8 Dec: 21m51s for the two censuses of an upgrade); this one asks
through the door's `calls`, every place's notes in one request, every room's and every place's next page in one request a
round. READS ONLY; it writes nothing in the vault or beside it and prints no key. Run it as that one is run (on A, the
script on standard input): `python3 -I - <vault> 120 < tools/m2/door_census.py`. M2_CENSUS=one asks one `oneiron call`
a read, as vault_census.py does (the unmended path, kept for tools/m3/readback_in_a_minute.sh to compare with).
"""
import json
import os
import socket
import subprocess
import sys
import tempfile
import time

VAULT = sys.argv[1] if len(sys.argv) > 1 else ""
SECS = int(sys.argv[2]) if len(sys.argv) > 2 else 120
if not VAULT or "/" in VAULT or VAULT.startswith("."):
    sys.exit("usage: door_census.py <vault> [<call seconds>]")
D = os.path.join(os.path.expanduser("~"), ".local/share/oneiron", VAULT)
DOOR = os.path.join(D, "keys", "door")
BATCH = int(os.environ.get("M2_READBACK_BATCH") or 64)
errors, not_served = [], {}


def ask(params, n):
    """One `calls` request: (answers, None), or (None, why) for the whole request."""
    s = socket.socket(socket.AF_UNIX)
    s.settimeout(SECS + 5 * n)
    try:
        s.connect(DOOR)
        s.sendall((json.dumps({"jsonrpc": "2.0", "id": 1, "method": "calls", "params": params}) + "\n").encode())
        line = s.makefile("rb").readline()
    except socket.timeout:
        return None, f"did not answer in {SECS + 5 * n} s"
    except OSError as exc:
        return None, f"exit 1: no host answers at the door {DOOR}: {exc}"
    finally:
        s.close()
    try:
        got = json.loads(line)
    except ValueError:
        return None, "exit 1: the door's answer is no JSON"
    answers = (got.get("result") or {}).get("answers") if isinstance(got, dict) else None
    if not isinstance(answers, list) or len(answers) != n:
        return None, f"exit 1: {' '.join(str((got.get('error') or {}).get('message') or got).split())[:200]}"
    return answers, None


def call(verb, place, args):
    """One read at the Owner's door by its own `oneiron call`, as vault_census.py reads: (answer as JSON, None) or (None, why)."""
    here = tempfile.mkdtemp(prefix="vault-census-")
    env = {"PATH": "/usr/bin:/bin", "HOME": os.path.expanduser("~"), "ONEIRON_DOOR": DOOR}
    try:
        p = subprocess.run([os.path.join(D, "bin", "oneiron"), "call", verb, "--place", place, json.dumps(args)], stdin=subprocess.DEVNULL,
                           capture_output=True, text=True, timeout=SECS, env=env, cwd=here)
    except subprocess.TimeoutExpired:
        return None, f"{verb} did not answer in {SECS} s"
    finally:
        os.rmdir(here) if not os.listdir(here) else None
    try:
        d = json.loads(p.stdout)
    except ValueError:
        return None, f"{verb} exit {p.returncode}: {' '.join((p.stderr or p.stdout).split())[:200]}"
    if isinstance(d, dict) and "output" in d:
        return d["output"], None
    if p.returncode != 0 or (isinstance(d, dict) and ("code" in d or "message" in d) and "turns" not in d and "tasks" not in d):
        msg = d.get("message") if isinstance(d, dict) else None
        return None, f"{verb} refused: {' '.join(str(msg or p.stderr or p.stdout).split())[:200]}"
    return d, None


def calls(items):
    """Each (verb, place JSON text, args): (answer as JSON, None) or (None, why), as vault_census.py's call gives them."""
    if os.environ.get("M2_CENSUS") == "one":
        return [call(*item) for item in items]
    out = []
    for i in range(0, len(items), BATCH):
        part = items[i:i + BATCH]
        answers, why = ask({"calls": [{"verb": v, "place": json.loads(p), "args": a} for v, p, a in part]}, len(part))
        for k, (verb, _, _) in enumerate(part):
            if answers is None:
                out.append((None, f"{verb} {why}"))
                continue
            a = answers[k]
            if "error" in a:
                msg = (a["error"] or {}).get("message") if isinstance(a["error"], dict) else None
                out.append((None, f"{verb} refused: {' '.join(str(msg or a['error']).split())[:200]}"))
                continue
            d = a.get("result")
            out.append((d["output"], None) if isinstance(d, dict) and "output" in d else (d, None))
    return out


def lines(name):
    try:
        with open(os.path.join(D, name)) as f:
            return [ln.rstrip("\n") for ln in f if ln.strip()]
    except OSError as exc:
        errors.append(f"the file {name} was not read: {exc.strerror}")
        return []


def program():
    try:
        with open(os.path.join(D, "bin", "commit")) as f:
            return f.readline().strip()
    except OSError:
        return ""


places = list(dict.fromkeys(lines("places")))
rooms = []
for ln in lines("rooms"):
    room, _, place = ln.partition(" ")
    if room and (room, place) not in rooms:
        rooms.append((room, place))
seats = []
for f in sorted(os.listdir(D)) if os.path.isdir(D) else []:
    if f.startswith("lead-") and f.endswith(".made"):
        rec = {}
        try:
            for ln in open(os.path.join(D, f)):
                k, _, v = ln.rstrip("\n").partition("=")
                rec.setdefault(k, v)
        except OSError:
            pass
        seats.append({"name": f[5:-5], "person": rec.get("person", "")})

notes = {}
for place, (d, why) in zip(places, calls([("notes.list", p, {"kind": None, "tag": None, "about": None, "count": None}) for p in places])):
    if why:
        errors.append(f"notes of {place[:80]}: {why}")
        continue
    notes[place] = sorted({n.get("note") for n in d if isinstance(n, dict) and n.get("note")})

# every room's next page in one round; a room ends at its last page, a refusal, or 500 pages
turns, open_turns = {}, {}
state = {k: {"after": None, "seen": set(), "opened": set(), "pages": 0} for k in range(len(rooms))}
left = list(range(len(rooms)))
while left:
    more = []
    for k, (d, why) in zip(left, calls([("talk.read.room", rooms[k][1], {"room": rooms[k][0], "after": state[k]["after"], "rows": None}) for k in left])):
        st, room = state[k], rooms[k][0]
        if why:
            errors.append(f"turns of the room {room[:16]}: {why}")
            st["seen"] = None
            continue
        for t in d.get("turns") or []:
            tid = t.get("turn")
            if not tid:
                continue
            st["seen"].add(tid)
            msgs = t.get("messages") or []
            end = (msgs[-1].get("end") if msgs and isinstance(msgs[-1], dict) else None) or t.get("end")
            if end == "Incomplete":
                st["opened"].add(tid)
            elif tid in st["opened"]:
                st["opened"].discard(tid)
        st["after"] = d.get("next_after")
        st["pages"] += 1
        if st["after"] and st["pages"] < 500:
            more.append(k)
    left = more
for k, (room, _) in enumerate(rooms):
    if state[k]["seen"] is not None:
        turns[room] = sorted(state[k]["seen"])
        open_turns[room] = sorted(state[k]["opened"])

# every place's next page of tasks in one round
tstate = {k: {"nx": None, "got": set(), "pages": 0, "bad": None} for k in range(len(places))}
left = list(range(len(places)))
while left:
    more = []
    asked = [("tasks.list", places[k], {"asked": None, "origin": None, "role": None, "live_only": False, "count": 0, "after": tstate[k]["nx"],
                                        "ready_only": False}) for k in left]
    for k, (d, why) in zip(left, calls(asked)):
        st = tstate[k]
        if why:
            st["bad"] = why
            continue
        for pair in d.get("tasks") or []:
            t = pair[1] if isinstance(pair, list) and len(pair) > 1 else pair
            if isinstance(t, dict) and t.get("task"):
                st["got"].add(t["task"])
        st["nx"] = d.get("next")
        st["pages"] += 1
        if st["nx"] and st["pages"] < 500:
            more.append(k)
    left = more
tasks = {}
for k, place in enumerate(places):
    st = tstate[k]
    if st["bad"] is None:
        tasks[place] = sorted(st["got"])
    elif "refused" in st["bad"] and st["pages"] == 0:
        not_served[place] = st["bad"][:120]
    else:
        errors.append(f"tasks of {place[:80]}: {st['bad']}")

print(json.dumps({"vault": VAULT, "program": program(), "at": time.time(), "places": places, "rooms": [r for r, _ in rooms],
                  "seats": seats, "notes": notes, "turns": turns, "open": open_turns, "tasks": tasks, "not_served": not_served,
                  "errors": errors}))
