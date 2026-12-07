#!/usr/bin/env bash
# thread_read_flat.sh: A PRIVATE THREAD'S READ COSTS WHAT IT RETURNS, NOT THE ROOM'S LENGTH (row thread-read-flat), on ONE machine:
#   [M1_PROGRAM=<oneiron>] bash tools/m2/thread_read_flat.sh [--keep]
# With no M1_PROGRAM, the program of this tree is built as tools/m2/room_read_flat.sh builds it. Its own vault (tools/m1/lib.sh).
# The Owner makes a room of 6 turns and a room of 60 turns, each at its own place (q43), and starts a private thread in each
# at a place of its own (Scope's scope.start_thread; the Owner, its starter, is a member). The thread's turns are posted at its
# place: 6 in the small room's thread, 30 in the big room's. Then, at the thread's place, talk.read.room rows=2 oldest first,
# rows=2 newest first and rows=2 after a middle turn of the thread must each read the same number of store rows in both
# rooms (the door's method rows_read, the least of 5 tries, as room_read_flat.sh counts) and give the thread's turns alone.
# TALK-N10: while the core refuses a thread's post (talk.link_refused: its act is shown its anchor at the room's place, and
# the commit refuses its put at the thread's place), the thread holds no turn: the reads at its place are measured over
# none, the page after a middle turn is not measured, and the green line says so. The Owner's pages of each room at the
# room's place hold no thread turn. Then the pack's test of a room written before the index (three members, a thread of two,
# the third member's pages, the same reads after its next post completes the index by place) runs by name.
# One line: "thread_read_flat: green (...)" or "thread_read_flat: red (...)". --keep leaves the folders. Exit 0 green, 1 red, 2 usage.
set -uo pipefail
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
ROOT=$(cd "$HERE/../.." && pwd)
# shellcheck source=../m1/lib.sh
. "$HERE/../m1/lib.sh"
# shellcheck source=seat.sh
. "$HERE/seat.sh"
while [ $# -gt 0 ]; do
  case "$1" in
    --keep) M1_KEEP=1; shift ;;
    *) sed -n '2,${/^#/!q;p}' "$0"; exit 2 ;;
  esac
done
exec < /dev/null
m1_config
M1_HOST_B=""
M1_PROGRAM=${M1_PROGRAM:-}
case "$M1_PROGRAM" in ""|/*) ;; *) M1_PROGRAM=$PWD/$M1_PROGRAM ;; esac
T=$(mktemp -d /tmp/m2-thread-read-flat.XXXXXX)
trap m1_cleanup EXIT
TEST=a_private_threads_place_is_read_by_the_index_by_place_before_and_after_the_index_and_the_third_member_reads_no_thread_turn

build() {
  [ -z "$M1_PROGRAM" ] || return 0
  local pkg="" bin=""
  read -r pkg bin < <(python3 -I -c 'import sys, tomllib; t = tomllib.load(open(sys.argv[1], "rb")); p = t["package"]["name"]; b = [x.get("name", p) for x in t.get("bin", [])]; print(p, b[0] if b else p)' "$ROOT/hosts/home/Cargo.toml" 2>/dev/null)
  [ -n "$pkg" ] || { WHY="no M1_PROGRAM, and this tree has no program of hosts/home to build"; return 1; }
  ( cd "$ROOT" && PATH=$HOME/.cargo/bin:$PATH && cargo build -q -p host-node && cargo build -q -p "$pkg" ) > "$T/build.log" 2>&1 \
    || { WHY="the program of this tree does not build: $(grep -m1 -E '^error' "$T/build.log" | cut -c1-200)"; return 1; }
  M1_PROGRAM=$ROOT/target/debug/$bin
  [ -x "$M1_PROGRAM" ] || { WHY="the build left no program target/debug/$bin"; return 1; }
}

# draw <file>: a new place (a world of its own) from `id` on A
draw() {
  ask "\`id\` on A (a place)" "$1" oa id || return 1
  local p; p=$(head -1 "$1"); [ -n "$p" ] && [ "$p" != "$PLACE" ] || { WHY="\`id\` on A drew no new place: $(first "$1")"; return 1; }
  printf '%s' "$p"
}

thread_read_flat() {
  build || return 1
  need_a && need_pack talk || return 1
  local small big place2 tp1 tp2
  ask "scope.make_room on A" "$T/rm1" oa call scope.make_room --place "$PLACE" "$M1_MAKE_ROOM" || return 1
  small=$(room_made "$T/rm1") || { WHY="scope.make_room did not answer done with a room: $(first "$T/rm1")"; return 1; }
  # One room a place (q43): the room of 60 turns stands at a place drawn for it; each thread at a place of its own.
  place2=$(draw "$T/p2") || return 1
  ask "scope.make_room on A" "$T/rm2" oa call scope.make_room --place "$place2" "$M1_MAKE_ROOM" || return 1
  big=$(room_made "$T/rm2") || { WHY="scope.make_room did not answer done with a room: $(first "$T/rm2")"; return 1; }
  tp1=$(draw "$T/tp1") || return 1
  tp2=$(draw "$T/tp2") || return 1
  python3 -I -c '
import json, socket, sys
door = sys.argv[1]
small, big = sys.argv[3], sys.argv[4]
place = {small: json.loads(sys.argv[2]), big: json.loads(sys.argv[5])}
thread_place = {small: json.loads(sys.argv[6]), big: json.loads(sys.argv[7])}
s = socket.socket(socket.AF_UNIX); s.connect(door); f = s.makefile("rw")
n = [0]
def out(ok, why="", line=""):
    print(json.dumps({"ok": ok, "why": why, "line": line})); sys.exit(0)
def ask(method, params, refused_ok=False):
    n[0] += 1
    f.write(json.dumps({"jsonrpc": "2.0", "id": n[0], "method": method, "params": params}) + "\n"); f.flush()
    a = json.loads(f.readline())
    if "result" not in a:
        if refused_ok:
            return a
        why = json.dumps(a)
        word = (a.get("error") or {}).get("data", {}).get("receipt", {}).get("word") if isinstance((a.get("error") or {}).get("data"), dict) else None
        out(False, "%s %s answered %s: %s" % (method, params.get("verb", ""), word, why[-300:]))
    return a["result"]
def call_at(at, verb, args, refused_ok=False):
    r = ask("call", {"verb": verb, "place": at, "args": args}, refused_ok)
    if r.get("answer") != "done":
        if refused_ok:
            return None, json.dumps(r)
        out(False, "%s answered %s" % (verb, json.dumps(r)[:300]))
    return r.get("output"), None
def placing(room, head, thread=None):
    return {"room": room, "thread": thread, "head": head, "answers": None, "addressed": [], "once_for": None, "continues": None, "regenerates": None, "started_session": None}
def post(at, room, head, text, thread=None, refused_ok=False):
    o, why = call_at(at, "talk.turn.post", {"placing": placing(room, head, thread), "parts": [{"text": text, "quote": None}], "end": "Complete"}, refused_ok)
    return (o or {}).get("turn"), why
def counted(at, verb, args):
    best, o = None, None
    for _ in range(5):
        c0 = ask("rows_read", {})["rows_read"]
        o, _ = call_at(at, verb, args)
        c1 = ask("rows_read", {})["rows_read"]
        best = c1 - c0 if best is None else min(best, c1 - c0)
    return best, o
def texts(page):
    return [m.get("text") for t in (page or {}).get("turns", []) for m in t.get("messages", [])]
sizes = {"6": (small, 6, 6), "60": (big, 60, 30)}
trunk, threads, refusals = {}, {}, []
for size, (room, k, m) in sizes.items():
    head, turns = None, []
    for i in range(k):
        head, _ = post(place[room], room, head, "turn %d" % i); turns.append(head)
    trunk[size] = turns
    call_at(thread_place[room], "scope.start_thread", room)
    # The thread hangs off the room middle turn; its turns are posted at its place.
    anchor, tturns, last = turns[k // 2], [], turns[k // 2]
    for i in range(m):
        t, why = post(thread_place[room], room, last, "thread turn %d" % i, thread=anchor, refused_ok=True)
        if t is None:
            refusals.append(why); break
        tturns.append(t); last = t
    threads[size] = tturns
held = {size: len(t) for size, t in threads.items()}
if refusals and "talk.link_refused" not in refusals[0]:
    out(False, "a post in the private thread was refused for another cause than TALK-N10: %s" % refusals[0][:300])
counts, bad = {}, []
for size, (room, k, m) in sizes.items():
    tt = threads[size]; j = len(tt)
    want = {"oldest": ["thread turn 0", "thread turn 1"][:j], "newest": ["thread turn %d" % i for i in (j - 1, j - 2) if i >= 0]}
    asks = {"oldest": {"room": room, "after": None, "rows": 2, "order": "OldestFirst"},
            "newest": {"room": room, "after": None, "rows": 2, "order": "NewestFirst"}}
    if j >= 4:
        want["after"] = ["thread turn %d" % (j // 2 - 1), "thread turn %d" % (j // 2)]
        asks["after"] = {"room": room, "after": tt[j // 2 - 2], "rows": 2, "order": "OldestFirst"}
    for name, args in asks.items():
        c, o = counted(thread_place[room], "talk.read.room", args)
        if texts(o) != want[name]:
            bad.append("%s at the thread place of the room of %s turns gave %s, not %s" % (name, size, texts(o), want[name]))
        if name != "after" and not tt and (o or {}).get("head") is not None:
            bad.append("%s at the thread place of the room of %s turns named a head of the trunk" % (name, size))
        counts.setdefault(name, {})[size] = c
    whole, _ = call_at(place[room], "talk.read.room", {"room": room, "after": None, "rows": None, "order": None})
    if any(t.startswith("thread turn") for t in texts(whole)) or texts(whole)[:2] != ["turn 0", "turn 1"]:
        bad.append("the Owner page of the room of %s turns at its place gave %s" % (size, texts(whole)[:4]))
for name, c in counts.items():
    if c.get("6") != c.get("60"):
        bad.append("%s read %s rows at the thread place in the room of 6 turns and %s in the room of 60" % (name, c.get("6"), c.get("60")))
names = {"oldest": "rows=2 oldest first", "newest": "rows=2 newest first", "after": "rows=2 after a middle turn of the thread"}
line = "; ".join("%s %d and %d rows" % (names[n], c["6"], c["60"]) for n, c in counts.items())
line += "; thread turns held: %d and %d" % (held["6"], held["60"])
if refusals:
    line += " (TALK-N10: a post in a private thread is refused talk.link_refused, so the threads hold no turn and the page after a middle thread turn is not measured)"
out(not bad, "; ".join(bad) + " (" + line + ")" if bad else "", line)
' "$T/a.keys/door" "$PLACE" "$small" "$big" "$place2" "$tp1" "$tp2" > "$T/counts" 2> "$T/counts.err"
  local ok; ok=$(python3 -I -c 'import json, sys; print(json.load(open(sys.argv[1]))["ok"])' "$T/counts" 2>/dev/null)
  if [ "$ok" != True ]; then
    WHY=$(python3 -I -c 'import json, sys; print(json.load(open(sys.argv[1]))["why"])' "$T/counts" 2>/dev/null)
    WHY=${WHY:-"the counts did not answer: $(first "$T/counts.err" "$T/counts")"}; return 1
  fi
  LINE=$(python3 -I -c 'import json, sys; print(json.load(open(sys.argv[1]))["line"])' "$T/counts")
  passed "the store's rows read at a private thread's place, in the room of 6 and of 60 turns: $LINE"
  ( cd "$ROOT" && PATH=$HOME/.cargo/bin:$PATH && cargo test -q -p pack-talk --test talk "$TEST" -- --exact "keeper::$TEST" ) > "$T/test.log" 2>&1 \
    && grep -q "1 passed" "$T/test.log" \
    || { WHY="the pack's test $TEST did not pass: $(grep -m1 -E 'panicked|error|FAILED' "$T/test.log" | cut -c1-200)"; return 1; }
  passed "the pack's test $TEST"
}

WHY=""; LINE=""
if thread_read_flat; then
  echo "thread_read_flat: green (the store's rows read at a private thread's place, in a room of 6 turns and one of 60: $LINE; the same in both; the pack's test of a room written before the index passed: three members, a thread of two, the third member's pages hold no thread turn, the thread's place reads the same after one post completes the index by place)"; exit 0
else echo "thread_read_flat: red (${WHY:-no answer})"; exit 1; fi
