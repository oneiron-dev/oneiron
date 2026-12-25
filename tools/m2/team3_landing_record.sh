#!/usr/bin/env bash
# team3_landing_record.sh: read the record of a real scratch program.land and its target.
#   bash tools/m2/team3_landing_record.sh replace|build|after
# replace: re-hand in under the same work id while the first transport is in flight.
# build: two original trees build; test the independent build of the published tree.
# after: check what the landed record tells the Owner about the after command and grade.
# A disposable vault and local Git transport; M1_PROGRAM names the staged oneiron, else this tree's is built (tools/m1/trees_program.py).
set -uo pipefail
usage() { sed -n '2,${/^#/!q;p}' "$0"; exit 2; }
[ $# -eq 1 ] || usage
here=$(cd "$(dirname "$0")/../review" && pwd)
case "$1" in
  replace) exec python3 -IB "$here/team3_handin_in_flight.py" HandInInFlight.test_the_standing_record_does_not_claim_the_replacement_and_the_retry_lands_it ;;
  build) exec python3 -IB "$here/team3_landing_guard_build.py" GuardBuild.test_the_inside_landing_does_not_publish_a_merged_tree_that_fails_the_workspace_build ;;
  after) exec python3 -IB "$here/team3_landing_after_grade.py" AfterAndGrade.test_the_actual_landing_record_carries_the_after_and_the_grade_that_are_wired ;;
  *) usage ;;
esac
