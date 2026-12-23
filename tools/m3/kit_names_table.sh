#!/usr/bin/env bash
# kit_names_table.sh: A SEAT STARTED FROM ITS KIT SEES THE ROWS GIVEN TO IT BY NAME (row m3-kit-names-the-table; q67).
# Its OWN scratch vault on A (this machine) and B (a second host on this machine; no ssh), two builders attached as the
# lane attaches one (tools/m2/lane.sh: each a place of its own and its room there, a member at the table's place, its kit
# kept in attach-<builder>.txt) and a company attached as tools/m2/attach.sh attaches one (no table); no unit, no lane or
# trial folder, no key printed. The dispatcher is the vault's Owner at A's door. A table of two open rows is imported
# (lane.sh import): m3-given and m3-first-come.
#   kit       b1's printed kit carries the table's place in the hooks' variables (ONEIRON_TABLE in its export line, the
#             same place the lane's record names) and its hook line 1 names no --table; the company's kit has no
#             ONEIRON_TABLE;
#   dispatch  the dispatcher gives m3-given to b1 by its person (tasks.assign): it reads Assigned to b1;
#   start     b1's hook start, run from its printed kit alone (the export line, then hook line 1, in bash under env -i:
#             no --table and no ONEIRON_TABLE set by this check), shows "- task <m3-given> given to you by name at the
#             table, assigned: m3-given"; b2's, from its own kit alone, shows no task given by name;
#   cause     b1's same lines with the kit's ONEIRON_TABLE unset show no task given by name (what the kit carries is the
#             cause);
#   wins      a third row, m3-own, imported at b1's own place and given to b1 there: b1's same lines with --table
#             naming that place, and with an ONEIRON_TABLE set after the kit's line to it, show m3-own and not m3-given:
#             --table and ONEIRON_TABLE still win.
# With no M1_PROGRAM it builds this tree's program first (cargo).
#   [M1_PROGRAM=<oneiron>] bash tools/m3/kit_names_table.sh [--keep]
# One line a case, then the last line: "kit names the table: green: the row given by name was shown at hook start from
# the kit alone (...)" or "kit names the table: red, <first unexpected answer>"; exit 0, 1, 2 (an argument other than
# --keep: this usage).
# M3 piece: 5
set -uo pipefail
here=$(cd "$(dirname "$0")" && pwd); m2=$(cd "$here/../m2" && pwd)
eval "$(sed -e '/^team_claim_dep() {/,$d' -e "s|^HERE=.*|HERE=$m2|" "$m2/team_claim_dep.sh")"
red() { echo "kit names the table: red, $1"; exit 1; }
build || red "$WHY"
need_a && need_pack tasks && need_pack program && need_pack notes && need_pack talk && need_b || red "$WHY"
PA=$M1_PROGRAM; DOOR_A=$T/a.keys/door; PB=$TB/o; DOOR_B=$TB/b.keys/door; FA=$T; SEAT_A=$T/a.seat; SEAT_B=$TB/b.seat
lane_builder b1 || red "b1 was not attached: $WHY"
lane_builder b2 || red "b2 was not attached: $WHY"
attach co && kit co > "$T/kit.co" || red "the company co was not attached, or its kit not printed: $WHY"
rec() { sed -n "s/^$2=//p" "$FA/lead-$1.made" | head -1; }
P1=$(person_of b1); P2=$(person_of b2)
[ -n "$P1" ] && [ -n "$P2" ] && [ "$P1" != "$P2" ] || red "the two builders have no persons of their own: ${P1:-none}, ${P2:-none}"
[ "$(rec b1 table)" = "$TABLE" ] && [ "$(rec b2 table)" = "$TABLE" ] && [ "$(rec b1 place)" != "$TABLE" ] \
  || red "the builders' records do not name the table's place ${TABLE:0:16} apart from their own"
echo "seated: b1 ${P1:0:12} and b2 ${P2:0:12}, each at a place of its own with its room; the table at ${TABLE:0:16}; the company co, no table"

# kit: the export line of each kit and its hook line 1, as the kit printed them
four_of() { grep -m1 '^export ONEIRON_DOOR=' "$1"; }
h1_of() { grep -F -- ' hook start --query ' "$1" | grep -v -F -- 'ssh -o BatchMode' | head -1; }
var_of() { python3 -I -c 'import shlex, sys; print(dict(w.split("=", 1) for w in shlex.split(sys.argv[1][len("export "):])).get(sys.argv[2], ""))' "$1" "$2"; }
for b in b1 b2; do
  k=$FA/attach-$b.txt
  [ -s "$k" ] || red "no kit of $b was kept beside the vault"
  [ -n "$(four_of "$k")" ] && [ -n "$(h1_of "$k")" ] || red "$b's kit prints no export line or no hook line 1: $(first "$k")"
  [ "$(var_of "$(four_of "$k")" ONEIRON_TABLE)" = "$TABLE" ] || red "$b's kit does not carry the table's place in the hooks' variables: $(four_of "$k" | cut -c1-300)"
  ! grep -q -e '--table' <<< "$(h1_of "$k")" || red "$b's hook line 1 names --table: $(h1_of "$k")"
done
[ -n "$(four_of "$T/kit.co")" ] || red "the company's kit prints no export line: $(first "$T/kit.co")"
[ -z "$(var_of "$(four_of "$T/kit.co")" ONEIRON_TABLE)" ] || red "the company's kit, with no table, carries an ONEIRON_TABLE: $(four_of "$T/kit.co" | cut -c1-300)"
echo "kit: green (b1's and b2's kits carry ONEIRON_TABLE, the table's place, in the hooks' export line, and their hook line 1 names no --table; the company's kit has none)"

# the table: two open rows; a third, m3-own, is imported at b1's own place (for the case wins)
mk_rows() {
  python3 -I - "$@" <<'PY'
import sqlite3, sys
c = sqlite3.connect(sys.argv[1])
c.execute("create table rows (id text primary key, kind text, position real, steps text, piece text, done_cmd text, done_expect text, "
          "take_first text, depends_on text, state text, claimed_by text, landed_commit text, question text, about text, "
          "default_meanwhile text, answer text)")
for pos, rid in enumerate(sys.argv[2:], 1):
    c.execute("insert into rows values (?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)", (rid, "build", float(pos), "7", "the row " + rid, "true", "", "", "", "open", "", "", "", "", "", ""))
c.commit()
PY
}
mk_rows "$T/table.sqlite" m3-given m3-first-come && mk_rows "$T/own.sqlite" m3-own || red "the tables were not made"
bash "$m2/lane.sh" rows "$T/table.sqlite" > "$T/rows.json" 2> "$T/rows.err" || red "lane.sh rows did not read the table: $(first "$T/rows.err")"
lane_import b1 "$T/rows.json" || red "the import: $WHY"
TG=$(task_of m3-given); TF=$(task_of m3-first-come)
[ -n "$TG" ] && [ -n "$TF" ] || red "the import recorded no task for m3-given or m3-first-come: $(first "$FA/imported")"

# dispatch: the Owner gives m3-given to b1 by its person
o() { oa call "$2" --place "$3" "$4" > "$T/$1" 2> "$T/$1.err"; }
o assign tasks.assign "$TABLE" "{\"task\":\"$TG\",\"to\":\"$P1\"}" && [ "$(jget "$T/assign" answer)" = done ] \
  || red "the dispatcher's tasks.assign of m3-given to b1: $(first "$T/assign.err" "$T/assign")"
o get1 tasks.get "$TABLE" "{\"task\":\"$TG\"}" || red "tasks.get of m3-given: $(first "$T/get1.err")"
[ "$(jget "$T/get1" state)" = Assigned ] && [ "$(jget "$T/get1" assignee)" = "$P1" ] || red "m3-given does not read Assigned to b1 after the dispatch: $(first "$T/get1")"
OWN=$(rec b1 place)
bash "$m2/lane.sh" rows "$T/own.sqlite" > "$T/own.json" 2> "$T/own.err" || red "lane.sh rows did not read the second table: $(first "$T/own.err")"
TABLE=$OWN lane_import b1 "$T/own.json" || red "the import of m3-own at b1's own place: $WHY"
TO=$(task_of m3-own); [ -n "$TO" ] || red "the import recorded no task for m3-own: $(first "$FA/imported")"
o assign2 tasks.assign "$OWN" "{\"task\":\"$TO\",\"to\":\"$P1\"}" && [ "$(jget "$T/assign2" answer)" = done ] \
  || red "the dispatcher's tasks.assign of m3-own to b1 at its own place: $(first "$T/assign2.err" "$T/assign2")"
echo "dispatch: green (the dispatcher gave m3-given ${TG:0:12} to b1 by its person at the table: Assigned; and m3-own ${TO:0:12} at b1's own place, which is no table of the kit's)"

# from_kit <builder> <out> [<shell words after the kit's export line>] [<words after hook line 1>]: the builder's hook
# start from its printed kit alone, in bash with nothing in its environment but PATH; recall.txt in $T/<out>/
TASK="what is given to me to build"
from_kit() {
  local k=$FA/attach-$1.txt
  rm -rf "${T:?}/$2"; mkdir -p "$T/$2"
  ( cd "$T/$2" && timeout 120 env -i PATH=/usr/bin:/bin ONEIRON_REPLY_VIEW=whole bash -c "$(four_of "$k"); ${3:-:}; TASK=$(printf '%q' "$TASK"); $(h1_of "$k") ${4:-}" ) > "$T/$2.out" 2> "$T/$2.err"
}
LINE="- task $TG given to you by name at the table, assigned: m3-given"
from_kit b1 start1 || red "b1's hook line 1 from its kit gave exit $?: $(first "$T/start1.err")"
grep -qxF -- "$LINE" "$T/start1/recall.txt" || red "b1's hook start from its kit alone does not show the row given to it by name: $(first "$T/start1/recall.txt" "$T/start1.err")"
from_kit b2 start2 || red "b2's hook line 1 from its kit gave exit $?: $(first "$T/start2.err")"
! grep -qF -- "given to you by name" "$T/start2/recall.txt" || red "b2's hook start from its kit shows a task given by name: $(grep -m1 -F -- "given to you by name" "$T/start2/recall.txt")"
echo "start: green (b1's hook start from its kit alone, under env -i with no --table and no ONEIRON_TABLE set by this check, shows: $(cut -c1-120 <<< "$LINE"); b2's shows none)"

# cause: the same lines without the kit's ONEIRON_TABLE show none
from_kit b1 cause 'unset ONEIRON_TABLE' || red "b1's hook line 1 with ONEIRON_TABLE unset gave exit $?: $(first "$T/cause.err")"
! grep -qF -- "given to you by name" "$T/cause/recall.txt" || red "b1's hook start with the kit's ONEIRON_TABLE unset still shows a task given by name: the kit's variable is not the cause"
echo "cause: green (b1's same lines with the kit's ONEIRON_TABLE unset show no task given by name)"

# wins: --table, and an ONEIRON_TABLE set after the kit's line, name b1's own place: each shows m3-own, given there, and
# not m3-given, given at the kit's table
OWNLINE="- task $TO given to you by name at the table, assigned: m3-own"
from_kit b1 wins1 ':' "--table $(printf '%q' "$OWN")" || red "b1's hook line 1 with --table gave exit $?: $(first "$T/wins1.err")"
grep -qxF -- "$OWNLINE" "$T/wins1/recall.txt" && ! grep -qF -- "$TG" "$T/wins1/recall.txt" \
  || red "b1's hook start from its kit with --table naming its own place does not show m3-own alone: --table does not win: $(first "$T/wins1/recall.txt" "$T/wins1.err")"
from_kit b1 wins2 "export ONEIRON_TABLE=$(printf '%q' "$OWN")" || red "b1's hook line 1 with a later ONEIRON_TABLE gave exit $?: $(first "$T/wins2.err")"
grep -qxF -- "$OWNLINE" "$T/wins2/recall.txt" && ! grep -qF -- "$TG" "$T/wins2/recall.txt" \
  || red "b1's hook start from its kit with ONEIRON_TABLE set after the kit's line to its own place does not show m3-own alone: ONEIRON_TABLE does not win: $(first "$T/wins2/recall.txt" "$T/wins2.err")"
echo "wins: green (with --table, and with an ONEIRON_TABLE set after the kit's line, naming b1's own place, b1's hook start shows m3-own given there and not m3-given)"

echo "kit names the table: green: the row given by name was shown at hook start from the kit alone (b1's kit carries ONEIRON_TABLE; b2, given nothing, shows none; a company's kit carries no table; --table and ONEIRON_TABLE still win)"
