#!/usr/bin/env bash
# arrived_ids_held_to_roster.sh: THE DOOR TELLS WHICH TURNS ARRIVED IN A ROOM ONLY TO A CALLER WHO MAY READ THEM (row
# m3-arrived-ids-held-to-the-roster; q163 (2); the direction note's line 7). The door's `arrived` names the ids of a room's
# turns that came in from another machine (row m3-late-carried-answer-is-recalled); an id is told only when the caller's
# own `talk.read.turn` gives that turn. Its OWN scratch vault on A (this machine) and B (a second host on this machine;
# no ssh), as tools/m3/late_carried_answer_recalled.sh makes them; two fixture companies moved in by
# tools/m3/move_company_in.sh: co-a (its lead on its room's roster) and co-b (a seat of the same vault, off co-a's room's
# roster). The Owner posts on B into co-a's room a turn, and a turn at the band RESTRICTED (talk.turn.post's `level` 3,
# the strictest a turn takes); both are carried to A. A caller is proved as the hook proves its reads: the key
# folder's proofs (`oneiron --as <keys> prove`), one a turn, handed to `arrived` in `calls`. No lead, loop or unit is
# started; no key printed.
#   roster  the lead of co-a, at A's seats' door, is told the carried turn's id and reads it whole;
#   off     co-b's lead, at the same door, is told no id: the answer of a room where nothing came in (co-b's own room),
#           with no refusal; so is a caller who proves nobody;
#   held    the Owner (A's Owner's door) is told both ids; each lead is told the restricted turn's id exactly when its
#           own talk.read.turn gives that turn (the same sight, no second rule). A JOINT the product lacks, said on the
#           line: talk writes no turn under a holders term (a turn at RESTRICTED reads to the room's roster), so no turn
#           held from the roster can be carried in, and "told only to its holder and the Owner" is not measured here.
# With no M1_PROGRAM it builds this tree's program first (cargo).
#   [M1_PROGRAM=<oneiron>] bash tools/m3/arrived_ids_held_to_roster.sh [--keep]
# One line a part, then the last line: "arrived ids held to the roster: green: ..." or "arrived ids held to the roster:
# red, <first unexpected answer>"; exit 0, 1, 2 (usage).
set -uo pipefail
here=$(cd "$(dirname "$0")" && pwd); m2=$(cd "$here/../m2" && pwd)
KEEP=""
case "${1:-}" in "") ;; --keep) KEEP=--keep ;; *) sed -n '2,${/^#/!q;p}' "$0"; exit 2 ;; esac
set -- $KEEP
eval "$(sed -e '/^team_claim_dep() {/,$d' -e "s|^HERE=.*|HERE=$m2|" "$m2/team_claim_dep.sh")"
# shellcheck source=move_company_in.sh
. "$here/move_company_in.sh"
red() { echo "arrived ids held to the roster: red, $1"; exit 1; }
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

# ---- the turns carried in: A's commit before them is the `after` of every read below
before=$(arrived "$DOOR_A" - "$P" "$ROOM" 0) || red "arrived at A's door: $before"
C0=$(field "$before" commit); case "$C0" in ''|null|*[!0-9]*) red "arrived at A's door named no commit: $before" ;; esac
TURN=$(post_on_b "the ledger's second column is counted twice" null 2> "$T/post.err") || red "the Owner's turn on B: $(first "$T/post.err")"
HELD=$(post_on_b "the restricted line: the kestrel account's number" 3 2> "$T/post.err") || red "the Owner's restricted turn on B: $(first "$T/post.err")"
for t in "$TURN" "$HELD"; do
  for i in $(seq 1 120); do read_on "$DOOR_A" "$t" && break; sleep 0.5; done
  read_on "$DOOR_A" "$t" || red "the turn $t written on B was not carried to A in 60 s"
done
echo "carried: the Owner's turn $TURN and his restricted turn $HELD written on B in co-a's room reached A (A's commit before them $C0)"
reads_a=no; read_on "$SEAT_A" "$HELD" --as "$KEYS_A" && reads_a=yes
reads_b=no; read_on "$SEAT_A" "$HELD" --as "$KEYS_B" && reads_b=yes

# ---- roster
lead=$(arrived "$SEAT_A" "$KEYS_A" "$P" "$ROOM" "$C0") || red "arrived as co-a's lead: $lead"
names "$lead" "$TURN" || red "co-a's lead, on the room's roster, is not told the carried turn $TURN: $lead"
read_on "$SEAT_A" "$TURN" --as "$KEYS_A" || red "co-a's lead does not read the carried turn $TURN it was told"
echo "roster: green (a seat on the room's roster is told the carried turn's id $TURN and reads it: $lead)"

# ---- off
off=$(arrived "$SEAT_A" "$KEYS_B" "$P" "$ROOM" "$C0") || red "arrived as co-b's lead: $off"
empty=$(arrived "$SEAT_A" "$KEYS_B" "$P_B" "$ROOM_B" "$C0") || red "arrived as co-b's lead in its own room: $empty"
for a in "$off" "$empty"; do
  [ "$(field "$a" error)" = null ] || red "arrived as co-b's lead was refused: $a"
done
[ "$(field "$off" turns)" = "[]" ] || red "co-b's lead, off co-a's roster, is told ids of co-a's room: $off"
[ "$(field "$off" kept)" = "$(field "$empty" kept)" ] && [ "$(field "$off" turns)" = "$(field "$empty" turns)" ] \
  || red "co-b's lead is answered for co-a's room ($off) otherwise than for a room where nothing came in ($empty)"
nobody=$(arrived "$SEAT_A" - "$P" "$ROOM" "$C0") || red "arrived proving nobody: $nobody"
[ "$(field "$nobody" error)" = null ] && [ "$(field "$nobody" turns)" = "[]" ] || red "a caller who proves nobody at the seats' door is told ids or refused: $nobody"
echo "off: green (a seat off the room's roster is told no id, the answer of a room where nothing came in: $off; proving nobody: $nobody)"

# ---- held
owner=$(arrived "$DOOR_A" - "$P" "$ROOM" "$C0") || red "arrived as the Owner: $owner"
names "$owner" "$HELD" || red "the Owner is not told the restricted turn $HELD he wrote: $owner"
names "$owner" "$TURN" || red "the Owner is not told the carried turn $TURN: $owner"
told_a=no; names "$lead" "$HELD" && told_a=yes
told_b=no; names "$off" "$HELD" && told_b=yes
[ "$told_a" = "$reads_a" ] || red "co-a's lead is told the restricted turn's id: $told_a, and reads it: $reads_a: $lead"
[ "$told_b" = "$reads_b" ] || red "co-b's lead is told the restricted turn's id: $told_b, and reads it: $reads_b: $off"
echo "held: green (the Owner, its writer, is told the restricted turn's id $HELD; co-a's lead is told it $told_a and reads it $reads_a, co-b's lead told $told_b, reads $reads_b: each by its own read)"
echo "held: JOINT, not measured: talk writes no turn under a holders term (a turn at RESTRICTED reads to the room's roster), so no turn held from the room's roster can be carried in"
echo "arrived ids held to the roster: green: a seat on the roster is told the carried turn's id; a seat off the roster is told none; a held turn's id is told only to its holder and the Owner, as its read gives it (JOINT: talk makes no turn held from its roster)"
