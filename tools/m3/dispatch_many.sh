#!/usr/bin/env bash
# dispatch_many.sh: A SEAT THAT IS NOT THE OWNER GIVES SEVERAL ROWS TO SEVERAL SEATS IN ONE GO (row
# m3-dispatch-many-by-a-seat). Its OWN scratch vault on A (this machine) and B (a second host on this machine; no ssh),
# three seats attached as the lane attaches a builder (tools/m2/lane.sh: each a place of its own and its room there,
# and a member at the table's place): the dispatcher `look` and the builders b1 and b2. No unit, no lane or trial
# folder, no key printed. The vault's Owner imports a table of four open rows (lane.sh import): m3-one, m3-two,
# m3-three and m3-kept.
#   grant     the Owner gives look the power tasks.dispatch (the giving of the table's rows; in no role preset) by
#             grant.give at the table's place, in a Grant of the role member (so the giving goes as a member's reversible
#             work does, with no ask); b1 and b2 are given nothing more than a member's role there;
#   dispatch  look, named from the roster at the table, gives m3-one and m3-two to b1 and m3-three to b2 in ONE call
#             of tasks.dispatch through its own door: one receipt, signed by look (not the Owner), three tasks moved;
#             each reads Assigned to its builder;
#   start     each builder's hook start (its own place and room, the table's place as --table) shows exactly its own
#             tasks given by name and none of the other's;
#   refused   b2, without the grant, is refused grant.missing_power by name when it gives m3-kept to itself; look's
#             plain tasks.assign of m3-kept, whose owner it is not, is refused tasks.not_owner (tasks.assign stands as
#             it was); m3-kept still reads Open;
#   hand-in   b2's take of a row given to b1 is refused tasks.not_assignee, naming b1; each builder takes its own
#             tasks and hands each in on a branch of its own (program.hand_in);
#   read      look reads on each row: handed in by its builder on its branch (program.landing).
# With no M1_PROGRAM it builds this tree's program first (cargo).
#   [M1_PROGRAM=<oneiron>] bash tools/m3/dispatch_many.sh [--keep]
# One line a case, then the last line: "dispatch many: green (...)" or "dispatch many: red, <first unexpected
# answer>"; exit 0, 1, 2 (an argument other than --keep: this usage).
# M3 piece: 5
set -uo pipefail
here=$(cd "$(dirname "$0")" && pwd); m2=$(cd "$here/../m2" && pwd)
eval "$(sed -e '/^team_claim_dep() {/,$d' -e "s|^HERE=.*|HERE=$m2|" "$m2/team_claim_dep.sh")"
red() { echo "dispatch many: red, $1"; exit 1; }
build || red "$WHY"
need_a && need_pack tasks && need_pack program && need_pack notes && need_pack talk && need_b || red "$WHY"
PA=$M1_PROGRAM; DOOR_A=$T/a.keys/door; PB=$TB/o; DOOR_B=$TB/b.keys/door; FA=$T; SEAT_A=$T/a.seat; SEAT_B=$TB/b.seat
for s in look b1 b2; do lane_builder "$s" || red "$s was not attached: $WHY"; done
rec() { sed -n "s/^$2=//p" "$FA/lead-$1.made" | head -1; }
PL=$(person_of look); P1=$(person_of b1); P2=$(person_of b2)
[ -n "$PL" ] && [ -n "$P1" ] && [ -n "$P2" ] && [ "$PL" != "$P1" ] && [ "$PL" != "$P2" ] && [ "$P1" != "$P2" ] \
  || red "the three seats have no persons of their own: ${PL:-none}, ${P1:-none}, ${P2:-none}"
for s in look b1 b2; do [ "$(rec "$s" place)" != "$TABLE" ] || red "$s's place is the table's"; done
[ "$(printf '%s\n' "$(rec look place)" "$(rec b1 place)" "$(rec b2 place)" | sort -u | wc -l)" = 3 ] \
  && [ "$(printf '%s\n' "$(rec look room)" "$(rec b1 room)" "$(rec b2 room)" | sort -u | wc -l)" = 3 ] \
  || red "the seats have no place and room each of their own"
echo "seated: look ${PL:0:12}, b1 ${P1:0:12} and b2 ${P2:0:12}, each at a place of its own with its room; the table at ${TABLE:0:12}"

# the table: four open rows
python3 -I - "$T/table.sqlite" <<'PY' || red "the four-row table was not made"
import sqlite3, sys
c = sqlite3.connect(sys.argv[1])
c.execute("create table rows (id text primary key, kind text, position real, steps text, piece text, done_cmd text, done_expect text, "
          "take_first text, depends_on text, state text, claimed_by text, landed_commit text, question text, about text, "
          "default_meanwhile text, answer text)")
for pos, rid in enumerate(("m3-one", "m3-two", "m3-three", "m3-kept"), 1):
    c.execute("insert into rows values (?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)", (rid, "build", float(pos), "7", "the piece of " + rid, "true", "", "", "", "open", "", "", "", "", "", ""))
c.commit()
PY
bash "$m2/lane.sh" rows "$T/table.sqlite" > "$T/rows.json" 2> "$T/rows.err" || red "lane.sh rows did not read the table: $(first "$T/rows.err")"
lane_import b1 "$T/rows.json" || red "the import: $WHY"
T1=$(task_of m3-one); T2=$(task_of m3-two); T3=$(task_of m3-three); TK=$(task_of m3-kept)
[ -n "$T1" ] && [ -n "$T2" ] && [ -n "$T3" ] && [ -n "$TK" ] || red "the import recorded no task for each of the four rows: $(first "$FA/imported")"

# o <out> <verb> <place> <args>: the Owner's call; b <seat> <out> <verb> <place> <args>: the seat's own
o() { oa call "$2" --place "$3" "$4" > "$T/$1" 2> "$T/$1.err"; }
b() { local who=$1 out=$2; shift 2; as_builder "$who" call "$1" --place "$2" "$3" > "$T/$out" 2> "$T/$out.err"; }
isdone() { [ "$(jget "$T/$1" answer)" = done ]; }
refused_as() { ! isdone "$1" && grep -qF -- "$2" "$T/$1" "$T/$1.err"; }
state_of() { b look "get.$1" tasks.get "$TABLE" "{\"task\":\"$1\"}" || return 1; printf '%s %s' "$(jget "$T/get.$1" state)" "$(jget "$T/get.$1" assignee)"; }

# grant: the Owner gives look the giving of the table's rows, by name, at the table's place
GIVE='{"holder":{"kind":"Person","id":"@PERSON@"},"role":"member","powers":["tasks.dispatch"],"reach":{"At":@PLACE@},"kind":"Ordinary","line_maxima":{},"widens":null}'
oa call grant.give "$(fill "$GIVE" PERSON "$PL" PLACE "$TABLE")" > "$T/grant" 2> "$T/grant.err"
isdone grant || red "the Owner's grant.give of tasks.dispatch to look at the table's place: $(first "$T/grant.err" "$T/grant")"
echo "grant: green (the Owner gave look ${PL:0:12} the power tasks.dispatch at the table's place; b1 and b2 hold a member's role there only)"

# dispatch: look names b1 and b2 from the roster at the table and gives three rows in one act
b look roster notes.list "$TABLE" '{"kind":null,"tag":"lane-builder","about":null,"count":null}' || red "look's notes.list of the roster: $(first "$T/roster.err" "$T/roster")"
named() { unwrap < "$T/roster" | python3 -I -c 'import json, sys; print(next((n["title"].rsplit(" ", 1)[1] for n in json.load(sys.stdin) if n["title"].startswith("lane builder %s is the person " % sys.argv[1])), ""))' "$1"; }
N1=$(named b1); N2=$(named b2)
[ "$N1" = "$P1" ] && [ "$N2" = "$P2" ] || red "the roster at the table does not name b1's and b2's persons: ${N1:-nothing}, ${N2:-nothing}"
b look dispatch tasks.dispatch "$TABLE" "{\"gives\":[{\"task\":\"$T1\",\"to\":\"$N1\"},{\"task\":\"$T2\",\"to\":\"$N1\"},{\"task\":\"$T3\",\"to\":\"$N2\"}]}"
isdone dispatch || red "look's tasks.dispatch of three rows: $(first "$T/dispatch.err" "$T/dispatch")"
[ "$(actor "$T/dispatch")" = "$PL" ] || red "the dispatch is not signed by look's person: $(actor "$T/dispatch")"
moved=$(unwrap < "$T/dispatch" | python3 -I -c 'import json, sys; d = json.load(sys.stdin); print(" ".join("%s:%s" % (m["task"], m["state"]) for m in d["moved"]))')
[ "$moved" = "$T1:Assigned $T2:Assigned $T3:Assigned" ] || red "the dispatch did not answer the three tasks Assigned: [$moved]"
for pair in "$T1 $P1" "$T2 $P1" "$T3 $P2"; do
  set -- $pair
  [ "$(state_of "$1")" = "Assigned $2" ] || red "task ${1:0:12} does not read Assigned to ${2:0:12} after the dispatch: $(first "$T/get.$1" "$T/get.$1.err")"
done
echo "dispatch: green (look, not the Owner, gave m3-one and m3-two to b1 and m3-three to b2 in one call of tasks.dispatch, one receipt $(python3 -I -c 'import json, sys; print(json.load(open(sys.argv[1]))["receipt"]["id"][:12])' "$T/dispatch" 2>/dev/null): each reads Assigned to its builder)"

# start: each builder's hook start shows exactly its own
hs() { ONEIRON_REPLY_VIEW=whole as_builder "$1" hook start --query "what is given to me to build" --place "$(rec "$1" place)" --room "$(rec "$1" room)" --table "$TABLE" > "$T/start.$1" 2> "$T/start.$1.err"; }
given() { grep -F -- "given to you by name at the table" "$T/start.$1" | sed -n 's/^- task \([^ ]*\) given to you by name at the table, \([a-z]*\): \(.*\)$/\1 \2 \3/p' | sort | tr '\n' ';'; }
hs b1 || red "b1's hook start failed: $(first "$T/start.b1.err")"
hs b2 || red "b2's hook start failed: $(first "$T/start.b2.err")"
want1=$(printf '%s assigned m3-one\n%s assigned m3-two\n' "$T1" "$T2" | sort | tr '\n' ';'); want2="$T3 assigned m3-three;"
[ "$(given b1)" = "$want1" ] || red "b1's hook start does not show exactly m3-one and m3-two: [$(given b1)] $(first "$T/start.b1")"
[ "$(given b2)" = "$want2" ] || red "b2's hook start does not show exactly m3-three: [$(given b2)] $(first "$T/start.b2")"
echo "start: green (b1's hook start shows m3-one and m3-two, given to it by name, and nothing of b2's; b2's shows m3-three alone)"

# refused: the seat without the grant, by name; tasks.assign stands as it was
b b2 give2 tasks.dispatch "$TABLE" "{\"gives\":[{\"task\":\"$TK\",\"to\":\"$P2\"}]}"
refused_as give2 grant.missing_power || red "b2's tasks.dispatch, without the grant, was not refused grant.missing_power: $(first "$T/give2.err" "$T/give2")"
grep -qF -- tasks.dispatch "$T/give2" "$T/give2.err" || red "the refusal of b2's dispatch does not name tasks.dispatch: $(first "$T/give2.err" "$T/give2")"
b look assignk tasks.assign "$TABLE" "{\"task\":\"$TK\",\"to\":\"$P2\"}"
refused_as assignk tasks.not_owner || red "look's plain tasks.assign of m3-kept, which it does not own, was not refused tasks.not_owner: $(first "$T/assignk.err" "$T/assignk")"
[ "$(state_of "$TK")" = "Open " ] || red "m3-kept does not read Open after the refusals: $(first "$T/get.$TK")"
echo "refused: green (b2, without the grant, refused grant.missing_power naming tasks.dispatch; look's plain tasks.assign of a row it does not own refused tasks.not_owner; m3-kept stays Open)"

# hand-in: each builder takes its own and hands each in on its own branch; b2's take of b1's row is refused by name
b b2 take21 tasks.take "$TABLE" "{\"task\":\"$T1\"}"
refused_as take21 tasks.not_assignee && grep -qF -- "$P1" "$T/take21" "$T/take21.err" \
  || red "b2's take of m3-one, given to b1, was not refused tasks.not_assignee naming b1: $(first "$T/take21.err" "$T/take21")"
hand() { b "$1" "hand.$2" program.hand_in "$TABLE" "{\"work\":\"$2\",\"repo\":\"$T/repo\",\"branch\":\"$3\",\"head\":\"0123456789abcdef0123456789abcdef01234567\"}"; }
for t in "b1 $T1 row/m3-one" "b1 $T2 row/m3-two" "b2 $T3 row/m3-three"; do
  set -- $t
  b "$1" "take.$2" tasks.take "$TABLE" "{\"task\":\"$2\"}" && isdone "take.$2" || red "$1's take of ${2:0:12}, given to it: $(first "$T/take.$2.err" "$T/take.$2")"
  hand "$1" "$2" "$3"
  [ "$(jget "$T/hand.$2" reads)" = handed-in ] || red "$1's hand-in of ${2:0:12} on $3 does not read handed-in: $(first "$T/hand.$2.err" "$T/hand.$2")"
done
echo "hand-in: green (b1 took and handed in m3-one and m3-two, b2 m3-three, each on its own branch; b2's take of b1's row refused tasks.not_assignee, naming b1)"

# read: the dispatcher reads each hand-in on its row
for t in "$T1 $P1 row/m3-one" "$T2 $P1 row/m3-two" "$T3 $P2 row/m3-three"; do
  set -- $t
  b look "landing.$1" program.landing "$TABLE" "\"$1\"" || red "look's program.landing of ${1:0:12}: $(first "$T/landing.$1.err" "$T/landing.$1")"
  [ "$(jget "$T/landing.$1" reads)" = handed-in ] && [ "$(jget "$T/landing.$1" handed_in_by)" = "$2" ] && [ "$(jget "$T/landing.$1" branch)" = "$3" ] \
    || red "look does not read ${1:0:12} handed in by ${2:0:12} on $3: $(first "$T/landing.$1")"
done
echo "read: green (look read on each row its hand-in: m3-one and m3-two by b1, m3-three by b2, each on its own branch)"

echo "dispatch many: green (three rows given by a granted seat in one act, each shown to its builder only, the seat without the grant refused by name, each hand-in read back on its row)"
