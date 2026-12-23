#!/usr/bin/env bash
# resident_lost_machine.sh: A RESIDENT OUTLIVES THE LOSS OF A MACHINE (row m3-resident-outlives-a-lost-machine; the
# owner's line 4: the continuity of the house's people is the Engine itself; tools/m3/resident_second_machine.sh showed
# the same person on host B while both machines stand, this check what is left when one is gone).
# M3 piece: 5
# Its OWN scratch vault on host A (the machine it runs on) and host B (by ssh at M1_HOST_B, from the environment, else
# ~/.config/oneiron/m1.env, as the M1 steps make theirs: tools/m1/lib.sh), both started with the seats' side of the door
# (tools/m2/seat.sh), removed at the end; no unit, no lane or trial folder, no standing vault, no key printed, no model
# call, no pin: the check neither records nor decides which model a person is. Without M1_HOST_B it says UNRUN and exits
# 1: it never passes unmeasured. Eight acts, one line each:
#   1 attach   the resident is attached by the attach tool (tools/m2/attach.sh attach) on A: a person, a place and a room
#              of its own, its key folder copied to B as the tool copies it; another seat is attached the same way, a
#              member at the resident's place too;
#   2 on A     its first session keeps three turns by hook start and hook end on A and writes in them two notes (a plan
#              and a decision, at their kinds' level) and one held note (a result, writer_only), and ends by hook end;
#   3 met      the two machines meet: B holds the three notes and the three turns Complete, read as the resident on B;
#   4 lost     host A's side of this vault is stopped and set aside: its data, its keys and the key folders that lay on A
#              (the ssh path of the two doors goes with it); B alone answers;
#   5 on B     a NEW session with the same kit on B alone (the hook lines, its key folder on B, B's seats' side) is the
#              SAME person: people.read answers as the resident, the Owner's roster of people on B reads as before the
#              loss (no second person) and the records of places and rooms beside the vault are unchanged; its hook
#              start recalls the three notes and the three turns; the held note is held to it: the other seat, a member
#              at its place, reads it neither in its recall nor by notes.find or notes.list on B; it writes a note (a
#              result) and its hook end keeps its turn in the SAME room;
#   6 fresh A  a FRESH host A joins from B by the product's own way for a new machine: the Owner on B shows the link
#              (machine.show_link), A is made joining (`make --joining`), answers the pairing (`pair answer`), B redeems
#              it and gives it the full copy (machine.redeem, machine.set_residence), the Owner's key on A is made and
#              enrolled from B; the resident and the other seat move to it by ONE command each,
#              tools/m3/move_resident_to_machine.sh (named for the new machine by the move act, machine.name_agent
#              moved_from the lost machine, and their key folders back from B as attach copies them), and the
#              resident's move told again changes nothing; the Owner's roster on the fresh A is the one of B;
#   7 on A     the resident's next session on the fresh A is the same person: its hook start recalls the plan, the
#              decision, the note written on B and the four turns (B's among them), and asked with the held note's own
#              words, the held note too; it ends by hook end in the same room;
#   8 retired  the lost machine is retired: its removal (machine.remove by the Owner on B) is refused
#              machine.last_full_copy while it is the home; the Owner moves the home to B (machine.pick_home); then the
#              removal passes and a second one finds no such machine; the resident is the same person on both machines
#              left, each holds every note of it, and a note it writes on the fresh A is read on B too.
# With no M1_PROGRAM it builds this tree's program first (cargo).
#   [M1_PROGRAM=<oneiron>] [M1_HOST_B=<ssh name>] bash tools/m3/resident_lost_machine.sh [--keep]
# One line an act, then the last line: "resident lost machine: green: the resident is the same person <id> after a
# machine is lost, the home moved and the lost machine retired; ..." or "resident lost machine: red, <first unexpected answer>" or "resident lost machine: UNRUN, ...".
# Exit 0 green; 1 red or unrun; 2 an argument other than --keep (this usage).
set -uo pipefail
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
ROOT=$(cd "$HERE/../.." && pwd)
M2=$ROOT/tools/m2
while [ $# -gt 0 ]; do
  case "$1" in
    --keep) M1_KEEP=1; shift ;;
    *) sed -n '2,${/^#/!q;p}' "$0"; exit 2 ;;
  esac
done
# shellcheck source=../m2/attach.sh
. "$M2/attach.sh"
# shellcheck source=../m2/seat.sh
. "$M2/seat.sh"
# shellcheck source=move_resident_to_machine.sh
. "$HERE/move_resident_to_machine.sh"
# No input of its own: each ssh to B would read the caller's standard input.
exec < /dev/null
m1_config
if [ -z "$M1_HOST_B" ]; then
  echo "resident lost machine: UNRUN, no second machine: M1_HOST_B is not set (nor in $M1_CONF_FILE); the resident was not measured across the loss of a machine"
  exit 1
fi
M1_PROGRAM=${M1_PROGRAM:-}
case "$M1_PROGRAM" in ""|/*) ;; *) M1_PROGRAM=$PWD/$M1_PROGRAM ;; esac
T=$(mktemp -d /tmp/m3-resident-lost.XXXXXX)
trap m1_cleanup EXIT
WHY=""
red() { echo "resident lost machine: red, $1"; exit 1; }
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
build || red "$WHY"
need_a && need_pack notes && need_pack talk && need_b || red "the vault on A and B: $WHY"
PA=$M1_PROGRAM; DOOR_A=$T/a.keys/door; PB=$TB/o; DOOR_B=$TB/b.keys/door; FA=$T; SEAT_A=$T/a.seat; SEAT_B=$TB/b.seat
world() { python3 -I -c 'import json, sys; print(json.loads(sys.argv[1])["world"][:12])' "$1" 2> /dev/null || echo "${1:0:12}"; }
W=$(python3 -I -c 'import random, string; print("".join(random.choice(string.ascii_lowercase) for _ in range(9)))')
NAME=resident1; OTHER=other1
LOST_MACHINE=$A_MACHINE

# ---- 1 attach: the resident, and another seat that is a member at the resident's place too
attach "$NAME" > "$T/attach.out" 2>&1 || red "1 attach: the resident $NAME was not attached: $WHY"
P=$LEAD; PLACE_R=$COMPANY; ROOM_R=$ROOM; K1=$KA; K1B=$KB
[ -n "$P" ] && [ -n "$PLACE_R" ] && [ -n "$ROOM_R" ] && [ -d "$K1" ] || red "1 attach: the record lead-$NAME.made names no person, place or room"
on_b "test -d $K1B" || red "1 attach: the resident's key folder is not on B"
M2_ALSO_AT=$PLACE_R attach "$OTHER" > "$T/attach.other" 2>&1 || red "1 attach: the seat $OTHER was not attached: $WHY"
O=$LEAD; PLACE_O=$COMPANY; ROOM_O=$ROOM; KO=$KA; KOB=$KB
[ "$O" != "$P" ] && [ "$PLACE_O" != "$PLACE_R" ] && [ "$ROOM_O" != "$ROOM_R" ] || red "1 attach: $OTHER has no person, place and room of its own"
KA=$K1; KB=$K1B; LEAD=$P; COMPANY=$PLACE_R; ROOM=$ROOM_R
cp "$FA/lead-$NAME.made" "$T/made.1"; cp "$FA/places" "$T/places.1"; cp "$FA/rooms" "$T/rooms.1"
echo "1 attach: green (the resident $NAME is the person ${P:0:12}, its own place $(world "$PLACE_R") and its room ${ROOM_R:0:12} there; its key folder on A and on B; the seat $OTHER is ${O:0:12}, a member at the resident's place too)"
ACTS="1 attach as ${P:0:12}"

# who <a|b> <key folder> <place> <room> <session> <args...>: the program on that host at its seats' side of the door, in a
# session that holds the kit's four variables and the session, nothing else (the hook lines as attach.sh prints them)
who() {
  local side=$1 key=$2 place=$3 room=$4 session=$5; shift 5
  if [ "$side" = a ]; then
    ( cd "$T" && env -i PATH=/usr/bin:/bin ONEIRON_REPLY_VIEW=whole ONEIRON_DOOR="$SEAT_A" ONEIRON_AS="$key" ONEIRON_PLACE="$place" ONEIRON_ROOM="$room" \
        ONEIRON_SESSION="$session" timeout "${M1_CALL_SECS:-60}" "$PA" --as "$key" "$@" )
  else
    local q; q=$(printf '%q ' "$@")
    on_b "cd $TB && env -i PATH=/usr/bin:/bin ONEIRON_REPLY_VIEW=whole ONEIRON_DOOR=$SEAT_B ONEIRON_AS=$key ONEIRON_PLACE=$(printf '%q' "$place") ONEIRON_ROOM=$room ONEIRON_SESSION=$session timeout ${M1_CALL_SECS:-60} $PB --as $key $q"
  fi
}
res() { local side=$1 session=$2; shift 2; local k=$K1; [ "$side" = a ] || k=$K1B; who "$side" "$k" "$PLACE_R" "$ROOM_R" "$session" "$@"; }
note_json() {  # note_json <kind> <title> <text> [<level>]: a note at its kind's level, or at that level (writer_only: held)
  python3 -I -c '
import json, sys
print(json.dumps({"kind": sys.argv[1], "title": sys.argv[2], "text": sys.argv[3], "tags": [], "about": [],
  "overrides": {"extraction": None, "level": sys.argv[4] or None, "retention": None, "archive_after_days": None},
  "source": "Observed", "written_from": [], "origin": None}))' "$1" "$2" "$3" "${4:-}"
}
note_of() { unwrap < "$1" | python3 -I -c 'import json, sys; print(json.load(sys.stdin)["note"])' 2> /dev/null; }
kept_turn() { sed -n 's/^kept turn \([0-9a-f]*\) in room .*/\1/p' "$1" | tail -n 1; }
# turns_with <room file> <person> <word...>: the one Complete turn of the person holding each word, in order
turns_with() {
  python3 -I - "$@" <<'PY'
import json, sys
room, person, words = json.load(open(sys.argv[1])), sys.argv[2], sys.argv[3:]
out = []
for w in words:
    t = [t for t in room if t["row"]["author"] == person and t["end"] == "Complete" and any(w in (m.get("text") or "") for m in t["messages"])]
    if len(t) != 1:
        sys.exit(f"the room holds {len(t)} Complete turns of the resident with '{w}', not one")
    out.append(t[0]["turn"])
print(" ".join(out))
PY
}
# holds <notes file> <note...>: the listed notes hold each of them
holds() { python3 -I -c 'import json, sys; have = {n["note"] for n in json.load(open(sys.argv[1]))}; sys.exit(0 if set(sys.argv[2:]) <= have else 1)' "$@" 2> /dev/null; }
# complete <room file> <turn>: the room holds that turn, Complete, by the resident
complete() { python3 -I -c '
import json, sys
t = [t for t in json.load(open(sys.argv[1])) if t["turn"] == sys.argv[2]]
sys.exit(0 if len(t) == 1 and t[0]["row"]["author"] == sys.argv[3] and t[0]["end"] == "Complete" else 1)' "$1" "$2" "$P" 2> /dev/null; }

# ---- 2 on A: three turns, two notes and one held note, ended by hook end
S1=resident-on-a-$W
declare -a TURNS=() NOTES=()
# each turn holds one word of each set; each later recall asks with one set alone (words no note holds)
TA=("${W}amber" "${W}birch" "${W}cedar"); TB_=("${W}dune" "${W}elm" "${W}fjord"); TC=("${W}gale" "${W}heath" "${W}isle"); TD=("${W}juniper" "${W}kelp" "${W}larch")
HELD_WORDS="saltmarsh tidepool"
for i in 0 1 2; do
  res a "$S1" hook start --session "$S1" --query "the resident's first session, its turn $((i + 1))" > "$T/s1.start.$i" 2> "$T/s1.start.$i.err" \
    || red "2 on A: hook start of turn $((i + 1)) exited non-zero: $(first "$T/s1.start.$i.err" "$T/s1.start.$i")"
  case $i in
    0) kind=plan; level=""; title="the resident's plan $W"; text="Keep the house's ledger of lighthouses in order, one entry a night." ;;
    1) kind=decision; level=""; title="the resident's decision $W"; text="The ledger is kept by night watches; the morning reads it." ;;
    *) kind=result; level=writer_only; title="the resident's held result $W"; text="Held: the $HELD_WORDS entries of the ledger are the resident's own." ;;
  esac
  res a "$S1" call notes.create --place "$PLACE_R" "$(note_json "$kind" "$title" "$text" "$level")" > "$T/s1.note.$i" 2> "$T/s1.note.$i.err" \
    && n=$(note_of "$T/s1.note.$i") && [ -n "$n" ] \
    || red "2 on A: notes.create of the ${level:+held }$kind note as the resident: $(first "$T/s1.note.$i.err" "$T/s1.note.$i")"
  NOTES+=("$n")
  printf 'asked: the resident'"'"'s first session, its turn %s\ndone and said: turn %s of the resident: %s %s %s %s\n' "$((i + 1))" "$((i + 1))" "${TA[$i]}" "${TB_[$i]}" "${TC[$i]}" "${TD[$i]}" \
    | res a "$S1" hook end --session "$S1" > "$T/s1.end.$i" 2> "$T/s1.end.$i.err" \
    || red "2 on A: hook end of turn $((i + 1)) exited non-zero: $(first "$T/s1.end.$i.err" "$T/s1.end.$i")"
done
HELD=${NOTES[2]}
room_of a "$T/room.2" || red "2 on A: $WHY"
turns_with "$T/room.2" "$P" "${TA[@]}" > "$T/turns.2" 2> "$T/turns.2.err" || red "2 on A: $(first "$T/turns.2.err")"
read -r -a TURNS < "$T/turns.2"
echo "2 on A: green (session $S1 kept the turns ${TURNS[0]:0:12}, ${TURNS[1]:0:12} and ${TURNS[2]:0:12} Complete in its room on A and wrote the plan ${NOTES[0]:0:12}, the decision ${NOTES[1]:0:12} and the held result ${HELD:0:12}; ended by hook end)"
ACTS="$ACTS; 2 on A session $S1: 3 turns, 2 notes and 1 held"

# ---- 3 met: B holds the three notes and the three turns, read as the resident on B
t0=$(date +%s); met=no
while [ $(( $(date +%s) - t0 )) -lt "${M3_MEET_SECS:-120}" ]; do
  if notes_of b "$T/notes.3" 2> /dev/null && room_of b "$T/room.3" 2> /dev/null \
     && turns_with "$T/room.3" "$P" "${TA[@]}" > "$T/turns.3" 2> /dev/null && cmp -s "$T/turns.2" "$T/turns.3" && holds "$T/notes.3" "${NOTES[@]}"; then
    met=yes; break
  fi
  sleep 2
done
[ "$met" = yes ] || red "3 met: B does not hold the resident's three notes and three turns ${M3_MEET_SECS:-120} s after the session on A ended: ${WHY:-$(first "$T/turns.3" "$T/notes.3")}"
echo "3 met: green (in $(( $(date +%s) - t0 )) s B held, read as the resident with its key on B, the three notes and the three turns Complete)"
ACTS="$ACTS; 3 met: B held them"

# roster <a|b> <out> [<Owner's key folder on A>]: the people of the vault as the Owner reads them on that machine, one id
# a line, sorted
roster() {
  if [ "$1" = a ]; then oa ${3:+--as "$3"} call people.read null; else ob --as "$TB/ann" call people.read null; fi > "$T/roster.$1.raw" 2> "$T/roster.$1.err" \
    && python3 -I -c '
import json, sys
o = json.load(open(sys.argv[1]))["output"]
for p in sorted(str(x[0] if isinstance(x, list) else x) for x in o["people"]): print(p)' "$T/roster.$1.raw" > "$2" 2> "$T/roster.$1.err" \
    || { WHY="the Owner's people.read on ${1^^}: $(first "$T/roster.$1.err" "$T/roster.$1.raw")"; return 1; }
}
# shows <recall file> <what> <note...> -- <turn...>: the recall is the resident's and shows those notes and turns
shows() {
  local f=$1 what=$2 x; shift 2
  grep -q "^the vault recalls for $P " "$f" || { WHY="$what: the recall is not for the person $P: $(head -1 "$f")"; return 1; }
  while [ $# -gt 0 ] && [ "$1" != -- ]; do
    grep -qF -- "- note $1" "$f" || { WHY="$what: the recall does not show the note $1: $(first "$f")"; return 1; }; shift
  done
  [ $# -eq 0 ] || shift
  for x in "$@"; do grep -qF -- "- turn $x in room $ROOM_R" "$f" || { WHY="$what: the recall does not show the turn $x in room ${ROOM_R:0:12}: $(first "$f")"; return 1; }; done
}
# not_read_by_other <side> <what>: the other seat reads the held note on that machine neither in its recall (asked with the
# note's own words) nor by notes.find or notes.list at its own place or at the resident's, where it is a member
not_read_by_other() {
  local side=$1 k=$KO at pl rf rl leaks=""
  [ "$side" = a ] || k=$KOB
  who "$side" "$k" "$PLACE_O" "$ROOM_O" "other-$side-$W" hook start --session "other-$side-$W" --query "$HELD_WORDS ledger $W" > "$T/o.start.$side" 2> "$T/o.start.$side.err" \
    || { WHY="$2: the other seat's hook start on ${side^^} exited non-zero: $(first "$T/o.start.$side.err" "$T/o.start.$side")"; return 1; }
  grep -qF -- "$HELD" "$T/o.start.$side" && leaks="$leaks recall"
  grep -qF -- "held result" "$T/o.start.$side" && leaks="$leaks recall:its title"
  OTHER_READS=""
  for at in own resident; do
    pl=$PLACE_O; [ $at = own ] || pl=$PLACE_R
    who "$side" "$k" "$PLACE_O" "$ROOM_O" "other-$side-$W" call notes.find --place "$pl" "$(fill "$M1_FIND" WORDS "$HELD_WORDS ledger $W")" > "$T/o.find.$side.$at" 2> "$T/o.find.$side.$at.err"; rf=$?
    who "$side" "$k" "$PLACE_O" "$ROOM_O" "other-$side-$W" call notes.list --place "$pl" "$M2_NOTES" > "$T/o.list.$side.$at" 2> "$T/o.list.$side.$at.err"; rl=$?
    cat "$T/o.find.$side.$at"* "$T/o.list.$side.$at"* | grep -qF -- "$HELD" && leaks="$leaks $at:notes"
    { [ $rf = 0 ] && [ $rl = 0 ]; } || { WHY="$2: notes.find or notes.list of the other seat at the $at place on ${side^^} was refused: $(first "$T/o.find.$side.$at.err" "$T/o.list.$side.$at.err")"; return 1; }
    if [ $at = resident ]; then
      local seen=0 x; for x in "${NOTES[0]}" "${NOTES[1]}"; do grep -qF -- "$x" "$T/o.list.$side.$at" && seen=$((seen + 1)); done
      OTHER_READS="it lists $seen of the resident's 2 notes at its place"
    fi
  done
  [ -z "$leaks" ] || { WHY="$2: the other seat ${O:0:12} read the resident's held note on ${side^^}:$leaks"; return 1; }
}

roster a "$T/people.a.before" && roster b "$T/people.b.before" || red "4 lost: $WHY"
cmp -s "$T/people.a.before" "$T/people.b.before" || red "4 lost: the Owner reads other people on A ($(wc -l < "$T/people.a.before")) than on B ($(wc -l < "$T/people.b.before")) before the loss"

# ---- 4 lost: host A's side of this vault is stopped and set aside
stop_a
[ -n "$FWD_PID" ] && { kill "$FWD_PID" 2> /dev/null; wait "$FWD_PID" 2> /dev/null; FWD_PID=""; }
mkdir -p "$T/lost" && mv "$T/a.data" "$T/a.keys" "$K1" "$KO" "$T/lost/" && rm -f "$T/a.seat" "$T/b.door" || red "4 lost: host A's side could not be set aside"
oa status > "$T/a.gone" 2>&1 && red "4 lost: A still answers status after it was stopped and set aside"
ob status > "$T/b.alone" 2> "$T/b.alone.err" && grep -q "$A_VAULT" "$T/b.alone" || red "4 lost: B alone does not answer status with the vault: $(first "$T/b.alone.err" "$T/b.alone")"
echo "4 lost: green (host A's side stopped; its data, its keys and the key folders on A set aside, the path of the two doors cut; B alone answers with the vault ${A_VAULT:0:12})"
ACTS="$ACTS; 4 A lost (machine ${LOST_MACHINE:0:12})"

# ---- 5 on B alone: a new session with the same kit is the same person
S2=resident-on-b-$W
res b "$S2" call people.read --place "$PLACE_R" null > "$T/s2.people" 2> "$T/s2.people.err" || red "5 on B: people.read in the session on B alone: $(first "$T/s2.people.err" "$T/s2.people")"
[ "$(actor "$T/s2.people")" = "$P" ] || red "5 on B: the session on B alone speaks as $(actor "$T/s2.people"), not $P"
res b "$S2" hook start --session "$S2" --count 6 --query "${TB_[*]}" > "$T/s2.start" 2> "$T/s2.start.err" || red "5 on B: hook start on B alone exited non-zero: $(first "$T/s2.start.err" "$T/s2.start")"
shows "$T/s2.start" "5 on B" "${NOTES[@]}" -- "${TURNS[@]}" || red "$WHY"
not_read_by_other b "5 on B" || red "$WHY"
held_b=$OTHER_READS
res b "$S2" call notes.create --place "$PLACE_R" "$(note_json result "the resident's result $W" "Written on the second machine alone: the ledger's north page is copied to the harbour office.")" > "$T/s2.note" 2> "$T/s2.note.err" \
  && NB=$(note_of "$T/s2.note") && [ -n "$NB" ] || red "5 on B: notes.create of the result note on B alone as the resident: $(first "$T/s2.note.err" "$T/s2.note")"
# its turn holds the words the session on the fresh A asks with (the set TC, one of which each turn on A holds too)
printf 'asked: %s\ndone and said: the session on the second machine alone read its recall and wrote its result: %s\n' "${TB_[*]}" "${TC[*]}" | res b "$S2" hook end --session "$S2" > "$T/s2.end" 2> "$T/s2.end.err" \
  || red "5 on B: hook end on B alone exited non-zero: $(first "$T/s2.end.err" "$T/s2.end")"
BT=$(kept_turn "$T/s2.end"); [ -n "$BT" ] && grep -q "^kept turn $BT in room $ROOM_R" "$T/s2.end" || red "5 on B: hook end on B alone kept no turn in the resident's room ${ROOM_R:0:12}: $(first "$T/s2.end" "$T/s2.end.err")"
room_of b "$T/room.5" || red "5 on B: $WHY"
complete "$T/room.5" "$BT" || red "5 on B: the turn $BT is not kept Complete by ${P:0:12} in its room on B"
roster b "$T/people.b.after" || red "5 on B: $WHY"
cmp -s "$T/people.b.before" "$T/people.b.after" || red "5 on B: the people of the vault on B changed with the session on B alone ($(wc -l < "$T/people.b.before") then $(wc -l < "$T/people.b.after"))"
[ "$(grep -cx "$P" "$T/people.b.after")" = 1 ] || red "5 on B: the Owner on B does not read the resident ${P:0:12} once among the people"
cmp -s "$FA/lead-$NAME.made" "$T/made.1" && cmp -s "$FA/places" "$T/places.1" && cmp -s "$FA/rooms" "$T/rooms.1" || red "5 on B: the records beside the vault changed"
echo "5 on B: green (session $S2 on B alone with the kit's hook lines and the key folder on B: people.read answered as ${P:0:12}; the Owner reads the same $(wc -l < "$T/people.b.after") people on B as before the loss; its hook start recalled for ${P:0:12} the plan, the decision, the held result and the three turns; the held result is held to it: the other seat ${O:0:12} read it neither in its recall nor by notes.find or notes.list on B ($held_b); it wrote the result ${NB:0:12} and hook end kept its turn ${BT:0:12} Complete in the same room ${ROOM_R:0:12})"
ACTS="$ACTS; 5 on B alone session $S2 as ${P:0:12}, recall 3 notes 3 turns, held kept, wrote ${NB:0:12}"

# ---- 6 fresh A: a new machine joins from B by the product's own way
ask "machine.show_link on B (the Owner's key there)" "$T/b.offer" ob --as "$TB/ann" call machine.show_link "$(fill "$M1_SHOW_LINK" OWNER "$OWNER")" || red "6 fresh A: $WHY"
ask "\`make <data> <keys> --joining\` on the fresh A" "$T/a2.make" oa make "$T/a.data" "$T/a.keys" --joining || red "6 fresh A: $WHY"
# the new path of the two doors: the listening socket the cut path left on B is removed first (B's sshd does not unlink it)
on_b "rm -f $TB/a.door" && start_forward || red "6 fresh A: $WHY"
A_PID=""; start_a --peer "$B_MACHINE=$(peer_door_of_b)" || red "6 fresh A: $WHY"
unwrap < "$T/b.offer" > "$T/b.offer.json" || cp "$T/b.offer" "$T/b.offer.json"
oa pair answer < "$T/b.offer.json" > "$T/a2.answer" 2> "$T/a2.answer.err" || red "6 fresh A: \`pair answer\` on the fresh A gave: $(first "$T/a2.answer.err" "$T/a2.answer")"
A2=$(jget "$T/a2.answer" machine); [[ "$A2" =~ ^[0-9a-f]{16,}$ ]] || red "6 fresh A: \`pair answer\` on the fresh A printed no machine id: $(first "$T/a2.answer")"
[ "$A2" != "$LOST_MACHINE" ] || red "6 fresh A: the fresh A answered the lost machine's id"
ask "machine.redeem on B" "$T/b.redeem" ob --as "$TB/ann" call machine.redeem "$(unwrap < "$T/a2.answer" || cat "$T/a2.answer")" || red "6 fresh A: $WHY"
grep -q "$A2" "$T/b.redeem" || red "6 fresh A: machine.redeem on B did not answer the fresh A's machine $A2: $(first "$T/b.redeem")"
stop_b; start_b --peer "$A2=$(peer_door_of_a)" || red "6 fresh A: $WHY"
ask "machine.set_residence of the fresh A on B" "$T/b.res" ob --as "$TB/ann" call machine.set_residence "$(fill "$M1_RESIDENCE" MACHINE "$A2")" || red "6 fresh A: $WHY"
t0=$(date +%s); ok=no
while [ $(( $(date +%s) - t0 )) -lt 90 ]; do
  oa status > "$T/a2.status" 2> "$T/a2.status.err" && grep -q "$A_VAULT" "$T/a2.status" && grep -Eq '"?joined"?: *true' "$T/a2.status" && { ok=yes; break; }
  sleep 1
done
[ "$ok" = yes ] || red "6 fresh A: \`status\` on the fresh A does not show the vault ${A_VAULT:0:12} joined in 90 s: $(first "$T/a2.status" "$T/a2.status.err")"
joined_in=$(( $(date +%s) - t0 ))
# the Owner's key on the fresh A, made there and enrolled from B (as need_b enrols his key on B from A)
ask "\`key new <folder> --person <owner>\` on the fresh A" "$T/a2.key" oa key new "$T/ann" --person "$OWNER" || red "6 fresh A: $WHY"
enrol=$(jget "$T/a2.key" args_raw) || red "6 fresh A: \`key new --person\` on the fresh A printed no args_raw: $(first "$T/a2.key")"
call="m3-lost-enrol-$(basename "$T")"
ob --as "$TB/ann" call people.enrol_key --call "$call" --args-raw "$enrol" > "$T/a.enrol" 2> "$T/a.enrol.err" \
  || red "6 fresh A: people.enrol_key of the Owner's key of the fresh A on B was refused: $(first "$T/a.enrol.err" "$T/a.enrol")"
case "$(jget "$T/a.enrol" answer)" in
  done) ;;
  held) # the Owner's one confirm, given at B's door as owners_confirm gives it at A's
    eval "m1_$(declare -f oa)"; oa() { ob --as "$TB/ann" "$@"; }
    owners_confirm "$call" "$enrol" > "$T/a2.confirm.out" || red "6 fresh A: $WHY"
    eval "$(declare -f m1_oa | sed '1s/m1_oa/oa/')" ;;
  *) red "6 fresh A: people.enrol_key of the Owner's key of the fresh A on B answered neither done nor held: $(first "$T/a.enrol")" ;;
esac
# the other seat and the resident move to the new machine by one command each; the resident's move told again changes nothing
move_resident_to_machine "$OTHER" "$A2" "$LOST_MACHINE" || red "6 fresh A: the move of $OTHER to the fresh A: $WHY"
move_resident_to_machine "$NAME" "$A2" "$LOST_MACHINE" && [ "$MOVED" = moved ] || red "6 fresh A: the move of $NAME to the fresh A: ${WHY:-it says $MOVED}"
move_resident_to_machine "$NAME" "$A2" "$LOST_MACHINE" && [ "$MOVED" = "already there" ] || red "6 fresh A: the move of $NAME told again: ${WHY:-it says $MOVED, not already there}"
KA=$K1; KB=$K1B; LEAD=$P; COMPANY=$PLACE_R; ROOM=$ROOM_R
t0=$(date +%s)
while :; do
  M1_CALL_SECS=20 roster a "$T/people.a2" "$T/ann" 2> /dev/null && break
  [ $(( $(date +%s) - t0 )) -lt 60 ] || red "6 fresh A: the Owner's key made on the fresh A does not read the people there 60 s after its enrolment: $WHY"
  sleep 1
done
roster b "$T/people.b.joined" || red "6 fresh A: $WHY"
cmp -s "$T/people.a2" "$T/people.b.joined" && cmp -s "$T/people.b.joined" "$T/people.b.before" \
  || red "6 fresh A: the Owner reads other people on the fresh A ($(wc -l < "$T/people.a2")) than on B ($(wc -l < "$T/people.b.joined"), before the loss $(wc -l < "$T/people.b.before"))"
echo "6 fresh A: green (the fresh A is the machine ${A2:0:12}, joined from B in $joined_in s: machine.show_link and machine.redeem by the Owner on B, \`make --joining\` and \`pair answer\` on A, the full copy given; the Owner's key made on A and enrolled from B reads the same $(wc -l < "$T/people.a2") people as B and as before the loss; the resident and the other seat moved to it from the lost ${LOST_MACHINE:0:12} by tools/m3/move_resident_to_machine.sh, named for it and their key folders back from B; told again, the resident's move changed nothing)"
ACTS="$ACTS; 6 fresh A ${A2:0:12} joined from B"

# ---- 7 on A: the resident's next session on the fresh A recalls all of it, B's writes too
t0=$(date +%s); back=no
while [ $(( $(date +%s) - t0 )) -lt "${M3_MEET_SECS:-120}" ]; do
  if speaks a 20 2> /dev/null && notes_of a "$T/notes.7" 2> /dev/null && holds "$T/notes.7" "${NOTES[@]}" "$NB" \
     && room_of a "$T/room.7" 2> /dev/null && complete "$T/room.7" "$BT" && complete "$T/room.7" "${TURNS[0]}" \
     && complete "$T/room.7" "${TURNS[1]}" && complete "$T/room.7" "${TURNS[2]}"; then back=yes; break; fi
  sleep 2
done
[ "$back" = yes ] || red "7 on A: the fresh A does not hold, read as the resident, its four notes and four turns ${M3_MEET_SECS:-120} s after it joined: ${WHY:-$(first "$T/notes.7")}"
waited=$(( $(date +%s) - t0 ))
S3=resident-on-fresh-a-$W
res a "$S3" call people.read --place "$PLACE_R" null > "$T/s3.people" 2> "$T/s3.people.err" || red "7 on A: people.read in the session on the fresh A: $(first "$T/s3.people.err" "$T/s3.people")"
[ "$(actor "$T/s3.people")" = "$P" ] || red "7 on A: the session on the fresh A speaks as $(actor "$T/s3.people"), not $P"
res a "$S3" hook start --session "$S3" --count 6 --query "${TC[*]}" > "$T/s3.start" 2> "$T/s3.start.err" || red "7 on A: hook start on the fresh A exited non-zero: $(first "$T/s3.start.err" "$T/s3.start")"
shows "$T/s3.start" "7 on A" "${NOTES[0]}" "${NOTES[1]}" "$NB" -- "${TURNS[@]}" "$BT" || red "$WHY"
grep -F -- "- note $NB" "$T/s3.start" | grep -q "your newest result" || red "7 on A: the recall on the fresh A does not show the note ${NB:0:12} written on B alone as the resident's newest result: $(first "$T/s3.start")"
printf 'asked: %s\ndone and said: the session on the fresh first machine read its recall\n' "${TC[*]}" | res a "$S3" hook end --session "$S3" > "$T/s3.end" 2> "$T/s3.end.err" \
  || red "7 on A: hook end on the fresh A exited non-zero: $(first "$T/s3.end.err" "$T/s3.end")"
# its second turn asks with the held note's own words: the held note is the resident's to recall on the new machine too
res a "$S3" hook start --session "$S3" --count 6 --query "$HELD_WORDS" > "$T/s3.start2" 2> "$T/s3.start2.err" || red "7 on A: the second hook start on the fresh A exited non-zero: $(first "$T/s3.start2.err" "$T/s3.start2")"
shows "$T/s3.start2" "7 on A, asked with the held note's words" "$HELD" -- || red "$WHY"
printf 'asked: %s\ndone and said: the held entries are read back on the fresh first machine\n' "$HELD_WORDS" | res a "$S3" hook end --session "$S3" > "$T/s3.end2" 2> "$T/s3.end2.err" \
  || red "7 on A: the second hook end on the fresh A exited non-zero: $(first "$T/s3.end2.err" "$T/s3.end2")"
AT=$(kept_turn "$T/s3.end2"); [ -n "$AT" ] && grep -q "^kept turn $AT in room $ROOM_R" "$T/s3.end2" || red "7 on A: hook end on the fresh A kept no turn in the resident's room ${ROOM_R:0:12}: $(first "$T/s3.end2" "$T/s3.end2.err")"
not_read_by_other a "7 on A" || red "$WHY"
cmp -s "$FA/lead-$NAME.made" "$T/made.1" && cmp -s "$FA/places" "$T/places.1" && cmp -s "$FA/rooms" "$T/rooms.1" || red "7 on A: the records beside the vault changed"
echo "7 on A: green (the fresh A held B's note and turn in $waited s; session $S3 on the fresh A spoke as ${P:0:12}; its hook start recalled the plan, the decision, the result ${NB:0:12} written on B alone as its newest result, the three turns of A and B's turn ${BT:0:12}; asked with the held note's words it recalled the held result ${HELD:0:12}, which the other seat reads not on the fresh A either; hook end kept its turn ${AT:0:12} in the same room)"
ACTS="$ACTS; 7 on fresh A session $S3 recalled 4 notes and 4 turns"

# ---- 8 retired: the home moves to B and the lost machine is removed
M3_MACHINE='{"machine":"@MACHINE@"}'
owner_b call machine.remove "$(fill "$M3_MACHINE" MACHINE "$LOST_MACHINE")" > "$T/rm.1" 2>&1 && red "8 retired: the removal of the lost machine ${LOST_MACHINE:0:12}, the home, passed before the home moved: $(first "$T/rm.1")"
grep -q 'machine.last_full_copy' "$T/rm.1" || red "8 retired: the removal of the lost machine while it is the home was refused, and not machine.last_full_copy: $(first "$T/rm.1")"
ask "machine.pick_home of B by the Owner on B" "$T/home" owner_b call machine.pick_home "$(fill "$M3_MACHINE" MACHINE "$B_MACHINE")" || red "8 retired: $WHY"
[ "$(jget "$T/home" answer)" = done ] || red "8 retired: machine.pick_home of B did not answer done: $(first "$T/home")"
ask "machine.remove of the lost machine by the Owner on B, the home moved" "$T/rm.2" owner_b call machine.remove "$(fill "$M3_MACHINE" MACHINE "$LOST_MACHINE")" || red "8 retired: $WHY"
[ "$(jget "$T/rm.2" answer)" = done ] || red "8 retired: machine.remove of the lost machine did not answer done after the home moved: $(first "$T/rm.2")"
owner_b call machine.remove "$(fill "$M3_MACHINE" MACHINE "$LOST_MACHINE")" > "$T/rm.3" 2>&1 && red "8 retired: a second removal of the lost machine passed: $(first "$T/rm.3")"
grep -q 'machine_not_in' "$T/rm.3" || red "8 retired: a second removal of the lost machine was not refused as no machine of the vault: $(first "$T/rm.3")"
S4=resident-after-retire-$W
res a "$S4" call notes.create --place "$PLACE_R" "$(note_json result "the resident's result after the retirement $W" "Written on the fresh first machine once the lost one was retired: the ledger is whole.")" > "$T/s4.note" 2> "$T/s4.note.err" \
  && NR=$(note_of "$T/s4.note") && [ -n "$NR" ] || red "8 retired: notes.create on the fresh A as the resident after the retirement: $(first "$T/s4.note.err" "$T/s4.note")"
t0=$(date +%s); both=no
while [ $(( $(date +%s) - t0 )) -lt "${M3_MEET_SECS:-120}" ]; do
  if notes_of a "$T/notes.8a" 2> /dev/null && holds "$T/notes.8a" "${NOTES[@]}" "$NB" "$NR" \
     && notes_of b "$T/notes.8b" 2> /dev/null && holds "$T/notes.8b" "${NOTES[@]}" "$NB" "$NR"; then both=yes; break; fi
  sleep 2
done
[ "$both" = yes ] || red "8 retired: the fresh A and B do not both hold, read as the resident, its five notes and the note ${NR:0:12} written after the retirement ${M3_MEET_SECS:-120} s after: ${WHY:-$(first "$T/notes.8b")}"
for side in a b; do
  res $side "$S4" call people.read --place "$PLACE_R" null > "$T/s4.people.$side" 2> "$T/s4.people.$side.err" && [ "$(actor "$T/s4.people.$side")" = "$P" ] \
    || red "8 retired: the resident's key on ${side^^} does not speak as ${P:0:12} after the retirement: $(first "$T/s4.people.$side.err" "$T/s4.people.$side")"
done
roster b "$T/people.b.retired" && cmp -s "$T/people.b.retired" "$T/people.b.before" || red "8 retired: the Owner on B reads other people after the retirement: ${WHY:-$(wc -l < "$T/people.b.retired") against $(wc -l < "$T/people.b.before")}"
echo "8 retired: green (the removal of the lost ${LOST_MACHINE:0:12} while it was the home was refused machine.last_full_copy; the Owner moved the home to B ${B_MACHINE:0:12}; then the removal passed and a second one found no such machine; the resident speaks as ${P:0:12} on the fresh A and on B, both hold its five notes, and its note ${NR:0:12} written on the fresh A after the retirement in $(( $(date +%s) - t0 )) s on B; the Owner reads the same $(wc -l < "$T/people.b.retired") people)"
ACTS="$ACTS; 8 home moved to B, the lost ${LOST_MACHINE:0:12} retired, note ${NR:0:12} read on both"
echo "resident lost machine: green: the resident is the same person $P after a machine is lost, the home moved and the lost machine retired (host A lost, host B alone, a fresh host A joined from B and the resident moved to it by one command; one vault, no second person, place or room): $ACTS"
