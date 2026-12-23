#!/usr/bin/env bash
# recall_newest.sh: THE START HOOK'S RECALL BRINGS THE SEAT'S NEWEST DECISION AND RESULT WHATEVER THE START'S WORDS (row
# hole-recall-newest; ja-ocr's line of 10:04: the order's filename, which stands in every start, pulled in a decision
# 5 hours old, and the last turn's decision and its newest result were missed). On two machines: host A, the machine it
# runs on; host B by ssh at M1_HOST_B (unset: a second host on this machine, and the check stays red), as in tools/m1.
#   [M1_PROGRAM=<oneiron>] [M1_HOST_B=<ssh name>] bash tools/m2/recall_newest.sh [--keep]
# With no M1_PROGRAM, the program of this tree is built as tools/m2/recall_plan.sh builds it. Its OWN vault on A and B
# (tools/m1/lib.sh; never the trial vault or the lane's), both started with the seats' side of the door (tools/m2/seat.sh),
# the packs notes and talk. The Owner makes a room, registers the kinds plan, decision and result, and makes a seat as
# ja-ocr's lead is made (an agent let in, the role member, both machines named for it, its key enrolled, in the room).
# Then the seat, with its key folder and the seats' side alone: it writes a plan; a decision whose title holds the start's
# words; then 32 other notes and 8 turns (kept with the hook lines as tools/m2/attach.sh prints them), each holding the
# start's words; then a newer decision and a newer result that share no word with the start. `hook start` with the
# start's words, on A (its turn then kept with hook end) and then on B (until B holds the rows, at most 90 s), must print:
# the plan first, that newest decision second, that newest result third, and no note twice; what B's hook says beside its
# recall (talk's opening of the turn in the room) is printed in the line. The hook's wall time on each host is printed (B's is
# measured on B). One line: "recall_newest: green (...)" or "recall_newest: red (<the first answer not expected>)";
# lines "passed: ..." come before it. --keep leaves both hosts' folders. Exit 0 green, 1 red, 2 usage.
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
# No input of its own: each ssh to B would read the caller's standard input.
exec < /dev/null
m1_config
M1_PROGRAM=${M1_PROGRAM:-}
case "$M1_PROGRAM" in ""|/*) ;; *) M1_PROGRAM=$PWD/$M1_PROGRAM ;; esac
T=$(mktemp -d /tmp/m2-recall-newest.XXXXXX)
trap m1_cleanup EXIT

M2_INVITE='{"kind":"Agent","label":"lead","lasts":86400000,"by_link":false,"asks_account":false}'
M2_ACCEPT='{"invitation":"@INVITATION@"}'
M2_ROLE='{"holder":{"kind":"Person","id":"@PERSON@"},"role":"member","reach":"Vault"}'
M2_NAME_AGENT='{"agent":"@PERSON@","machine":"@MACHINE@","moved_from":null}'
M2_ROOM_ADD='{"room":"@ROOM@","who":"@PERSON@","history":"Full","role":null}'
M2_KIND='{"kind":"@KIND@","name":"@NAME@","extraction":"allowed","level":"vault","retention":"durable","archive_after_days":null}'
M2_NOTE='{"kind":"@KIND@","title":"@TITLE@","text":"@TEXT@","tags":[],"about":[],"overrides":{"extraction":null,"level":null,"retention":null,"archive_after_days":null},"source":"Observed","written_from":[],"origin":null}'
# the start's words: the order's name stands in every start, as it did in ja-ocr's
QUERY="ORDER-MOVE-INTO-ONEIRON: read the order and go on with the vertical scans"
OLD_TITLE="Decision on the order move into oneiron for the vertical scans"
# the newest decision and result: no word of the start
DEC_TITLE="Decision 1003: kanji head first"; DEC_TEXT="kanji head trains before furigana head; batch size halved"
RES_TITLE="Result JO-122: kanji head accuracy"; RES_TEXT="kanji head accuracy rose to 0.93 at epoch four"
OTHERS=32; TURNS=8
SEAT=""; KA=""; KB=""; ROOM=""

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

# as_a <args...>: the program as the seat on A, in a session that holds only its key folder and the path of the seats' side
as_a() { ( cd "$T" && env -i PATH=/usr/bin:/bin ONEIRON_DOOR="$T/a.seat" timeout "${M1_CALL_SECS:-60}" "$M1_PROGRAM" --as "$KA" "$@" ); }
# hooks <start|end> <task> [result]: a hook line on A as tools/m2/attach.sh prints it, with the hooks' four variables
hooks() {
  local four=(ONEIRON_DOOR="$T/a.seat" ONEIRON_AS="$KA" ONEIRON_PLACE="$PLACE" ONEIRON_ROOM="$ROOM")
  if [ "$1" = start ]; then
    ( cd "$T" && env -i PATH=/usr/bin:/bin ONEIRON_REPLY_VIEW=whole "${four[@]}" timeout "${M1_CALL_SECS:-120}" "$M1_PROGRAM" hook start --query "$2" )
  else
    printf 'asked: %s\ndone and said: %s\n' "$2" "${3:-}" | ( cd "$T" && env -i PATH=/usr/bin:/bin "${four[@]}" timeout "${M1_CALL_SECS:-120}" "$M1_PROGRAM" hook end )
  fi
}
# start_b_hook <out>: `hook start` with the start's words on B as the seat, the same four variables; its wall time, measured on
# B, in MS
MS=0
start_b_hook() {
  local q; q=$(printf '%q' "$QUERY")
  on_b "cd $TB && t0=\$(date +%s%N); env -i PATH=/usr/bin:/bin ONEIRON_REPLY_VIEW=whole ONEIRON_DOOR=$TB/b.seat ONEIRON_AS=$KB ONEIRON_PLACE=$(printf '%q' "$PLACE") ONEIRON_ROOM=$ROOM timeout ${M1_CALL_SECS:-120} $TB/o hook start --query $q > $TB/start.out 2> $TB/start.err; echo \$(( (\$(date +%s%N) - t0) / 1000000 )) > $TB/start.ms"
  on_b "cat $TB/start.out" > "$1"; on_b "cat $TB/start.err" > "$1.err"; MS=$(on_b "cat $TB/start.ms")
}
# out <file> <field>: a field of a done call's output (a string bare, anything else as JSON); nothing when not done
out() { python3 -I -c '
import json, sys
d = json.load(open(sys.argv[1]))
if d.get("answer") != "done": sys.exit(1)
v = (d.get("output") or {}).get(sys.argv[2])
print(v if isinstance(v, str) else json.dumps(v))' "$@" 2>/dev/null; }

make_seat() {
  ask "people.invite of an agent on A" "$T/inv" oa call people.invite "$M2_INVITE" || return 1
  local inv; inv=$(unwrap < "$T/inv" > "$T/inv.json" && jget "$T/inv.json" invitation) || { WHY="people.invite on A answered no invitation: $(first "$T/inv")"; return 1; }
  SEAT=$(jget "$T/inv.json" person) || { WHY="people.invite on A answered no person: $(first "$T/inv")"; return 1; }
  ask "people.accept of the agent's invitation on A" "$T/acc" oa call people.accept "$(fill "$M2_ACCEPT" INVITATION "$inv")" || return 1
  [ "$(jget "$T/acc" answer)" = done ] || { WHY="people.accept on A did not answer done: $(first "$T/acc")"; return 1; }
  ask "grant.give_role of member to the seat on A" "$T/role" oa call grant.give_role "$(fill "$M2_ROLE" PERSON "$SEAT")" || return 1
  [ "$(jget "$T/role" answer)" = done ] || { WHY="grant.give_role of member to the seat on A did not answer done: $(first "$T/role")"; return 1; }
  local m; for m in "$A_MACHINE" "$B_MACHINE"; do
    ask "machine.name_agent of the seat for machine ${m:0:12} on A" "$T/named.$m" oa call machine.name_agent "$(fill "$M2_NAME_AGENT" PERSON "$SEAT" MACHINE "$m")" || return 1
    [ "$(jget "$T/named.$m" answer)" = done ] || { WHY="machine.name_agent of the seat for machine ${m:0:12} on A did not answer done: $(first "$T/named.$m")"; return 1; }
  done
  ask "scope.add_to_room of the seat on A" "$T/added" oa call scope.add_to_room --place "$PLACE" "$(fill "$M2_ROOM_ADD" ROOM "$ROOM" PERSON "$SEAT")" || return 1
  [ "$(jget "$T/added" answer)" = done ] || { WHY="scope.add_to_room of the seat on A did not answer done: $(first "$T/added")"; return 1; }
  KA=$T/seat
  ask "\`key new <folder> --person <seat>\` on A" "$T/key" oa key new "$KA" --person "$SEAT" || return 1
  local enrol; enrol=$(jget "$T/key" args_raw) || { WHY="\`key new --person\` on A printed no args_raw: $(first "$T/key")"; return 1; }
  local call; call="m2-recall-newest-enrol-$(basename "$T")"
  oa call people.enrol_key --call "$call" --args-raw "$enrol" > "$T/a.enrol" 2> "$T/a.enrol.err" \
    || { WHY="people.enrol_key of the seat's key on A was refused: $(first "$T/a.enrol.err" "$T/a.enrol")"; return 1; }
  case "$(jget "$T/a.enrol" answer)" in
    done) ;;
    held) owners_confirm "$call" "$enrol" || return 1 ;;
    *) WHY="people.enrol_key of the seat's key on A answered neither done nor held: $(first "$T/a.enrol")"; return 1 ;;
  esac
  KB=$TB/seat
  if [ -n "$M1_HOST_B" ]; then
    scp -q -r -o BatchMode=yes "$KA" "$M1_HOST_B:$KB" 2> "$T/kb.err" || { WHY="the seat's key folder does not copy to B: $(first "$T/kb.err")"; return 1; }
  else cp -a "$KA" "$KB"; fi
  passed "the seat ${SEAT:0:12}: let in, the role member, both machines named, in the room, its key enrolled and its key folder on B"
}

# writes <kind> <title> <text> <file>: notes.create as the seat through the keyed door on A; NOTE its id
NOTE=""
writes() {
  ask "notes.create of a $1 note as the seat" "$4" as_a call notes.create --place "$PLACE" "$(fill "$M2_NOTE" KIND "$1" TITLE "$2" TEXT "$3")" || return 1
  NOTE=$(out "$4" note) || { WHY="notes.create of a $1 note as the seat did not answer done: $(first "$4")"; return 1; }
}

PLAN=""; DEC=""; RES=""
# judge <file> <host>: the start's recall holds the plan first, the newest decision second, the newest result third, and
# no note twice
judge() {
  local lines; lines=$(grep -E '^- ' "$1")
  [ -n "$lines" ] || { WHY="hook start on $2 recalled nothing: $(first "$1" "$1.err")"; return 1; }
  case "$(printf '%s\n' "$lines" | sed -n 1p)" in "- note $PLAN:"*"a note of kind plan"*) ;; *) WHY="the first recall line on $2 is not the plan $PLAN: $(printf '%s\n' "$lines" | sed -n 1p | head -c 300)"; return 1 ;; esac
  case "$(printf '%s\n' "$lines" | sed -n 2p)" in "- note $DEC:"*"a note of kind decision"*) ;; *) WHY="the second recall line on $2 is not the newest decision $DEC: $(printf '%s\n' "$lines" | sed -n 2p | head -c 300) (all: $(first "$1"))"; return 1 ;; esac
  case "$(printf '%s\n' "$lines" | sed -n 3p)" in "- note $RES:"*"a note of kind result"*) ;; *) WHY="the third recall line on $2 is not the newest result $RES: $(printf '%s\n' "$lines" | sed -n 3p | head -c 300) (all: $(first "$1"))"; return 1 ;; esac
  local twice; twice=$(printf '%s\n' "$lines" | sed -n 's/^- note \([0-9a-f]*\):.*/\1/p' | sort | uniq -d | head -1)
  [ -z "$twice" ] || { WHY="the note $twice stands twice in the recall on $2"; return 1; }
  N_LINES=$(printf '%s\n' "$lines" | wc -l)
}

recall_newest() {
  build || return 1
  need_a && need_pack notes && need_pack talk && need_b || return 1
  own_key_only a && own_key_only b || return 1
  ask "scope.make_room on A" "$T/rm" oa call scope.make_room --place "$PLACE" "$M1_MAKE_ROOM" || return 1
  ROOM=$(room_made "$T/rm") || { WHY="scope.make_room on A did not answer done with a room: $(first "$T/rm")"; return 1; }
  local k
  for k in plan decision result; do
    ask "notes.kind.register of the kind $k on A" "$T/kind.$k" oa call notes.kind.register --place "$PLACE" "$(fill "$M2_KIND" KIND "$k" NAME "${k^}")" || return 1
    [ "$(jget "$T/kind.$k" answer)" = done ] || { WHY="notes.kind.register of the kind $k did not answer done: $(first "$T/kind.$k")"; return 1; }
  done
  make_seat || return 1
  writes plan "The plan" "the plan of the lead: train the small model on the sorted pages, then publish the card" "$T/plan" || return 1; PLAN=$NOTE
  writes decision "$OLD_TITLE" "the order is read first and the vertical scans go on" "$T/old" || return 1; local old=$NOTE
  local i
  for i in $(seq 1 "$OTHERS"); do
    writes observation "Scan page $i of the order move into oneiron" "read the order, go on with the vertical scans, page $i" "$T/other.$i" || return 1
  done
  for i in $(seq 1 "$TURNS"); do
    hooks start "turn $i: $QUERY" > "$T/turn.$i" 2> "$T/turn.$i.err"
    grep -q . "$T/turn.$i.err" && { WHY="hook start of turn $i said: $(first "$T/turn.$i.err")"; return 1; }
    hooks end "turn $i: $QUERY" "read the order and went on with the vertical scans, part $i" > "$T/end.$i" 2> "$T/end.$i.err"
    grep -q '^kept turn ' "$T/end.$i" || { WHY="hook end of turn $i kept no turn: $(first "$T/end.$i.err" "$T/end.$i")"; return 1; }
  done
  passed "the seat wrote the plan ${PLAN:0:12}, the decision ${old:0:12} whose title holds the start's words, then $OTHERS other notes and $TURNS turns that hold them"
  writes decision "$DEC_TITLE" "$DEC_TEXT" "$T/dec" || return 1; DEC=$NOTE
  writes result "$RES_TITLE" "$RES_TEXT" "$T/res" || return 1; RES=$NOTE
  passed "the seat wrote the newer decision ${DEC:0:12} and the newer result ${RES:0:12}, no word of the start in either"
  local t0 t1
  t0=$(date +%s%N); hooks start "$QUERY" > "$T/a.start" 2> "$T/a.start.err"; t1=$(date +%s%N)
  A_MS=$(( (t1 - t0) / 1000000 ))
  grep -q . "$T/a.start.err" && { WHY="hook start on A said: $(first "$T/a.start.err")"; return 1; }
  judge "$T/a.start" A || return 1
  A_LINES=$N_LINES
  passed "hook start on A: the plan, the newest decision and the newest result are its first three lines ($A_LINES lines, $A_MS ms)"
  # A's turn is kept, as a turn ends, before the seat starts on B
  hooks end "$QUERY" "read the order on A" > "$T/a.end" 2> "$T/a.end.err"
  grep -q '^kept turn ' "$T/a.end" || { WHY="hook end of A's turn kept no turn: $(first "$T/a.end.err" "$T/a.end")"; return 1; }
  local s0; s0=$(date +%s)
  while :; do
    start_b_hook "$T/b.start"
    if judge "$T/b.start" B; then break; fi
    [ $(( $(date +%s) - s0 )) -lt 90 ] || { grep -q . "$T/b.start.err" && WHY="$WHY; hook start on B said: $(first "$T/b.start.err")"; return 1; }
    sleep 2
  done
  B_MS=$MS; B_LINES=$N_LINES
  # what B's hook said beside its recall (the opening of the turn in the room is talk's, not the recall's): printed, not hidden
  grep -q . "$T/b.start.err" && B_SAID="; B's hook also said: $(first "$T/b.start.err")"
  passed "hook start on B: the plan, the newest decision and the newest result are its first three lines ($B_LINES lines, $B_MS ms measured on B)"
  if [ -z "$M1_HOST_B" ]; then
    WHY="the recall held on two hosts ON THIS MACHINE; no second machine: M1_HOST_B is not set (nor in $M1_CONF_FILE)"; return 1
  fi
}

WHY=""; B_SAID=""; A_MS=0; B_MS=0; A_LINES=0; B_LINES=0; N_LINES=0
if recall_newest; then
  echo "recall_newest: green (as a seat through the keyed door with the hook lines as attach.sh prints them, after $OTHERS other notes and $TURNS turns that hold the start's words: the plan ${PLAN:0:12}, the newest decision ${DEC:0:12} and the newest result ${RES:0:12} are the first three recall lines on A ($A_LINES lines, hook start $A_MS ms) and on B $M1_HOST_B ($B_LINES lines, hook start $B_MS ms)$B_SAID)"; exit 0
else echo "recall_newest: red (${WHY:-no answer})"; exit 1; fi
