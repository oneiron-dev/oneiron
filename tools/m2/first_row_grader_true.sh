#!/usr/bin/env bash
# first_row_grader_true.sh: THE FIRST-ROW GRADER READS THE SHARED TASK AT THE TABLE'S PLACE AND THROUGH EVERY PAGE (row
# t03-04-first-row-grader-true; TEAM-03 and TEAM-04 of the batch read of the team: tools/m2/first_row.sh read the rows at
# the builder's own place, and only the first page of tasks.list).
#   bash tools/m2/first_row_grader_true.sh
# The two booked checks of the batch read, as written: tools/review/test_team_table_read.py
# Table.test_first_row_reads_shared_table_not_turn_place (the grader's own functions, the builder's place apart from the
# table's: the row is found at the table's place) and Table.test_first_row_follows_next (the builder's row on the second
# page: found by following next); each with its control where the places coincide and one page holds the row. They hold
# no vault: the lane's vault and the trial vault are not touched, nothing is called over ssh and no unit is asked.
# One line: "first_row_grader_true: green (...)" or "first_row_grader_true: red: <...>". Exit 0 green, 1 red, 2 usage.
set -uo pipefail
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
ROOT=$(cd "$HERE/../.." && pwd)
[ $# -eq 0 ] || { sed -n '2,${/^#/!q;p}' "$0"; exit 2; }
exec < /dev/null
T=$(mktemp -d /tmp/m2-first-row-grader.XXXXXX)
trap 'rm -rf "$T"' EXIT
WHY=""
check() {
  local t
  for t in Table.test_first_row_reads_shared_table_not_turn_place Table.test_first_row_follows_next; do
    ( cd "$ROOT" && timeout 300 python3 -IB tools/review/test_team_table_read.py "$t" ) > "$T/$t.log" 2>&1 \
      || { WHY="the booked check tools/review/test_team_table_read.py $t failed: $(grep -m1 -E 'Error|FAIL' "$T/$t.log" | cut -c1-240)"; return 1; }
    echo "passed: the booked check tools/review/test_team_table_read.py $t, as written"
  done
}
if check; then echo "first_row_grader_true: green (the booked checks Table.test_first_row_reads_shared_table_not_turn_place and Table.test_first_row_follows_next of tools/review/test_team_table_read.py pass as written: tools/m2/first_row.sh finds the builder's landed row at the table's place, apart from its own, and on the list's second page)"; exit 0; fi
echo "first_row_grader_true: red: ${WHY:-no answer}"; exit 1
