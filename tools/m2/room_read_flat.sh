#!/usr/bin/env bash
# room_read_flat.sh: A ROOM'S READ COSTS WHAT IT RETURNS, NOT THE ROOM'S LENGTH (row hole-room-read-flat), on ONE machine:
#   [M1_PROGRAM=<oneiron>] bash tools/m2/room_read_flat.sh [--keep]
# With no M1_PROGRAM, the program of this tree is built as tools/m2/room_newest.sh builds it. Its own vault (tools/m1/lib.sh);
# the Owner makes a room of 6 turns and a room of 60 turns at his side of the door. The measure is the store's own count
# of the rows its reads handed out while the host answered lines at its door (the door's method rows_read; the host's own
# turns between two lines are not counted), never a clock: around each read, the least of 5 tries. talk.read.room rows=2 oldest
# first, rows=2 newest first and rows=2 after a turn in the middle (the page is the room's two middle turns, so its
# look-ahead turn is not the room's newest in either room: a page that ends at the newest turn reads that turn once
# for the page and the head, not twice), and talk.read.turn of the middle turn (seen()'s point reads), must each read
# the same number of rows in both rooms and give the turns they should. Then the pack's test of a room written before the index
# runs by name (cargo test -p pack-talk). One line: "room_read_flat: green (<the counts>)" or "room_read_flat: red (...)".
# --keep leaves the folders. Exit 0 green, 1 red, 2 usage.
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
T=$(mktemp -d /tmp/m2-room-read-flat.XXXXXX)
trap m1_cleanup EXIT
TEST=a_room_written_before_the_index_reads_the_same_pages_in_both_orders_and_its_next_post_completes_the_index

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

room_read_flat() {
  build || return 1
  need_a && need_pack talk || return 1
  local small big place2
  ask "scope.make_room on A" "$T/rm1" oa call scope.make_room --place "$PLACE" "$M1_MAKE_ROOM" || return 1
  small=$(room_made "$T/rm1") || { WHY="scope.make_room did not answer done with a room: $(first "$T/rm1")"; return 1; }
  # One room a place (q43): the room of 60 turns stands at a place drawn for it.
  ask "\`id\` on A (a place for the second room)" "$T/p2" oa id || return 1
  place2=$(head -1 "$T/p2"); [ -n "$place2" ] && [ "$place2" != "$PLACE" ] || { WHY="\`id\` on A drew no new place: $(first "$T/p2")"; return 1; }
  ask "scope.make_room on A" "$T/rm2" oa call scope.make_room --place "$place2" "$M1_MAKE_ROOM" || return 1
  big=$(room_made "$T/rm2") || { WHY="scope.make_room did not answer done with a room: $(first "$T/rm2")"; return 1; }
  python3 -I -c '
import json, socket, sys
door, small, big = sys.argv[1], sys.argv[3], sys.argv[4]
places = {small: json.loads(sys.argv[2]), big: json.loads(sys.argv[5])}
s = socket.socket(socket.AF_UNIX); s.connect(door); f = s.makefile("rw")
n = [0]
def ask(method, params):
    n[0] += 1
    f.write(json.dumps({"jsonrpc": "2.0", "id": n[0], "method": method, "params": params}) + "\n"); f.flush()
    a = json.loads(f.readline())
    if "result" not in a:
        print(json.dumps({"ok": False, "why": "%s answered %s" % (method, json.dumps(a)[:300])})); sys.exit(0)
    return a["result"]
def call(verb, args):
    r = ask("call", {"verb": verb, "place": places[args.get("room") or args["placing"]["room"]], "args": args})
    if r.get("answer") != "done":
        print(json.dumps({"ok": False, "why": "%s answered %s" % (verb, json.dumps(r)[:300])})); sys.exit(0)
    return r.get("output")
def post(room, head, text):
    return call("talk.turn.post", {"placing": {"room": room, "thread": None, "head": head, "answers": None, "addressed": [], "once_for": None, "continues": None, "regenerates": None, "started_session": None}, "parts": [{"text": text, "quote": None}], "end": "Complete"})["turn"]
def fill(room, count):
    turns, head = [], None
    for i in range(count):
        head = post(room, head, "turn %d" % i); turns.append(head)
    return turns
def counted(verb, args):
    best, out = None, None
    for _ in range(5):
        c0 = ask("rows_read", {})["rows_read"]
        out = call(verb, args)
        c1 = ask("rows_read", {})["rows_read"]
        best = c1 - c0 if best is None else min(best, c1 - c0)
    return best, out
def texts(page):
    return [m.get("text") for t in page.get("turns", []) for m in t.get("messages", [])]
rooms = {"6": (small, fill(small, 6)), "60": (big, fill(big, 60))}
counts, bad = {}, []
for size, (room, turns) in rooms.items():
    # The page after `before` is the two middle turns of the room; its look-ahead turn is not the newest turn of either room.
    k = len(turns); before, mid = turns[k // 2 - 2], turns[k // 2 - 1]
    want = {"oldest": ["turn 0", "turn 1"], "newest": ["turn %d" % (k - 1), "turn %d" % (k - 2)], "after": ["turn %d" % (k // 2 - 1), "turn %d" % (k // 2)], "turn": ["turn %d" % (k // 2 - 1)]}
    asks = {"oldest": ("talk.read.room", {"room": room, "after": None, "rows": 2, "order": "OldestFirst"}),
            "newest": ("talk.read.room", {"room": room, "after": None, "rows": 2, "order": "NewestFirst"}),
            "after": ("talk.read.room", {"room": room, "after": before, "rows": 2, "order": "OldestFirst"}),
            "turn": ("talk.read.turn", {"room": room, "turn": mid})}
    for name, (verb, args) in asks.items():
        c, out = counted(verb, args)
        got = texts(out) if name != "turn" else [m.get("text") for m in ((out or {}).get("turn") or {}).get("messages", [])]
        if got != want[name]:
            bad.append("%s in the room of %s turns gave %s, not %s" % (name, size, got, want[name]))
        counts.setdefault(name, {})[size] = c
for name, c in counts.items():
    if c["6"] != c["60"]:
        bad.append("%s read %d rows in the room of 6 turns and %d in the room of 60" % (name, c["6"], c["60"]))
line = "; ".join("%s %d and %d rows" % ({"oldest": "rows=2 oldest first", "newest": "rows=2 newest first", "after": "rows=2 after a turn in the middle", "turn": "seen() of the middle turn by talk.read.turn"}[n], c["6"], c["60"]) for n, c in counts.items())
print(json.dumps({"ok": not bad, "why": "; ".join(bad) + " (" + line + ")" if bad else "", "line": line}))
' "$T/a.keys/door" "$PLACE" "$small" "$big" "$place2" > "$T/counts" 2> "$T/counts.err"
  local ok; ok=$(python3 -I -c 'import json, sys; print(json.load(open(sys.argv[1]))["ok"])' "$T/counts" 2>/dev/null)
  if [ "$ok" != True ]; then
    WHY=$(python3 -I -c 'import json, sys; print(json.load(open(sys.argv[1]))["why"])' "$T/counts" 2>/dev/null)
    WHY=${WHY:-"the counts did not answer: $(first "$T/counts.err" "$T/counts")"}; return 1
  fi
  LINE=$(python3 -I -c 'import json, sys; print(json.load(open(sys.argv[1]))["line"])' "$T/counts")
  passed "the store's rows read, in the room of 6 and of 60 turns: $LINE"
  ( cd "$ROOT" && PATH=$HOME/.cargo/bin:$PATH && cargo test -q -p pack-talk --test talk "$TEST" -- --exact "keeper::$TEST" ) > "$T/test.log" 2>&1 \
    && grep -q "1 passed" "$T/test.log" \
    || { WHY="the pack's test $TEST did not pass: $(grep -m1 -E 'panicked|error|FAILED' "$T/test.log" | cut -c1-200)"; return 1; }
  passed "the pack's test $TEST"
}

WHY=""; LINE=""
if room_read_flat; then
  echo "room_read_flat: green (the store's rows read, in a room of 6 turns and one of 60: $LINE; the same in both; the pack's test of a room written before the index passed: same pages in both orders, its index completed by one post)"; exit 0
else echo "room_read_flat: red (${WHY:-no answer})"; exit 1; fi
