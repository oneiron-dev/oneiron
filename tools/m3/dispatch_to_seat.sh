#!/usr/bin/env bash
# dispatch_to_seat.sh: A BUILD TASK IS DISPATCHED TO A SEATED BUILDER AND ITS HAND-IN COMES BACK ON THE TASK'S ROW (row
# m3-dispatch-to-seat). Its OWN scratch vault on A (this machine) and B (a second host on this machine; no ssh), two
# builders attached as the lane attaches one (tools/m2/lane.sh: each a place of its own and its room there, and a member
# at the table's place), no unit, no lane or trial folder, no key printed. The dispatcher is the vault's Owner at A's
# door, who owns the table's rows. A table of two open rows is imported (lane.sh import): the row m3-given and the row
# m3-first-come.
#   dispatch  the dispatcher names builder one by its name (the roster note "lane builder b1 is the person ...") and
#             gives it m3-given through the door (tasks.assign): it reads Assigned to b1's person;
#   start     b1's hook start (its own place and room, the table's place as --table) shows the task given to it by
#             name; b2's does not;
#   refused   b2's claim of m3-given (tasks.take, and tasks.accept) is refused tasks.not_assignee, by name; b2 takes
#             m3-first-come, given to nobody, first come as before;
#   claim     b1 claims m3-given with a take (the lane's claim): Taken, held by b1;
#   plan      b1 notes its plan at its own place, about the task;
#   hand-in   a hand-in of m3-given by b2, who did not claim it, is refused program.not_the_holder (TEAM-21, asserted
#             only) and so is b2's finish (tasks.not_holder); b1 hands it in with a branch name and notes a result line;
#   read      the dispatcher reads on the row: the claim (holder), the plan and the result line (notes about the task)
#             and the hand-in (program.landing: handed-in, its branch), each by b1's person.
# With no M1_PROGRAM it builds this tree's program first (cargo).
#   [M1_PROGRAM=<oneiron>] bash tools/m3/dispatch_to_seat.sh [--keep]
# One line a case, then the last line: "dispatch to seat: green (...)" or "dispatch to seat: red, <first unexpected
# answer>"; exit 0, 1, 2 (an argument other than --keep: this usage).
# M3 piece: 5
set -uo pipefail
here=$(cd "$(dirname "$0")" && pwd); m2=$(cd "$here/../m2" && pwd)
eval "$(sed -e '/^team_claim_dep() {/,$d' -e "s|^HERE=.*|HERE=$m2|" "$m2/team_claim_dep.sh")"
red() { echo "dispatch to seat: red, $1"; exit 1; }
build || red "$WHY"
need_a && need_pack tasks && need_pack program && need_pack notes && need_pack talk && need_b || red "$WHY"
PA=$M1_PROGRAM; DOOR_A=$T/a.keys/door; PB=$TB/o; DOOR_B=$TB/b.keys/door; FA=$T; SEAT_A=$T/a.seat; SEAT_B=$TB/b.seat
lane_builder b1 || red "b1 was not attached: $WHY"
lane_builder b2 || red "b2 was not attached: $WHY"
rec() { sed -n "s/^$2=//p" "$FA/lead-$1.made" | head -1; }
P1=$(person_of b1); P2=$(person_of b2)
[ -n "$P1" ] && [ -n "$P2" ] && [ "$P1" != "$P2" ] || red "the two builders have no persons of their own: ${P1:-none}, ${P2:-none}"
[ "$(rec b1 place)" != "$(rec b2 place)" ] && [ "$(rec b1 room)" != "$(rec b2 room)" ] && [ "$(rec b1 place)" != "$TABLE" ] \
  || red "the builders have no place and room of their own apart from the table's"
echo "seated: b1 ${P1:0:12} and b2 ${P2:0:12}, each at a place of its own with its room; the table at ${TABLE:0:12}"

# the table: two open rows
python3 -I - "$T/table.sqlite" <<'PY' || red "the two-row table was not made"
import sqlite3, sys
c = sqlite3.connect(sys.argv[1])
c.execute("create table rows (id text primary key, kind text, position real, steps text, piece text, done_cmd text, done_expect text, "
          "take_first text, depends_on text, state text, claimed_by text, landed_commit text, question text, about text, "
          "default_meanwhile text, answer text)")
for rid, pos, piece in (("m3-given", 1, "the row the dispatcher gives by name"), ("m3-first-come", 2, "the row given to nobody")):
    c.execute("insert into rows values (?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)", (rid, "build", float(pos), "7", piece, "true", "", "", "", "open", "", "", "", "", "", ""))
c.commit()
PY
bash "$m2/lane.sh" rows "$T/table.sqlite" > "$T/rows.json" 2> "$T/rows.err" || red "lane.sh rows did not read the table: $(first "$T/rows.err")"
lane_import b1 "$T/rows.json" || red "the import: $WHY"
TG=$(task_of m3-given); TF=$(task_of m3-first-come)
[ -n "$TG" ] && [ -n "$TF" ] || red "the import recorded no task for m3-given or m3-first-come: $(first "$FA/imported")"

# o <out> <verb> <place> <args>: the Owner's call; b <builder> <out> <verb> <place> <args>: the builder's own
o() { oa call "$2" --place "$3" "$4" > "$T/$1" 2> "$T/$1.err"; }
b() { local who=$1 out=$2; shift 2; as_builder "$who" call "$1" --place "$2" "$3" > "$T/$out" 2> "$T/$out.err"; }
isdone() { [ "$(jget "$T/$1" answer)" = done ]; }
refused_as() { ! isdone "$1" && grep -qF -- "$2" "$T/$1" "$T/$1.err"; }

# dispatch: the builder named b1, its person read from the roster at the table, given the row by name
o roster notes.list "$TABLE" '{"kind":null,"tag":"lane-builder","about":null,"count":null}' || red "notes.list of the roster: $(first "$T/roster.err" "$T/roster")"
named=$(unwrap < "$T/roster" | python3 -I -c 'import json, sys; print(next((n["title"].rsplit(" ", 1)[1] for n in json.load(sys.stdin) if n["title"].startswith("lane builder b1 is the person ")), ""))')
[ "$named" = "$P1" ] || red "the roster at the table does not name b1's person: ${named:-nothing}"
o assign tasks.assign "$TABLE" "{\"task\":\"$TG\",\"to\":\"$named\"}" && isdone assign || red "the dispatcher's tasks.assign of m3-given to b1: $(first "$T/assign.err" "$T/assign")"
o get1 tasks.get "$TABLE" "{\"task\":\"$TG\"}" || red "tasks.get of m3-given: $(first "$T/get1.err")"
[ "$(jget "$T/get1" state)" = Assigned ] && [ "$(jget "$T/get1" assignee)" = "$P1" ] || red "m3-given does not read Assigned to b1 after the dispatch: $(first "$T/get1")"
echo "dispatch: green (the dispatcher named b1, read its person ${P1:0:12} from the roster at the table and gave it m3-given ${TG:0:12}: Assigned)"

# start: b1's hook start shows the task given to it; b2's does not
hs() { ONEIRON_REPLY_VIEW=whole as_builder "$1" hook start --query "what is given to me to build" --place "$(rec "$1" place)" --room "$(rec "$1" room)" --table "$TABLE" > "$T/start.$1" 2> "$T/start.$1.err"; }
hs b1 || red "b1's hook start failed: $(first "$T/start.b1.err")"
grep -qF -- "- task $TG given to you by name at the table, assigned: m3-given" "$T/start.b1" \
  || red "b1's hook start does not show the task given to it: $(first "$T/start.b1" "$T/start.b1.err")"
hs b2 || red "b2's hook start failed: $(first "$T/start.b2.err")"
grep -qF -- "$TG" "$T/start.b2" && red "b2's hook start shows the task given to b1: $(first "$T/start.b2")"
echo "start: green (b1's hook start shows: $(grep -F -- "- task $TG" "$T/start.b1" | cut -c1-140); b2's does not)"

# refused: b2's claim of the row given to b1, by name; the row given to nobody stays first come
b b2 take2 tasks.take "$TABLE" "{\"task\":\"$TG\"}"
refused_as take2 tasks.not_assignee || red "b2's take of the row given to b1 was not refused tasks.not_assignee: $(first "$T/take2.err" "$T/take2")"
grep -qF -- "$P1" "$T/take2" "$T/take2.err" || red "the refusal of b2's take does not name b1's person: $(first "$T/take2.err" "$T/take2")"
b b2 accept2 tasks.accept "$TABLE" "{\"task\":\"$TG\"}"
refused_as accept2 tasks.not_assignee || red "b2's accept of the row given to b1 was not refused tasks.not_assignee: $(first "$T/accept2.err" "$T/accept2")"
b b2 takef tasks.take "$TABLE" "{\"task\":\"$TF\"}" && isdone takef || red "b2's take of m3-first-come, given to nobody: $(first "$T/takef.err" "$T/takef")"
echo "refused: green (b2's take and accept of m3-given refused tasks.not_assignee, naming b1; b2 took m3-first-come, given to nobody, first come)"

# claim: b1 takes the row given to it
b b1 take1 tasks.take "$TABLE" "{\"task\":\"$TG\"}" && isdone take1 || red "b1's take of the row given to it: $(first "$T/take1.err" "$T/take1")"
[ "$(actor "$T/take1")" = "$P1" ] || red "b1's take is not signed by b1's person"
echo "claim: green (b1 took m3-given, signed by ${P1:0:12})"

# plan: b1's own place, about the task
note_args() { python3 -I -c 'import json, sys; print(json.dumps({"kind": sys.argv[1], "title": sys.argv[2], "text": sys.argv[3], "tags": [], "about": [sys.argv[4]],
  "overrides": {"extraction": None, "level": None, "retention": None, "archive_after_days": None}, "source": "Observed", "written_from": [], "origin": None}))' "$@"; }
b b1 plan notes.create "$(rec b1 place)" "$(note_args plan "plan of m3-given" "build the row given to me by name, then hand it in on its branch" "$TG")" && isdone plan \
  || red "b1's plan note: $(first "$T/plan.err" "$T/plan")"
echo "plan: green (b1 noted its plan $(jget "$T/plan" note | cut -c1-12) at its own place, about m3-given)"

# hand-in: by b2, who did not claim it, refused; by b1, with its branch and a result line
hand() { b "$1" "$2" program.hand_in "$TABLE" "{\"work\":\"$TG\",\"repo\":\"$T/repo\",\"branch\":\"$3\",\"head\":\"0123456789abcdef0123456789abcdef01234567\"}"; }
hand b2 hand2 row/m3-given-by-b2
[ "$(jget "$T/hand2" reads)" != handed-in ] && grep -qF program.not_the_holder "$T/hand2" "$T/hand2.err" \
  || red "b2's hand-in of the row b1 claimed was not refused program.not_the_holder: $(first "$T/hand2.err" "$T/hand2")"
b b2 finish2 tasks.finish "$TABLE" "{\"task\":\"$TG\",\"attempt\":null,\"result\":\"not mine\",\"behind\":null,\"judged\":null}"
refused_as finish2 tasks.not_holder || red "b2's finish of the row b1 claimed was not refused tasks.not_holder: $(first "$T/finish2.err" "$T/finish2")"
hand b1 hand1 row/m3-given
[ "$(jget "$T/hand1" reads)" = handed-in ] || red "b1's hand-in of m3-given does not read handed-in: $(first "$T/hand1.err" "$T/hand1")"
b b1 result notes.create "$(rec b1 place)" "$(note_args result "result of m3-given" "handed in on row/m3-given: the row given to me is built" "$TG")" && isdone result \
  || red "b1's result line: $(first "$T/result.err" "$T/result")"
echo "hand-in: green (b2's hand-in refused program.not_the_holder and its finish tasks.not_holder; b1 handed in row/m3-given and noted its result line)"

# read: the dispatcher reads claim, plan, result line and hand-in on the row
o get2 tasks.get "$TABLE" "{\"task\":\"$TG\"}" || red "the dispatcher's tasks.get of m3-given: $(first "$T/get2.err")"
[ "$(jget "$T/get2" state)" = Taken ] && [ "$(jget "$T/get2" holder)" = "$P1" ] || red "the dispatcher does not read m3-given Taken, held by b1: $(first "$T/get2")"
o about notes.list "$(rec b1 place)" "{\"kind\":null,\"tag\":null,\"about\":\"$TG\",\"count\":null}" || red "the dispatcher's notes.list about m3-given: $(first "$T/about.err" "$T/about")"
by_kind=$(unwrap < "$T/about" | python3 -I -c 'import json, sys; ns = json.load(sys.stdin); print(" ".join(sorted(n["kind"] for n in ns if n["writer"] == sys.argv[1] and sys.argv[2] in n["about"])))' "$P1" "$TG")
[ "$by_kind" = "plan result" ] || red "the dispatcher does not read b1's plan and result line about m3-given: kinds by b1 [$by_kind]: $(first "$T/about")"
o landing program.landing "$TABLE" "\"$TG\"" || red "the dispatcher's program.landing of m3-given: $(first "$T/landing.err" "$T/landing")"
[ "$(jget "$T/landing" reads)" = handed-in ] && [ "$(jget "$T/landing" handed_in_by)" = "$P1" ] && [ "$(jget "$T/landing" branch)" = row/m3-given ] \
  || red "the dispatcher does not read the hand-in of m3-given by b1 on row/m3-given: $(first "$T/landing")"
echo "read: green (the dispatcher read on m3-given: Taken, held by b1; b1's plan and result line about it; handed in by b1 on row/m3-given)"

echo "dispatch to seat: green (the task given by name was shown at hook start, claimed, planned and handed in by that builder and read by the dispatcher on its row; the other builder's claim and a hand-in by a non-claimant were refused by name)"
