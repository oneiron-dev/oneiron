#!/usr/bin/env bash
# question_inside.sh: A BUILDER'S QUESTION ON ITS ROW IS ANSWERED BY THE STEERING SEAT AND SHOWN TO THE ASKER (row
# m3-question-rows-inside). Its OWN scratch vault on A (this machine) and B (a second host on this machine; no ssh),
# three seats attached as the lane attaches a builder (tools/m2/lane.sh: each a place of its own and its room there, and
# a member at the table's place): the steering seat `look` and the builders b1 and b2. No unit, no lane or trial folder,
# no key printed. The vault's Owner imports a table of two open rows (lane.sh import): m3-one and m3-two. The steering
# is the ONE grant of m3-steer-table-inside: the power tasks.dispatch at the table's place; its answer is one act of
# tasks.steer (Answer), and the questions are read with tasks.questions at the table.
#   grant     the Owner gives look the power tasks.dispatch at the table's place; b1 and b2 hold a member's role only;
#   ask       b1 takes m3-one and asks a question about it (tasks.ask at the table, the row as its task, the row's owner
#             asked, Proceed meanwhile): a question of several lines; b1 keeps the row (it reads taken, b1 its holder);
#   read      look's read of the open questions (tasks.questions, open only) shows the question in full, every byte,
#             with the row it is about (m3-one: its id and its line) and its asker b1;
#   refused   b2, without the grant, is refused grant.missing_power naming tasks.dispatch when it answers through the
#             steering, and tasks.not_asked when it answers the ask itself (tasks.answer); the question stays open;
#   answer    look answers (tasks.steer Answer): its receipt is look's, with its time; the question settles;
#   start     b1's next hook start (its own place and room, the table's place as --table) shows the question and the
#             answer in full, every line, with who answered and when; its hook start after that shows them no more;
#   answered  the question then reads as answered (tasks.questions as b1 and tasks.get of the ask): settled, the answer
#             under look's name at the time of look's act, the text whole; it is no open question in look's read.
# With no M1_PROGRAM it builds this tree's program first (cargo).
#   [M1_PROGRAM=<oneiron>] bash tools/m3/question_inside.sh [--keep]
# One line a case, then the last line: "question inside: green (...)" or "question inside: red, <first unexpected
# answer>"; exit 0, 1, 2 (an argument other than --keep: this usage).
# M3 piece: 5
set -uo pipefail
here=$(cd "$(dirname "$0")" && pwd); m2=$(cd "$here/../m2" && pwd)
eval "$(sed -e '/^team_claim_dep() {/,$d' -e "s|^HERE=.*|HERE=$m2|" "$m2/team_claim_dep.sh")"
red() { echo "question inside: red, $1"; exit 1; }
build || red "$WHY"
need_a && need_pack tasks && need_pack program && need_pack notes && need_pack talk && need_b || red "$WHY"
PA=$M1_PROGRAM; DOOR_A=$T/a.keys/door; PB=$TB/o; DOOR_B=$TB/b.keys/door; FA=$T; SEAT_A=$T/a.seat; SEAT_B=$TB/b.seat
for s in look b1 b2; do lane_builder "$s" || red "$s was not attached: $WHY"; done
rec() { sed -n "s/^$2=//p" "$FA/lead-$1.made" | head -1; }
PL=$(person_of look); P1=$(person_of b1); P2=$(person_of b2)
[ -n "$PL" ] && [ -n "$P1" ] && [ -n "$P2" ] && [ "$PL" != "$P1" ] && [ "$PL" != "$P2" ] && [ "$P1" != "$P2" ] \
  || red "the three seats have no persons of their own: ${PL:-none}, ${P1:-none}, ${P2:-none}"
for s in look b1 b2; do [ "$(rec "$s" place)" != "$TABLE" ] || red "$s's place is the table's"; done
echo "seated: look ${PL:0:12}, b1 ${P1:0:12} and b2 ${P2:0:12}, each at a place of its own; the table at ${TABLE:0:12}"

# the table: two open rows
python3 -I - "$T/table.sqlite" <<'PY' || red "the two-row table was not made"
import sqlite3, sys
c = sqlite3.connect(sys.argv[1])
c.execute("create table rows (id text primary key, kind text, position real, steps text, piece text, done_cmd text, done_expect text, "
          "take_first text, depends_on text, state text, claimed_by text, landed_commit text, question text, about text, "
          "default_meanwhile text, answer text)")
for pos, rid in enumerate(("m3-one", "m3-two"), 1):
    c.execute("insert into rows values (?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)", (rid, "build", float(pos), "7", "the piece of " + rid, "true", "", "", "", "open", "", "", "", "", "", ""))
c.commit()
PY
bash "$m2/lane.sh" rows "$T/table.sqlite" > "$T/rows.json" 2> "$T/rows.err" || red "lane.sh rows did not read the table: $(first "$T/rows.err")"
lane_import b1 "$T/rows.json" || red "the import: $WHY"
T1=$(task_of m3-one); T2=$(task_of m3-two)
[ -n "$T1" ] && [ -n "$T2" ] || red "the import recorded no task for each of the two rows: $(first "$FA/imported")"

# b <seat> <out> <verb> <args>: the seat's own call at the table's place
b() { local who=$1 out=$2; shift 2; as_builder "$who" call "$1" --place "$TABLE" "$2" > "$T/$out" 2> "$T/$out.err"; }
isdone() { [ "$(jget "$T/$1" answer)" = done ]; }
# out <file> <python expression over o (the output) and r (the receipt)>
out() { python3 -I -c 'import json, sys; d = json.load(open(sys.argv[1])); o, r = d.get("output"), d.get("receipt"); v = eval(sys.argv[2]); print("" if v is None else (v if isinstance(v, str) else json.dumps(v)))' "$T/$1" "$2" 2>/dev/null; }

# grant
GIVE='{"holder":{"kind":"Person","id":"@PERSON@"},"role":"member","powers":["tasks.dispatch"],"reach":{"At":@PLACE@},"kind":"Ordinary","line_maxima":{},"widens":null}'
oa call grant.give "$(fill "$GIVE" PERSON "$PL" PLACE "$TABLE")" > "$T/grant" 2> "$T/grant.err"
isdone grant || red "the Owner's grant.give of tasks.dispatch to look at the table's place: $(first "$T/grant.err" "$T/grant")"
echo "grant: green (the Owner gave look ${PL:0:12} the steering, the power tasks.dispatch, at the table's place; b1 and b2 hold a member's role there only)"

# ask: b1 takes m3-one and asks about it; it keeps the row
b b1 take1 tasks.take "{\"task\":\"$T1\"}" && isdone take1 || red "b1's take of m3-one: $(first "$T/take1.err" "$T/take1")"
b b1 row1 tasks.get "{\"task\":\"$T1\"}" && isdone row1 || red "b1's read of m3-one: $(first "$T/row1.err" "$T/row1")"
OWNER=$(out row1 'o["owner"]'); [ -n "$OWNER" ] || red "m3-one reads no owner: $(first "$T/row1")"
QUESTION="m3-one: should the questions read page by page, or is one page of 256 asks enough for the table?
The lane has 67 question rows so far; a page of 256 holds them all, but a vault of a year would not.
Meanwhile I build the one page and say so in the hand-in. $(printf 'word%.0s ' $(seq 1 120))the end."
ASK=$(python3 -I -c 'import json, sys; print(json.dumps({"task": sys.argv[1], "spec": {"what": sys.argv[2], "options": [{"id": "answered", "then": "go on as the answer says"}], "rec": None, "who": [sys.argv[3]], "need": 0, "decide": "First", "until": None, "default": "Proceed", "consult": False}}))' "$T1" "$QUESTION" "$OWNER")
b b1 ask tasks.ask "$ASK" && isdone ask || red "b1's question on m3-one (tasks.ask): $(first "$T/ask.err" "$T/ask")"
Q=$(out ask 'o["asked"]["ask"] if "asked" in o else o["ask"]'); [ -n "$Q" ] || red "b1's question answered no ask: $(first "$T/ask")"
b b1 kept1 tasks.get "{\"task\":\"$T1\"}" && [ "$(out kept1 '[o["state"], o["holder"]]')" = "[\"Taken\", \"$P1\"]" ] \
  || red "b1 does not keep m3-one after its question: $(first "$T/kept1" "$T/kept1.err")"
echo "ask: green (b1 took m3-one and asked about it, ask ${Q:0:12}, $(printf '%s' "$QUESTION" | wc -c) bytes in $(printf '%s\n' "$QUESTION" | wc -l) lines; m3-one still reads taken by b1)"

# read: the steering seat's read of the open questions
b look open tasks.questions '{"asker":null,"open_only":true}' && isdone open || red "look's read of the open questions: $(first "$T/open.err" "$T/open")"
[ "$(out open '[[q["ask"], q["row"], q["row_line"], q["asker"], q["state"], q["answer"]] for q in o["questions"]]')" = "[[\"$Q\", \"$T1\", \"m3-one\", \"$P1\", \"Asked\", null]]" ] \
  || red "look's read of the open questions does not show b1's question, open, on m3-one: $(first "$T/open")"
python3 -I -c 'import json, sys; q = json.load(open(sys.argv[1]))["output"]["questions"][0]; sys.exit(0 if q["question"] == sys.argv[2] else 1)' "$T/open" "$QUESTION" \
  || red "look's read does not show the question in full: $(first "$T/open")"
echo "read: green (look's read of the open questions shows b1's question in full, every byte, with the row it is about: m3-one ${T1:0:12}, asked by b1)"

# refused: b2, without the grant, cannot answer
b b2 no.steer tasks.steer "{\"Answer\":{\"ask\":\"$Q\",\"text\":\"not mine to answer\"}}"
! isdone no.steer && grep -qF -- grant.missing_power "$T/no.steer" "$T/no.steer.err" && grep -qF -- tasks.dispatch "$T/no.steer" "$T/no.steer.err" \
  || red "b2's answer through the steering, without the grant, was not refused grant.missing_power naming tasks.dispatch: $(first "$T/no.steer.err" "$T/no.steer")"
b b2 no.answer tasks.answer "{\"ask\":\"$Q\",\"option\":\"answered\",\"evidence\":[]}"
! isdone no.answer && grep -qF -- tasks.not_asked "$T/no.answer" "$T/no.answer.err" \
  || red "b2's tasks.answer of b1's question was not refused tasks.not_asked: $(first "$T/no.answer.err" "$T/no.answer")"
b look still tasks.questions '{"asker":null,"open_only":true}' && [ "$(out still '[q["state"] for q in o["questions"]]')" = '["Asked"]' ] \
  || red "b1's question does not read open after b2's refused answers: $(first "$T/still")"
echo "refused: green (b2, without the grant, refused grant.missing_power naming tasks.dispatch, and its tasks.answer refused tasks.not_asked; the question stays open)"

# answer: the steering seat answers
ANSWER="Answer to m3-one: one page of 256 is enough for now.
When the lane passes 200 questions, page it (a row of its own); say so in your hand-in."
ANS=$(python3 -I -c 'import json, sys; print(json.dumps({"Answer": {"ask": sys.argv[1], "text": sys.argv[2]}}))' "$Q" "$ANSWER")
b look answer tasks.steer "$ANS" && isdone answer || red "look's answer (tasks.steer Answer): $(first "$T/answer.err" "$T/answer")"
[ "$(actor "$T/answer")" = "$PL" ] || red "look's answer is not recorded under look's person: $(actor "$T/answer")"
AT=$(out answer 'r["at"]'); [ -n "$AT" ] || red "look's answer has no time on its receipt"
[ "$(out answer 'o["state"]')" = Settled ] || red "look's answer does not settle the question: $(first "$T/answer")"
echo "answer: green (look answered b1's question; its receipt is look's, at $(date -u -d "@$((AT / 1000))" +%H:%M:%S)Z; the question settled)"

# start: b1's next hook start shows the question and the answer in full, once
start() { ONEIRON_REPLY_VIEW=whole as_builder b1 hook start --query "go on with m3-one" --place "$(rec b1 place)" --room "$(rec b1 room)" --table "$TABLE" > "$T/$1" 2> "$T/$1.err" || red "b1's hook start ($1) failed: $(first "$T/$1.err")"; }
start start.1
grep -qxF -- "- your question $Q on the row $T1 (m3-one) is answered by $PL at $AT:" "$T/start.1" \
  || red "b1's hook start does not name its answered question, who answered and when: $(first "$T/start.1" "$T/start.1.err")"
missing=""
while IFS= read -r line; do grep -qxF -- "  | $line" "$T/start.1" || missing="$missing [$line]"; done < <(printf '%s\n' "$QUESTION" "$ANSWER")
[ -z "$missing" ] || red "b1's hook start leaves out lines of the question or the answer:$missing"
grep -q '^\[PARTIAL\]\|^PARTIAL' "$T/start.1" && red "b1's hook start says its picture is partial: $(head -1 "$T/start.1")"
start start.2
! grep -qF -- "- your question $Q" "$T/start.2" || red "b1's second hook start shows the answer again: $(first "$T/start.2")"
echo "start: green (b1's next hook start shows its question and look's answer in full, $(printf '%s\n' "$QUESTION" "$ANSWER" | wc -l) lines, answered by look at its act's time; the start after it shows them no more)"

# answered: the question reads as answered, who answered and when
b b1 mine tasks.questions "{\"asker\":\"$P1\",\"open_only\":false}" && isdone mine || red "b1's read of its questions: $(first "$T/mine.err" "$T/mine")"
[ "$(out mine '[[q["ask"], q["state"], q["answer"]["by"], q["answer"]["at"]] for q in o["questions"]]')" = "[[\"$Q\", \"Settled\", \"$PL\", $AT]]" ] \
  || red "b1's question does not read answered by look at $AT: $(first "$T/mine")"
python3 -I -c 'import json, sys; q = json.load(open(sys.argv[1]))["output"]["questions"][0]; sys.exit(0 if q["answer"]["text"] == sys.argv[2] and q["question"] == sys.argv[3] else 1)' "$T/mine" "$ANSWER" "$QUESTION" \
  || red "b1's read does not give the question and the answer whole: $(first "$T/mine")"
b b1 getq tasks.get "{\"task\":\"$Q\"}" && [ "$(out getq '[o["state"], o["result"]["by"], o["parent"]]')" = "[\"Settled\", \"$PL\", \"$T1\"]" ] \
  || red "the ask does not read settled with look's answer on m3-one: $(first "$T/getq" "$T/getq.err")"
b look after tasks.questions '{"asker":null,"open_only":true}' && [ "$(out after 'len(o["questions"])')" = 0 ] || red "the answered question is still an open one in look's read: $(first "$T/after")"
b b1 kept2 tasks.get "{\"task\":\"$T1\"}" && [ "$(out kept2 '[o["state"], o["holder"]]')" = "[\"Taken\", \"$P1\"]" ] || red "b1 does not keep m3-one after the answer: $(first "$T/kept2")"
echo "answered: green (b1's question reads settled, answered by look at $AT, question and answer whole; no open question is left in look's read; b1 still holds m3-one)"

echo "question inside: green (a builder's question shown in full to the steering seat, the answer shown once at the asker's hook start, the seat without the grant refused)"
