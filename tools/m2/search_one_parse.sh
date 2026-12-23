#!/usr/bin/env bash
# search_one_parse.sh: THE ROOM-TURN SEARCH AND THE NOTE SEARCH PARSE ONE JAPANESE TASK THE SAME WAY (row
# hole-search-one-parse; M2-16 of the batch read of M2: a Japanese task recalled a note but not the kept turn holding the
# same words, since the room's turns were matched by the hook's word splitter and the notes by the vault's word index).
# On ONE machine: host A, the machine it runs on.
#   [M1_PROGRAM=<oneiron>] bash tools/m2/search_one_parse.sh [--keep]
# With no M1_PROGRAM, the program of this tree is built as tools/m2/recall_plan.sh builds it. Its OWN vault on A, started
# with the seats' side of the door (tools/m2/seat.sh), the packs notes and talk installed (tools/m1/lib.sh); never the
# trial vault or the lane's. The Owner makes a room and a seat as ja-ocr's lead is made (an agent let in, the role
# member, its machine named, its key made and enrolled, in the room) and says one turn in the room, in Japanese
# (talk.turn.post: the room's talk). The seat, with its key folder and the seats' side alone: it writes a note that holds
# the task's words (notes.create) and keeps one turn whose words hold them too, with the hook lines as
# tools/m2/attach.sh prints them. Then `hook start --query <the Japanese task>`, a clause written without spaces that
# neither the note nor the Owner's turn holds whole: its recall names the note AND the Owner's turn (one parse: both
# matched by the vault's word rule), and not the turn the hooks kept (a note holds the words: q41). One line:
# "search_one_parse: green (...)" or "search_one_parse: red (<the first answer that was not the expected one>)"; lines
# "passed: ..." come before it. --keep leaves A's folders. Exit 0 green, 1 red, 2 usage.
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
T=$(mktemp -d /tmp/m2-search-one-parse.XXXXXX)
trap m1_cleanup EXIT

M2_INVITE='{"kind":"Agent","label":"lead","lasts":86400000,"by_link":false,"asks_account":false}'
M2_ACCEPT='{"invitation":"@INVITATION@"}'
M2_ROLE='{"holder":{"kind":"Person","id":"@PERSON@"},"role":"member","reach":"Vault"}'
M2_NAME_AGENT='{"agent":"@PERSON@","machine":"@MACHINE@","moved_from":null}'
M2_ROOM_ADD='{"room":"@ROOM@","who":"@PERSON@","history":"Full","role":null}'
M2_NOTE='{"kind":"observation","title":"@TITLE@","text":"@TEXT@","tags":[],"about":[],"overrides":{"extraction":null,"level":null,"retention":null,"archive_after_days":null},"source":"Observed","written_from":[],"origin":null}'
M2_TALK='{"placing":{"room":"@ROOM@","thread":null,"head":null,"answers":null,"addressed":[],"once_for":null,"continues":null,"regenerates":null,"started_session":null},"parts":[{"text":"@TEXT@","quote":null}],"end":"Complete"}'
# the task: one clause to a word splitter; no note and no turn holds it whole
TASK="低信頼の行を拾い直す"
# the Owner's turn in the room (the booked check's words), the seat's note, and the turn the seat's hooks keep
TALK_TEXT="MMFlash の領収書を読んだ。低信頼の行が 12 件あった。"
NOTE_TITLE="領収書の読み"
NOTE_TEXT="低信頼の行を拾い直す作業: MMFlash の領収書を読んだ。"
KEPT_ASK="領収書の低信頼の行を数える"
KEPT_SAID="低信頼の行を 12 件数えた"
SEAT=""; KA=""; ROOM=""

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

# as_a <args...>: the program as the seat, in a session that holds only its key folder and the path of the seats' side
as_a() { ( cd "$T" && env -i PATH=/usr/bin:/bin ONEIRON_DOOR="$T/a.seat" timeout "${M1_CALL_SECS:-60}" "$M1_PROGRAM" --as "$KA" "$@" ); }
# hooks <start|end> <task> [result]: a hook line as tools/m2/attach.sh prints it, with the hooks' four variables
hooks() {
  local four=(ONEIRON_DOOR="$T/a.seat" ONEIRON_AS="$KA" ONEIRON_PLACE="$PLACE" ONEIRON_ROOM="$ROOM")
  local TASK=$2 RESULT=${3:-}
  if [ "$1" = start ]; then
    ( cd "$T" && env -i PATH=/usr/bin:/bin ONEIRON_REPLY_VIEW=whole "${four[@]}" timeout "${M1_CALL_SECS:-120}" "$M1_PROGRAM" hook start --query "$TASK" )
  else
    printf 'asked: %s\ndone and said: %s\n' "$TASK" "$RESULT" | ( cd "$T" && env -i PATH=/usr/bin:/bin "${four[@]}" timeout "${M1_CALL_SECS:-120}" "$M1_PROGRAM" hook end )
  fi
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
  ask "machine.name_agent of the seat on A" "$T/named" oa call machine.name_agent "$(fill "$M2_NAME_AGENT" PERSON "$SEAT" MACHINE "$A_MACHINE")" || return 1
  [ "$(jget "$T/named" answer)" = done ] || { WHY="machine.name_agent of the seat on A did not answer done: $(first "$T/named")"; return 1; }
  ask "scope.add_to_room of the seat on A" "$T/added" oa call scope.add_to_room --place "$PLACE" "$(fill "$M2_ROOM_ADD" ROOM "$ROOM" PERSON "$SEAT")" || return 1
  [ "$(jget "$T/added" answer)" = done ] || { WHY="scope.add_to_room of the seat on A did not answer done: $(first "$T/added")"; return 1; }
  KA=$T/seat
  ask "\`key new <folder> --person <seat>\` on A" "$T/key" oa key new "$KA" --person "$SEAT" || return 1
  local enrol; enrol=$(jget "$T/key" args_raw) || { WHY="\`key new --person\` on A printed no args_raw: $(first "$T/key")"; return 1; }
  local call; call="m2-search-one-parse-enrol-$(basename "$T")"
  oa call people.enrol_key --call "$call" --args-raw "$enrol" > "$T/a.enrol" 2> "$T/a.enrol.err" \
    || { WHY="people.enrol_key of the seat's key on A was refused: $(first "$T/a.enrol.err" "$T/a.enrol")"; return 1; }
  case "$(jget "$T/a.enrol" answer)" in
    done) ;;
    held) owners_confirm "$call" "$enrol" || return 1 ;;
    *) WHY="people.enrol_key of the seat's key on A answered neither done nor held: $(first "$T/a.enrol")"; return 1 ;;
  esac
  passed "the seat ${SEAT:0:12} on A: let in, the role member, its machine named, in the room, its key enrolled"
}

search_one_parse() {
  build || return 1
  need_a && need_pack notes && need_pack talk || return 1
  own_key_only a || return 1
  ask "scope.make_room on A" "$T/rm" oa call scope.make_room --place "$PLACE" "$M1_MAKE_ROOM" || return 1
  ROOM=$(room_made "$T/rm") || { WHY="scope.make_room on A did not answer done with a room: $(first "$T/rm")"; return 1; }
  make_seat || return 1
  # the room's talk: the Owner says one turn in the room
  ask "talk.turn.post of the Owner's turn on A" "$T/talk" oa call talk.turn.post --place "$PLACE" "$(fill "$M2_TALK" ROOM "$ROOM" TEXT "$TALK_TEXT")" || return 1
  local talk; talk=$(out "$T/talk" turn) || { WHY="talk.turn.post of the Owner's turn did not answer done: $(first "$T/talk")"; return 1; }
  passed "the Owner said the turn ${talk:0:12} in the room ${ROOM:0:12}: $TALK_TEXT"
  # the seat's note, through the keyed door
  ask "notes.create of the seat's note" "$T/note" as_a call notes.create --place "$PLACE" "$(fill "$M2_NOTE" TITLE "$NOTE_TITLE" TEXT "$NOTE_TEXT")" || return 1
  local note; note=$(out "$T/note" note) || { WHY="notes.create of the seat's note did not answer done: $(first "$T/note")"; return 1; }
  passed "the seat wrote the note ${note:0:12}: $NOTE_TEXT"
  # one turn the seat's hooks keep, its words holding the task's terms too
  hooks start "$KEPT_ASK" > "$T/start.kept" 2> "$T/start.kept.err"
  grep -q . "$T/start.kept.err" && { WHY="hook start of the seat's turn said: $(first "$T/start.kept.err")"; return 1; }
  hooks end "$KEPT_ASK" "$KEPT_SAID" > "$T/end.kept" 2> "$T/end.kept.err"
  local kept; kept=$(sed -n 's/^kept turn \([0-9a-f]*\) in room .*/\1/p' "$T/end.kept")
  [ -n "$kept" ] || { WHY="hook end of the seat's turn kept no turn: $(first "$T/end.kept.err" "$T/end.kept")"; return 1; }
  passed "the seat's hooks kept the turn ${kept:0:12} (asked: $KEPT_ASK / done and said: $KEPT_SAID)"
  # the Japanese task: the note and the Owner's turn, found by one parse; not the turn the hooks kept
  hooks start "$TASK" > "$T/task" 2> "$T/task.err"
  grep -q . "$T/task.err" && { WHY="hook start of the Japanese task said: $(first "$T/task.err")"; return 1; }
  local lines; lines=$(grep -E '^- ' "$T/task")
  [ -n "$lines" ] || { WHY="hook start of the Japanese task '$TASK' recalled nothing: $(first "$T/task")"; return 1; }
  printf '%s\n' "$lines" | grep -q "^- note $note:" || { WHY="the recall of the Japanese task '$TASK' does not name the note $note: $(first "$T/task")"; return 1; }
  printf '%s\n' "$lines" | grep -q "^- turn $talk in room $ROOM" \
    || { WHY="the recall of the Japanese task '$TASK' names the note $note but not the Owner's turn $talk that holds the same words: $(first "$T/task")"; return 1; }
  printf '%s\n' "$lines" | grep -q "$kept" && { WHY="the recall of the Japanese task names the turn $kept the seat's hooks kept, though a note holds the words: $(first "$T/task")"; return 1; }
  passed "hook start '$TASK' as the seat recalled the note ${note:0:12} and the Owner's turn ${talk:0:12}, and not the hooks' turn ${kept:0:12} ($(printf '%s\n' "$lines" | wc -l) lines)"
  NOTE_ID=$note; TALK_ID=$talk; LINES=$(printf '%s\n' "$lines" | wc -l)
}

WHY=""; NOTE_ID=""; TALK_ID=""; LINES=0
if search_one_parse; then
  echo "search_one_parse: green (as a seat through the keyed door with the hook lines as attach.sh prints them: the Japanese task '$TASK' recalled the note ${NOTE_ID:0:12} and the room's turn ${TALK_ID:0:12} that holds the same words, matched by one parse, and no turn the hooks kept; $LINES lines)"; exit 0
else echo "search_one_parse: red (${WHY:-no answer})"; exit 1; fi
