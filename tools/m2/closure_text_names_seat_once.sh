#!/usr/bin/env bash
# closure_text_names_seat_once.sh: THE CLOSING LINE OF AN ORPHANED START NAMES THE SEAT ONCE (row
# hole-closure-text-names-the-seat-once; ja-ocr's hole of 9 Dec 09:19, said before at 07:55: the text a hook start wrote
# when it closed an orphaned start mark read "by a start of this seat of this seat"; hole-orphan-start-mark-closed-quietly,
# 79b605993c, mended it on rebuild; ja-ocr's 09:19 ran an older program). Wherever a closure is told, the hook start's reply
# and the seat's room, the seat is named once. Its OWN scratch vault on A (this machine) and B (a second host on this
# machine; no ssh), made and removed here: no unit, no lane or trial folder, no real company's folder, no lead and no model
# started, no key printed. A fixture company moves in by the one command (tools/m3/move_company_in.sh); its lead is the ONE
# attached seat. Every start runs the kit's hook line as the SSH form does (SSH_CONNECTION set; no kit server took the
# start), so the mark's beat decides whether its harness is gone; the check AGES a mark's beat past the bound of 600 s:
#   (a) nameless  a start with no session that opened its turn and died; its beat aged past the bound; a new start with
#                 no session closes it: ONE closure turn; no line of the start's reply or of the room holds "of this seat
#                 of this seat"; the closure says "of this seat" once, and the start's ONE line names the mark
#   (b) named     the same for a start that named its session, closed by the start of another named session
# With no M1_PROGRAM it builds this tree's program first (cargo).
#   [M1_PROGRAM=<oneiron>] bash tools/m2/closure_text_names_seat_once.sh [--keep]
# Lines "(a) pass: ...", "(b) pass: ...", then the last line: "closure text names the seat once: green: ..." or "closure
# text names the seat once: red, <first unexpected answer>"; exit 0, 1, 2 (usage).
set -uo pipefail
m2=$(cd "$(dirname "$0")" && pwd); m3=$(cd "$m2/../m3" && pwd)
case "${1:-}" in ""|--keep) ;; *) sed -n '2,${/^#/!q;p}' "$0"; exit 2 ;; esac
[ $# -le 1 ] || { sed -n '2,${/^#/!q;p}' "$0"; exit 2; }
eval "$(sed -e '/^team_claim_dep() {/,$d' -e "s|^HERE=.*|HERE=$m2|" "$m2/team_claim_dep.sh")"
# shellcheck source=../m3/move_company_in.sh
. "$m3/move_company_in.sh"
red() { echo "closure text names the seat once: red, $1"; exit 1; }
build || red "$WHY"
need_a && need_pack notes && need_pack talk && need_b || red "$WHY"
PA=$M1_PROGRAM; DOOR_A=$T/a.keys/door; PB=$TB/o; DOOR_B=$TB/b.keys/door; FA=$T; SEAT_A=$T/a.seat; SEAT_B=$TB/b.seat
rec() { sed -n "s/^$2=//p" "$FA/lead-$1.made" | head -1; }

cat > "$T/closure.py" <<'PY'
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

TWICE, ONCE = "of this seat of this seat", "of this seat"

def run_case(name, first_args, task_d, next_args, task_e, end_args):
    global case
    case = name
    if marks(): red(f"the case starts with marks {list(marks())} open")
    before = marks()
    hook("start", first_args + ["--query", task_d])
    died, (died_path, died_text) = new_mark(before)
    if "\nroom " not in died_text: red("the start with words names no room it opened a turn in")
    age(died_path)
    c0 = len(closures(turns()))
    page, err = hook("start", next_args + ["--query", task_e])
    told = [l for l in (page + err).split("\n") if TWICE in l]
    if told: red(f"a line of the start's reply names the seat twice: {told[0][:300]!r}")
    lines = [l for l in page.split("\n") if LINE in l]
    if len(lines) != 1 or died not in lines[0]: red(f"the start said {len(lines)} lines that a session ended without an end, or not of {died}: {page[:400]!r}")
    if died in marks(): red(f"the mark {died} still stands")
    ts = turns()
    cl = closures(ts)
    if len(cl) != c0 + 1: red(f"the start made {len(cl) - c0} closure turns, not 1")
    t, e, text = [c for c in cl if f"asked: {task_d}" in c[2]][0]
    if e != "Complete": red(f"the closure turn is {e}, not Complete")
    room_twice = [l for _, _, x in ts for l in x.split("\n") if TWICE in l]
    if room_twice: red(f"a line of the room names the seat twice: {room_twice[0][:300]!r}")
    # the closing itself: the turn's last message, from its mark on (its first message, the recall, may show the room)
    text = text[text.rindex(MARK):]
    if text.count(ONCE) != 1: red(f"the closure says {ONCE!r} {text.count(ONCE)} times, not once: {text[-500:]!r}")
    p = subprocess.run([program, "hook", "end"] + end_args, input=f"asked: {task_e}\ndone and said: the turn of {task_e!r} ended in order\n", env=dict(ENV, **FAR), stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True, timeout=180)
    if "kept turn" not in p.stdout: red(f"the end of {task_e!r} kept no turn: {(p.stderr or p.stdout)[:300]!r}")
    said = [l for l in text.split("\n") if ONCE in l][0]
    at = said.index(ONCE)
    print(f"{name} pass: the dead session's mark {died[:32]}... closed by the next start in ONE closure turn, Complete; no line of the start's reply or of the room ({len(ts)} turns) holds {TWICE!r}; the closure names the seat once: ...{said[max(0, at - 70):at + len(ONCE)]!r}", flush=True)

run_case("(a)", [], "the nameless turn of (a) that dies: fold the tide tables", [], "the next nameless start of (a): fold the star charts", [])
run_case("(b)", ["--session", "seat-closure-dies"], "the named turn of (b) that dies: fold the river maps", ["--session", "seat-closure-next"], "the next named start of (b): fold the bell ropes", ["--session", "seat-closure-next"])
PY

CO=co-closure
move_company_in "$CO" "$T/folder-$CO" > "$T/move.$CO" 2>&1 || red "$CO did not move in: $WHY $(first "$T/move.$CO")"
python3 -I "$T/closure.py" "$PA" "$SEAT_A" "$FA/lead-$CO" "$(rec $CO place)" "$(rec $CO room)" > "$T/closure.out" 2> "$T/closure.err"
rc=$?
sed -e '/^RED /d' "$T/closure.out"
[ "$rc" = 0 ] || red "$(sed -n 's/^RED //p' "$T/closure.out" | head -1)$(tail -n 5 "$T/closure.err" | cut -c1-300)"
echo "closure text names the seat once: green: an orphaned start closed by a new hook start (with no session and named); no line of the reply or the room holds 'of this seat of this seat'"
