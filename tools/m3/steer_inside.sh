#!/usr/bin/env bash
# steer_inside.sh: A GRANTED SEAT STEERS THE TABLE FROM INSIDE (row m3-steer-table-inside). Its OWN scratch vault on A
# (this machine) and B (a second host on this machine; no ssh), three seats attached as the lane attaches a builder
# (tools/m2/lane.sh: each a place of its own and its room there, and a member at the table's place): the steering seat
# `look` and the builders b1 and b2. No unit, no lane or trial folder, no key printed. The vault's Owner imports a table
# of two open rows (lane.sh import): m3-one and m3-two. Every steering act is ONE call of tasks.steer at the table's
# place, whose power is tasks.dispatch: the ONE steering grant (row m3-dispatch-many-by-a-seat), no second.
#   grant    the Owner gives look the power tasks.dispatch at the table's place (grant.give, in a member's Grant);
#            b1 and b2 hold a member's role there only;
#   add      look adds two rows, steer-one and steer-two, open to take, each its done command;
#   order    look puts the second (steer-two) first;
#   change   look changes the first one's (steer-one's) done command: tasks.get reads the new one;
#   close    look closes steer-one with a reason: it reads done, the reason its result under look's name;
#   reopen   look reopens it with what is left: it reads open again;
#   next     b1's next rows (tasks.list ready_only at the table, as `$V next` reads) come in the new order: steer-two,
#            m3-one, m3-two, steer-one;
#   refused  b2, without the grant, is refused grant.missing_power by name on each steering act (add, order, change,
#            close, reopen), and its plain tasks.revise of a row it does not own tasks.not_owner; nothing it asked moved;
#   own      a builder's own acts stay as they are: b1 takes m3-two and gives it back (its own reopen of the row it
#            holds), b2 takes m3-one and hands it in on its branch (program.hand_in);
#   record   every act of look's has its receipt signed by look's person, with its time; the rows it added are look's,
#            the close's reason is look's result.
# With no M1_PROGRAM it builds this tree's program first (cargo).
#   [M1_PROGRAM=<oneiron>] bash tools/m3/steer_inside.sh [--keep]
# One line a case, then the last line: "steer inside: green (...)" or "steer inside: red, <first unexpected answer>";
# exit 0, 1, 2 (an argument other than --keep: this usage).
# M3 piece: 5
set -uo pipefail
here=$(cd "$(dirname "$0")" && pwd); m2=$(cd "$here/../m2" && pwd)
eval "$(sed -e '/^team_claim_dep() {/,$d' -e "s|^HERE=.*|HERE=$m2|" "$m2/team_claim_dep.sh")"
red() { echo "steer inside: red, $1"; exit 1; }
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
get() { b "$1" "get.$2" tasks.get "{\"task\":\"$2\"}"; }
ACTS=""
# steer <out> <args>: look's act; its receipt must be look's, with its time
steer() {
  b look "$1" tasks.steer "$2"
  isdone "$1" || red "look's tasks.steer ($1): $(first "$T/$1.err" "$T/$1")"
  [ "$(actor "$T/$1")" = "$PL" ] || red "look's act $1 is not recorded under look's person: $(actor "$T/$1")"
  local at; at=$(out "$1" 'r["at"]'); [ -n "$at" ] || red "look's act $1 has no time on its receipt"
  ACTS="$ACTS $1 $(date -u -d "@$((at / 1000))" +%H:%M:%S)Z;"
}
# nosteer <out> <args>: b2's act is refused grant.missing_power, naming the steering power
nosteer() {
  b b2 "$1" tasks.steer "$2"
  ! isdone "$1" && grep -qF -- grant.missing_power "$T/$1" "$T/$1.err" \
    || red "b2's tasks.steer ($1), without the grant, was not refused grant.missing_power: $(first "$T/$1.err" "$T/$1")"
  grep -qF -- tasks.dispatch "$T/$1" "$T/$1.err" || red "the refusal of b2's $1 does not name the power tasks.dispatch: $(first "$T/$1.err" "$T/$1")"
}
row() { printf '{"Add":{"line":"%s","brief":{"objective":"the piece of %s","intent":"","limits":[],"read_first":[],"done_means":["%s"],"ask_when":[]},"waits_on":[],"open_to_take":true}}' "$1" "$1" "$2"; }

# grant
GIVE='{"holder":{"kind":"Person","id":"@PERSON@"},"role":"member","powers":["tasks.dispatch"],"reach":{"At":@PLACE@},"kind":"Ordinary","line_maxima":{},"widens":null}'
oa call grant.give "$(fill "$GIVE" PERSON "$PL" PLACE "$TABLE")" > "$T/grant" 2> "$T/grant.err"
isdone grant || red "the Owner's grant.give of tasks.dispatch to look at the table's place: $(first "$T/grant.err" "$T/grant")"
echo "grant: green (the Owner gave look ${PL:0:12} the steering, the power tasks.dispatch, at the table's place; b1 and b2 hold a member's role there only)"

# add
nosteer no.add "$(row steer-b2 true)"
steer add.one "$(row steer-one 'bash tools/m3/one.sh')"; steer add.two "$(row steer-two 'bash tools/m3/two.sh')"
S1=$(out add.one 'o["task"]'); S2=$(out add.two 'o["task"]')
[ -n "$S1" ] && [ -n "$S2" ] && [ "$S1" != "$S2" ] || red "the two adds did not answer two rows: $(first "$T/add.one") $(first "$T/add.two")"
for t in "$S1 steer-one" "$S2 steer-two"; do
  set -- $t
  get b1 "$1" && [ "$(out "get.$1" '[o["line"], o["state"], o["owner"], o["open_to_take"]]')" = "[\"$2\", \"Open\", \"$PL\", true]" ] \
    || red "the added row $2 does not read open to take, look's: $(first "$T/get.$1" "$T/get.$1.err")"
done
echo "add: green (look added steer-one ${S1:0:12} and steer-two ${S2:0:12}, open to take, each with its done command; b2's add refused)"

# order: the second first
nosteer no.order "{\"Order\":{\"task\":\"$S1\",\"to\":\"First\"}}"
steer order "{\"Order\":{\"task\":\"$S2\",\"to\":\"First\"}}"
[ "$(out order 'o["ordered"][0]')" = "[\"$S2\", 1]" ] || red "steer-two was not put first: $(first "$T/order")"
echo "order: green (look put steer-two first: $(out order 'len(o["ordered"])') rows numbered again; b2's order refused)"

# change: the first one's done command
CH='{"Change":{"task":"@T@","line":null,"objective":null,"done_means":["bash tools/m3/one_changed.sh","the last line says green"],"waits_on":null,"open_to_take":null}}'
nosteer no.change "$(fill "$CH" T "$S2")"
steer change "$(fill "$CH" T "$S1")"
get b1 "$S1" && [ "$(out "get.$S1" 'o["brief"]["done_means"]')" = '["bash tools/m3/one_changed.sh", "the last line says green"]' ] \
  || red "steer-one does not read its new done command: $(first "$T/get.$S1")"
get b1 "$S2" && [ "$(out "get.$S2" 'o["brief"]["done_means"]')" = '["bash tools/m3/two.sh"]' ] || red "b2's refused change moved steer-two: $(first "$T/get.$S2")"
echo "change: green (look changed steer-one's done command to bash tools/m3/one_changed.sh; b2's change refused, steer-two's stands)"

# close with a reason
nosteer no.close "{\"Close\":{\"task\":\"$S2\",\"reason\":\"not mine to close\"}}"
steer close "{\"Close\":{\"task\":\"$S1\",\"reason\":\"closed: one_changed.sh is folded into m3-one\"}}"
get b1 "$S1" && [ "$(out "get.$S1" '[o["state"], o["result"]["by"], o["result"]["text"]]')" = "[\"Done\", \"$PL\", \"closed: one_changed.sh is folded into m3-one\"]" ] \
  || red "steer-one does not read done with look's reason: $(first "$T/get.$S1")"
get b1 "$S2" && [ "$(out "get.$S2" 'o["state"]')" = Open ] || red "b2's refused close moved steer-two: $(first "$T/get.$S2")"
echo "close: green (look closed steer-one with its reason, its result under look's name; b2's close refused)"

# reopen with what is left
nosteer no.reopen "{\"Reopen\":{\"task\":\"$S1\",\"left\":\"not mine to reopen\"}}"
get b1 "$S1" && [ "$(out "get.$S1" 'o["state"]')" = Done ] || red "b2's refused reopen moved steer-one: $(first "$T/get.$S1")"
steer reopen "{\"Reopen\":{\"task\":\"$S1\",\"left\":\"left: the second half of one_changed.sh\"}}"
[ "$(out reopen 'o["state"]')" = Open ] && get b1 "$S1" && [ "$(out "get.$S1" '[o["state"], o["result"]]')" = '["Open", null]' ] \
  || red "steer-one does not read open again after the reopen: $(first "$T/reopen") $(first "$T/get.$S1")"
echo "reopen: green (look reopened steer-one with what is left; it reads open; b2's reopen refused)"

# next: b1's ready rows in the new order
b b1 next tasks.list '{"asked":null,"origin":null,"role":null,"live_only":false,"count":0,"after":null,"ready_only":true}' || red "b1's ready list: $(first "$T/next.err" "$T/next")"
got=$(out next '" ".join(seen["task"] for _, seen in o["tasks"])')
[ "$got" = "$S2 $T1 $T2 $S1" ] || red "b1's next rows are not steer-two, m3-one, m3-two, steer-one: [$got]"
echo "next: green (b1's next rows come in the new order: steer-two, m3-one, m3-two, steer-one)"

# refused: b2's plain revise of a row it does not own
b b2 revise tasks.revise "{\"task\":\"$T1\",\"line\":null,\"objective\":\"not mine\",\"intent\":null,\"limits\":null,\"read_first\":null,\"done_means\":null,\"ask_when\":null,\"priority\":1}"
! isdone revise && grep -qF -- tasks.not_owner "$T/revise" "$T/revise.err" || red "b2's tasks.revise of m3-one was not refused tasks.not_owner: $(first "$T/revise.err" "$T/revise")"
echo "refused: green (b2, without the grant, refused grant.missing_power naming tasks.dispatch on add, order, change, close and reopen; its plain revise refused tasks.not_owner; nothing it asked moved)"

# own: a builder's claim, its give-back of the row it holds and its hand-in stay as they are
b b1 take2 tasks.take "{\"task\":\"$T2\"}" && isdone take2 || red "b1's take of m3-two: $(first "$T/take2.err" "$T/take2")"
b b1 back2 tasks.give_back "{\"task\":\"$T2\",\"text\":\"given back: left for another\"}" && isdone back2 || red "b1's give-back of m3-two: $(first "$T/back2.err" "$T/back2")"
b b2 take1 tasks.take "{\"task\":\"$T1\"}" && isdone take1 || red "b2's take of m3-one: $(first "$T/take1.err" "$T/take1")"
b b2 hand1 program.hand_in "{\"work\":\"$T1\",\"repo\":\"$T/repo\",\"branch\":\"row/m3-one\",\"head\":\"0123456789abcdef0123456789abcdef01234567\"}"
[ "$(jget "$T/hand1" reads)" = handed-in ] || red "b2's hand-in of m3-one does not read handed-in: $(first "$T/hand1.err" "$T/hand1")"
echo "own: green (b1 took m3-two and gave it back, b2 took m3-one and handed it in on its branch: a builder's own acts stand as they were)"

echo "record: green (every act of look's signed by look's person ${PL:0:12}, with its time:$ACTS added rows look's, the close's reason look's result)"
echo "steer inside: green (a granted seat added, ordered, changed, closed and reopened rows, each act recorded under its name, the seat without the grant refused)"
