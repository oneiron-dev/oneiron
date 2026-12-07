#!/usr/bin/env bash
# landing_green_closed.sh: THE LANDING WRAPPER READS GREEN ONLY WHEN ITS ROW IS CLOSED (row t16-landing-green-closed; the
# batch read of the TEAM, finding TEAM-16). lane_land of tools/m2/lane.sh, once the landing reads landed, is green only
# when the row's task is finished there by the builder that holds it (taken or blocked), or reads Done already; a row in
# any other state (open, held by another, failed, cancelled, ...) is said by its state, the table is exported all the
# same (TEAM-15) and the answer is red.
#   bash tools/m2/landing_green_closed.sh
# First the finding's booked check, as written: tools/review/test_team_landing.py
# AfterLanding.test_a_landing_whose_task_was_not_taken_does_not_read_green, and TEAM-15's beside it in the same class
# (the real lane_land, inert door replies). Then the same wrapper with the same inert replies (no vault, no program, no
# push: no vault of its own is needed, the door's replies are scripted, and no standing vault is touched) on each state:
#  1. Open: no finish, exported once, red, the line names the state;
#  2. Taken by another person: no finish, exported once, red, the line names the holder;
#  3. Failed and 4. Cancelled: no finish, exported once, red;
#  5. the control, Taken by the builder: finished once, exported once, green, "its row is done";
#  6. Blocked by the builder: finished once, exported once, green;
#  7. Done already: no finish, exported once, green, "its row was done already";
#  8. Taken by the builder and its finish refused: exported once, red (TEAM-15's path, still red).
# One line: "landing_green_closed: green (...)" or "landing_green_closed: red: <the first answer not expected>".
# Exit 0 green, 1 red, 2 usage.
set -uo pipefail
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
ROOT=$(cd "$HERE/../.." && pwd)
[ $# -eq 0 ] || { sed -n '2,${/^#/!q;p}' "$0"; exit 2; }
exec < /dev/null
T=$(mktemp -d /tmp/m2-land-closed.XXXXXX)
trap 'rm -rf "$T"' EXIT
red() { echo "landing_green_closed: red: $*"; exit 1; }

# the booked check reads CARGO_TARGET_DIR when it is loaded (its Landing class runs the program); AfterLanding does not
( cd "$ROOT" && CARGO_TARGET_DIR=${CARGO_TARGET_DIR:-$ROOT/target} python3 -IB tools/review/test_team_landing.py \
    AfterLanding.test_a_landing_whose_task_was_not_taken_does_not_read_green \
    AfterLanding.test_the_table_is_exported_after_a_landing_even_when_the_finish_is_refused ) > "$T/booked" 2>&1 \
  || red "the booked check of TEAM-16 (or TEAM-15's beside it) fails: $(grep -m1 -E '^(AssertionError|[A-Za-z]*Error)' "$T/booked" | cut -c1-300)"

# lane <task json> <finish rc>: lane_land with inert door replies, the landing read landed; prints
# "rc=<> finish=<> export=<> why=<>"
lane() {
  env -i PATH=/usr/bin:/bin HOME="$T" TASK_JSON="$1" FINISH_RC="$2" bash -c '
cd "$0" || exit 9
set -uo pipefail
. tools/m2/lane.sh
T=$(mktemp -d); WHY=""; FINISH=0; EXPORT=0
attached() { LEAD=personA; return 0; }
table_place() { TABLE=place1; return 0; }
lane_export() { EXPORT=$((EXPORT+1)); EXPORTED=dest; EXPORT_ROWS=3; return 0; }
lead_a() {
  case "$2" in
    program.land) printf "{\"reads\":\"landing\",\"state\":\"Landing\"}\n" ;;
    program.landing) printf "{\"reads\":\"landed\",\"commit\":\"c0ffee\",\"branch\":\"row/x\",\"scan\":\"0 hits\"}\n" ;;
    tasks.finish) FINISH=$((FINISH+1)); [ "$FINISH_RC" = 0 ] || { echo "tasks.not_holder: the task is held by personA" >&2; return "$FINISH_RC"; }
      printf "{\"answer\":\"done\"}\n" ;;
    *) echo "unexpected lead_a $*" >&2; return 3 ;;
  esac
}
oa() {
  case "$2" in
    tasks.get) printf "%s\n" "$TASK_JSON" ;;
    *) echo "unexpected oa $*" >&2; return 3 ;;
  esac
}
M2_LAND_SECS=3 lane_land engine work1 main remote private > /dev/null 2> "$T/stderr"
rc=$?
rm -rf "$T"
printf "rc=%s finish=%s export=%s why=%s\n" "$rc" "$FINISH" "$EXPORT" "$WHY"
' "$ROOT" 2>&1 | tail -1
}
# want <name> <task json> <finish rc> <rc finish export> <a word the why holds>
want() {
  local name=$1 got have
  got=$(lane "$2" "$3")
  have=$(printf '%s' "$got" | sed -E 's/^rc=([^ ]*) finish=([^ ]*) export=([^ ]*) why=.*/\1 \2 \3/')
  [ "$have" = "$4" ] || red "$name: rc, finish, export read '$have', not '$4': $got"
  case "$got" in *"$5"*) ;; *) red "$name: the line does not name '$5': $got" ;; esac
  case "$got" in *"work1 landed at c0ffee from row/x"*"the table exported whole to dest (3 rows)"*) ;;
    *) red "$name: the line does not say the landing and the export: $got" ;; esac
}
want "an open row" '{"output":{"state":"Open","holder":null}}' 0 "1 0 1" "ITS ROW IS NOT DONE: the row work1 reads Open, not taken by engine"
want "a row taken by another" '{"output":{"state":"Taken","holder":"personB"}}' 0 "1 0 1" "ITS ROW IS NOT DONE: the row work1 reads Taken held by personB"
want "a failed row" '{"output":{"state":"Failed","holder":null}}' 0 "1 0 1" "ITS ROW IS NOT DONE: the row work1 reads Failed"
want "a cancelled row" '{"output":{"state":"Cancelled","holder":null}}' 0 "1 0 1" "ITS ROW IS NOT DONE: the row work1 reads Cancelled"
want "the control, the row taken and finished" '{"output":{"state":"Taken","holder":"personA"}}' 0 "0 1 1" "its row is done; the table exported"
want "a row blocked by the builder, finished" '{"output":{"state":"Blocked","holder":"personA"}}' 0 "0 1 1" "its row is done; the table exported"
want "a row done already" '{"output":{"state":"Done","holder":null}}' 0 "0 0 1" "its row was done already; the table exported"
want "the finish refused" '{"output":{"state":"Taken","holder":"personA"}}' 1 "1 1 1" "ITS ROW IS NOT DONE: tasks.finish of work1 as engine gave exit 1"
echo "landing_green_closed: green (the booked check of TEAM-16 as written, TEAM-15's beside it; a landed row that is open, held by another, failed or cancelled is exported and reads red by its state, nothing finished; taken or blocked by the builder it is finished and reads green; done already it reads green; a refused finish reads red)"
