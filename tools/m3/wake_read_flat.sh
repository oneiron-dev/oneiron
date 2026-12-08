#!/usr/bin/env bash
# wake_read_flat.sh: THE WAKE READ-OUT TAKES THE SAME TIME IN A YEAR-OLD COMPANY AS IN A NEW ONE (row
# m3-wake-read-flat-in-old-vault; the owner's line 1, usable: a carrier polls this read for every company; q148). Its OWN
# throwaway vault on A (this machine) and B (a second host on this machine; no ssh), made and removed, ONE fixture company
# moved in by tools/m3/move_company_in.sh and its carrier made by tools/m3/carrier.sh make; no lead, no loop, no job, no
# unit and no model is started, no key printed. Then:
#   stages  the company at a small stage (400 turns, 64 notes) and at a large one (3000 turns, 3000 notes): the Owner's
#           notes and posts through A's door, the lead's wake on a turn in the room and the Owner's resume set once; at
#           each stage the carrier takes once after the fill, then 8 turns more (7 the lead's, one an answer of the
#           Owner's), the vault rests (M3_SETTLE seconds, default 5) and the carrier's talk.wake.read is clocked: one
#           warm-up run, then 5 runs, the median counted; its line and what is due are the same at both stages; then
#           the carrier takes that answer;
#   polls   3000 turns more of the Owner's, each Incomplete (no answer: nothing is due), the mark far behind them; the
#           carrier polls 5 times (tools/m3/company_wake.sh poll, the read and the take that moves the mark when the read
#           went past a page): the fifth poll's rows are no more than the second's.
# GREEN: the large stage's median within 1.5 times the small stage's, the same line at both, and the polls' rows flat.
# With no M1_PROGRAM it builds this tree's program first (cargo).
#   [M1_PROGRAM=<oneiron>] [M3_SETTLE=5] bash tools/m3/wake_read_flat.sh [--keep]
# One line a stage, one a poll, then the last line: "wake read flat: green: the wake read-out takes the same time in a
# year-old company as in a new one ..." or "wake read flat: red, <why>"; exit 0, 1, 2 (usage).
# M3 piece: 7
set -uo pipefail
here=$(cd "$(dirname "$0")" && pwd); m2=$(cd "$here/../m2" && pwd)
KEEP=""
case "${1:-}" in "") ;; --keep) KEEP=--keep ;; *) sed -n '2,${/^#/!q;p}' "$0"; exit 2 ;; esac
set -- $KEEP
eval "$(sed -e '/^team_claim_dep() {/,$d' -e "s|^HERE=.*|HERE=$m2|" "$m2/team_claim_dep.sh")"
# shellcheck source=move_company_in.sh
. "$here/move_company_in.sh"
# shellcheck source=carrier.sh
. "$here/carrier.sh"
red() { echo "wake read flat: red, $1"; exit 1; }
build || red "$WHY"
need_a && need_pack notes && need_pack talk && need_b || red "$WHY"
PA=$M1_PROGRAM; DOOR_A=$T/a.keys/door; PB=$TB/o; DOOR_B=$TB/b.keys/door; FA=$T; SEAT_A=$T/a.seat; SEAT_B=$TB/b.seat
rec() { sed -n "s/^$2=//p" "$FA/lead-$1.made" | head -1; }
mkdir -p "$T/folder-co-w" && printf '# Handover\nNEXT: fold the kestrel ledger.\n' > "$T/folder-co-w/HANDOVER.md"
move_company_in co-w "$T/folder-co-w" > "$T/move.co-w" 2>&1 || red "co-w did not move in: $WHY $(first "$T/move.co-w")"
carrier_make co-w > "$T/carrier.co-w" 2>&1 || red "the carrier of co-w was not made: $WHY $(first "$T/carrier.co-w")"
P=$(rec co-w place) ROOM=$(rec co-w room) LEAD=$(rec co-w person)
wake() { ( cd "$T" && env -i PATH=/usr/bin:/bin ONEIRON_PROGRAM="$PA" ONEIRON_DOOR="$SEAT_A" ONEIRON_AS="$1" ONEIRON_WAKE_ROWS=1 timeout 900 bash "$here/company_wake.sh" "${@:2}" ); }
wake "$FA/lead-co-w" set "$P" - "fold the next kestrel page" > "$T/set" 2>&1 || red "the lead's wake: $(first "$T/set")"
( cd "$T" && env -i PATH=/usr/bin:/bin ONEIRON_PROGRAM="$PA" ONEIRON_DOOR="$DOOR_A" timeout 120 bash "$here/company_wake.sh" resume "$P" ) > "$T/resume" 2>&1 \
  || red "the Owner's resume: $(first "$T/resume")"
export M3_T=$T M3_PA=$PA M3_DOOR_A=$DOOR_A M3_SEAT_A=$SEAT_A M3_P=$P M3_ROOM=$ROOM M3_LEAD=$LEAD M3_HERE=$here
export M3_CARRIER=$FA/carrier-co-w M3_LEADKEY=$FA/lead-co-w M3_SETTLE=${M3_SETTLE:-5}
python3 -I - <<'PY'
import json, os, socket, statistics, subprocess, sys, time
T, PA, DOOR, SEAT, P, ROOM, LEAD, HERE = (os.environ[k] for k in ("M3_T", "M3_PA", "M3_DOOR_A", "M3_SEAT_A", "M3_P", "M3_ROOM", "M3_LEAD", "M3_HERE"))
CARRIER, LEADKEY, SETTLE = os.environ["M3_CARRIER"], os.environ["M3_LEADKEY"], float(os.environ["M3_SETTLE"])
PLACE = json.loads(P)
BOUND, RUNS = 1.5, 5
def red(why):
    print(f"wake read flat: red, {why}"); sys.exit(1)
def ask(params):
    with socket.socket(socket.AF_UNIX) as s:
        s.settimeout(900); s.connect(DOOR)
        s.sendall((json.dumps({"jsonrpc": "2.0", "id": 1, "method": "calls", "params": params}) + "\n").encode())
        return json.loads(s.makefile("rb").readline())
def calls(items):
    out = []
    for i in range(0, len(items), 50):
        got = ask({"calls": items[i:i + 50]})
        answers = (got.get("result") or {}).get("answers") or []
        if len(answers) != len(items[i:i + 50]):
            red(f"the door answered {len(answers)} of {len(items[i:i + 50])} calls: {json.dumps(got)[:300]}")
        for a in answers:
            if "error" in a:
                e = a["error"] if isinstance(a["error"], dict) else {}
                red(f"the Owner's {items[0]['verb']} was refused: {e.get('message')} ({json.dumps((e.get('data') or {}).get('word'))})")
            out.append(a["result"])
    return out
HEAD = {"at": None}
def post(text, end="Complete"):
    return {"verb": "talk.turn.post", "place": PLACE, "args": {"placing": {"room": ROOM, "thread": None, "head": HEAD["at"], "answers": None, "addressed": [],
            "once_for": None, "continues": None, "regenerates": None, "started_session": None}, "parts": [{"text": text, "quote": None}], "end": end}}
def moved(out):
    """The head after a post: the one its answer gives."""
    o = out.get("output") if isinstance(out.get("output"), dict) else out
    HEAD["at"] = o.get("head") or o.get("turn") or HEAD["at"]
def owner_posts(texts, end="Complete"):
    """The Owner's posts through A's door, each on the head the one before gave (one request a turn)."""
    for text in texts:
        moved(calls([post(text, end)])[0])
def note(n):
    return {"verb": "notes.create", "place": PLACE, "args": {"kind": "observation", "title": f"kestrel ledger page {n}", "text": f"the margin of page {n}: " + "words " * 20,
            "tags": ["ledger", f"page-{n % 7}"], "about": [], "overrides": {"extraction": None, "level": None, "retention": None, "archive_after_days": None},
            "source": "Observed", "written_from": [], "origin": None}}
def as_key(key, verb, args):
    t0 = time.monotonic()
    p = subprocess.run([PA, "call", verb, "--place", P, json.dumps(args)], capture_output=True, text=True, timeout=600,
                       env={"PATH": "/usr/bin:/bin", "ONEIRON_DOOR": SEAT, "ONEIRON_AS": key}, cwd=T)
    secs = time.monotonic() - t0
    try:
        out = json.loads(p.stdout)
    except ValueError:
        out = {}
    if p.returncode or out.get("answer") != "done":
        red(f"{verb} with the key {os.path.basename(key)}: {(p.stdout or p.stderr).strip()[-300:]}")
    return out["output"], secs
def wake(verb):
    return as_key(CARRIER, f"talk.wake.{verb}", {"room": ROOM, "lead": LEAD, "page": 64})[0]
def load():
    return open("/proc/loadavg").read().split()[0]
made = {"turns": 0, "notes": 0}
def fill(turns, notes):
    calls([note(n) for n in range(made["notes"], notes)]); made["notes"] = max(made["notes"], notes)
    owner_posts(f"the Owner's turn {n}: the kestrel ledger, page {n}" for n in range(made["turns"], turns)); made["turns"] = max(made["turns"], turns)
seen = {}
HEAD["at"] = (calls([{"verb": "talk.read.room", "place": PLACE, "args": {"room": ROOM, "after": None, "rows": 1, "order": "NewestFirst"}}])[0].get("output") or {}).get("head")
for turns, notes in ((400, 64), (3000, 3000)):
    t0 = time.monotonic()
    fill(turns, notes)
    took = wake("take")
    if not took.get("taken"):
        red(f"the take after the fill to {turns} turns took nothing: {took.get('line')}")
    for k in range(8):
        if k == 4:
            owner_posts([f"the Owner's answer at the stage of {turns} turns"])
        else:
            moved(as_key(LEADKEY, "talk.turn.post", post(f"the lead's turn {k} at the stage of {turns} turns")["args"])[0])
    filled = time.monotonic() - t0
    time.sleep(SETTLE)
    wake("read")
    times, lines = [], set()
    for _ in range(RUNS):
        out, secs = as_key(CARRIER, "talk.wake.read", {"room": ROOM, "lead": LEAD, "page": 64})
        times.append(secs); lines.add(out["line"]); rows = out.get("rows")
    if len(lines) != 1:
        red(f"the read-out said more than one line at the stage of {turns} turns: {sorted(lines)}")
    line = lines.pop()
    med = statistics.median(times)
    seen[turns] = (med, line, rows)
    print(f"stage of {turns} turns, {notes} notes (filled in {filled:.1f} s, rested {SETTLE:g} s): the read-out's median {med:.3f} s "
          f"(runs {' '.join(f'{t:.3f}' for t in times)}), rows {rows}, load {load()}, line '{line}'", flush=True)
    if line != "due now: an answer in the room":
        red(f"at the stage of {turns} turns the read-out says '{line}', not the Owner's answer due")
    took = wake("take")
    if took.get("line") != "taken: an answer in the room":
        red(f"the take of the answer at the stage of {turns} turns says '{took.get('line')}'")
(small, sline, _), (large, lline, _) = seen[400], seen[3000]
if sline != lline:
    red(f"the line differs between the stages: '{sline}' at 400 turns, '{lline}' at 3000")
ratio = large / small
if ratio > BOUND:
    red(f"GROWS: talk.wake.read: {small:.3f} s at 400 turns and 64 notes, {large:.3f} s at 3000 turns and 3000 notes ({ratio:.2f} times, bound {BOUND})")
# the polls: a room where nothing is due, the mark far behind
t0 = time.monotonic()
owner_posts((f"the Owner's unfinished turn {n}" for n in range(3000)), end="Incomplete")
print(f"polls: 3000 unfinished turns of the Owner's in {time.monotonic() - t0:.1f} s, nothing due", flush=True)
before = wake("read")["line"]
polls = []
for n in range(5):
    p = subprocess.run(["bash", f"{HERE}/company_wake.sh", "poll", P, ROOM, LEAD], capture_output=True, text=True, timeout=900, cwd=T,
                       env={"PATH": "/usr/bin:/bin", "ONEIRON_PROGRAM": PA, "ONEIRON_DOOR": SEAT, "ONEIRON_AS": CARRIER, "ONEIRON_WAKE_ROWS": "1"})
    rows = [l.split(": ", 1)[1] for l in p.stderr.splitlines() if l.startswith("rows read: ")]
    if p.returncode or not rows:
        red(f"the carrier's poll {n + 1}: exit {p.returncode}: {(p.stderr or p.stdout).strip()[-300:]}")
    polls.append(int(rows[-1]))
    print(f"poll {n + 1} of a room of 3000 turns where nothing is due: rows {rows[-1]}, line '{p.stdout.strip()}'", flush=True)
    if p.stdout.strip() != before:
        red(f"the poll {n + 1} says '{p.stdout.strip()}', the read said '{before}' before the polls")
if before.startswith("due now"):
    red(f"in the room of 3000 unfinished turns something is due: '{before}'")
if polls[4] > polls[1]:
    red(f"the fifth poll read {polls[4]} rows, the second {polls[1]}: every poll reads the room again from its mark")
print(f"wake read flat: green: the wake read-out takes the same time in a year-old company as in a new one (talk.wake.read {small:.3f} s at 400 turns "
      f"and 64 notes, {large:.3f} s at 3000 turns and 3000 notes, {ratio:.2f} times, bound {BOUND}; one line '{sline}' at both; the polls of a room where "
      f"nothing is due read {', '.join(map(str, polls))} rows)")
PY
