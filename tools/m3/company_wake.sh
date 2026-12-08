#!/usr/bin/env bash
# company_wake.sh: A COMPANY'S WAKE AND PAUSE, HELD IN THE VAULT AND READ OUT BY ONE COMMAND (row
# m3-wake-and-pause-held-in-the-vault; q74 (2) and (3)): the vault HOLDS what is due, the carrier (the loop) stays outside it
# and nothing here starts or stops a lead. Everything is notes at the company's place and the turns of its room, through
# the door of ONEIRON_DOOR with the program of ONEIRON_PROGRAM (else M1_PROGRAM), the key the door or ONEIRON_AS gives:
#   set <place> <unix seconds> <reason>   the lead (its own key): its next wake, not before that time; the newest set counts
#                                          (a note of kind plan tagged wake). "-" for the time: a wake on the next turn in the
#                                          room, with no time of its own (the move-in carries a LOOP-STATE.json with no until so)
#   pause <place> | resume <place>         the Owner: the lead is paused, or not (a note tagged wake-pause; the newest counts)
#   end <place> <room> <text>              whoever ran the job (the carrier's key, tools/m3/carrier.sh make; or the Owner's):
#                                          the job's end, by its NAME: talk.turn.job_end writes a turn of the room on its
#                                          head, marked JobEnd on its row (row m3-wake-read-by-mark-and-since); it records an
#                                          end and starts nothing
#   read <place> <room> <lead>             READ ONLY, one line: "paused", "due now: <reason>", "not before <unix seconds>:
#                                          <reason>", "on a turn in the room: <reason>" or "nothing due". Due now: a wake whose
#                                          time has come, or a turn in the room by anyone but the lead that no take has taken:
#                                          "a job's end in the room" for a turn marked JobEnd (by that mark only: a turn whose
#                                          words say "job end" is an answer), else "an answer in the room". It reads from the
#                                          point the newest take holds: what came after, not the whole room
#                                          (ONEIRON_WAKE_ROWS=1: "rows read: N" on the standard error)
#   take <place> <room> <lead>             the carrier (its own key, tools/m3/carrier.sh make; or the Owner's): when due (and not paused), "taken: <reason>" once (a note tagged
#                                          wake-taken names what it took); else the read's line and exit 1
# Exit 0, 1 (take: nothing to take; a call refused), 2 usage.
set -uo pipefail
[ $# -ge 2 ] || { sed -n '2,${/^#/!q;p}' "$0"; exit 2; }
exec python3 -I - "$@" <<'PY'
import json, os, subprocess, sys, time
verb, place, rest = sys.argv[1], sys.argv[2], sys.argv[3:]
program = os.environ.get("ONEIRON_PROGRAM") or os.environ.get("M1_PROGRAM")
if not program or verb not in ("set", "pause", "resume", "end", "read", "take") or (verb == "set" and len(rest) != 2) or (verb in ("end", "read", "take") and len(rest) != 2):
    print("usage: company_wake.sh set|pause|resume|end|read|take <place> ...", file=sys.stderr); sys.exit(2)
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
PAGE = int(os.environ.get("ONEIRON_WAKE_PAGE") or 64)   # the rows one page of a read takes
ROWS = [0]   # the rows this call read: printed on the standard error with ONEIRON_WAKE_ROWS set
def tagged(tag, count=None):   # the newest first
    got = call("notes.list", {"kind": None, "tag": tag, "about": None, "count": count})
    ROWS[0] += len(got)
    return got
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
if verb == "end":
    room, said = rest
    head = call("talk.read.room", {"room": room, "after": None, "rows": 1, "order": "NewestFirst"}).get("head")
    posted = call("talk.turn.job_end", {"placing": {"room": room, "thread": None, "head": head, "answers": None, "addressed": [], "once_for": None,
        "continues": None, "regenerates": None, "started_session": None}, "parts": [{"text": said, "quote": None}], "end": "Complete"})
    print("job end:", posted["turn"]); sys.exit(0)
room, lead = rest
# THE POINT (row m3-wake-read-by-mark-and-since, (3)): the newest take holds where the room was read to (its read_on) and
# the wake it took; a read goes on from there, page by page, so it reads what came after and not the whole room. A take
# written before the point was kept (its text the ids it took alone) reads as before: every take's ids, the room's first page
paused = tagged("wake-pause", 1)
last = tagged("wake-taken", 1)
point = {}
for line in (text_of(last[0]["note"]).splitlines() if last else []):
    k, _, v = line.partition(" ")
    if k in ("room", "wake") and v and v != "-":
        point[k] = json.loads(v) if k == "room" else v
taken = set()
if last and "room" not in point:
    for t in tagged("wake-taken"):
        taken.update(text_of(t["note"]).split())
turns, read_on = [], point.get("room")
while True:
    page = call("talk.read.room", {"room": room, "after": read_on, "rows": PAGE if "room" in point else None})
    got = page.get("turns", [])
    ROWS[0] += len(got); turns += got
    read_on = page.get("read_on") or read_on
    if "room" not in point or not page.get("more") or not page.get("next_after"):
        break
    read_on = page["next_after"]
due = None
def job_end(t):   # a job's end is the turn's named mark, never its words
    mark = t["row"].get("mark")
    return mark == "JobEnd" or (isinstance(mark, dict) and "JobEnd" in mark)
for t in turns:
    if t["row"]["author"] != lead and t["end"] == "Complete" and t["turn"] not in taken:
        due = (t["turn"], "a job's end in the room" if job_end(t) else "an answer in the room")
wakes = tagged("wake", 1)
later = None
def wake_taken(n):
    return n == point.get("wake") or n in taken
if wakes:
    w = wakes[0]
    at = at_of(w)
    if not wake_taken(w["note"]):
        if at is not None and at <= time.time():
            due = due or (w["note"], "the wake the lead set: " + " ".join(text_of(w["note"]).split())[:160])
        else:
            later = (at, " ".join(text_of(w["note"]).split())[:160])
if os.environ.get("ONEIRON_WAKE_ROWS"):
    print(f"rows read: {ROWS[0]}", file=sys.stderr)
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
# take: every due thing at once, so a second read is not due for it; the point moves to where this read ended
took = [t["turn"] for t in turns if t["row"]["author"] != lead and t["end"] == "Complete" and t["turn"] not in taken]
wake = point.get("wake")
if wakes and not wake_taken(wakes[0]["note"]) and at_of(wakes[0]) is not None and at_of(wakes[0]) <= time.time():
    took.append(wakes[0]["note"]); wake = wakes[0]["note"]
# the ids it took, the first 64 of them (the point holds where the read ended; the ids say what, for a person)
note("wake-taken", "wake taken", f"room {json.dumps(read_on) if read_on is not None else '-'}\nwake {wake or '-'}\ntook {' '.join(took[:64])}" + (f" (+{len(took) - 64} more)" if len(took) > 64 else ""))
print("taken: " + due[1])
PY
