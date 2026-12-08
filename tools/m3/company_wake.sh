#!/usr/bin/env bash
# company_wake.sh: A COMPANY'S WAKE AND PAUSE, HELD IN THE VAULT AND READ OUT BY ONE COMMAND (row
# m3-wake-and-pause-held-in-the-vault; q74 (2) and (3)): the vault HOLDS what is due, the carrier (the loop) stays outside it
# and nothing here starts or stops a lead. Everything is notes at the company's place and the turns of its room, through
# the door of ONEIRON_DOOR with the program of ONEIRON_PROGRAM (else M1_PROGRAM), the key the door or ONEIRON_AS gives:
#   set <place> <unix seconds> <reason>   the lead (its own key): its next wake, not before that time; the newest set counts
#                                          (a note of kind plan tagged wake). "-" for the time: a wake on the next turn in the
#                                          room, with no time of its own (the move-in carries a LOOP-STATE.json with no until so)
#   pause <place> | resume <place>         the Owner: the lead is paused, or not (a note tagged wake-pause; the newest counts)
#   read <place> <room> <lead>             READ ONLY, one line: "paused", "due now: <reason>", "not before <unix seconds>:
#                                          <reason>", "on a turn in the room: <reason>" or "nothing due". Due now: a wake whose time has come, or a turn in the
#                                          room by anyone but the lead (an answer, a job's end) that no take has taken
#   take <place> <room> <lead>             the carrier (its own key, tools/m3/carrier.sh make; or the Owner's): when due (and not paused), "taken: <reason>" once (a note tagged
#                                          wake-taken names what it took); else the read's line and exit 1
# Exit 0, 1 (take: nothing to take; a call refused), 2 usage.
set -uo pipefail
[ $# -ge 2 ] || { sed -n '2,${/^#/!q;p}' "$0"; exit 2; }
exec python3 -I - "$@" <<'PY'
import json, os, subprocess, sys, time
verb, place, rest = sys.argv[1], sys.argv[2], sys.argv[3:]
program = os.environ.get("ONEIRON_PROGRAM") or os.environ.get("M1_PROGRAM")
if not program or verb not in ("set", "pause", "resume", "read", "take") or (verb == "set" and len(rest) != 2) or (verb in ("read", "take") and len(rest) != 2):
    print("usage: company_wake.sh set|pause|resume|read|take <place> ...", file=sys.stderr); sys.exit(2)
def call(name, args):
    p = subprocess.run([program, "call", name, "--place", place, json.dumps(args)], capture_output=True, text=True, timeout=60)
    try:
        out = json.loads(p.stdout)
    except ValueError:
        out = {}
    if p.returncode or out.get("answer") != "done":
        said = (p.stdout or p.stderr).strip()
        why = out.get("refusal") or out.get("error") or (out.get("data") or {}).get("refusal") or (out.get("data") or {}).get("reason") or out.get("message")
        print(f"company wake: {name} {'held' if out.get('answer') == 'held' else 'refused'}: {json.dumps(why)[:300] if why else said[-300:]}", file=sys.stderr); sys.exit(1)
    return out["output"]
def note(tag, title, text, kind="plan"):
    return call("notes.create", {"kind": kind, "title": title, "text": text, "tags": [tag], "about": [],
        "overrides": {"extraction": None, "level": None, "retention": None, "archive_after_days": None}, "source": "Observed", "written_from": [], "origin": None})["note"]
def tagged(tag):   # the newest first
    return call("notes.list", {"kind": None, "tag": tag, "about": None, "count": None})
def text_of(n):
    t = call("notes.brief.view", {"note": n}).get("text") or ""
    return t[len("the next wake's reason: "):] if t.startswith("the next wake's reason: ") else t
def at_of(w):   # a wake's time, None for a wake on the next turn in the room
    last = w["title"].rsplit(" ", 1)[-1]
    return int(last) if last.isdigit() else None
if verb == "set":
    at, why = rest
    if at != "-": int(at)
    print("wake set:", note("wake", f"wake not before {int(at)}" if at != "-" else "wake on a turn in the room", "the next wake's reason: " + why)); sys.exit(0)
if verb in ("pause", "resume"):
    print(f"{verb}d:", note("wake-pause", "paused" if verb == "pause" else "resumed", f"the Owner {verb}d the lead")); sys.exit(0)
room, lead = rest
paused = tagged("wake-pause")
taken = set()
for t in tagged("wake-taken"):
    taken.update(text_of(t["note"]).split())
due = None
turns = call("talk.read.room", {"room": room, "after": None, "rows": None}).get("turns", [])
for t in turns:
    if t["row"]["author"] != lead and t["end"] == "Complete" and t["turn"] not in taken:
        said = " ".join(m.get("text") or "" for m in t["messages"])
        due = (t["turn"], "a job's end in the room" if said.lower().startswith("job end") else "an answer in the room")
wakes = tagged("wake")
later = None
if wakes:
    w = wakes[0]
    at = at_of(w)
    if w["note"] not in taken:
        if at is not None and at <= time.time():
            due = due or (w["note"], "the wake the lead set: " + " ".join(text_of(w["note"]).split())[:160])
        else:
            later = (at, " ".join(text_of(w["note"]).split())[:160])
if paused and paused[0]["title"] == "paused":
    line = "paused"
elif due:
    line = "due now: " + due[1]
elif later:
    line = f"not before {later[0]}: {later[1]}" if later[0] is not None else f"on a turn in the room: {later[1]}"
else:
    line = "nothing due"
if verb == "read" or not line.startswith("due now"):
    print(line); sys.exit(0 if verb == "read" else 1)
# take: every due thing at once, so a second read is not due for it
took = [t["turn"] for t in turns if t["row"]["author"] != lead and t["end"] == "Complete" and t["turn"] not in taken]
if wakes and wakes[0]["note"] not in taken and at_of(wakes[0]) is not None and at_of(wakes[0]) <= time.time():
    took.append(wakes[0]["note"])
note("wake-taken", "wake taken", " ".join(took))
print("taken: " + due[1])
PY
