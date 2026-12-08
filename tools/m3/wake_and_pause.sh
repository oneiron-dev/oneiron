#!/usr/bin/env bash
# wake_and_pause.sh: A COMPANY'S WAKE AND PAUSE ARE HELD IN THE VAULT AND READ OUT BY ONE COMMAND (row
# m3-wake-and-pause-held-in-the-vault; q74 (2) and (3)). Its OWN scratch vault on A (this machine) and B (a second host on
# this machine; no ssh), two fixture companies moved in by tools/m3/move_company_in.sh, and a STUB in the loop's place: the
# commands of tools/m3/company_wake.sh alone; no lead, no loop and no unit is started. Then:
#   later     the lead sets its next wake for an hour on: the read says not before its time, with its reason;
#   answer    the Owner posts in the company's room: the read says due now, an answer in the room;
#   take      the carrier takes it: taken once; a second take has nothing; the read is not due again;
#   pause     the lead sets a wake now due; the Owner pauses: the read says paused; he resumes: due again;
#   restart   A stopped and started on its folders: the read is the same, and paused before it stays paused after;
#   apart     the other company's place reads nothing of this one.
# With no M1_PROGRAM it builds this tree's program first (cargo).
#   [M1_PROGRAM=<oneiron>] bash tools/m3/wake_and_pause.sh [--keep]
# The last line: "wake and pause: green: a company's wake and pause are held in the vault and read out by one command ..."
# or "wake and pause: red, <first unexpected answer>"; exit 0, 1, 2 (usage).
# M3 piece: 5
set -uo pipefail
here=$(cd "$(dirname "$0")" && pwd); m2=$(cd "$here/../m2" && pwd)
KEEP=""
case "${1:-}" in "") ;; --keep) KEEP=--keep ;; *) sed -n '2,${/^#/!q;p}' "$0"; exit 2 ;; esac
set -- $KEEP
eval "$(sed -e '/^team_claim_dep() {/,$d' -e "s|^HERE=.*|HERE=$m2|" "$m2/team_claim_dep.sh")"
# shellcheck source=move_company_in.sh
. "$here/move_company_in.sh"
red() { echo "wake and pause: red, $1"; exit 1; }
build || red "$WHY"
need_a && need_pack notes && need_pack talk && need_b || red "$WHY"
PA=$M1_PROGRAM; DOOR_A=$T/a.keys/door; PB=$TB/o; DOOR_B=$TB/b.keys/door; FA=$T; SEAT_A=$T/a.seat; SEAT_B=$TB/b.seat
rec() { sed -n "s/^$2=//p" "$FA/lead-$1.made" | head -1; }
for c in co-a co-b; do
  mkdir -p "$T/folder-$c" && printf '# Handover\nNEXT: fold the kestrel ledger.\n' > "$T/folder-$c/HANDOVER.md"
  move_company_in "$c" "$T/folder-$c" > "$T/move.$c" 2>&1 || red "$c did not move in: $WHY $(first "$T/move.$c")"
done
P=$(rec co-a place) ROOM=$(rec co-a room) LEAD=$(rec co-a person)
# the stub of the loop: the one command, as the Owner and carrier (his door) or as the lead (its seat and key)
wake() { ( cd "$T" && env -i PATH=/usr/bin:/bin ONEIRON_PROGRAM="$PA" ONEIRON_DOOR="$DOOR_A" timeout 120 bash "$here/company_wake.sh" "$@" ); }
lead_wake() { ( cd "$T" && env -i PATH=/usr/bin:/bin ONEIRON_PROGRAM="$PA" ONEIRON_DOOR="$SEAT_A" ONEIRON_AS="$FA/lead-co-a" ONEIRON_PLACE="$P" ONEIRON_ROOM="$ROOM" timeout 120 bash "$here/company_wake.sh" "$@" ); }
reads() { wake read "$P" "$ROOM" "$LEAD" 2> "$T/read.err" || echo "exit $?: $(first "$T/read.err")"; }
expect() { local got; got=$(reads); case "$got" in $2) ;; *) red "$1: the read says '$got'" ;; esac; }

# later
AT=$(( $(date +%s) + 3600 ))
lead_wake set "$P" "$AT" "fold the kestrel ledger" > "$T/set1" 2>&1 || red "the lead's set: $(first "$T/set1")"
expect "a wake set for later" "not before $AT: fold the kestrel ledger"
echo "later: green (the lead set its wake an hour on: not before $AT, with its reason)"

# answer: the Owner's post in the room, addressed to the lead
oa call talk.read.room --place "$P" "{\"room\":\"$ROOM\",\"after\":null,\"rows\":null}" > "$T/room" 2> "$T/room.err" || red "the Owner's read of the room: $(first "$T/room.err")"
HEAD=$(python3 -I -c 'import json, sys; print(json.dumps(json.load(open(sys.argv[1]))["output"]["head"]))' "$T/room") || red "the room has no head"
ARGS=$(python3 -I -c 'import json, sys; print(json.dumps({"placing": {"room": sys.argv[1], "thread": None, "head": json.loads(sys.argv[3]), "answers": None, "addressed": [{"Person": sys.argv[2]}],
  "once_for": None, "continues": None, "regenerates": None, "started_session": None}, "parts": [{"text": "the margin notes may be published", "quote": None}], "end": "Complete"}))' "$ROOM" "$LEAD" "$HEAD")
oa call talk.turn.post --place "$P" "$ARGS" > "$T/post" 2> "$T/post.err" && [ "$(jget "$T/post" answer)" = done ] || red "the Owner's post in the room: $(first "$T/post.err" "$T/post")"
expect "an answer in the room" "due now: an answer in the room"
echo "answer: green (the Owner's post in the room makes the wake due now, with that reason)"

# take
wake take "$P" "$ROOM" "$LEAD" > "$T/take1" 2>&1 || red "the carrier's take: $(first "$T/take1")"
grep -qx "taken: an answer in the room" "$T/take1" || red "the take says: $(first "$T/take1")"
wake take "$P" "$ROOM" "$LEAD" > "$T/take2" 2>&1 && red "a second take took again: $(first "$T/take2")"
expect "after the take" "not before $AT: fold the kestrel ledger"
echo "take: green (taken once; a second take has nothing; the read is not due again)"

# pause
lead_wake set "$P" "$(( $(date +%s) - 1 ))" "read the answer" > "$T/set2" 2>&1 || red "the lead's second set: $(first "$T/set2")"
expect "a wake whose time has come" "due now: the wake the lead set: read the answer"
wake pause "$P" > "$T/pause" 2>&1 || red "the Owner's pause: $(first "$T/pause")"
expect "paused" "paused"
wake take "$P" "$ROOM" "$LEAD" > "$T/take3" 2>&1 && red "a paused lead's wake was taken"
wake resume "$P" > "$T/resume" 2>&1 || red "the Owner's resume: $(first "$T/resume")"
expect "resumed" "due now: the wake the lead set: read the answer"
echo "pause: green (paused reads paused whatever is due, and no take; resumed reads due again)"

# restart
BEFORE=$(reads)
stop_a; [ -z "$A_PID" ] || red "A did not stop"
m1_start_a "${A_FLAGS[@]}" || red "A did not start again: $WHY"
[ "$(reads)" = "$BEFORE" ] || red "after the restart the read says '$(reads)', before it '$BEFORE'"
wake pause "$P" > "$T/pause2" 2>&1 || red "the Owner's second pause: $(first "$T/pause2")"
stop_a; m1_start_a "${A_FLAGS[@]}" || red "A did not start again: $WHY"
expect "paused across a restart" "paused"
wake resume "$P" > "$T/resume2" 2>&1 || red "the Owner's second resume: $(first "$T/resume2")"
echo "restart: green (after A's restart the read is the same, and paused before it stays paused)"

# apart
GOT=$(wake read "$(rec co-b place)" "$(rec co-b room)" "$(rec co-b person)" 2>&1)
[ "$GOT" = "nothing due" ] || red "the other company's place reads '$GOT'"
echo "apart: green (the other company's place reads nothing due)"
echo "wake and pause: green: a company's wake and pause are held in the vault and read out by one command (notes tagged wake, wake-pause and wake-taken at its place and its room's turns; set by the lead, paused by the Owner, taken once by the carrier, the same after a restart, nothing at another place)"
