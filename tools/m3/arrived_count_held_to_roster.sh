#!/usr/bin/env bash
# arrived_count_held_to_roster.sh: THE DOOR TELLS A CALLER OFF A ROOM'S ROSTER THE SAME HOWEVER MANY TURNS ARRIVED (row
# m3-arrived-count-held-to-the-roster; q167; the direction note's line 7). Since m3-arrived-ids-held-to-the-roster the
# door's `arrived` names an id only when the caller's own `talk.read.turn` gives the turn, with 32 proofs a start; more
# turns than proofs answered `kept` false, and so told a proved caller OFF the roster that more than 32 turns came into
# a room it cannot read. Built as tools/m3/arrived_ids_held_to_roster.sh builds its two sides: its OWN scratch vault on
# A (this machine) and B (a second host on this machine; no ssh); two fixture companies moved in by
# tools/m3/move_company_in.sh: co-a (its lead on its room's roster) and co-b (a seat of the same vault, off co-a's
# room's roster). The Owner posts on B into co-a's room 1 turn, then 39 more; they are carried to A. A caller is proved
# as the hook proves its reads: 32 proofs of its key folder (`oneiron --as <keys> prove`), handed to `arrived`.
# At 0, 1 and 40 turns carried in (each read with the `after` of A's commit before the first):
#   off     co-b's lead is answered the same at the three sizes, as for a room where nothing came in (co-b's own room):
#           no id, `kept` true, no refusal;
#   roster  co-a's lead is told nothing at 0, the id at 1, `kept` false at 40, and then reads all 40 from the room.
# No lead, loop or unit is started; no key printed. With no M1_PROGRAM it builds this tree's program first (cargo).
#   [M1_PROGRAM=<oneiron>] bash tools/m3/arrived_count_held_to_roster.sh [--keep]
# One line a size, then the last line: "arrived count held to the roster: green: ..." or "arrived count held to the
# roster: red, <first unexpected answer>"; exit 0, 1, 2 (usage).
set -uo pipefail
here=$(cd "$(dirname "$0")" && pwd); m2=$(cd "$here/../m2" && pwd)
KEEP=""
case "${1:-}" in "") ;; --keep) KEEP=--keep ;; *) sed -n '2,${/^#/!q;p}' "$0"; exit 2 ;; esac
set -- $KEEP
eval "$(sed -e '/^team_claim_dep() {/,$d' -e "s|^HERE=.*|HERE=$m2|" "$m2/team_claim_dep.sh")"
# shellcheck source=move_company_in.sh
. "$here/move_company_in.sh"
red() { echo "arrived count held to the roster: red, $1"; exit 1; }
build || red "$WHY"
need_a && need_pack notes && need_pack talk && need_b || red "$WHY"
PA=$M1_PROGRAM; DOOR_A=$T/a.keys/door; PB=$TB/o; DOOR_B=$TB/b.keys/door; FA=$T; SEAT_A=$T/a.seat; SEAT_B=$TB/b.seat
rec() { sed -n "s/^$2=//p" "$FA/lead-$1.made" | head -1; }
for co in co-a co-b; do
  mkdir -p "$T/folder-$co"
  printf '# Handover\nNEXT: count the %s ledger.\n' "$co" > "$T/folder-$co/HANDOVER.md"
  move_company_in "$co" "$T/folder-$co" > "$T/move.$co" 2>&1 || red "$co did not move in: $WHY $(first "$T/move.$co")"
done
P=$(rec co-a place) ROOM=$(rec co-a room) KEYS_A=$FA/lead-co-a
P_B=$(rec co-b place) ROOM_B=$(rec co-b room) KEYS_B=$FA/lead-co-b
[ -n "$ROOM" ] && [ -n "$ROOM_B" ] && [ "$ROOM" != "$ROOM_B" ] || red "the two companies' rooms are not two: $ROOM, $ROOM_B"
printf '#!/bin/sh\nexec %q --as %q "$@"\n' "$PB" "$TB/ann" > "$T/owner-on-b" && chmod +x "$T/owner-on-b"
# read_on <door> <turn> [--as <keys>]: whether the turn of co-a's room reads there
read_on() {
  local door=$1 turn=$2; shift 2
  ( cd "$T" && env -i PATH=/usr/bin:/bin ONEIRON_DOOR="$door" timeout 30 "$PA" "$@" call talk.read.turn --place "$P" "{\"room\":\"$ROOM\",\"turn\":\"$turn\"}" ) 2>/dev/null \
    | python3 -I -c 'import json, sys; a = json.load(sys.stdin); sys.exit(0 if (a.get("output") or {}).get("turn") else 1)' 2>/dev/null
}
# arrived <door> <keys or -> <place> <room> <after>: the door's answer to `arrived`, as JSON on one line (the result, or
# {"error": ...}); with keys, proved by 32 proofs of that key folder, as the hook proves its reads
arrived() {
  ( cd "$T" && env -i PATH=/usr/bin:/bin ONEIRON_DOOR="$1" python3 -I - "$PA" "$@" ) <<'PY'
import json, os, socket, subprocess, sys
program, door, keys, place, room, after = sys.argv[1:]
calls = []
if keys != "-":
    names = [os.urandom(16).hex() for _ in range(32)]
    p = subprocess.run([program, "--as", keys, "prove", *names], capture_output=True, text=True, timeout=60)
    if p.returncode:
        sys.exit("prove: " + (p.stderr or p.stdout)[:300])
    calls = [{"call": n, "as": json.loads(line)} for n, line in zip(names, p.stdout.splitlines())]
s = socket.socket(socket.AF_UNIX); s.connect(door); f = s.makefile("rw")
f.write(json.dumps({"jsonrpc": "2.0", "id": 1, "method": "arrived", "params": {"room": room, "after": int(after), "place": json.loads(place), "calls": calls}}) + "\n"); f.flush()
a = json.loads(f.readline())
print(json.dumps(a["result"] if "result" in a else {"error": a.get("error")}))
PY
}
field() { python3 -I -c 'import json, sys; a = json.loads(sys.argv[1]); v = a.get(sys.argv[2]); print(json.dumps(v) if not isinstance(v, str) else v)' "$1" "$2"; }
names() { python3 -I -c 'import json, sys; a = json.loads(sys.argv[1]); sys.exit(0 if sys.argv[2] in (a.get("turns") or []) else 1)' "$1" "$2"; }
# post_on_b <text> <level or null>: the Owner's turn on B in co-a's room, on its head; prints the turn's id
post_on_b() {
  ( cd "$T" && env -i PATH=/usr/bin:/bin ONEIRON_DOOR="$DOOR_B" python3 -I - "$T/owner-on-b" "$P" "$ROOM" "$1" "$2" ) <<'PY'
import json, subprocess, sys, time
program, place, room, text, level = sys.argv[1:]
def call(name, args):
    p = subprocess.run([program, "call", name, "--place", place, json.dumps(args)], capture_output=True, text=True, timeout=60)
    try:
        out = json.loads(p.stdout or "{}")
    except ValueError:
        out = {}
    return out, (p.stdout or p.stderr)[:300]
for _ in range(120):
    page, said = call("talk.read.room", {"room": room, "after": None, "rows": 1, "order": "NewestFirst", "limit": 0})
    if page.get("answer") == "done":
        break
    time.sleep(0.5)
else:
    sys.exit("the room of co-a does not read on B in 60 s: " + said)
head = page["output"].get("head")
out, said = call("talk.turn.post", {"placing": {"room": room, "thread": None, "head": head, "answers": None, "addressed": [], "once_for": None,
    "continues": None, "regenerates": None, "started_session": None}, "parts": [{"text": text, "quote": None}], "end": "Complete", "level": json.loads(level)})
if out.get("answer") != "done":
    sys.exit("talk.turn.post on B: " + said)
print(out["output"]["turn"])
PY
}

# shape <answer>: what of an answer a caller learns beyond the commit: kept, turns and error
shape() { python3 -I -c 'import json, sys; a = json.loads(sys.argv[1]); print(json.dumps({k: a.get(k) for k in ("kept", "turns", "error")}, sort_keys=True))' "$1"; }
# room_ids <keys>: the ids of co-a's room's newest 64 turns as that key reads them at A's seats' door, one a line
room_ids() {
  ( cd "$T" && env -i PATH=/usr/bin:/bin ONEIRON_DOOR="$SEAT_A" timeout 60 "$PA" --as "$1" call talk.read.room --place "$P" "{\"room\":\"$ROOM\",\"after\":null,\"rows\":64,\"order\":\"NewestFirst\"}" ) 2>/dev/null \
    | python3 -I -c 'import json, sys; a = json.load(sys.stdin); [print(t["turn"]) for t in (a.get("output") or {}).get("turns") or []]'
}

before=$(arrived "$DOOR_A" - "$P" "$ROOM" 0) || red "arrived at A's door: $before"
C0=$(field "$before" commit); case "$C0" in ''|null|*[!0-9]*) red "arrived at A's door named no commit: $before" ;; esac
TURNS=()
off_seen=""
for size in 0 1 40; do
  while [ "${#TURNS[@]}" -lt "$size" ]; do
    t=$(post_on_b "the ledger's line ${#TURNS[@]}: counted once" null 2> "$T/post.err") || red "the Owner's turn ${#TURNS[@]} on B: $(first "$T/post.err")"
    TURNS+=("$t")
  done
  for t in "${TURNS[@]}"; do
    for i in $(seq 1 120); do read_on "$DOOR_A" "$t" && break; sleep 0.5; done
    read_on "$DOOR_A" "$t" || red "the turn $t written on B was not carried to A in 60 s"
  done
  off=$(arrived "$SEAT_A" "$KEYS_B" "$P" "$ROOM" "$C0") || red "arrived as co-b's lead at $size: $off"
  empty=$(arrived "$SEAT_A" "$KEYS_B" "$P_B" "$ROOM_B" "$C0") || red "arrived as co-b's lead in its own room at $size: $empty"
  [ "$(field "$off" error)" = null ] || red "arrived as co-b's lead was refused at $size: $off"
  [ "$(shape "$off")" = "$(shape "$empty")" ] || red "at $size turns co-b's lead, off co-a's roster, is answered for co-a's room ($off) otherwise than for a room where nothing came in ($empty)"
  [ -z "$off_seen" ] || [ "$(shape "$off")" = "$off_seen" ] || red "at $size turns co-b's lead is answered $(shape "$off"), at 0 turns $off_seen"
  off_seen=$(shape "$off")
  lead=$(arrived "$SEAT_A" "$KEYS_A" "$P" "$ROOM" "$C0") || red "arrived as co-a's lead at $size: $lead"
  [ "$(field "$lead" error)" = null ] || red "arrived as co-a's lead was refused at $size: $lead"
  case $size in
    0) [ "$(field "$lead" turns)" = "[]" ] && [ "$(field "$lead" kept)" = true ] || red "at 0 turns co-a's lead is told: $lead" ;;
    1) names "$lead" "${TURNS[0]}" && [ "$(field "$lead" kept)" = true ] || red "at 1 turn co-a's lead, on the roster, is not told its id ${TURNS[0]}: $lead"
       read_on "$SEAT_A" "${TURNS[0]}" --as "$KEYS_A" || red "co-a's lead does not read the turn ${TURNS[0]} it was told" ;;
    40) [ "$(field "$lead" kept)" = false ] && [ "$(field "$lead" turns)" = "[]" ] || red "at 40 turns co-a's lead, with 32 proofs, is not answered kept=false: $lead"
        room_ids "$KEYS_A" > "$T/room-ids" || red "co-a's lead does not read the room"
        for t in "${TURNS[@]}"; do grep -qx "$t" "$T/room-ids" || red "co-a's lead, told to read the room back, does not read the carried turn $t in it"; done ;;
  esac
  echo "size $size: green (co-b's lead, off the roster: $(shape "$off"), as in its own room where nothing came in; co-a's lead, on it: $(shape "$lead"))"
done
echo "arrived count held to the roster: green: a seat off the roster is answered the same after 0, 1 and 40 carried turns ($off_seen, as for a room where nothing came in); a seat on the roster is told the id at 1 and, told kept=false at 40, reads all 40 from the room"
