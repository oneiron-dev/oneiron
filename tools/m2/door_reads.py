#!/usr/bin/env python3
"""door_reads.py: AN UPGRADE'S READBACK IN A FEW REQUESTS (row m3-readback-and-census-in-a-minute).

`trial.sh upgrade` reads, before and after, every note of the places and every turn of the rooms beside the vault, on A
and on B (holds). One `oneiron call` a read costs one request at the door, and a request waits for a turn of the host's
loop (measured on the lane's vault on 8 Dec: 3.5 to 6.5 s for `status` alone; a proved call on B costs two: its challenge
and the call). This reader asks the SAME reads through the door's `calls` method, all the places' notes.list in one
request and every room's next page of talk.read.room in one request a round (proved on B: the challenges of a round in
one `prove`), and prints the SAME lines holds prints, unsorted (the caller sorts):
  python3 -I door_reads.py <door socket> <places and rooms JSON> [<program> <key folder>]
<places and rooms JSON>: {"places": [<place JSON text>...], "rooms": [[<room>, <place JSON text>]...]}, as it is or in
base64 (as ssh carries it to B, the script itself on standard input). With <program> and <key folder> every call is
proved by that key (`<program> --as <key folder> prove <names>`), as `ob --as ann call` is on B. READS ONLY.
Exit 0 with every line printed; 1 with "door_reads: <why>" on standard error (a read refused or not answered).
"""
import base64
import hashlib
import json
import os
import secrets
import socket
import subprocess
import sys

BATCH = int(os.environ.get("M2_READBACK_BATCH") or 64)
WAIT = int(os.environ.get("M2_READBACK_SECS") or 600)
LIST = {"kind": None, "tag": None, "about": None, "count": None}


def digest(value):
    return hashlib.sha256(json.dumps(value, sort_keys=True, ensure_ascii=False).encode()).hexdigest()[:16]


def fail(why):
    sys.stderr.write("door_reads: " + why + "\n")
    sys.exit(1)


def ask(door, method, params):
    s = socket.socket(socket.AF_UNIX)
    s.settimeout(WAIT)
    try:
        s.connect(door)
        s.sendall((json.dumps({"jsonrpc": "2.0", "id": 1, "method": method, "params": params}) + "\n").encode())
        line = s.makefile("rb").readline()
    except OSError as e:
        fail(f"the door {door} did not answer {method}: {e}")
    finally:
        s.close()
    try:
        return json.loads(line)
    except ValueError:
        fail(f"the door's answer to {method} is no JSON: {line[:200]!r}")


def calls(door, prover, items):
    """Each item (verb, place JSON text, args) told through the door's `calls`, BATCH a request: the outputs in order."""
    out = []
    for i in range(0, len(items), BATCH):
        part = items[i:i + BATCH]
        ps = [{"verb": v, "place": json.loads(p), "args": a} for v, p, a in part]
        if prover:
            names = [secrets.token_hex(32) for _ in ps]
            prog, folder = prover
            r = subprocess.run([prog, "--as", folder, "prove", *names], capture_output=True, text=True, timeout=WAIT, stdin=subprocess.DEVNULL)
            proofs = [ln for ln in r.stdout.splitlines() if ln.strip()]
            if r.returncode != 0 or len(proofs) != len(names):
                fail(f"prove of {len(names)} calls: exit {r.returncode}: {' '.join((r.stderr or r.stdout).split())[:200]}")
            for p, n, proof in zip(ps, names, proofs):
                p["call"], p["as"] = n, json.loads(proof)
        got = ask(door, "calls", {"calls": ps})
        answers = (got.get("result") or {}).get("answers")
        if not isinstance(answers, list) or len(answers) != len(ps):
            fail(f"the door did not answer each of {len(ps)} calls: {json.dumps(got.get('error') or got)[:200]}")
        for (verb, place, _), a in zip(part, answers):
            if "error" in a:
                fail(f"{verb} at {place[:80]}: {json.dumps(a['error'])[:200]}")
            r = a.get("result")
            out.append(r["output"] if isinstance(r, dict) and "output" in r else r)
    return out


def main():
    if len(sys.argv) not in (3, 5):
        sys.exit(__doc__)
    door = sys.argv[1]
    arg = sys.argv[2]
    spec = json.loads(arg if arg.lstrip().startswith("{") else base64.b64decode(arg))
    prover = (sys.argv[3], sys.argv[4]) if len(sys.argv) == 5 else None
    lines = []
    places = [p for p in spec.get("places") or [] if p]
    for place, notes in zip(places, calls(door, prover, [("notes.list", p, LIST) for p in places])):
        if not isinstance(notes, list):
            fail(f"notes.list at {place[:80]} gave no list")
        for n in notes:
            lines.append(f"note {n['note']}")
            for field in ("kind", "title", "tags", "about", "version", "pin"):
                if field in n:
                    value = n[field]
                    if field == "version" and isinstance(value, dict) and isinstance(value.get("heads"), list):
                        value = dict(value, heads=sorted(value["heads"], key=json.dumps))
                    lines.append(f"note {n['note']} {field} {digest(value)}")
            if "edited" in n:
                lines.append(f"note {n['note']} edited {json.dumps(n['edited'])}")
    # every room's first page in one round, then the rooms with a next page, until none has one
    left = [(r, p, None) for r, p in spec.get("rooms") or [] if r]
    while left:
        pages = calls(door, prover, [("talk.read.room", p, {"room": r, "after": a, "rows": None}) for r, p, a in left])
        more = []
        for (room, place, _), page in zip(left, pages):
            for t in page["turns"]:
                lines.append(f"turn {t['turn']}")
                for i, m in enumerate(t.get("messages") or []):
                    lines.append(f"turn {t['turn']} message {m.get('message', i)} {digest(m.get('text'))}")
            if page["next_after"]:
                more.append((room, place, page["next_after"]))
        left = more
    sys.stdout.write("".join(line + "\n" for line in lines))


main()
