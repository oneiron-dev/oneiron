#!/usr/bin/env bash
# landing_failed_export_green.sh: A LANDED ROW WHOSE TABLE EXPORT FAILED STILL READS GREEN
# PAGE.md 11:33 (M2-03 (b)): "from the switch on, the table is exported to a file outside the vault after every
# landing, so no program can take the only copy". tools/m2/lane.sh:559-562 writes the export's failure on the landing's
# line and then returns 0 when the row was closed: "lane land green: ... THE TABLE'S EXPORT FAILED: ...". A harness reads
# the exit status, not the suffix; the only outside copy is missing and the landing says green. lane_export fails this way
# whenever its destination is unset (lane.sh:479) - which, with the two inputs a builder is handed, is every step-9
# landing (see landing_two_inputs_export.sh).
# This test runs the real lane_land and the real lane_export with inert door replies (no vault, no binary, no push) on
# the ordinary path: the landing reads landed, the row is taken by its builder and finished, and no export destination
# is set. Green when the wrapper does not read green while its table was not written outside the vault.
# One line: "landing_failed_export_green: green (...)" or "landing_failed_export_green: red: <...>". Exit 0, 1, 2.
set -uo pipefail
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
ROOT=$(cd "$HERE/../.." && pwd)
[ $# -eq 0 ] || { sed -n '2,14p' "$0"; exit 2; }
exec < /dev/null
T=$(mktemp -d /tmp/m2-failed-export.XXXXXX)
trap 'rm -rf "$T"' EXIT
red() { echo "landing_failed_export_green: red: $*"; exit 1; }

got=$( cd "$ROOT" && env -i PATH=/usr/bin:/bin HOME="$T" bash -c '
cd "$0" || exit 9
set -uo pipefail
. tools/m2/lane.sh
T=$(mktemp -d); trap "rm -rf $T" EXIT
WHY=""; FINISH=0; FA=""
attached() { LEAD=personA; return 0; }
table_place() { TABLE=place1; return 0; }
lead_a() {
  case "$2" in
    program.land) printf "{\"reads\":\"landing\",\"state\":\"Landing\"}\n" ;;
    program.landing) printf "{\"reads\":\"landed\",\"commit\":\"0123456789abcdef0123456789abcdef01234567\",\"branch\":\"row/x\",\"scan\":\"ran before the push: 0 hits\"}\n" ;;
    tasks.finish) FINISH=$((FINISH+1)); printf "{\"answer\":\"done\"}\n" ;;
    *) echo "unexpected lead_a $*" >&2; return 3 ;;
  esac
}
oa() {
  case "$2" in
    tasks.get) printf "{\"output\":{\"state\":\"Taken\",\"holder\":\"personA\"}}\n" ;;
    *) echo "unexpected oa $*" >&2; return 3 ;;
  esac
}
M2_LAND_SECS=3 lane_land engine work1 main remote private > /dev/null 2> "$T/stderr"
printf "rc=%s finish=%s why=%s\n" "$?" "$FINISH" "$WHY"
' "$ROOT" 2> "$T/harness.err" ) || red "the harness did not run: $(head -c 300 "$T/harness.err")"
line=$(printf '%s' "$got" | tail -1)
case "$line" in
  *"its row is done"*) ;;
  *) red "the landing did not close the row as expected (the check is stale): $line" ;;
esac
# the real lane_export ran and failed for the reason the seat path always gives
case "$line" in
  *"THE TABLE'S EXPORT FAILED: no destination is set"*) ;;
  *) red "the landing's line does not name the failed export by its reason: $line" ;;
esac
rc=${line%% *}; rc=${rc#rc=}
if [ "$rc" = 0 ]; then
  red "the landing closed its row and returned 0 after its only outside copy was not written: $line (lane.sh:559-562; lane_export_to lane.sh:466, no destination lane.sh:479)"
fi
echo "landing_failed_export_green: green (a landing whose table export failed reads red, naming the failed export)"
