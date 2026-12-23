#!/usr/bin/env bash
# resident_second_machine.sh: A RESIDENT IS THE SAME PERSON ON THE SECOND MACHINE (row m3-resident-on-the-second-machine;
# the owner's line 4: M1 runs one vault on two of our own machines; tools/m3/resident_carries_over.sh proved the person
# across sessions, harnesses and an upgrade on one of them). Its OWN scratch vault on host A (the machine it runs on) and
# host B (by ssh at M1_HOST_B, from the environment, else ~/.config/oneiron/m1.env, as the M1 steps make theirs:
# tools/m1/lib.sh), both started with the seats' side of the door (tools/m2/seat.sh), removed at the end; no unit, no lane
# or trial folder, no key printed, no model call, no pin. Without M1_HOST_B it says UNRUN and exits 1: it never passes
# unmeasured. Six acts, one line each:
#   1 attach   the resident is attached by the attach tool (tools/m2/attach.sh attach) on A: a person of its own, a place
#              of its own and its room there, its key folder copied to B as the tool copies it;
#   2 on A     its first session keeps three turns by hook start and hook end on A, writes two held notes in them (a plan
#              and a decision, writer_only) and ends by hook end;
#   3 met      the two machines meet: B holds both notes and the three turns Complete, read as the resident on B;
#   4 on B     a NEW session on B with the same kit (the hook lines, its key folder on B, at B's seats' side) is the SAME
#              person: people.read answers as the resident, a second attach makes nothing, the Owner's roster of people
#              reads the same on A and on B before and after (no second person), the records of places and rooms beside
#              the vault are unchanged; its hook start's recall shows both notes and the three turns; it writes a held
#              note (a result) on B and its hook end keeps its turn in the SAME room;
#   5 on A     the resident's next session on A, once A holds B's note and turn, recalls the note written on B (its
#              newest result) and B's turn, beside the plan and the decision;
#   6 held     another seat, attached the same way, reads none of the resident's three held notes on A or on B: not in its
#              hook start's recall (asked with the notes' own words), not by notes.find or notes.list at its place or at
#              the resident's.
# With no M1_PROGRAM it builds this tree's program first (cargo).
#   [M1_PROGRAM=<oneiron>] [M1_HOST_B=<ssh name>] bash tools/m3/resident_second_machine.sh [--keep]
# One line an act, then the last line: "resident second machine: green: the resident is the same person <id> on both
# machines; ..." or "resident second machine: red, <first unexpected answer>" or "resident second machine: UNRUN, ...".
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
# No input of its own: each ssh to B would read the caller's standard input.
exec < /dev/null
m1_config
if [ -z "$M1_HOST_B" ]; then
  echo "resident second machine: UNRUN, no second machine: M1_HOST_B is not set (nor in $M1_CONF_FILE); the resident was not measured on two machines"
  exit 1
fi
M1_PROGRAM=${M1_PROGRAM:-}
case "$M1_PROGRAM" in ""|/*) ;; *) M1_PROGRAM=$PWD/$M1_PROGRAM ;; esac
T=$(mktemp -d /tmp/m3-resident-b.XXXXXX)
trap m1_cleanup EXIT
WHY=""
red() { echo "resident second machine: red, $1"; exit 1; }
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

# ---- 1 attach
attach "$NAME" > "$T/attach.out" 2>&1 || red "1 attach: the resident $NAME was not attached: $WHY"
P=$LEAD; PLACE_R=$COMPANY; ROOM_R=$ROOM; K1=$KA; K1B=$KB
[ -n "$P" ] && [ -n "$PLACE_R" ] && [ -n "$ROOM_R" ] && [ -d "$K1" ] || red "1 attach: the record lead-$NAME.made names no person, place or room"
on_b "test -d $K1B" || red "1 attach: the resident's key folder is not on B"
cp "$FA/lead-$NAME.made" "$T/made.1"; cp "$FA/places" "$T/places.1"; cp "$FA/rooms" "$T/rooms.1"
echo "1 attach: green (the resident $NAME is the person ${P:0:12}, its own place $(world "$PLACE_R") and its room ${ROOM_R:0:12} there; its key folder on A and on B, where its key speaks as ${P:0:12})"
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
note_json() {  # note_json <kind> <title> <text>: a held note (writer_only)
  python3 -I -c '
import json, sys
print(json.dumps({"kind": sys.argv[1], "title": sys.argv[2], "text": sys.argv[3], "tags": [], "about": [],
  "overrides": {"extraction": None, "level": "writer_only", "retention": None, "archive_after_days": None},
  "source": "Observed", "written_from": [], "origin": None}))' "$@"
}
note_of() { unwrap < "$1" | python3 -I -c 'import json, sys; print(json.load(sys.stdin)["note"])' 2> /dev/null; }
kept_turn() { sed -n 's/^kept turn \([0-9a-f]*\) in room .*/\1/p' "$1" | tail -n 1; }

# ---- 2 on A: three turns, two held notes, ended by hook end
S1=resident-on-a-$W
declare -a TURNS=() NOTES=()
TA=("${W}amber" "${W}birch" "${W}cedar"); TB_=("${W}dune" "${W}elm" "${W}fjord"); TC=("${W}gale" "${W}heath" "${W}isle"); TD=("${W}juniper" "${W}kelp" "${W}larch")
# each turn holds one word of each set; each later recall asks with its own set alone (words no note holds)
for i in 0 1 2; do
  res a "$S1" hook start --session "$S1" --query "the resident's first session, its turn $((i + 1))" > "$T/s1.start.$i" 2> "$T/s1.start.$i.err" \
    || red "2 on A: hook start of turn $((i + 1)) exited non-zero: $(first "$T/s1.start.$i.err" "$T/s1.start.$i")"
  case $i in
    0) kind=plan; title="the resident's plan $W"; text="Keep the house's ledger of lighthouses in order, one entry a night." ;;
    1) kind=decision; title="the resident's decision $W"; text="The ledger is kept by night watches; the morning reads it." ;;
    *) kind="" ;;
  esac
  if [ -n "$kind" ]; then
    res a "$S1" call notes.create --place "$PLACE_R" "$(note_json "$kind" "$title" "$text")" > "$T/s1.note.$i" 2> "$T/s1.note.$i.err" \
      && n=$(note_of "$T/s1.note.$i") && [ -n "$n" ] \
      || red "2 on A: notes.create of the $kind note as the resident: $(first "$T/s1.note.$i.err" "$T/s1.note.$i")"
    NOTES+=("$n")
  fi
  printf 'asked: the resident'"'"'s first session, its turn %s\ndone and said: turn %s of the resident: %s %s %s %s\n' "$((i + 1))" "$((i + 1))" "${TA[$i]}" "${TB_[$i]}" "${TC[$i]}" "${TD[$i]}" \
    | res a "$S1" hook end --session "$S1" > "$T/s1.end.$i" 2> "$T/s1.end.$i.err" \
    || red "2 on A: hook end of turn $((i + 1)) exited non-zero: $(first "$T/s1.end.$i.err" "$T/s1.end.$i")"
done
KA=$K1; KB=$K1B; LEAD=$P; COMPANY=$PLACE_R; ROOM=$ROOM_R
# turns_with <room file> <word...>: the one Complete turn of the resident holding each word, in order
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
room_of a "$T/room.2" || red "2 on A: $WHY"
turns_with "$T/room.2" "$P" "${TA[@]}" > "$T/turns.2" 2> "$T/turns.2.err" || red "2 on A: $(first "$T/turns.2.err")"
read -r -a TURNS < "$T/turns.2"
echo "2 on A: green (session $S1 kept the turns ${TURNS[0]:0:12}, ${TURNS[1]:0:12} and ${TURNS[2]:0:12} Complete in its room on A and wrote the held notes plan ${NOTES[0]:0:12} and decision ${NOTES[1]:0:12}; ended by hook end)"
ACTS="$ACTS; 2 on A session $S1: 3 turns, 2 held notes"

# ---- 3 met: B holds both notes and the three turns, read as the resident on B
t0=$(date +%s); met=no
while [ $(( $(date +%s) - t0 )) -lt "${M3_MEET_SECS:-120}" ]; do
  if notes_of b "$T/notes.3" 2> /dev/null && room_of b "$T/room.3" 2> /dev/null \
     && turns_with "$T/room.3" "$P" "${TA[@]}" > "$T/turns.3" 2> /dev/null && cmp -s "$T/turns.2" "$T/turns.3" \
     && python3 -I -c 'import json, sys; have = {n["note"] for n in json.load(open(sys.argv[1]))}; sys.exit(0 if set(sys.argv[2:]) <= have else 1)' "$T/notes.3" "${NOTES[@]}"; then
    met=yes; break
  fi
  sleep 2
done
[ "$met" = yes ] || red "3 met: B does not hold the resident's two notes and three turns ${M3_MEET_SECS:-120} s after the session on A ended: ${WHY:-$(first "$T/turns.3" "$T/notes.3")}"
echo "3 met: green (in $(( $(date +%s) - t0 )) s B held, read as the resident with its key on B, the notes ${NOTES[0]:0:12} and ${NOTES[1]:0:12} and the turns ${TURNS[0]:0:12}, ${TURNS[1]:0:12} and ${TURNS[2]:0:12} Complete)"
ACTS="$ACTS; 3 met: B held them"

# roster <a|b> <out>: the people of the vault as the Owner reads them on that machine, one id a line, sorted
roster() {
  if [ "$1" = a ]; then oa call people.read null; else ob --as "$TB/ann" call people.read null; fi > "$T/roster.$1.raw" 2> "$T/roster.$1.err" \
    && python3 -I -c '
import json, sys
o = json.load(open(sys.argv[1]))["output"]
for p in sorted(str(x[0] if isinstance(x, list) else x) for x in o["people"]): print(p)' "$T/roster.$1.raw" > "$2" 2> "$T/roster.$1.err" \
    || { WHY="the Owner's people.read on ${1^^}: $(first "$T/roster.$1.err" "$T/roster.$1.raw")"; return 1; }
}
# shows <recall file> <what> <turn...>: the recall is the resident's and shows both notes of A and those turns
shows() {
  local f=$1 what=$2 x; shift 2
  grep -q "^the vault recalls for $P " "$f" || { WHY="$what: the recall is not for the person $P: $(head -1 "$f")"; return 1; }
  for x in "${NOTES[@]}"; do grep -qF -- "- note $x" "$f" || { WHY="$what: the recall does not show the note $x: $(first "$f")"; return 1; }; done
  grep -F -- "- note ${NOTES[0]}" "$f" | grep -q "your newest plan" || { WHY="$what: the recall does not show ${NOTES[0]:0:12} as the newest plan"; return 1; }
  for x in "$@"; do grep -qF -- "- turn $x in room $ROOM_R" "$f" || { WHY="$what: the recall does not show the turn $x in room ${ROOM_R:0:12}: $(first "$f")"; return 1; }; done
}

# ---- 4 on B: a new session with the same kit on B is the same person
roster a "$T/people.a.before" && roster b "$T/people.b.before" || red "4 on B: $WHY"
cmp -s "$T/people.a.before" "$T/people.b.before" || red "4 on B: the Owner reads other people on A ($(wc -l < "$T/people.a.before")) than on B ($(wc -l < "$T/people.b.before")) before the session on B"
attach "$NAME" > "$T/attach.again" 2>&1 || red "4 on B: the second attach of $NAME: $WHY"
[ "$LEAD" = "$P" ] && cmp -s "$FA/lead-$NAME.made" "$T/made.1" && cmp -s "$FA/places" "$T/places.1" && cmp -s "$FA/rooms" "$T/rooms.1" \
  || red "4 on B: the second attach of $NAME made something new (person $LEAD; the record, places or rooms beside the vault changed)"
S2=resident-on-b-$W
res b "$S2" call people.read --place "$PLACE_R" null > "$T/s2.people" 2> "$T/s2.people.err" || red "4 on B: people.read in the session on B: $(first "$T/s2.people.err" "$T/s2.people")"
[ "$(actor "$T/s2.people")" = "$P" ] || red "4 on B: the session on B speaks as $(actor "$T/s2.people"), not $P"
res b "$S2" hook start --session "$S2" --query "${TB_[*]}" > "$T/s2.start" 2> "$T/s2.start.err" || red "4 on B: hook start on B exited non-zero: $(first "$T/s2.start.err" "$T/s2.start")"
shows "$T/s2.start" "4 on B" "${TURNS[@]}" || red "$WHY"
res b "$S2" call notes.create --place "$PLACE_R" "$(note_json result "the resident's result $W" "Written on the second machine: the ledger's north page is copied to the harbour office.")" > "$T/s2.note" 2> "$T/s2.note.err" \
  && NB=$(note_of "$T/s2.note") && [ -n "$NB" ] || red "4 on B: notes.create of the result note on B as the resident: $(first "$T/s2.note.err" "$T/s2.note")"
NOTES_B=("${NOTES[@]}" "$NB")
# its turn holds the words the next session on A asks with (the set TC, one of which each turn on A holds too)
printf 'asked: %s\ndone and said: the session on the second machine read its recall and wrote its result: %s\n' "${TB_[*]}" "${TC[*]}" | res b "$S2" hook end --session "$S2" > "$T/s2.end" 2> "$T/s2.end.err" \
  || red "4 on B: hook end on B exited non-zero: $(first "$T/s2.end.err" "$T/s2.end")"
BT=$(kept_turn "$T/s2.end"); [ -n "$BT" ] && grep -q "^kept turn $BT in room $ROOM_R" "$T/s2.end" || red "4 on B: hook end on B kept no turn in the resident's room ${ROOM_R:0:12}: $(first "$T/s2.end" "$T/s2.end.err")"
room_of b "$T/room.4" || red "4 on B: $WHY"
python3 -I -c '
import json, sys
t = [t for t in json.load(open(sys.argv[1])) if t["turn"] == sys.argv[2]]
sys.exit(0 if len(t) == 1 and t[0]["row"]["author"] == sys.argv[3] and t[0]["end"] == "Complete" else 1)' "$T/room.4" "$BT" "$P" \
  || red "4 on B: the turn $BT is not kept Complete by ${P:0:12} in its room on B"
roster a "$T/people.a.after" && roster b "$T/people.b.after" || red "4 on B: $WHY"
cmp -s "$T/people.a.before" "$T/people.a.after" && cmp -s "$T/people.b.before" "$T/people.b.after" \
  || red "4 on B: the people of the vault changed with the session on B (A: $(wc -l < "$T/people.a.before") then $(wc -l < "$T/people.a.after"); B: $(wc -l < "$T/people.b.before") then $(wc -l < "$T/people.b.after"))"
[ "$(grep -cx "$P" "$T/people.b.after")" = 1 ] || red "4 on B: the Owner on B does not read the resident ${P:0:12} once among the people"
cmp -s "$FA/lead-$NAME.made" "$T/made.1" && cmp -s "$FA/places" "$T/places.1" && cmp -s "$FA/rooms" "$T/rooms.1" || red "4 on B: the records beside the vault changed"
echo "4 on B: green (session $S2 on B with the kit's hook lines and the key folder on B: people.read answered as ${P:0:12}; a second attach made nothing; the Owner reads the same $(wc -l < "$T/people.b.after") people on A and on B before and after; its hook start's recall on B for ${P:0:12} showed the plan, the decision and the three turns; it wrote the held result ${NB:0:12} on B and hook end kept its turn ${BT:0:12} Complete in the same room ${ROOM_R:0:12})"
ACTS="$ACTS; 4 on B session $S2 as ${P:0:12}, recall 2 notes 3 turns, wrote ${NB:0:12}"

# ---- 5 on A: the next session on A recalls the note written on B
t0=$(date +%s); back=no
while [ $(( $(date +%s) - t0 )) -lt "${M3_MEET_SECS:-120}" ]; do
  if notes_of a "$T/notes.5" 2> /dev/null && grep -qF "$NB" "$T/notes.5" && room_of a "$T/room.5" 2> /dev/null \
     && python3 -I -c '
import json, sys
t = [t for t in json.load(open(sys.argv[1])) if t["turn"] == sys.argv[2]]
sys.exit(0 if len(t) == 1 and t[0]["end"] == "Complete" else 1)' "$T/room.5" "$BT"; then back=yes; break; fi
  sleep 2
done
[ "$back" = yes ] || red "5 on A: A does not hold the note ${NB:0:12} and the turn ${BT:0:12} written on B ${M3_MEET_SECS:-120} s after: ${WHY:-$(first "$T/notes.5")}"
waited=$(( $(date +%s) - t0 ))
S3=resident-back-on-a-$W
res a "$S3" hook start --session "$S3" --query "${TC[*]}" > "$T/s3.start" 2> "$T/s3.start.err" || red "5 on A: hook start exited non-zero: $(first "$T/s3.start.err" "$T/s3.start")"
# the recall has 2 x count lines (count 3): the plan, the decision and the result stand, and of the turns the newest
# that hold the words: B's turn among them
shows "$T/s3.start" "5 on A" "$BT" || red "$WHY"
grep -F -- "- note $NB" "$T/s3.start" | grep -q "your newest result" || red "5 on A: the recall on A does not show the note ${NB:0:12} written on B as the resident's newest result: $(first "$T/s3.start")"
printf 'asked: %s\ndone and said: the session back on the first machine read its recall\n' "${TC[*]}" | res a "$S3" hook end --session "$S3" > "$T/s3.end" 2> "$T/s3.end.err" \
  || red "5 on A: hook end exited non-zero: $(first "$T/s3.end.err" "$T/s3.end")"
echo "5 on A: green (A held B's note and turn in $waited s; session $S3's hook start on A recalled for ${P:0:12} the result ${NB:0:12} written on B as its newest result, B's turn ${BT:0:12} beside the plan and the decision of A; ended by hook end)"
ACTS="$ACTS; 5 on A session $S3 recalled the note written on B"

# ---- 6 held: another seat reads none of the resident's held notes, on A and on B
attach "$OTHER" > "$T/attach.other" 2>&1 || red "6 held: the seat $OTHER was not attached: $WHY"
O=$LEAD; PLACE_O=$COMPANY; ROOM_O=$ROOM; KO=$KA; KOB=$KB
[ "$O" != "$P" ] && [ "$PLACE_O" != "$PLACE_R" ] && [ "$ROOM_O" != "$ROOM_R" ] || red "6 held: $OTHER has no person, place and room of its own"
words="lighthouses ledger night watches morning harbour office north page $W plan decision result ${TA[*]}"
leaks=""; reads=""
for side in a b; do
  k=$KO; [ $side = a ] || k=$KOB
  who $side "$k" "$PLACE_O" "$ROOM_O" "other-$side-$W" hook start --session "other-$side-$W" --query "$words" > "$T/o.start.$side" 2> "$T/o.start.$side.err" \
    || red "6 held: the other seat's hook start on ${side^^} exited non-zero: $(first "$T/o.start.$side.err" "$T/o.start.$side")"
  # a recall that finds nothing for it says nothing; one that says something is the other seat's own
  ! grep -q "^the vault recalls for " "$T/o.start.$side" || grep -q "^the vault recalls for $O " "$T/o.start.$side" || red "6 held: the other seat's recall on ${side^^} is not for $O: $(head -1 "$T/o.start.$side")"
  for x in "${NOTES_B[@]}"; do grep -qF -- "$x" "$T/o.start.$side" && leaks="$leaks ${side^^}-recall:${x:0:12}"; done
  grep -qF -- "the resident's" "$T/o.start.$side" && leaks="$leaks ${side^^}-recall:a title"
  for at in own resident; do
    pl=$PLACE_O; [ $at = own ] || pl=$PLACE_R
    who $side "$k" "$PLACE_O" "$ROOM_O" "other-$side-$W" call notes.find --place "$pl" "$(fill "$M1_FIND" WORDS "lighthouses ledger night watches harbour office $W")" > "$T/o.find.$side.$at" 2> "$T/o.find.$side.$at.err"; rf=$?
    who $side "$k" "$PLACE_O" "$ROOM_O" "other-$side-$W" call notes.list --place "$pl" "$M2_NOTES" > "$T/o.list.$side.$at" 2> "$T/o.list.$side.$at.err"; rl=$?
    for x in "${NOTES_B[@]}"; do cat "$T/o.find.$side.$at"* "$T/o.list.$side.$at"* | grep -qF -- "$x" && leaks="$leaks ${side^^}-$at:${x:0:12}"; done
    [ $at = own ] && { [ $rf = 0 ] && [ $rl = 0 ] || red "6 held: notes.find or notes.list at its own place on ${side^^} was refused: $(first "$T/o.find.$side.own.err" "$T/o.list.$side.own.err")"; }
    reads="$reads ${side^^} at the $at place notes.find $([ $rf = 0 ] && echo answered || echo refused), notes.list $([ $rl = 0 ] && echo answered || echo refused);"
  done
done
[ -z "$leaks" ] || red "6 held: the seat $OTHER read the resident's held notes:$leaks"
echo "6 held: green (the seat $OTHER ${O:0:12}, its own place and room: its hook start on A and on B, asked with the notes' own words, recalled none of the three;$reads none of the resident's notes)"
ACTS="$ACTS; 6 the other seat ${O:0:12} reads none of the 3 held notes on A or B"
echo "resident second machine: green: the resident is the same person $P on both machines (host A and host B by ssh, one vault): $ACTS"
