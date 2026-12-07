#!/usr/bin/env bash
# landing_held_finish.sh: A LANDED ROW WHOSE FINISH THE GATE HELD READS "ITS ROW IS DONE" AND GREEN
# tools/m2/lane.sh:549-551 finishes the landed row with the builder's key and takes the call's exit alone as the row's
# close: `ask ... tasks.finish ... && line="$line; its row is done"`. A Gate answer of Held is a successful call: the door
# prints {"answer":"held","held":...} and exits 0 (hosts/node/src/door.rs:428-434; core-gate CallAnswer::Held, host.rs:17).
# The task then stands as it was (Taken by the builder) and the wrapper returns 0. The import path in the same file
# already distinguishes the two (lane.sh:245-253, made(): answer done is made, held is pending and not recorded), so a
# held finish at the landing is the one path that turns a pending act into "done".
# This test runs the real lane_land with inert door replies (no vault, no binary, no push): the landing reads landed, the
# row is Taken by its builder, and tasks.finish answers held with exit 0. Green when the wrapper does not read green and
# does not say the row is done.
# One line: "landing_held_finish: green (...)" or "landing_held_finish: red: <...>". Exit 0, 1, 2.
set -uo pipefail
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
ROOT=$(cd "$HERE/../.." && pwd)
[ $# -eq 0 ] || { sed -n '2,14p' "$0"; exit 2; }
exec < /dev/null
T=$(mktemp -d /tmp/m2-held-finish.XXXXXX)
trap 'rm -rf "$T"' EXIT
red() { echo "landing_held_finish: red: $*"; exit 1; }

# the stub is faithful to the door: a held call exits 0 with answer held
grep -q '"answer": "held"' "$ROOT/hosts/node/src/door.rs" || red "hosts/node/src/door.rs no longer prints a held call as answer held (the check is stale)"
grep -q 'Held { held' "$ROOT/core/core-gate/src/host.rs" || red "core-gate's CallAnswer::Held is gone (the check is stale)"

got=$( cd "$ROOT" && env -i PATH=/usr/bin:/bin HOME="$T" bash -c '
cd "$0" || exit 9
set -uo pipefail
. tools/m2/lane.sh
T=$(mktemp -d); trap "rm -rf $T" EXIT
WHY=""; FINISH=0; EXPORT=0
attached() { LEAD=personA; return 0; }
table_place() { TABLE=place1; return 0; }
lane_export() { EXPORT=$((EXPORT+1)); EXPORTED=dest; EXPORT_ROWS=3; return 0; }
lead_a() {
  case "$2" in
    program.land) printf "{\"reads\":\"landing\",\"state\":\"Landing\"}\n" ;;
    program.landing) printf "{\"reads\":\"landed\",\"commit\":\"0123456789abcdef0123456789abcdef01234567\",\"branch\":\"row/x\",\"scan\":\"ran before the push: 0 hits\"}\n" ;;
    tasks.finish) FINISH=$((FINISH+1)); printf "{\"answer\":\"held\",\"held\":\"the vault asks the Owner before the row closes\"}\n" ;;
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
printf "rc=%s finish=%s export=%s why=%s\n" "$?" "$FINISH" "$EXPORT" "$WHY"
' "$ROOT" 2> "$T/harness.err" ) || red "the harness did not run: $(head -c 300 "$T/harness.err")"
line=$(printf '%s' "$got" | tail -1)
rc=${line%% *}; rc=${rc#rc=}
case "$line" in
  *"its row is done"*) red "the finish answered held (the row stays Taken) and the landing still says 'its row is done': $line (lane.sh:549-551)";;
esac
[ "$rc" != 0 ] || red "the finish answered held (the row stays Taken) and the landing still read green: $line (lane.sh:549-551, 561-562)"
echo "landing_held_finish: green (a held finish is not read as the row's close)"
