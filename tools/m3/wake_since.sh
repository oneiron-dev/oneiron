#!/usr/bin/env bash
# wake_since.sh: A JOB'S END IS A NAMED MARK IN THE ROOM AND THE WAKE READ-OUT READS ONLY WHAT IS NEW (row
# m3-wake-read-by-mark-and-since; q79 (1) and (3)). Its OWN scratch vault on A (this machine) and B (a second host on this
# machine; no ssh), one fixture company moved in by tools/m3/move_company_in.sh, its carrier made by tools/m3/carrier.sh
# make, and a STUB in the loop's place: the commands of tools/m3/company_wake.sh; no lead, no loop, no job and no unit is
# started. Then:
#   mark    the carrier writes a job's end by its name (company_wake.sh end: talk.turn.job_end, a turn marked JobEnd): due
#           now, a job's end; the lead's own talk.turn.job_end is refused by name; a post whose words start "job end" makes
#           no job's end: the lead's wakes nothing, the Owner's reads as an answer;
#   since   rooms of 20, 200 and 2000 turns (the Owner's posts, one call a turn, each on the head its answer gives): the
#           carrier takes once, the Owner adds one answer, and the rows the read reads per call are printed for each size;
#           they do not grow with the room;
#   taken   a wake taken is not due again: a second take has nothing and the read says nothing due;
#   kept    nothing written before the point is lost when it moves: the room's mark counts every take, and the room holds every
#           turn written, read whole by the Owner.
# With no M1_PROGRAM it builds this tree's program first (cargo).
#   [M1_PROGRAM=<oneiron>] bash tools/m3/wake_since.sh [--keep]
# The last line: "wake since: green: a job's end is a named mark and the read-out reads only what is new ..." or
# "wake since: red, <first unexpected answer>"; exit 0, 1, 2 (usage).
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
red() { echo "wake since: red, $1"; exit 1; }
build || red "$WHY"
need_a && need_pack notes && need_pack talk && need_b || red "$WHY"
PA=$M1_PROGRAM; DOOR_A=$T/a.keys/door; PB=$TB/o; DOOR_B=$TB/b.keys/door; FA=$T; SEAT_A=$T/a.seat; SEAT_B=$TB/b.seat
rec() { sed -n "s/^$2=//p" "$FA/lead-$1.made" | head -1; }
mkdir -p "$T/folder-co-a" && printf '# Handover\nNEXT: fold the kestrel ledger.\n' > "$T/folder-co-a/HANDOVER.md"
move_company_in co-a "$T/folder-co-a" > "$T/move.co-a" 2>&1 || red "co-a did not move in: $WHY $(first "$T/move.co-a")"
carrier_make co-a > "$T/carrier.co-a" 2>&1 || red "the carrier of co-a was not made: $WHY $(first "$T/carrier.co-a")"
P=$(rec co-a place) ROOM=$(rec co-a room) LEAD=$(rec co-a person)
# the stub of the loop: the one command, with the carrier's key, the lead's, or the Owner's door
carrier() { ( cd "$T" && env -i PATH=/usr/bin:/bin ONEIRON_PROGRAM="$PA" ONEIRON_DOOR="$SEAT_A" ONEIRON_AS="$FA/carrier-co-a" ONEIRON_WAKE_ROWS=1 timeout 900 bash "$here/company_wake.sh" "$@" ); }
lead() { ( cd "$T" && env -i PATH=/usr/bin:/bin ONEIRON_PROGRAM="$PA" ONEIRON_DOOR="$SEAT_A" ONEIRON_AS="$FA/lead-co-a" timeout 120 bash "$here/company_wake.sh" "$@" ); }
reads() { carrier read "$P" "$ROOM" "$LEAD" 2> "$T/read.err" || echo "exit $?: $(first "$T/read.err")"; }
rows() { sed -n 's/^rows read: //p' "$1" | tail -1; }
expect() { local got; got=$(reads); case "$got" in $2) ;; *) red "$1: the read says '$got'" ;; esac; }
TAKES=0
take() { carrier take "$P" "$ROOM" "$LEAD" > "$T/take" 2> "$T/take.err" || red "$1: the carrier's take: $(first "$T/take.err" "$T/take")"
  grep -qx "taken: $2" "$T/take" || red "$1: the take says '$(first "$T/take")'"; TAKES=$((TAKES + 1)); }
# posts <who: owner|lead> <count> <text>: that many turns in the room, one call a turn, each on the head its answer gave;
# the Owner's at A's door (one connection a call), the lead's with its key at the seats' side
posts() { ( cd "$T" && python3 -I - "$1" "$2" "$3" "$PA" "$DOOR_A" "$SEAT_A" "$FA/lead-co-a" "$P" "$ROOM" ) <<'PY'
import json, os, socket, subprocess, sys
who, count, text, program, door, seat, key, place, room = sys.argv[1], int(sys.argv[2]), *sys.argv[3:]
def owner(verb, args):
    s = socket.socket(socket.AF_UNIX); s.settimeout(120); s.connect(door)
    s.sendall((json.dumps({"jsonrpc": "2.0", "id": 1, "method": "calls", "params": {"calls": [{"verb": verb, "place": json.loads(place), "args": args}]}}) + "\n").encode())
    got = json.loads(s.makefile("rb").readline()); s.close()
    a = ((got.get("result") or {}).get("answers") or [{}])[0]
    if "result" not in a:
        sys.exit(f"the Owner's {verb} was refused: {json.dumps(a.get('error') or got)[:300]}")
    return a["result"].get("output")
def lead(verb, args):
    p = subprocess.run([program, "--as", key, "call", verb, "--place", place, json.dumps(args)], capture_output=True, text=True, timeout=60,
                       env={"PATH": "/usr/bin:/bin", "ONEIRON_DOOR": seat})
    try:
        out = json.loads(p.stdout)
    except ValueError:
        out = {}
    if p.returncode or out.get("answer") != "done":
        sys.exit(f"the lead's {verb} was refused: {(p.stdout or p.stderr).strip()[-300:]}")
    return out["output"]
call = owner if who == "owner" else lead
head = call("talk.read.room", {"room": room, "after": None, "rows": 1, "order": "NewestFirst"}).get("head")
for n in range(count):
    said = text if count == 1 else f"{text} {n + 1} of {count}"
    posted = call("talk.turn.post", {"placing": {"room": room, "thread": None, "head": head, "answers": None, "addressed": [], "once_for": None,
        "continues": None, "regenerates": None, "started_session": None}, "parts": [{"text": said, "quote": None}], "end": "Complete"})
    head = posted.get("head") or posted["turn"]
print(head)
PY
}
# room_count: the turns the Owner reads in the room, whole, page by page
room_count() { python3 -I - "$DOOR_A" "$P" "$ROOM" <<'PY'
import json, socket, sys
door, place, room = sys.argv[1], json.loads(sys.argv[2]), sys.argv[3]
seen, after = set(), None
while True:
    s = socket.socket(socket.AF_UNIX); s.settimeout(120); s.connect(door)
    s.sendall((json.dumps({"jsonrpc": "2.0", "id": 1, "method": "calls", "params": {"calls": [{"verb": "talk.read.room", "place": place, "args": {"room": room, "after": after, "rows": 256}}]}}) + "\n").encode())
    got = json.loads(s.makefile("rb").readline()); s.close()
    a = ((got.get("result") or {}).get("answers") or [{}])[0]
    if "result" not in a:
        sys.exit(f"the Owner's read of the room was refused: {json.dumps(a.get('error') or got)[:300]}")
    page = a["result"]["output"]
    seen.update(t["turn"] for t in page.get("turns", []))
    if not page.get("more") or not page.get("next_after"):
        break
    after = page["next_after"]
print(len(seen))
PY
}
COUNT=$(room_count 2> "$T/count.err") || red "the Owner's read of the room: $(first "$T/count.err")"

# mark
carrier end "$P" "$ROOM" "the kestrel ledger is folded: 212 pages" > "$T/end" 2>&1 || red "the carrier's job end (talk.turn.job_end): $(first "$T/end")"
grep -q '^job end: ' "$T/end" || red "the carrier's job end says '$(first "$T/end")'"
COUNT=$((COUNT + 1))
expect "a job's end by its name" "due now: a job's end in the room"
take "the job's end" "a job's end in the room"
expect "after the job's end was taken" "nothing due"
lead end "$P" "$ROOM" "the lead says its own job is over" > "$T/lead.end" 2>&1 && red "the lead wrote a job's end by the name (only who ran the job does): $(first "$T/lead.end")"
LW=$(sed -n 's/^company wake: talk.turn.job_end refused: //p' "$T/lead.end" | head -1)
[ -n "$LW" ] || red "the lead's job end was not refused by the verb: $(first "$T/lead.end")"
posts lead 1 "job end: the lead's own words" > "$T/lead.words" 2>&1 || red "the lead's post: $(first "$T/lead.words")"
COUNT=$((COUNT + 1))
expect "the lead's words 'job end'" "nothing due"
posts owner 1 "job end: the Owner's words" > "$T/owner.words" 2>&1 || red "the Owner's post: $(first "$T/owner.words")"
COUNT=$((COUNT + 1))
expect "the Owner's words 'job end'" "due now: an answer in the room"
take "the Owner's words" "an answer in the room"
echo "mark: green (the carrier's talk.turn.job_end: due now, a job's end; the lead's refused ${LW:0:120}; the words 'job end' alone: the lead's wake nothing, the Owner's read as an answer)"

# since, and taken
SIZES=""; FIRST=""
for N in 20 200 2000; do
  if [ "$COUNT" -lt "$N" ]; then
    posts owner $((N - COUNT)) "a turn of the room" > "$T/fill.$N" 2>&1 || red "the room's fill to $N turns: $(first "$T/fill.$N")"
    COUNT=$N
  fi
  take "the room of $N turns" "an answer in the room"; TR=$(rows "$T/take.err")
  carrier take "$P" "$ROOM" "$LEAD" > "$T/take2.$N" 2>&1 && red "a second take took again in the room of $N turns: $(first "$T/take2.$N")"
  expect "after the take in the room of $N turns" "nothing due"
  posts owner 1 "one answer in the room of $N turns" > "$T/one.$N" 2>&1 || red "the Owner's one answer: $(first "$T/one.$N")"
  COUNT=$((COUNT + 1))
  expect "one answer in the room of $N turns" "due now: an answer in the room"
  R=$(rows "$T/read.err"); [ -n "$R" ] || red "the read printed no rows read"
  echo "room of $N turns: rows read per call: $R (the take that read the fill from the point: $TR)"
  FIRST=${FIRST:-$R}
  [ "$R" -le "$FIRST" ] || red "the rows read per call grew with the room: $R at $N turns, $FIRST at 20"
  SIZES="${SIZES:+$SIZES, }$N: $R"
  take "the one answer in the room of $N turns" "an answer in the room"
  expect "after the one answer was taken" "nothing due"
done
echo "since: green (rows read per call by room size: $SIZES; they do not grow with the room)"
echo "taken: green (each wake taken once: a second take had nothing and the read said nothing due)"

# kept
# the take's record is the room's mark (row m3-carrier-reads-are-verbs-of-their-own: talk.wake.take writes it, no note),
# which counts every take that moved the point
oa call talk.wake.read --place "$P" "{\"room\":\"$ROOM\",\"lead\":\"$LEAD\",\"page\":null}" > "$T/takes" 2> "$T/takes.err" || red "the Owner's read of the room's mark: $(first "$T/takes.err")"
GOT=$(unwrap < "$T/takes" | python3 -I -c 'import json, sys; print(json.load(sys.stdin)["takes"])') || red "the room's mark does not read: $(first "$T/takes")"
[ "$GOT" = "$TAKES" ] || red "the room's mark counts $GOT takes, $TAKES takes were made"
HAS=$(room_count 2> "$T/count.err") || red "the Owner's read of the room: $(first "$T/count.err")"
[ "$HAS" = "$COUNT" ] || red "the room holds $HAS turns, $COUNT were written"
echo "kept: green (the point moved $TAKES times: the room's mark counts every take and the room holds all $COUNT turns written)"
echo "wake since: green: a job's end is a named mark and the read-out reads only what is new (talk.turn.job_end writes the mark, the read-out finds a job's end by it alone; the read goes on from the point the newest take holds: rows read per call $SIZES by room size)"
