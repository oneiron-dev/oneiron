#!/usr/bin/env bash
# orphan_start_mark.sh: A SESSION MARK THAT NEVER OPENED A TURN IS CLOSED WITHOUT A TURN IN THE ROOM (row
# hole-orphan-start-mark-closed-quietly; ja-ocr's hole of 9 Dec 07:55: a hook start of 07:38 that named no session and was
# given no words left its mark hook-start-... and opened no turn; the start of 07:44 left it alone, inside the bound, and
# its turn ended cleanly; the start of 07:55 found the mark's beat 1044 s old and closed it as ENDED WITHOUT AN END in a
# NEW turn, after the clean turn of 07:44, and its sentence said "of this seat" twice). Now a gone mark under which no
# turn was opened (its start named no room it opened a turn in, took no door's turn, and its session noted no write)
# is ended with NO turn in the room: ONE note of the seat at its own place, of kind research tagged start-mark-ended and
# read only when asked for by name, names its session, when it began, its last beat and the reason (ended, no turn);
# nothing is posted and the start's page names no session ended without an end. A gone mark WITH an open turn is still
# closed as ENDED WITHOUT AN END, and the closing names when that session began and its last beat; "of this seat" once.
# Its OWN scratch vault on A (this machine) and B (a second host on this machine; no ssh), made and removed here: no
# unit, no lane or trial folder, no real company's folder, no lead and no model started, no key printed. A fixture
# company moves in by the one command (tools/m3/move_company_in.sh); its lead is the ONE attached seat. Every start runs
# the kit's hook line as the SSH form does (SSH_CONNECTION set; no kit server took the start), so the mark's beat
# decides whether its harness is gone; the check AGES a mark's beat past the bound of 600 s, it does not sleep it out:
#   (i)   a start with no session and no words (the mark alone, no turn); a second start inside the bound with a whole
#         clean turn; the first mark's beat aged past the bound; a third start: the room holds the clean turn and NO
#         closure turn after it, the mark is gone, its note reads ended with its reason, begin time and last beat, and
#         the third start's page names no session ENDED WITHOUT AN END
#   (ii)  a start that opened a turn and died; its beat aged past the bound; a next start: ONE closure turn, naming that
#         session's begin time and last beat, "of this seat" once in it, and the start's ONE line
#   (iii) a mark alone and an opened turn that died, both inside the bound; a next start closes nothing
# With no M1_PROGRAM it builds this tree's program first (cargo).
#   [M1_PROGRAM=<oneiron>] bash tools/m2/orphan_start_mark.sh [--keep]
# Lines "(i) pass: ...", "(ii) pass: ...", "(iii) pass: ...", then the last line: "orphan start mark: green: a mark with
# no turn is closed without a turn" or "orphan start mark: red, <first unexpected answer>"; exit 0, 1, 2 (usage).
set -uo pipefail
m2=$(cd "$(dirname "$0")" && pwd); m3=$(cd "$m2/../m3" && pwd)
case "${1:-}" in ""|--keep) ;; *) sed -n '2,${/^#/!q;p}' "$0"; exit 2 ;; esac
[ $# -le 1 ] || { sed -n '2,${/^#/!q;p}' "$0"; exit 2; }
eval "$(sed -e '/^team_claim_dep() {/,$d' -e "s|^HERE=.*|HERE=$m2|" "$m2/team_claim_dep.sh")"
# shellcheck source=../m3/move_company_in.sh
. "$m3/move_company_in.sh"
red() { echo "orphan start mark: red, $1"; exit 1; }
build || red "$WHY"
need_a && need_pack notes && need_pack talk && need_b || red "$WHY"
PA=$M1_PROGRAM; DOOR_A=$T/a.keys/door; PB=$TB/o; DOOR_B=$TB/b.keys/door; FA=$T; SEAT_A=$T/a.seat; SEAT_B=$TB/b.seat
rec() { sed -n "s/^$2=//p" "$FA/lead-$1.made" | head -1; }

cat > "$T/orphan.py" <<'PY'
import json, os, subprocess, sys, time
program, door, key, place, room = sys.argv[1:6]
LINE, MARK = "an earlier session of this seat ended without an end: ", "ENDED WITHOUT AN END: "
OPENED, TAG, KIND, REASON = "turn started with the vault's recall", "start-mark-ended", "research", "reason: ended, no turn: "
BOUND = 600
FAR = {"SSH_CONNECTION": "192.0.2.1 50000 192.0.2.2 22"}   # what sshd sets at the far end (a documentation address)
case = "setup"

def red(why):
    print(f"RED {case}: {why}", flush=True); sys.exit(1)

ENV = {"PATH": "/usr/bin:/bin", "ONEIRON_DOOR": door, "ONEIRON_AS": key, "ONEIRON_PLACE": place, "ONEIRON_ROOM": room}

def hook(event, args, said=""):
    p = subprocess.run([program, "hook", event] + args, input=said, env=dict(ENV, **FAR), stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True, timeout=180)
    if p.returncode != 0: red(f"hook {event} exited {p.returncode}: {(p.stderr or p.stdout).strip()[:300]}")
    return p.stdout, p.stderr

def start(task):
    out, err = hook("start", ["--query", task])
    return out

def end(task):
    out, err = hook("end", [], f"asked: {task}\ndone and said: the turn of {task!r} ended in order\n")
    if "kept turn" not in out: red(f"the end of {task!r} kept no turn: {(err or out)[:300]!r}")

def call(verb, args):
    p = subprocess.run([program, "call", verb, "--place", place, json.dumps(args)], env=ENV, stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True, timeout=120)
    try:
        got = json.loads(p.stdout)
    except ValueError:
        got = {}
    if got.get("answer") != "done": red(f"{verb} as the lead: {(p.stdout or p.stderr).strip()[:300]}")
    return got["output"]

def turns():
    """The seat's room as its lead reads it: [(turn, end, its whole text)] oldest first."""
    out, after = [], None
    while True:
        page = call("talk.read.room", {"room": room, "after": after, "rows": 200, "order": "OldestFirst", "limit": 4000})
        for t in page.get("turn_headers") or page.get("turns") or []:
            out.append((t.get("turn"), t.get("end"), "".join((m.get("text") or "") for m in t.get("messages") or [])))
        after = page.get("next_after")
        if not after: return out

def marks():
    """The marks of open starts in the seat's key folder: {session: (path, text)}."""
    d = os.path.join(key, "sessions-open")
    out = {}
    for f in sorted(os.listdir(d)) if os.path.isdir(d) else []:
        if "." in f: continue
        text = open(os.path.join(d, f), encoding="utf-8").read()
        out[text.split("\n", 1)[0].strip()] = (os.path.join(d, f), text)
    return out

def new_mark(before):
    m = {s: v for s, v in marks().items() if s not in before}
    if len(m) != 1: red(f"the start left {len(m)} new marks, not 1")
    return next(iter(m.items()))

def utc(seconds):
    return time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime(seconds))

def age(path, by=2 * BOUND):
    """The mark's beat put back past the bound (its time of change), as a start long gone leaves it. Its last beat."""
    at = int(time.time()) - by
    os.utime(path, (at, at))
    return utc(at)

def began(text):
    return utc(int(text.split("\n")[1].strip()) // 1_000_000_000)

def ended_notes():
    listed = call("notes.list", {"kind": KIND, "tag": TAG, "about": None, "count": 20})
    return [n for n in listed if TAG in (n.get("tags") or [])]

def note_text(note):
    got = call("memory.read_document_at", {"document": {"entity": note["note"], "fork": None}, "at": None, "offset": 0, "count": 4000})
    return got.get("text") or json.dumps(got)

def closures(ts):
    return [(t, end, text) for t, end, text in ts if MARK in text]

def ended_lines(page):
    return [l for l in page.split("\n") if LINE in l or MARK in l]

# (i) the mark alone, a clean turn inside the bound, then a start past the bound: no closure turn
case = "(i)"
if marks(): red(f"the case starts with marks {list(marks())} open")
t0 = turns()
before = marks()
page = start("")
alone, (alone_path, alone_text) = new_mark(before)
if not alone.startswith("hook-start-"): red(f"a start with no session marked {alone}, not a hook-start mark")
if "\nroom " in alone_text: red("the start with no words and no session names a room it opened a turn in")
if len(turns()) != len(t0): red("the start with no words and no session posted a turn in the room")
task_b = "the clean turn of (i): fold the heron ledger"
page_b = start(task_b)
if ended_lines(page_b): red(f"the start inside the bound named a session ended without an end: {ended_lines(page_b)[0][:300]!r}")
if alone not in marks(): red("the start inside the bound closed the mark alone")
end(task_b)
ts = turns()
clean = [(t, e, x) for t, e, x in ts if x.startswith(OPENED) and f"asked: {task_b}" in x]
if len(clean) != 1 or clean[0][1] != "Complete": red(f"the clean turn is found {len(clean)} times, or not Complete")
clean_at = [t for t, _, _ in ts].index(clean[0][0])
last_beat = age(alone_path)
start_at = began(alone_text)
task_c = "the third start of (i): fold the margin notes"
page_c = start(task_c)
if ended_lines(page_c): red(f"the third start's page names a session ended without an end: {ended_lines(page_c)[0][:300]!r}")
if alone in marks(): red(f"the mark alone {alone} still stands after a start past the bound")
ts = turns()
after = ts[clean_at + 1:]
if closures(ts): red(f"the room holds a closure turn: {closures(ts)[0][2][:300]!r}")
if [x for _, _, x in after if not (x.startswith(OPENED) and f"asked: {task_c}" in x)]: red(f"the room holds a turn after the clean turn that is not the third start's: {[x[:200] for _, _, x in after]!r}")
notes = [n for n in ended_notes() if alone in (n.get("title") or "")]
if len(notes) != 1: red(f"the mark alone's end is kept in {len(notes)} notes at the seat's place, not 1")
text = note_text(notes[0])
for want in (f"session: {alone}", f"began: {start_at}", f"last beat: {last_beat}", REASON):
    if want not in text: red(f"the note of the mark's end lacks {want!r}: {text[:400]!r}")
end(task_c)
print(f"(i) pass: the mark alone {alone[:28]}... (no turn) left alone by the start inside the bound, whose turn ended Complete; "
      f"the start past the bound ended it with no turn: the room holds the clean turn and after it only the third start's turn, "
      f"no closure; the mark's note reads ended (no turn), began {start_at}, last beat {last_beat}; the third start's page names no session ended without an end", flush=True)

# (ii) an opened turn that died, a start past the bound: ONE closure turn with the session's begin and last beat
case = "(ii)"
if marks(): red(f"the case starts with marks {list(marks())} open")
task_d = "the turn of (ii) that dies: fold the tide tables"
before = marks()
start(task_d)
died, (died_path, died_text) = new_mark(before)
if "\nroom " not in died_text: red("the start with words names no room it opened a turn in")
start_at = began(died_text)
last_beat = age(died_path)
notes_before = len(ended_notes())
task_e = "the next start of (ii): fold the star charts"
page_e = start(task_e)
lines = [l for l in page_e.split("\n") if LINE in l]
if len(lines) != 1 or died not in lines[0]: red(f"the next start said {len(lines)} lines that a session ended without an end, or not of {died}: {page_e[:400]!r}")
if died in marks(): red(f"the mark {died} still stands")
cl = closures(turns())
if len(cl) != 1: red(f"the room holds {len(cl)} closure turns, not 1")
t, e, text = cl[0]
if e != "Complete": red(f"the closure turn is {e}, not Complete")
if f"asked: {task_d}" not in text: red(f"the closure is not the dead session's turn: {text[:300]!r}")
for want in (f"That session began at {start_at}", f"its mark's last beat was at {last_beat}"):
    if want not in text: red(f"the closure lacks {want!r}: {text[-500:]!r}")
if text.count("of this seat") != 1: red(f"the closure says 'of this seat' {text.count('of this seat')} times, not once: {text[-500:]!r}")
if len(ended_notes()) != notes_before: red("a start mark with an open turn was ended as one with no turn")
end(task_e)
print(f"(ii) pass: the dead session's turn closed ONCE, Complete, as ENDED WITHOUT AN END, naming its begin {start_at} and last beat {last_beat}, 'of this seat' once; the start said one line", flush=True)

# (iii) inside the bound nothing is closed
case = "(iii)"
if marks(): red(f"the case starts with marks {list(marks())} open")
before = marks()
start("")
alone, _ = new_mark(before)
task_f = "the turn of (iii) that dies: fold the river maps"
before = marks()
start(task_f)
died, _ = new_mark(before)
c0, n0 = len(closures(turns())), len(ended_notes())
task_g = "the start of (iii) inside the bound: fold the bell ropes"
page_g = start(task_g)
# the page shows the room's newest turns, (ii)'s closure among them: the start's own ONE line is what a closing says
said = [l for l in page_g.split("\n") if LINE in l]
if said: red(f"a start inside the bound said a session ended without an end: {said[0][:300]!r}")
if alone not in marks() or died not in marks(): red("a start inside the bound closed a mark")
if len(closures(turns())) != c0 or len(ended_notes()) != n0: red("a start inside the bound closed a turn or ended a mark")
end(task_g)
if alone not in marks() or died not in marks(): red("the end of a start inside the bound closed another's mark")
print("(iii) pass: a start inside the bound closed nothing: the mark alone and the open turn's mark stand, no closure turn, no note, no line", flush=True)
PY

CO=co-orphan
move_company_in "$CO" "$T/folder-$CO" > "$T/move.$CO" 2>&1 || red "$CO did not move in: $WHY $(first "$T/move.$CO")"
python3 -I "$T/orphan.py" "$PA" "$SEAT_A" "$FA/lead-$CO" "$(rec $CO place)" "$(rec $CO room)" > "$T/orphan.out" 2> "$T/orphan.err"
rc=$?
sed -e '/^RED /d' "$T/orphan.out"
[ "$rc" = 0 ] || red "$(sed -n 's/^RED //p' "$T/orphan.out" | head -1)$(tail -n 5 "$T/orphan.err" | cut -c1-300)"
echo "orphan start mark: green: a mark with no turn is closed without a turn"
