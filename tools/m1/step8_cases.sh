#!/usr/bin/env bash
# step8_cases.sh: the rule of step 8 (two_machines.sh, step8) against records made up here, each in a folder of its own under
# /tmp with a `sleep` as the run's process. The record of a real day run is never read or touched. One line a case; exit 0
# when every case gave the colour and the words it should.
#   bash tools/m1/step8_cases.sh
set -uo pipefail
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
D=$(mktemp -d /tmp/m1-step8.XXXXXX); sleep 600 & RUN=$!
trap 'kill $RUN 2>/dev/null; rm -rf "$D"' EXIT
bad=0
# record <began, minutes ago> <hours> <rounds> [the round that failed]: a log as day.sh writes it, a round every 300 s
record() {
  local t0=$(( $(date +%s) - $1 * 60 )) n
  rm -f "$D/result" "$D/pid"; echo abc1234567 > "$D/commit"
  echo "$(date -d @$t0 '+%F %T') up: vault 01, A machine 01, B machine 02 on b; $2 h, a round every 300 s; the program of commit abc1234567 (sha256 0)" > "$D/day.log"
  for n in $(seq 1 "$3"); do
    echo "$(date -d @$(( t0 + 1 + (n - 1) * 300 )) '+%F %T') round $n of $(( $2 * 12 )): A ok; B $( [ "$n" = "${4:-}" ] && echo "fail: notes.find on B did not find it" || echo ok )" >> "$D/day.log"
  done
}
# expect <the case> <green|red> <words of the line>
expect() {
  local line; line=$(M1_CONFIG=/dev/null M1_DAY_DIR=$D M1_PROGRAM=/bin/false bash "$HERE/two_machines.sh" --steps 8 2> /dev/null)
  if [[ "$line" == "step 8 $2: "* ]] && [[ "$line" == *"$3"* ]]; then echo "ok: $1: $line"; else echo "NOT: $1: wanted $2 with \"$3\", got: $line"; bad=1; fi
}
record 61 24 13;    echo $RUN > "$D/pid"; expect "under way, 61 min, 13 clean rounds" green "clean for 1 h or more (round 13 of 288, 0 failed), by the owner's ruling of 7 Dec 2026"
record 41 24 9;     echo $RUN > "$D/pid"; expect "under way, 41 min" red "not yet for 1 h (round 9 of 288, 0 failed"
record 601 24 121 7; echo $RUN > "$D/pid"; expect "under way, 10 h, round 7 failed" red "a round of it failed: round 7 of 288: A ok; B fail"
record 61 24 13 13; echo $RUN > "$D/pid"; expect "under way, the last round failed" red "a round of it failed: round 13 of 288"
record 61 2 13;     echo $RUN > "$D/pid"; expect "under way, a run of 2 h" red "not the day (24 h)"
record 121 24 13;   echo $RUN > "$D/pid"; expect "under way, its rounds stopped an hour ago" red "rounds stopped coming"
record 61 24 13;    expect "its process gone, no result" red "ended early"
record 61 24 13;    echo $RUN > "$D/pid"; rm "$D/commit"; sed -i 's/; the program of commit.*//' "$D/day.log"
expect "under way, 61 min, a record that names no build" red "names no build"
record 61 24 13;    echo $RUN > "$D/pid"; sed -i 's/ on b; / on this machine; /' "$D/day.log"
expect "under way, 61 min, both hosts on one machine" red "ON THIS MACHINE"
record 1441 24 288; rm "$D/commit"; sed -i 's/; the program of commit.*//' "$D/day.log"; echo "green: 288 rounds over 24 h on A and on b" > "$D/result"
expect "finished, 24 h green, a record that names no build" red "names no build"
record 1441 24 288; echo "green: 288 rounds over 24 h on A and on b, every notes.create and notes.find done; the program of commit abc1234567" > "$D/result"
expect "finished, 24 h green" green "288 rounds over 24 h"
record 61 1 12;     echo "green: 12 rounds over 1 h on A and on b; the program of commit abc1234567" > "$D/result"
expect "finished, 1 h green" red "is not the day (24 h)"
record 1441 24 288 5; echo "red: 1 of 576 rounds failed; the first: round 5 of 288: A ok; B fail; the program of commit abc1234567" > "$D/result"
expect "finished, a round failed" red "1 of 576 rounds failed"
exit $bad
