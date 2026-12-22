#!/usr/bin/env bash
# company_wake.sh: A COMPANY'S WAKE AND PAUSE, HELD IN THE VAULT AND READ OUT BY ONE COMMAND (row
# m3-wake-and-pause-held-in-the-vault; q74 (2) and (3)): the vault HOLDS what is due, the carrier (the loop) stays outside it
# and nothing here starts or stops a lead. Everything is notes at the company's place and the turns of its room, through
# the door of ONEIRON_DOOR with the program of ONEIRON_PROGRAM (else M1_PROGRAM), the key the door or ONEIRON_AS gives:
#   set <place> <unix seconds> <reason> [--entry NAME]
#                                          the lead (its own key): its next wake, not before that time; the newest set counts
#                                          (a note of kind observation tagged wake). "-" for the time: a wake on the next turn in the
#                                          room, with no time of its own (the move-in carries a LOOP-STATE.json with no until so);
#                                          --entry needs a time and names a profile entry, never part of the reason
#   pause <place> | resume <place>         the Owner: the lead is paused, or not (a note tagged wake-pause; the newest counts)
#   end <place> <room> <text>              whoever ran the job (the carrier's key, tools/m3/carrier.sh make; or the Owner's):
#                                          the job's end, by its NAME: talk.turn.job_end writes a turn of the room on its
#                                          head, marked JobEnd on its row (row m3-wake-read-by-mark-and-since); it records an
#                                          end and starts nothing
#   read <place> <room> <lead>             READ ONLY, one line: "paused", "due now: <reason>", "not before <unix seconds>:
#                                          <reason>", "on a turn in the room: <reason>" or "nothing due". Due now: a wake whose
#                                          time has come, or a turn in the room by anyone but the lead that no take has taken:
#                                          "a job's end in the room" for a turn marked JobEnd (by that mark only: a turn whose
#                                          words say "job end" is an answer), else "an answer in the room"; "the Owner's words in
#                                          the room" when his words to the lead are due beside other turns. It reads from the
#                                          point the room's mark holds (the newest take): what came after, not the whole room
#                                          (ONEIRON_WAKE_ROWS=1: "rows read: N" on the standard error)
#   take <place> <room> <lead> [--entry NAME]
#                                          name the entry to take a named wake; the carrier (its own key, tools/m3/carrier.sh make;
#                                          or the Owner's): when due (and not paused), "taken: <reason>" once (the
#                                          room's mark, a row of talk.wake.mark, holds what it took); else the read's line and exit 1
#   poll <place> <room> <lead>             the carrier's poll (row m3-wake-read-flat-in-old-vault): the read, then, when it read
#                                          more than a page of rows (a room with no mark, or one far past its mark) and nothing
#                                          is due, the take, which then takes nothing and leaves the mark at the point it read
#                                          to; prints the read's line (ONEIRON_WAKE_ROWS=1: the rows of both on the standard error)
# read and take are the verbs talk.wake.read and talk.wake.take (row m3-carrier-reads-are-verbs-of-their-own): the read
# is made inside the vault, so the carrier's Grant holds those two and no read of a room's page or a note's text.
# Exit 0, 1 (take: nothing to take; a call refused), 2 usage.
set -uo pipefail
[ $# -ge 2 ] || { sed -n '2,${/^#/!q;p}' "$0"; exit 2; }
exec python3 -I - "$@" <<'PY'
import json, os, re, subprocess, sys, time
verb, place, rest = sys.argv[1], sys.argv[2], sys.argv[3:]
program = os.environ.get("ONEIRON_PROGRAM") or os.environ.get("M1_PROGRAM")
def usage():
    print("usage: company_wake.sh set|pause|resume|end|read|take|poll <place> ...", file=sys.stderr); sys.exit(2)
entry = None
if verb in ("set", "take") and len(rest) == 4:
    if rest[2] != "--entry" or not re.fullmatch(r"[A-Za-z0-9][A-Za-z0-9._-]*", rest[3]):
        usage()
    rest, entry = rest[:2], rest[3]
if not program or verb not in ("set", "pause", "resume", "end", "read", "take", "poll") or (verb in ("set", "end", "read", "take", "poll") and len(rest) != 2):
    usage()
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
def note(tag, title, text, kind="observation"):
    tags = [tag] if entry is None else [tag, "wake-entry:" + entry]
    return call("notes.create", {"kind": kind, "title": title, "text": text, "tags": tags, "about": [],
        "overrides": {"extraction": None, "level": None, "retention": None, "archive_after_days": None}, "source": "Observed", "written_from": [], "origin": None})["note"]
PAGE = int(os.environ.get("ONEIRON_WAKE_PAGE") or 64)   # the rows one page of a read takes
if verb == "set":
    at, why = rest
    if entry is not None:
        if at == "-": usage()
        try:
            if not 0 <= int(at) < 2**64: usage()
        except ValueError:
            usage()
    elif at != "-": int(at)
    print("wake set:", note("wake", f"wake not before {int(at)}" if at != "-" else "wake on a turn in the room", "the next wake's reason: " + why)); sys.exit(0)
if verb in ("pause", "resume"):
    print(f"{verb}d:", note("wake-pause", "paused" if verb == "pause" else "resumed", f"the Owner {verb}d the lead")); sys.exit(0)
if verb == "end":
    room, said = rest
    # no head named: talk.turn.job_end follows the room's own head (a carrier's Grant holds no talk.read.room; q102)
    posted = call("talk.turn.job_end", {"placing": {"room": room, "thread": None, "head": None, "answers": None, "addressed": [], "once_for": None,
        "continues": None, "regenerates": None, "started_session": None}, "parts": [{"text": said, "quote": None}], "end": "Complete"})
    print("job end:", posted["turn"]); sys.exit(0)
room, lead = rest
# THE CARRIER'S OWN VERBS (row m3-carrier-reads-are-verbs-of-their-own): the read and the take are talk.wake.read and
# talk.wake.take, read inside the vault from the point the room's mark holds (the take's own record, no note), so a
# carrier's Grant holds them and no read of a room's page or a note's text. The line is the one printed before.
args = {"room": room, "lead": lead, "page": PAGE}
if entry is not None:
    args["expect_entry"] = entry
got = call("talk.wake.read" if verb in ("read", "poll") else "talk.wake.take", args)
if verb == "poll":
    rows = got.get("rows", 0)
    if rows > PAGE and not got["line"].startswith("due now"):
        rows += call("talk.wake.take", {"room": room, "lead": lead, "page": PAGE}).get("rows", 0)
    got["rows"] = rows
if os.environ.get("ONEIRON_WAKE_ROWS"):
    print(f"rows read: {got.get('rows', 0)}", file=sys.stderr)
print(got["line"])
sys.exit(0 if verb in ("read", "poll") or got.get("taken") else 1)
PY
