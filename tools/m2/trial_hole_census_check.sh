#!/usr/bin/env bash
# trial_hole_census_check.sh: THE TRIAL'S HOLES COUNTED BY STRETCH, THE APPARATUS'S IN A COLUMN OF THEIR OWN (row
# trial-holes-by-stretch-apparatus-apart; the Orchestrator's sections of 9 Dec 12:33, 13:05, 13:18 and 13:54): the check of
# tools/m2/trial_hole_census.py on its OWN scratch vault on A (this machine) and B (a second host on this machine; no ssh),
# made and removed here: no unit, no lane or trial folder, no real company's folder, no lead and no model started, no key
# printed. A fixture company moves in by the one command (tools/m3/move_company_in.sh); its lead is the ONE attached seat,
# its hooks run as the kit's SSH form does (SSH_CONNECTION set), and the check AGES a mark's beat past the bound of 600 s
# (its time of change), as orphan_start_mark.sh does. It writes the loop's hooks.jsonl as the company's loop does (start
# and end rows with session, turn, began) and ONE upgrade's run.log (census, UPGRADED, final checks), then, in order:
#   stretch 1: loop turn A (ja-ocr-turn-...) starts and is killed (no end, its mark aged); loop turn B's start closes it
#     (ENDED WITHOUT AN END: a product hole) and ends; then ONE read by the seat's key outside every turn (notes.list):
#     a plain read leaves no receipt, so the census is given the door's own log (--log), which holds it
#   the upgrade: its check's window holds a start of no session and no words (hook-start-cbf29ce484222325-..., aged) and a
#     start named upgrade-check-... with no room whose end is lost (its mark stays in sessions-open)
#   stretch 2: loop turn C's start ends the aged mark of no words with no turn (a start-mark-ended note); inside C a
#     nameless start WITH words opens a turn and dies (aged); loop turn D's start closes it; C and D end
# It passes when the census prints stretch 1 VOID by 1 read (its turns A and B and A's product hole listed, in no total),
# stretch 2 counted (the check's window voids none): turns 2, product holes 0, apparatus holes 2 (the note of the
# no-words mark and the upgrade-check mark), to look at 1 (the nameless start after the first named turn), and its last
# line 'trial census: 2 stretches (1 VOID): 2 turns, 0 product holes, 2 apparatus holes, 1 to look at ...'; and when the
# same census with no log says that it counts no plain read (it cannot see the one in stretch 1).
# With no M1_PROGRAM it builds this tree's program first (cargo).
#   [M1_PROGRAM=<oneiron>] bash tools/m2/trial_hole_census_check.sh [--keep]
# The census's lines, then the last line: "trial hole census: ... green" or "trial hole census: red, <first unexpected
# answer>"; exit 0, 1, 2 (usage).
set -uo pipefail
m2=$(cd "$(dirname "$0")" && pwd); m3=$(cd "$m2/../m3" && pwd)
case "${1:-}" in ""|--keep) ;; *) sed -n '2,${/^#/!q;p}' "$0"; exit 2 ;; esac
[ $# -le 1 ] || { sed -n '2,${/^#/!q;p}' "$0"; exit 2; }
eval "$(sed -e '/^team_claim_dep() {/,$d' -e "s|^HERE=.*|HERE=$m2|" "$m2/team_claim_dep.sh")"
# shellcheck source=../m3/move_company_in.sh
. "$m3/move_company_in.sh"
red() { echo "trial hole census: red, $1"; exit 1; }
build || red "$WHY"
need_a && need_pack notes && need_pack talk && need_b || red "$WHY"
PA=$M1_PROGRAM; DOOR_A=$T/a.keys/door; PB=$TB/o; DOOR_B=$TB/b.keys/door; FA=$T; SEAT_A=$T/a.seat; SEAT_B=$TB/b.seat
rec() { sed -n "s/^$2=//p" "$FA/lead-$1.made" | head -1; }

cat > "$T/holes.py" <<'PY'
import json, os, subprocess, sys, time
program, door, key, place, room, here = sys.argv[1:7]
LINE = "an earlier session of this seat ended without an end: "
FAR = {"SSH_CONNECTION": "192.0.2.1 50000 192.0.2.2 22"}   # what sshd sets at the far end (a documentation address)
HOOKS, RUN = os.path.join(here, "hooks.jsonl"), os.path.join(here, "upgrades", "20000101-000000-check", "run.log")
os.makedirs(os.path.dirname(RUN), exist_ok=True)
ENV = {"PATH": "/usr/bin:/bin", "ONEIRON_DOOR": door, "ONEIRON_AS": key, "ONEIRON_PLACE": place, "ONEIRON_ROOM": room}
case = "setup"

def red(why):
    print(f"RED {case}: {why}", flush=True); sys.exit(1)

def local(t=None):
    return time.strftime("%Y-%m-%d %H:%M:%S", time.localtime(t))

def hook(event, args, said="", session=None, room_too=True):
    env = dict(ENV, **FAR)
    if session: env["ONEIRON_SESSION"] = session
    if not room_too: env.pop("ONEIRON_ROOM")
    t0 = time.time()
    p = subprocess.run([program, "hook", event] + args, input=said, env=env, stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True, timeout=180)
    if p.returncode != 0: red(f"hook {event} exited {p.returncode}: {(p.stderr or p.stdout).strip()[:300]}")
    return p.stdout, time.time() - t0

def row(r):
    with open(HOOKS, "a", encoding="utf-8") as f: f.write(json.dumps(r) + "\n")

def loop_start(session, words):
    out, secs = hook("start", ["--query", words], session=session)
    row({"at": local(), "hook": "start", "rc": 0, "seconds": round(secs, 1), "stdout": out, "session": session, "turn": session[12:27], "began": local()})
    return out

def loop_end(session, words):
    out, secs = hook("end", [], f"asked: {words}\ndone and said: the turn ended in order\n", session=session)
    if "kept turn" not in out: red(f"the end of {session} kept no turn: {out[:300]!r}")
    row({"at": local(), "hook": "end", "rc": 0, "seconds": round(secs, 1), "stdout": out, "session": session, "turn": session[12:27], "began": local(), "stamp": session[12:25]})

def marks():
    d = os.path.join(key, "sessions-open")
    out = {}
    for f in sorted(os.listdir(d)) if os.path.isdir(d) else []:
        if "." in f: continue
        out[open(os.path.join(d, f), encoding="utf-8").read().split("\n", 1)[0].strip()] = os.path.join(d, f)
    return out

def age(session):
    at = int(time.time()) - 1200
    os.utime(marks()[session], (at, at))

def name(tag):
    time.sleep(1.1)
    return f"ja-ocr-turn-{time.strftime('%Y%m%d-%H%M%S')}-{tag}"

def say(line):
    with open(RUN, "a", encoding="utf-8") as f: f.write(f"{local()} {line}\n")

if marks(): red(f"the check starts with marks {list(marks())} open")
start = time.time(); time.sleep(1.1)
case = "stretch 1"
A = name("a0a0a0")
loop_start(A, "the loop turn A that is killed: fold the heron ledger")
if A not in marks(): red(f"loop turn A left no mark under {A}")
age(A)
B = name("b0b0b0")
out = loop_start(B, "the loop turn B: fold the margin notes")
if not [l for l in out.split("\n") if LINE in l and A in l]: red(f"loop turn B's start did not close A: {out[:300]!r}")
loop_end(B, "the loop turn B: fold the margin notes")
time.sleep(3.5)
p = subprocess.run([program, "call", "notes.list", "--place", place, json.dumps({"kind": None, "tag": None, "about": None, "count": 1})], env=ENV, stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True, timeout=120)
if '"answer":"done"' not in p.stdout.replace(" ", ""): red(f"the seat's read outside its turns: {(p.stdout or p.stderr)[:300]}")
outside = time.time()
time.sleep(3.5)
case = "the upgrade"
say("ja-ocr-trial before census: vault_census.py (0 s); places 2, rooms 1")
time.sleep(1.1)
say("ja-ocr-trial UPGRADED from 0000000000 to 1111111111: green")
time.sleep(1.1)
before = set(marks())
hook("start", ["--query", "", "--room", ""], room_too=False)
nowords = [s for s in marks() if s not in before]
if len(nowords) != 1 or not nowords[0].startswith("hook-start-cbf29ce484222325-"): red(f"the start of no words left the marks {nowords}")
nowords = nowords[0]
age(nowords)
check = f"upgrade-check-1111111111-{time.strftime('%Y%m%dT%H%M%S', time.gmtime())}"
hook("start", ["--query", "", "--room", ""], session=check, room_too=False)
if check not in marks(): red(f"the named check's start left no mark {check}")
time.sleep(1.1)
say("locked timing: final checks 3 s; both locks held 3 s")
time.sleep(3.5)
case = "stretch 2"
C = name("c0c0c0")
loop_start(C, "the loop turn C: fold the star charts")
if nowords in marks(): red("loop turn C's start did not end the aged mark of no words")
if check not in marks(): red("loop turn C's start took the live mark of the named check")
before = set(marks())
hook("start", ["--query", "a stray nameless start: fold the river maps"])
stray = [s for s in marks() if s not in before]
if len(stray) != 1 or not stray[0].startswith("hook-start-") or stray[0].startswith("hook-start-cbf29ce484222325-"): red(f"the nameless start with words left the marks {stray}")
stray = stray[0]
age(stray)
loop_end(C, "the loop turn C: fold the star charts")
D = name("d0d0d0")
out = loop_start(D, "the loop turn D: fold the bell ropes")
if not [l for l in out.split("\n") if LINE in l and stray in l]: red(f"loop turn D's start did not close the stray start: {out[:300]!r}")
loop_end(D, "the loop turn D: fold the bell ropes")
time.sleep(1.1)
print(json.dumps({"from": start, "to": time.time(), "outside": outside, "A": A, "B": B, "C": C, "D": D, "nowords": nowords, "check": check, "stray": stray}))
PY

CO=co-holes
move_company_in "$CO" "$T/folder-$CO" > "$T/move.$CO" 2>&1 || red "$CO did not move in: $WHY $(first "$T/move.$CO")"
python3 -I "$T/holes.py" "$PA" "$SEAT_A" "$FA/lead-$CO" "$(rec $CO place)" "$(rec $CO room)" "$T" > "$T/holes.out" 2> "$T/holes.err"
rc=$?
[ "$rc" = 0 ] || red "$(sed -n 's/^RED //p' "$T/holes.out" | head -1)$(tail -n 5 "$T/holes.err" | cut -c1-300)"
made=$(tail -1 "$T/holes.out")
got() { python3 -I -c 'import json, sys; print(json.loads(sys.argv[1])[sys.argv[2]])' "$made" "$1"; }
census() {
  python3 -I "$m2/trial_hole_census.py" --program "$PA" --door "$DOOR_A" --seat "$(rec $CO person)" --place "$(rec $CO place)" \
    --room "$(rec $CO room)" --keys "$FA/lead-$CO" --hooks "$T/hooks.jsonl" --upgrades "$T/upgrades" --from "$(got from)" --to "$(got to)" "$@"
}
census > "$T/bare.out" 2> "$T/census.err" || red "the census with no log gave exit $?: $(first "$T/census.err" "$T/bare.out")"
grep -q '^reads: by the receipts alone (no --log and no --unit given): a plain read .* is NOT COUNTED here$' "$T/bare.out" || red "the census with no log does not say that it counts no plain read: $(grep -m1 '^reads: ' "$T/bare.out")"
census --log "$T/a.run.log" > "$T/census.out" 2> "$T/census.err" || red "the census gave exit $?: $(first "$T/census.err" "$T/census.out")"
cat "$T/census.out"
grep -q "^reads: [0-9]* by a person's key in the door's own log from " "$T/census.out" || red "the census does not count the reads of the door's own log: $(grep -m1 '^reads: ' "$T/census.out")"
s1=$(grep -m1 '^stretch ' "$T/census.out"); s2=$(grep '^stretch ' "$T/census.out" | sed -n 2p)
[ "$(grep -c '^stretch ' "$T/census.out")" = 2 ] || red "the census printed $(grep -c '^stretch ' "$T/census.out") stretches, not 2"
case "$s1" in *": VOID (0 acts, 1 reads by the seat's key outside its sessions, first "*": notes.list x1)"*) ;; *) red "stretch 1 is not VOID by the one read outside: ${s1:0:300}" ;; esac
case "$s1" in *"turns 2: $(got A), $(got B);"*) ;; *) red "stretch 1 does not list the turns A and B: ${s1:0:300}" ;; esac
case "$s1" in *"product holes 1: "*"closure turn, $(got A),"*"; apparatus holes 0: -; to look at 0: -;"*"in NO total") ;; *) red "stretch 1 does not hold A's closure in the product's column, in no total: ${s1:0:400}" ;; esac
case "$s2" in *": counts (0 acts, 0 reads by the seat's key outside its sessions)"*) ;; *) red "stretch 2 (with the check's window) is not counted: ${s2:0:300}" ;; esac
case "$s2" in *"turns 2: $(got C), $(got D); product holes 0: -; apparatus holes 2: "*) ;; *) red "stretch 2's turns or product holes are wrong: ${s2:0:400}" ;; esac
case "$s2" in *"note start-mark-ended, $(got nowords),"*) ;; *) red "the ended mark of no words is not in the apparatus's column: ${s2:0:500}" ;; esac
case "$s2" in *"mark in sessions-open, $(got check),"*"; to look at 1: "*) ;; *) red "the named check's mark is not in the apparatus's column: ${s2:0:500}" ;; esac
case "$s2" in *"to look at 1: "*"closure turn, $(got stray),"*"; door starts 0: -;"*) ;; *) red "the nameless start after the first named turn is not to look at: ${s2:0:600}" ;; esac
last=$(tail -1 "$T/census.out")
case "$last" in "trial census: 2 stretches (1 VOID): 2 turns, 0 product holes, 2 apparatus holes, 1 to look at "*) ;; *) red "the last line is '$last'" ;; esac
echo "trial hole census: each made orphan in its column (A's closure the product's, the no-words note and the upgrade-check mark the apparatus's, the nameless start after the first named turn to look at), the seat's read outside its sessions voids stretch 1, the check's window voids none; green"
