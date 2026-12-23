#!/usr/bin/env bash
# look_cycle_inside.sh: A WHOLE LOOK OF THE LANE RUNS THROUGH THE DOOR (row m3-look-cycle-inside). Its OWN scratch vault
# on A (this machine) and B (a second host on this machine; no ssh), three seats attached as the lane attaches a builder
# (tools/m2/lane.sh: each a place of its own and its room there, and a member at the table's place): the steering seat
# `look` and the builders b1 and b2. No unit, no lane or trial folder, no key printed. The vault's Owner imports a small
# table (lane.sh import) and writes the lane's direction note at the table's place (a note tagged `direction`); the
# builders' own calls then leave it with rows open, claimed, handed in and landed, one open question and one row at 3
# attempts:
#   m3-open (open), m3-claimed (b1's; b1 asks a question about it), m3-held (b2's, no hand-in, no question),
#   m3-handed (b2's, handed in on its branch), m3-landed (landed), m3-tries (b2 took it and gave it back three times).
# The look's kit is its own key folder and the seats' side of the door: the table's views by `lane.sh views` with its two
# inputs (ONEIRON_AS, ONEIRON_DOOR), every other act one call of its own at the table's place. ONE cycle, by the door only:
#   views     next, claims, stuck (0 ms) and changed (since the import) by lane.sh views, and the open questions
#             (tasks.questions, open only) each in full with its row: each is exactly what the table holds;
#   answer    look answers b1's question (tasks.steer Answer): it reads settled, the answer look's;
#   add       look adds a row (tasks.steer Add) with its piece, its steps, its done command and what it expects;
#   order     look puts it first (Order First): b1's next rows read it first;
#   done      look sets its done (Change done_means): tasks.get reads the new done command and its expect;
#   close     look closes m3-open with a why (Close): it reads done, the why its result under look's name;
#   reopen    look reopens m3-landed with what is left (Reopen): its landing set aside, it reads done no more;
#   direction look rewrites the direction note in place (memory.edit_document, the whole text replaced): still ONE note
#             tagged direction at the table's place, at most ten lines, its newest version look's; b1's and b2's next hook
#             start (--table) each show it in full, line by line;
#   record    look writes its record (notes.create at the table's place, tag look-record) naming every act; read back;
#   refused   b2, without the steering grant, is refused grant.missing_power naming tasks.dispatch on an add, an answer
#             and an order, and nothing it asked moved.
# Each act's receipt is look's, with its time. With no M1_PROGRAM it builds this tree's program first (cargo).
#   [M1_PROGRAM=<oneiron>] bash tools/m3/look_cycle_inside.sh [--keep]
# One line a case, then the last line: "look cycle inside: green: (...)" or "look cycle inside: red, <first unexpected
# answer>"; exit 0, 1, 2 (an argument other than --keep: this usage).
# M3 piece: 5
set -uo pipefail
here=$(cd "$(dirname "$0")" && pwd); m2=$(cd "$here/../m2" && pwd)
eval "$(sed -e '/^team_claim_dep() {/,$d' -e "s|^HERE=.*|HERE=$m2|" "$m2/team_claim_dep.sh")"
red() { echo "look cycle inside: red, $1"; exit 1; }
build || red "$WHY"
need_a && need_pack tasks && need_pack program && need_pack notes && need_pack talk && need_b || red "$WHY"
PA=$M1_PROGRAM; DOOR_A=$T/a.keys/door; PB=$TB/o; DOOR_B=$TB/b.keys/door; FA=$T; SEAT_A=$T/a.seat; SEAT_B=$TB/b.seat
for s in look b1 b2; do lane_builder "$s" || red "$s was not attached: $WHY"; done
rec() { sed -n "s/^$2=//p" "$FA/lead-$1.made" | head -1; }
PL=$(person_of look); P1=$(person_of b1); P2=$(person_of b2)
[ -n "$PL" ] && [ -n "$P1" ] && [ -n "$P2" ] && [ "$PL" != "$P1" ] && [ "$PL" != "$P2" ] && [ "$P1" != "$P2" ] \
  || red "the three seats have no persons of their own: ${PL:-none}, ${P1:-none}, ${P2:-none}"
echo "seated: look ${PL:0:12}, b1 ${P1:0:12} and b2 ${P2:0:12}, each at a place of its own; the table at ${TABLE:0:12}"

# the table
python3 -I - "$T/table.sqlite" <<'PY' || red "the table was not made"
import sqlite3, sys
c = sqlite3.connect(sys.argv[1])
c.execute("create table rows (id text primary key, kind text, position real, steps text, piece text, done_cmd text, done_expect text, "
          "take_first text, depends_on text, state text, claimed_by text, landed_commit text, question text, about text, "
          "default_meanwhile text, answer text)")
for pos, (rid, state, by, commit) in enumerate((("m3-open", "open", "", ""), ("m3-claimed", "claimed", "b1", ""), ("m3-held", "claimed", "b2", ""),
        ("m3-handed", "claimed", "b2", ""), ("m3-landed", "landed", "", "0123456789abcdef0123456789abcdef01234567"), ("m3-tries", "open", "", "")), 1):
    c.execute("insert into rows values (?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)", (rid, "build", float(pos), "7", "the piece of " + rid, "true", "", "", "", state, by, commit, "", "", "", ""))
c.commit()
PY
bash "$m2/lane.sh" rows "$T/table.sqlite" > "$T/rows.json" 2> "$T/rows.err" || red "lane.sh rows did not read the table: $(first "$T/rows.err")"
lane_import b1 "$T/rows.json" || red "the import: $WHY"
for r in open claimed held handed landed tries; do eval "T_$r=\$(task_of m3-$r)"; [ -n "$(eval echo "\$T_$r")" ] || red "the import recorded no task for m3-$r"; done
sleep 0.05; T0=$(date +%s%3N); sleep 0.05

# b <seat> <out> <verb> <args>: the seat's own call at the table's place
b() { local who=$1 out=$2; shift 2; as_builder "$who" call "$1" --place "$TABLE" "$2" > "$T/$out" 2> "$T/$out.err"; }
isdone() { [ "$(jget "$T/$1" answer)" = done ]; }
# out <file> <python expression over o (the output) and r (the receipt)>
out() { python3 -I -c 'import json, sys; d = json.load(open(sys.argv[1])); o, r = d.get("output"), d.get("receipt"); v = eval(sys.argv[2]); print("" if v is None else (v if isinstance(v, str) else json.dumps(v)))' "$T/$1" "$2" 2>/dev/null; }
get() { b look "get.$1" tasks.get "{\"task\":\"$2\"}" && isdone "get.$1" || red "look's read of the row $1: $(first "$T/get.$1.err" "$T/get.$1")"; }
note() { python3 -I -c 'import json, sys; print(json.dumps({"kind": "observation", "title": sys.argv[1], "text": sys.argv[2], "tags": [sys.argv[3]], "about": [], "overrides": {"extraction": None, "level": None, "retention": None, "archive_after_days": None}, "source": sys.argv[4], "written_from": [], "origin": None}))' "$@"; }

# the direction note, as the lane writes it: the Owner's, at the table's place
DIR0="1. The table is the record; take the next row.
2. Hand in what is done by 03:53."
oa call notes.create --place "$TABLE" "$(note direction "$DIR0" direction UserStated)" > "$T/dir0" 2> "$T/dir0.err"
isdone dir0 || red "the Owner's direction note at the table's place: $(first "$T/dir0.err" "$T/dir0")"
DN=$(out dir0 'o["note"]'); [ -n "$DN" ] || red "the direction note answered no note: $(first "$T/dir0")"

# the builders' own moves: a hand-in, a row taken and given back three times, a question on a held row
b b2 hand program.hand_in "{\"work\":\"$T_handed\",\"repo\":\"$T/repo\",\"branch\":\"row/m3-handed\",\"head\":\"0123456789abcdef0123456789abcdef01234567\"}"
[ "$(jget "$T/hand" reads)" = handed-in ] || red "b2's hand-in of m3-handed: $(first "$T/hand.err" "$T/hand")"
for n in 1 2 3; do
  b b2 take.$n tasks.take "{\"task\":\"$T_tries\"}" && isdone take.$n || red "b2's take $n of m3-tries: $(first "$T/take.$n.err" "$T/take.$n")"
  b b2 back.$n tasks.give_back "{\"task\":\"$T_tries\",\"text\":\"given back $n: the check is red\"}" && isdone back.$n || red "b2's give-back $n of m3-tries: $(first "$T/back.$n.err" "$T/back.$n")"
done
b b1 row1 tasks.get "{\"task\":\"$T_claimed\"}" && isdone row1 || red "b1's read of m3-claimed: $(first "$T/row1.err" "$T/row1")"
OWNER=$(out row1 'o["owner"]')
QUESTION="m3-claimed: the check needs a second host; may it run with one?
Meanwhile I build against the second host on this machine."
ASK=$(python3 -I -c 'import json, sys; print(json.dumps({"task": sys.argv[1], "spec": {"what": sys.argv[2], "options": [{"id": "answered", "then": "go on as the answer says"}], "rec": None, "who": [sys.argv[3]], "need": 0, "decide": "First", "until": None, "default": "Proceed", "consult": False}}))' "$T_claimed" "$QUESTION" "$OWNER")
b b1 ask tasks.ask "$ASK" && isdone ask || red "b1's question on m3-claimed (tasks.ask): $(first "$T/ask.err" "$T/ask")"
Q=$(out ask 'o["asked"]["ask"] if "asked" in o else o["ask"]'); [ -n "$Q" ] || red "b1's question answered no ask: $(first "$T/ask")"
echo "table: green (six rows imported: m3-open open, m3-claimed b1's with its question ${Q:0:12} open, m3-held b2's, m3-handed handed in by b2, m3-landed landed, m3-tries given back three times by b2; the Owner's direction note ${DN:0:12} at the table's place)"

# the steering grant: look's alone
GIVE='{"holder":{"kind":"Person","id":"@PERSON@"},"role":"member","powers":["tasks.dispatch"],"reach":{"At":@PLACE@},"kind":"Ordinary","line_maxima":{},"widens":null}'
oa call grant.give "$(fill "$GIVE" PERSON "$PL" PLACE "$TABLE")" > "$T/grant" 2> "$T/grant.err"
isdone grant || red "the Owner's grant.give of tasks.dispatch to look at the table's place: $(first "$T/grant.err" "$T/grant")"

# THE CYCLE. The views, by the look's kit: lane.sh views with its two inputs
kit() { local out=$1; shift; ( cd "$T" && env -i PATH=/usr/bin:/bin HOME="$HOME" ONEIRON_AS="$FA/lead-look" ONEIRON_DOOR="$SEAT_A" P="$PA" TABLE="$TABLE" bash "$m2/lane.sh" views "$@" ) > "$T/view.$out" 2>&1; }
view() {
  kit "$@" && [ "$(tail -n 1 "$T/view.$1" | cut -c1-16)" = "lane views green" ] || red "look's lane.sh views $*: $(tail -n 1 "$T/view.$1" | cut -c1-300)"
  head -n -1 "$T/view.$1" > "$T/view.$1.lines"
}
plain() { sed -E -e 's/ since [0-9]{4}-[0-9]{2}-[0-9]{2}T[0-9:.]+Z/ since TIME/' -e 's/ at [0-9]{4}-[0-9]{2}-[0-9]{2}T[0-9:.]+Z$/ at TIME/' -e 's/held [0-9]+ s/held N s/' "$T/view.$1.lines"; }
want() { local got; got=$(plain "$1"); [ "$got" = "$2" ] || red "look's view $1 printed [$(tr '\n' '|' < "$T/view.$1.lines")], not [$(tr '\n' '|' <<< "$2")]"; }
VIEWS=""
view next next
want next "next m3-open order 1 attempts 0
next m3-tries order 6 attempts 3"
VIEWS="$VIEWS next (m3-open, m3-tries at 3 attempts);"
view claims claims
want claims "claim m3-claimed claimed by b1 since TIME try 1
claim m3-held claimed by b2 since TIME try 1
claim m3-handed handed_in by b2 since TIME try 1 branch row/m3-handed"
VIEWS="$VIEWS claims (m3-claimed b1, m3-held b2, m3-handed b2 handed in);"
view stuck stuck 0
want stuck "stuck m3-held by b2 since TIME: held N s with no hand-in or question"
VIEWS="$VIEWS stuck (m3-held; m3-claimed has its question);"
view changed changed "$T0"
[ "$(plain changed)" = "claim m3-tries by b2 at TIME
reopen m3-tries by b2 at TIME
claim m3-tries by b2 at TIME
reopen m3-tries by b2 at TIME
claim m3-tries by b2 at TIME
reopen m3-tries by b2 at TIME" ] || red "look's view changed since the import printed [$(tr '\n' '|' < "$T/view.changed.lines")]"
VIEWS="$VIEWS changed since the import (b2's three claims and give-backs of m3-tries);"
b look questions tasks.questions '{"asker":null,"open_only":true}' && isdone questions || red "look's read of the open questions: $(first "$T/questions.err" "$T/questions")"
[ "$(out questions '[[q["ask"], q["row"], q["row_line"], q["asker"], q["state"]] for q in o["questions"]]')" = "[[\"$Q\", \"$T_claimed\", \"m3-claimed\", \"$P1\", \"Asked\"]]" ] \
  && python3 -I -c 'import json, sys; q = json.load(open(sys.argv[1]))["output"]["questions"][0]; sys.exit(0 if q["question"] == sys.argv[2] else 1)' "$T/questions" "$QUESTION" \
  || red "look's read of the open questions does not show b1's question in full on m3-claimed: $(first "$T/questions")"
VIEWS="$VIEWS questions (b1's on m3-claimed, in full)"
echo "views: green (look read through its kit:$VIEWS)"

# the steering acts, each look's, each read back from the table
ACTS=""
steer() {
  b look "$1" tasks.steer "$2"
  isdone "$1" || red "look's tasks.steer ($1): $(first "$T/$1.err" "$T/$1")"
  [ "$(actor "$T/$1")" = "$PL" ] || red "look's act $1 is not recorded under look's person: $(actor "$T/$1")"
  local at; at=$(out "$1" 'r["at"]'); [ -n "$at" ] || red "look's act $1 has no time on its receipt"
  ACTS="$ACTS $1 $(date -u -d "@$((at / 1000))" +%H:%M:%S)Z;"
}
nosteer() {
  b b2 "$1" tasks.steer "$2"
  ! isdone "$1" && grep -qF -- grant.missing_power "$T/$1" "$T/$1.err" && grep -qF -- tasks.dispatch "$T/$1" "$T/$1.err" \
    || red "b2's tasks.steer ($1), without the grant, was not refused grant.missing_power naming tasks.dispatch: $(first "$T/$1.err" "$T/$1")"
}

# answer
ANSWER="Answer: run it with the second host on this machine; say so in the hand-in."
nosteer no.answer "$(python3 -I -c 'import json, sys; print(json.dumps({"Answer": {"ask": sys.argv[1], "text": "not mine to answer"}}))' "$Q")"
steer answer "$(python3 -I -c 'import json, sys; print(json.dumps({"Answer": {"ask": sys.argv[1], "text": sys.argv[2]}}))' "$Q" "$ANSWER")"
get ask "$Q"; [ "$(out get.ask '[o["state"], o["result"]["by"], o["result"]["text"]]')" = "$(python3 -I -c 'import json, sys; print(json.dumps(["Settled", sys.argv[1], sys.argv[2]]))' "$PL" "$ANSWER")" ] \
  || red "b1's question does not read settled with look's answer: $(first "$T/get.ask")"
echo "answer: green (look answered b1's question; it reads settled, the answer look's; b2's answer refused)"

# add: a row with its piece, its steps, its done command and what it expects
PIECE="the piece of m3-new: the look's cycle adds a row"
ADD=$(python3 -I -c 'import json, sys; print(json.dumps({"Add": {"line": "m3-new", "brief": {"objective": sys.argv[1], "intent": "unblocks step 7", "limits": [], "read_first": [], "done_means": ["bash tools/m3/new.sh", "the last line says green"], "ask_when": []}, "waits_on": [], "open_to_take": True}}))' "$PIECE")
nosteer no.add "$(sed 's/m3-new/m3-b2/' <<< "$ADD")"
steer add "$ADD"
TN=$(out add 'o["task"]'); [ -n "$TN" ] || red "look's add answered no row: $(first "$T/add")"
get new "$TN"; [ "$(out get.new '[o["line"], o["state"], o["owner"], o["open_to_take"], o["brief"]["objective"], o["brief"]["intent"], o["brief"]["done_means"]]')" = "[\"m3-new\", \"Open\", \"$PL\", true, \"$PIECE\", \"unblocks step 7\", [\"bash tools/m3/new.sh\", \"the last line says green\"]]" ] \
  || red "the added row m3-new does not read back with its piece, steps, done and expect: $(first "$T/get.new")"
echo "add: green (look added m3-new ${TN:0:12}: its piece, its steps 'unblocks step 7', its done 'bash tools/m3/new.sh' and its expect read back; b2's add refused)"

# order: first
nosteer no.order "{\"Order\":{\"task\":\"$T_tries\",\"to\":\"First\"}}"
steer order "{\"Order\":{\"task\":\"$TN\",\"to\":\"First\"}}"
b b1 next tasks.list '{"asked":null,"origin":null,"role":null,"live_only":false,"count":0,"after":null,"ready_only":true}' && isdone next || red "b1's ready list: $(first "$T/next.err" "$T/next")"
[ "$(out next 'o["tasks"][0][1]["task"]')" = "$TN" ] || red "b1's next rows do not read m3-new first: $(first "$T/next")"
echo "order: green (look put m3-new first; b1's next rows read it first; b2's order refused)"

# done: set its done command and its expect
steer done "{\"Change\":{\"task\":\"$TN\",\"line\":null,\"objective\":null,\"done_means\":[\"bash tools/m3/new_whole.sh\",\"the last line starts 'new: green:'\"],\"waits_on\":null,\"open_to_take\":null}}"
get done "$TN"; [ "$(out get.done 'o["brief"]["done_means"]')" = "[\"bash tools/m3/new_whole.sh\", \"the last line starts 'new: green:'\"]" ] \
  || red "m3-new does not read its new done command and expect: $(first "$T/get.done")"
echo "done: green (look set m3-new's done to 'bash tools/m3/new_whole.sh', expecting the last line 'new: green:'; read back)"

# close with a why
WHYCLOSE="closed: m3-open is folded into m3-new"
steer close "$(python3 -I -c 'import json, sys; print(json.dumps({"Close": {"task": sys.argv[1], "reason": sys.argv[2]}}))' "$T_open" "$WHYCLOSE")"
get close "$T_open"; [ "$(out get.close '[o["state"], o["result"]["by"], o["result"]["text"]]')" = "[\"Done\", \"$PL\", \"$WHYCLOSE\"]" ] \
  || red "m3-open does not read done with look's why: $(first "$T/get.close")"
echo "close: green (look closed m3-open with its why, read back as its result under look's name)"

# reopen with what is left
steer reopen "{\"Reopen\":{\"task\":\"$T_landed\",\"left\":\"left: its check is red on the head since the merge\"}}"
get reopen "$T_landed"; RS=$(out get.reopen 'o["state"]')
[ "$(out get.reopen 'o["result"]')" = "" ] && [ -n "$RS" ] && [ "$RS" != Done ] && [ "$RS" != Failed ] || red "m3-landed does not read reopened, its landing set aside: $(out get.reopen '[o["state"], o["result"]]')"
echo "reopen: green (look reopened m3-landed with what is left; its landing is set aside, it reads ${RS,,})"

# the direction note, rewritten in place: ONE note, at most ten lines
DIR1="1. The table is the record; take the next row: m3-new first.
2. m3-open is folded into m3-new; m3-landed is open again, its check red on the head.
3. A check with two hosts may run with the second on this machine.
4. Hand in what is done by 03:53; put back what is not, with what is left."
EDIT=$(python3 -I -c 'import json, sys; print(json.dumps({"entity": sys.argv[1], "replace": sys.argv[2], "at": None, "source": "Observed", "written_from": []}))' "$DN" "$DIR1")
b look direction memory.edit_document "$EDIT" && isdone direction || red "look's rewrite of the direction note (memory.edit_document): $(first "$T/direction.err" "$T/direction")"
[ "$(actor "$T/direction")" = "$PL" ] || red "the rewrite of the direction note is not look's: $(actor "$T/direction")"
b look dirs notes.list '{"kind":null,"tag":"direction","about":null,"count":16}' && isdone dirs || red "look's list of the direction notes: $(first "$T/dirs.err" "$T/dirs")"
[ "$(out dirs '[[n["note"], n["editor"]] for n in o if "direction" in n["tags"]]')" = "[[\"$DN\", \"$PL\"]]" ] || red "the table's place does not hold ONE direction note, rewritten last by look: $(first "$T/dirs")"
b look dirread memory.read_document_at "{\"document\":{\"entity\":\"$DN\",\"fork\":null},\"at\":null,\"offset\":0,\"count\":8000}" && [ "$(out dirread 'o["text"]')" = "$DIR1" ] \
  || red "the direction note does not read back as look wrote it: $(first "$T/dirread" "$T/dirread.err")"
[ "$(printf '%s\n' "$DIR1" | wc -l)" -le 10 ] || red "the direction note has more than ten lines"
ACTS="$ACTS direction $(date -u -d "@$(( $(out direction 'r["at"]') / 1000 ))" +%H:%M:%S)Z;"
# every seat's next hook start shows it in full
for s in b1 b2; do
  ONEIRON_REPLY_VIEW=whole as_builder "$s" hook start --query "go on" --place "$(rec "$s" place)" --room "$(rec "$s" room)" --table "$TABLE" > "$T/start.$s" 2> "$T/start.$s.err" || red "$s's hook start failed: $(first "$T/start.$s.err")"
  grep -qF -- "- the direction at the table, note $DN " "$T/start.$s" || red "$s's hook start does not name the direction note: $(first "$T/start.$s" "$T/start.$s.err")"
  grep -qF -- "rewritten last by $PL " "$T/start.$s" || red "$s's hook start does not name look as the direction's last writer: $(grep -F 'the direction at the table' "$T/start.$s")"
  missing=""; while IFS= read -r line; do grep -qxF -- "  | $line" "$T/start.$s" || missing="$missing [$line]"; done <<< "$DIR1"
  [ -z "$missing" ] || red "$s's hook start leaves out lines of the direction:$missing"
  grep -q '^\[PARTIAL\]\|^PARTIAL' "$T/start.$s" && red "$s's hook start says its picture is partial: $(head -1 "$T/start.$s")"
done
echo "direction: green (look rewrote the ONE direction note ${DN:0:12} in place, $(printf '%s\n' "$DIR1" | wc -l) lines, read back; b1's and b2's hook start each show it in full, rewritten last by look)"

# the record
RECORD="look cycle at $(date -u +%H:%M:%S)Z: read the views next, claims, stuck, changed and the open questions; acts:$ACTS"
b look record notes.create "$(note "look record" "$RECORD" look-record Observed)" && isdone record || red "look's record: $(first "$T/record.err" "$T/record")"
RN=$(out record 'o["note"]')
b look records notes.list '{"kind":null,"tag":"look-record","about":null,"count":4}' && [ "$(out records '[[n["note"], n["writer"]] for n in o]')" = "[[\"$RN\", \"$PL\"]]" ] \
  || red "look's record does not read back at the table's place: $(first "$T/records")"
b look recread memory.read_document_at "{\"document\":{\"entity\":\"$RN\",\"fork\":null},\"at\":null,\"offset\":0,\"count\":8000}" && [ "$(out recread 'o["text"]')" = "$RECORD" ] \
  || red "look's record does not read back as written: $(first "$T/recread")"
echo "record: green (look's record ${RN:0:12} at the table's place, read back whole: $RECORD)"

# refused: nothing b2 asked moved
get tries "$T_tries"; [ "$(out get.tries '[o["state"], o["line"]]')" = '["Open", "m3-tries"]' ] || red "b2's refused acts moved m3-tries: $(first "$T/get.tries")"
b look b2rows tasks.list '{"asked":null,"origin":null,"role":null,"live_only":false,"count":0,"after":null,"ready_only":false}'
grep -qF -- '"m3-b2"' "$T/b2rows" && red "b2's refused add made a row"
echo "refused: green (b2, without the steering grant, refused grant.missing_power naming tasks.dispatch on its answer, add and order; nothing it asked moved)"

echo "look cycle inside: green: (views read: next, claims, stuck, changed since a time and the open questions in full with their row; steer acts done and each read back: answer, add with piece, steps, done and expect, order first, set done, close with a why, reopen, the direction note rewritten and shown in full in b1's and b2's hook start, the look's record; b2 refused by name: grant.missing_power, tasks.dispatch)"
