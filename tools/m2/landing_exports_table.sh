#!/usr/bin/env bash
# landing_exports_table.sh: NO LANDED RESULT SKIPS THE TABLE'S EXPORT (row t15-landing-exports-table; the batch read of
# the TEAM, finding TEAM-15). lane_land of tools/m2/lane.sh, once the landing reads landed, exports the table in every
# case, also when the row's read (tasks.get) or its finish (tasks.finish) is refused; the answer is then red, after the
# export, and names the refusal.
#   bash tools/m2/landing_exports_table.sh
# First the finding's booked check, as written: tools/review/test_team_landing.py
# AfterLanding.test_the_table_is_exported_after_a_landing_even_when_the_finish_is_refused (the real lane_land, inert door
# replies). Then the same wrapper with the same inert replies (no vault, no program, no push: a vault of its own is not
# needed, the door's replies are scripted) on four more paths:
#  1. the finish refused: exported once, red, the line names the refusal and the landing;
#  2. the row's read refused: no finish, exported once, red, the line names the refusal;
#  3. the control: the row taken by the builder, its finish done: exported once, green, "its row is done";
#  4. a landing handed back (not landed): no read of the row, no finish, no export, red.
# One line: "landing_exports_table: green (...)" or "landing_exports_table: red: <the first answer not expected>".
# Exit 0 green, 1 red, 2 usage.
set -uo pipefail
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
ROOT=$(cd "$HERE/../.." && pwd)
[ $# -eq 0 ] || { sed -n '2,${/^#/!q;p}' "$0"; exit 2; }
exec < /dev/null
T=$(mktemp -d /tmp/m2-land-export.XXXXXX)
trap 'rm -rf "$T"' EXIT
red() { echo "landing_exports_table: red: $*"; exit 1; }

# the booked check reads CARGO_TARGET_DIR when it is loaded (its Landing class runs the program); AfterLanding does not
( cd "$ROOT" && CARGO_TARGET_DIR=${CARGO_TARGET_DIR:-$ROOT/target} python3 -IB tools/review/test_team_landing.py \
    AfterLanding.test_the_table_is_exported_after_a_landing_even_when_the_finish_is_refused ) > "$T/booked" 2>&1 \
  || red "the booked check of TEAM-15 fails: $(grep -m1 -E '^(AssertionError|[A-Za-z]*Error)' "$T/booked" | cut -c1-300)"
echo "passed: the booked check (test_team_landing.py AfterLanding, the finish refused) exports the table"

# lane <landing reads> <task get rc> <task json> <finish rc>: lane_land with inert door replies; prints
# "rc=<> get=<> finish=<> export=<> why=<>"
lane() {
  env -i PATH=/usr/bin:/bin HOME="$T" LANDING="$1" GET_RC="$2" TASK_JSON="$3" FINISH_RC="$4" bash -c '
cd "$0" || exit 9
set -uo pipefail
. tools/m2/lane.sh
T=$(mktemp -d); WHY=""; GET=0; FINISH=0; EXPORT=0
attached() { LEAD=personA; return 0; }
table_place() { TABLE=place1; return 0; }
lane_export() { EXPORT=$((EXPORT+1)); EXPORTED=dest; EXPORT_ROWS=3; return 0; }
lead_a() {
  case "$2" in
    program.land) printf "{\"reads\":\"landing\",\"state\":\"Landing\"}\n" ;;
    program.landing) printf "{\"reads\":\"%s\",\"commit\":\"c0ffee\",\"branch\":\"row/x\",\"scan\":\"0 hits\",\"files\":[\"README\"]}\n" "$LANDING" ;;
    tasks.finish) FINISH=$((FINISH+1)); [ "$FINISH_RC" = 0 ] || { echo "tasks.not_holder: the task is held by personA" >&2; return "$FINISH_RC"; }
      printf "{\"answer\":\"done\"}\n" ;;
    *) echo "unexpected lead_a $*" >&2; return 3 ;;
  esac
}
oa() {
  case "$2" in
    tasks.get) GET=$((GET+1)); [ "$GET_RC" = 0 ] || { echo "door.unreachable: the door did not answer" >&2; return "$GET_RC"; }
      printf "%s\n" "$TASK_JSON" ;;
    *) echo "unexpected oa $*" >&2; return 3 ;;
  esac
}
M2_LAND_SECS=3 lane_land engine work1 main remote private > /dev/null 2> "$T/stderr"
rc=$?
rm -rf "$T"
printf "rc=%s get=%s finish=%s export=%s why=%s\n" "$rc" "$GET" "$FINISH" "$EXPORT" "$WHY"
' "$ROOT" 2>&1 | tail -1
}
TAKEN='{"output":{"state":"Taken","holder":"personA"}}'
# want <name> <got line> <rc get finish export> <a word the why holds>
want() {
  local name=$1 got=$2 counts=$3 word=$4 have
  have=$(printf '%s' "$got" | sed -E 's/^rc=([^ ]*) get=([^ ]*) finish=([^ ]*) export=([^ ]*) why=.*/\1 \2 \3 \4/')
  [ "$have" = "$counts" ] || red "$name: rc, get, finish, export read '$have', not '$counts': $got"
  case "$got" in *"$word"*) ;; *) red "$name: the line does not name '$word': $got" ;; esac
  echo "passed: $name ($counts)"
}

got=$(lane landed 0 "$TAKEN" 1)
want "the finish refused" "$got" "1 1 1 1" "ITS ROW IS NOT DONE: tasks.finish of work1 as engine gave exit 1: tasks.not_holder"
case "$got" in *"work1 landed at c0ffee from row/x"*"the table exported whole to dest (3 rows)"*) ;; *) red "the finish refused: the line does not say the landing and the export: $got" ;; esac
got=$(lane landed 4 "$TAKEN" 0)
want "the row's read refused" "$got" "1 1 0 1" "ITS ROW IS NOT DONE: tasks.get of work1 at the table's place gave exit 4: door.unreachable"
got=$(lane landed 0 "$TAKEN" 0)
want "the control, the row finished" "$got" "0 1 1 1" "its row is done; the table exported whole to dest (3 rows)"
got=$(lane "handed back" 0 "$TAKEN" 0)
want "a landing handed back" "$got" "1 0 0 0" "the landing of work1 reads handed back"
echo "landing_exports_table: green (the booked check of TEAM-15 as written; a landing whose row's finish or read is refused exports the table once and reads red, naming the refusal; the finished control exports and reads green; a landing handed back exports nothing)"
