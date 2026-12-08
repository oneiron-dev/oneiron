#!/usr/bin/env bash
# room_page_stops_at_the_head.sh: THE ROOM PAGE AND THE HEAD MOVE READ ONLY THE HEAD OF THEIR ROOM, HOWEVER LONG THE ROOM
# IS (row m3-room-page-stops-at-the-room-head; the owner's line 1, usable: every seat's hook start reads its room's page,
# and a lead and a builder post all day into one room; q170 of row m3-post-read-stops-at-the-room-head).
# Its OWN throwaway vault on A (this machine) and B (a second host on this machine; no ssh), made and removed: no unit,
# no lane or trial folder, no lead started, no model, no key printed. Both hosts run with ONEIRON_TURN_TRACE, so each
# call of the door's `calls` prints its rows read and its milliseconds ("host.call: <end> <ms> <rows> <verb>").
#   rooms   three rooms, each at a place of its own, filled side by side to 4000 turns, the Owner's posts one request
#           a step through A's door (one post a room in each):
#           (i)   every post names the turn the one before gave, on the trunk: the head row is the newest turn;
#           (ii)  8 turns of the trunk, then one long thread off the 8th, each reply naming the one before: the head row
#                 stands at the 8th turn;
#           (iii) 2 turns of the trunk posted on B, then one long thread off the 2nd posted on A, each reply naming the
#                 one before: A holds no head row of the room (it never moved its head there), B holds one;
#   clock   at 800, 2400 and 4000 turns, in each room: ONE talk.read.room (newest first, 16 turns: the same page at
#           every stage) on A, and ONE talk.head.move from the head to the turn before it (in (iii) on B, the machine
#           that holds the head row; its call proved by the Owner's key there), each its own request of `calls`, and
#           its trace line read: the rows served and the body's milliseconds printed. The move is made back after it
#           (not clocked), and one move there and back before the first stage writes each machine's line whole.
# GREEN: in each room and for each call the rows served at 4000 turns are no more than those at 800 plus 8. Else one line
# a call that grows: "GROWS: <room>: <call>: <a> rows at 800 turns, <b> at 4000".
# With no M1_PROGRAM it builds this tree's program first (cargo).
#   [M1_PROGRAM=<oneiron>] [M3_STAGES=800,2400,4000] bash tools/m3/room_page_stops_at_the_head.sh [--keep]
# One line a stage and room, then the last line: "room page stops at the head: green: ..." or "room page stops at the
# head: red, <why>"; exit 0, 1, 2 (usage).
set -uo pipefail
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
ROOT=$(cd "$HERE/../.." && pwd)
while [ $# -gt 0 ]; do
  case "$1" in
    --keep) M1_KEEP=1; shift ;;
    *) sed -n '2,${/^#/!q;p}' "$0"; exit 2 ;;
  esac
done
# shellcheck source=../m2/attach.sh
. "$HERE/../m2/attach.sh"
exec < /dev/null
m1_config
M1_HOST_B=""
M1_PROGRAM=${M1_PROGRAM:-}
case "$M1_PROGRAM" in ""|/*) ;; *) M1_PROGRAM=$PWD/$M1_PROGRAM ;; esac
T=$(mktemp -d /tmp/m3-room-page.XXXXXX)
trap m1_cleanup EXIT
WHY=""
export ONEIRON_TURN_TRACE=1
red() { echo "room page stops at the head: red, $1"; exit 1; }
eval "$(sed -n '/^build() {/,/^}/p' "$HERE/../m2/team_claim_dep.sh")"
build || red "$WHY"
need_a && need_b && pack_in talk || red "$WHY"
post_args() {  # post_args <room> <head or null> <text>
  python3 -I -c 'import json, sys; h = None if sys.argv[2] == "null" else sys.argv[2]
print(json.dumps({"placing": {"room": sys.argv[1], "thread": None, "head": h, "answers": None, "addressed": [], "once_for": None, "continues": None,
  "regenerates": None, "started_session": None}, "parts": [{"text": sys.argv[3], "quote": None}], "end": "Complete"}))' "$@"
}
for r in 1 2 3; do
  ask "\`id\` on A (the place of room $r)" "$T/place.$r" oa id || red "$WHY"
  P=$(head -1 "$T/place.$r"); [ -n "$P" ] || red "\`id\` on A drew no place"
  ask "scope.make_room at the place of room $r on A" "$T/room.$r" oa call scope.make_room --place "$P" "$M1_MAKE_ROOM" || red "$WHY"
  R=$(room_made "$T/room.$r") || red "scope.make_room on A did not answer done with a room: $(first "$T/room.$r")"
  printf '%s\n%s\n' "$P" "$R" > "$T/room$r"
done
# (iii)'s trunk on B, by the Owner's key there
P3=$(sed -n 1p "$T/room3"); R3=$(sed -n 2p "$T/room3"); head=null
for k in 1 2; do
  ask "talk.turn.post of (iii)'s trunk turn $k on B" "$T/b.post.$k" ob --as "$TB/ann" call talk.turn.post --place "$P3" "$(post_args "$R3" "$head" "the trunk of the room's thread, turn $k")" || red "$WHY"
  head=$(jget "$T/b.post.$k" turn) || red "talk.turn.post on B answered no turn: $(first "$T/b.post.$k")"
done
M3_T=$T M3_TB=$TB M3_PROGRAM=$M1_PROGRAM M3_STAGES=${M3_STAGES:-800,2400,4000} M3_X0=$(jget "$T/b.post.1" turn) M3_X=$head \
  python3 -I - <<'PY'
import json, os, socket, subprocess, sys, time
T, TB, PROGRAM = os.environ["M3_T"], os.environ["M3_TB"], os.environ["M3_PROGRAM"]
STAGES = [int(s) for s in os.environ["M3_STAGES"].split(",")]
X0, X = os.environ["M3_X0"], os.environ["M3_X"]
DOOR_A, DOOR_B = f"{T}/a.keys/door", f"{TB}/b.keys/door"
LOG_A, LOG_B = f"{T}/a.run.log", f"{TB}/run.log"
rooms = []
for r in (1, 2, 3):
    p, room = open(f"{T}/room{r}").read().split("\n")[:2]
    rooms.append({"place": json.loads(p), "room": room})
NAMES = ["(i) every post names the turn before", "(ii) a head row at an early turn, one long thread after it", "(iii) no head row on A, one long thread"]

def red(why):
    print(f"room page stops at the head: red, {why}", flush=True)
    sys.exit(1)

def ask(door, method, params):
    with socket.socket(socket.AF_UNIX) as s:
        s.settimeout(300)
        s.connect(door)
        s.sendall((json.dumps({"jsonrpc": "2.0", "id": 1, "method": method, "params": params}) + "\n").encode())
        return json.loads(s.makefile("rb").readline())

def calls(door, items, what):
    got = ask(door, "calls", {"calls": items})
    answers = (got.get("result") or {}).get("answers") or []
    if len(answers) != len(items):
        red(f"{what}: the door answered {len(answers)} of {len(items)} calls: {json.dumps(got)[:300]}")
    for a in answers:
        if "error" in a:
            red(f"{what} was refused: {json.dumps(a['error'])[:400]}")
    return [a["result"] for a in answers]

def proved(item):
    """An item for B's door, proved by the Owner's key on B (`prove`, one call's name)."""
    name = f"m3-room-page-{time.monotonic_ns()}"
    out = subprocess.run([PROGRAM, "--as", f"{TB}/ann", "prove", name], env=dict(os.environ, ONEIRON_DOOR=DOOR_B), capture_output=True, text=True, timeout=60)
    if out.returncode != 0 or not out.stdout.strip():
        red(f"`prove` on B gave exit {out.returncode}: {out.stderr.strip()[:300]}")
    return dict(item, call=name, **{"as": json.loads(out.stdout.strip().splitlines()[0])})

def traced(door, log, item, what):
    """One call alone in its request; its trace line: (rows served, body ms) and its answer."""
    before = os.path.getsize(log)
    out = calls(door, [item], what)[0]
    for _ in range(50):
        with open(log, "rb") as f:
            f.seek(before)
            lines = [l for l in f.read().decode(errors="replace").splitlines() if l.startswith("host.call: ") and l.endswith(" " + item["verb"])]
        if lines:
            _, _, ms, rows, _ = lines[-1].split(" ", 4)
            return int(rows), int(ms), out
        time.sleep(0.1)
    red(f"{what}: no trace line of {item['verb']} in {log}")

def post(r, head, thread, text):
    room = rooms[r]
    return {"verb": "talk.turn.post", "place": room["place"], "args": {
        "placing": {"room": room["room"], "thread": thread, "head": head, "answers": None, "addressed": [], "once_for": None,
                    "continues": None, "regenerates": None, "started_session": None},
        "parts": [{"text": text, "quote": None}], "end": "Complete"}}

def read_room(r, rows=16):
    return {"verb": "talk.read.room", "place": rooms[r]["place"], "args": {"room": rooms[r]["room"], "after": None, "rows": rows, "order": "NewestFirst", "limit": None}}

def move(r, frm, to):
    return {"verb": "talk.head.move", "place": rooms[r]["place"], "args": {"room": rooms[r]["room"], "from": frm, "to": to}}

def turn_of(out):
    o = out.get("output") or {}
    return o.get("turn")

# (iii)'s trunk, posted on B, is shown on A before its thread is posted there
t0 = time.monotonic()
while True:
    page = calls(DOOR_A, [read_room(2, 4)], "talk.read.room of (iii) on A")[0].get("output") or {}
    if X in json.dumps(page):
        break
    if time.monotonic() - t0 > 120:
        red(f"(iii)'s trunk posted on B is not shown on A in 120 s: {json.dumps(page)[:300]}")
    time.sleep(0.5)

# the fill: one request a step, one post a room in each
tips = [None, None, X]          # the turn each room's next post names
anchors = [None, None, X]       # the thread each room's next post is in
trunk = [[], [], [X0, X]]       # the trunk turns of each room, oldest first
count = [0, 0, 2]
results = {}
warm = False

def wait_b(newest):
    """B shows the newest turn of (iii) (the thread posted on A is carried to B before B's move)."""
    t0 = time.monotonic()
    while True:
        out = subprocess.run([PROGRAM, "--as", f"{TB}/ann", "call", "talk.read.room", "--place", json.dumps(rooms[2]["place"]),
                              json.dumps({"room": rooms[2]["room"], "after": None, "rows": 1, "order": "NewestFirst", "limit": None})],
                             env=dict(os.environ, ONEIRON_DOOR=DOOR_B), capture_output=True, text=True, timeout=120)
        if newest in out.stdout:
            return time.monotonic() - t0
        if time.monotonic() - t0 > 240:
            red(f"B does not show (iii)'s newest turn in 240 s: {out.stdout[:200]} {out.stderr[:200]}")
        time.sleep(0.5)

def head_of(r):
    out = calls(DOOR_A, [read_room(r, 1)], "a read of the head")[0].get("output") or {}
    return out.get("head")

def moves_there_and_back(r, clocked):
    """The head of room r moved to the turn before it and back: (rows, ms) of the first, on A, or on B for (iii)."""
    door, log = (DOOR_B, LOG_B) if r == 2 else (DOOR_A, LOG_A)
    head = tips[0] if r == 0 else trunk[r][-1]
    back = trunk[r][-2]
    there = move(r, head, back)
    again = move(r, back, head)
    if r == 2:
        there, again = proved(there), proved(again)
    rows, ms, out = traced(door, log, there, f"talk.head.move of {NAMES[r]}")
    calls(door, [again], f"the move back of {NAMES[r]}")
    return rows, ms

step = 0
target = max(STAGES)
t_fill = time.monotonic()
while min(count) < target:
    items = []
    for r in range(3):
        # (iii) holds its two trunk turns from B: its thread is posted from the step the other two rooms hold two turns
        if count[r] >= target or (r == 2 and count[2] > count[0]):
            continue
        if r == 1 and len(trunk[1]) < 8:
            items.append((r, post(r, tips[r], None, f"room ii, trunk turn {count[r] + 1}")))
        else:
            items.append((r, post(r, tips[r], anchors[r], f"room {'i' * (r + 1)}, turn {count[r] + 1}: the ledger page {count[r] + 1}")))
    outs = calls(DOOR_A, [it for _, it in items], "the fill's posts")
    for (r, it), out in zip(items, outs):
        t = turn_of(out)
        if not t:
            red(f"a post of {NAMES[r]} answered no turn: {json.dumps(out)[:300]}")
        if r == 0:
            trunk[0] = (trunk[0] + [t])[-2:]
        elif r == 1 and anchors[1] is None:
            trunk[1].append(t)
            if len(trunk[1]) == 8:
                anchors[1] = t
        tips[r] = t
        count[r] += 1
    if not warm and len(trunk[1]) == 8 and count[0] >= 8:
        wait_b(tips[2])
        for r in range(3):
            moves_there_and_back(r, False)
        warm = True
    for stage in STAGES:
        if warm and all(c == stage for c in count) and stage not in results:
            fill_s = time.monotonic() - t_fill
            carried = wait_b(tips[2])
            results[stage] = []
            for r in range(3):
                rr, rms, page = traced(DOOR_A, LOG_A, read_room(r), f"talk.read.room of {NAMES[r]}")
                mr, mms = moves_there_and_back(r, True)
                head = (page.get("output") or {}).get("head")
                says = {0: f"its head row is the newest turn: {'yes' if head == tips[0] else 'NO (' + str(head) + ')'}",
                        1: f"its head is the 8th turn: {'yes' if head == anchors[1] else 'NO (' + str(head) + ')'}",
                        2: f"its head on A is the thread's anchor: {'yes' if head == X else 'NO (' + str(head) + ')'}"}[r]
                print(f"{stage} turns: {NAMES[r]}: talk.read.room {rr} rows served, body {rms} ms; talk.head.move {mr} rows served, body {mms} ms; {says}", flush=True)
                results[stage].append((rr, mr))
            print(f"{stage} turns: filled in {fill_s:.1f} s (B carried the thread in {carried:.1f} s more)", flush=True)
if not warm or any(s not in results for s in STAGES):
    red("the fill ended before every stage was clocked")
lo, hi = min(STAGES), max(STAGES)
grows = []
for r in range(3):
    for k, call in enumerate(["talk.read.room", "talk.head.move"]):
        a, b = results[lo][r][k], results[hi][r][k]
        if b > a + 8:
            grows.append(f"GROWS: {NAMES[r]}: {call}: {a} rows at {lo} turns, {b} at {hi}")
for g in grows:
    print(g, flush=True)
if grows:
    red(f"{len(grows)} of 6 calls serve more rows at {hi} turns than at {lo} plus 8")
print(f"room page stops at the head: green: in each of the three rooms the room page and the head move serve no more rows at {hi} turns than at {lo} plus 8 "
      f"(" + "; ".join(f"{NAMES[r].split(' ')[0]} read {results[lo][r][0]}/{results[hi][r][0]}, move {results[lo][r][1]}/{results[hi][r][1]}" for r in range(3)) + ")", flush=True)
PY
