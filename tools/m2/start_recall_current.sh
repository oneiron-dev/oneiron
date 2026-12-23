#!/usr/bin/env bash
# start_recall_current.sh: A START WHOSE WORDS ARE THE ORDER'S FILE NAME STILL RECALLS THE CURRENT WORK (row
# hole-start-recall-current, M2-15 of the batch read of M2; ja-ocr's line of 11:04: the 10:54 start, its words the
# order's file name, left out the two result notes of its newest turn). On ONE machine, its OWN scratch vaults.
#   [M1_PROGRAM=<oneiron>] bash tools/m2/start_recall_current.sh
# With no M1_PROGRAM, the program of this tree is built (cargo build -p host-home --bin oneiron). Two checks, each in a
# fresh vault of its own as the Owner at the door: (1) M2-15's booked check, unchanged
# (tools/review/test_m2_builder.py Builder.test_start_recalls_recent_work_when_filename_only_matches_old_work): an old
# decision whose title is the start's words, then a newer plan, decision and result: `hook start --query ORDER-BATCH-RUN`
# recalls all three newer ones; (2) tools/m2/start_recall_current_client.py: one turn kept with the hook lines writes a
# decision and TWO results that share no word with the start, while an old decision and eight notes hold the file name:
# the next start by the file name recalls the plan, the decision and both results as current, and neither the old
# decision nor a result written before that turn. One line: "start_recall_current: green (...)" or
# "start_recall_current: red (<the first check that failed and what it said>)". Exit 0 green, 1 red, 2 usage.
set -uo pipefail
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
ROOT=$(cd "$HERE/../.." && pwd)
[ $# -eq 0 ] || { sed -n '2,${/^#/!q;p}' "$0"; exit 2; }
exec < /dev/null
T=$(mktemp -d /tmp/m2-start-recall-current.XXXXXX)
trap 'rm -rf "$T"' EXIT
red() { echo "start_recall_current: red ($1)"; exit 1; }
M1_PROGRAM=${M1_PROGRAM:-}
case "$M1_PROGRAM" in ""|/*) ;; *) M1_PROGRAM=$PWD/$M1_PROGRAM ;; esac
if [ -z "$M1_PROGRAM" ]; then
  ( cd "$ROOT" && PATH=$HOME/.cargo/bin:$PATH && cargo build -q -p host-home --bin oneiron ) > "$T/build.log" 2>&1 \
    || red "the program of this tree does not build: $(grep -m1 -E '^error' "$T/build.log" | cut -c1-200)"
  M1_PROGRAM=${CARGO_TARGET_DIR:-$ROOT/target}/debug/oneiron
  case "$M1_PROGRAM" in /*) ;; *) M1_PROGRAM=$ROOT/$M1_PROGRAM ;; esac
fi
[ -x "$M1_PROGRAM" ] || red "no program at $M1_PROGRAM"
# both checks find the program as <CARGO_TARGET_DIR>/debug/oneiron
# both checks hold a start's lines to whole ids, so the program they run is asked for the whole view
mkdir -p "$T/target/debug" && printf '#!/bin/bash\nONEIRON_REPLY_VIEW=whole exec %q "$@"\n' "$M1_PROGRAM" > "$T/target/debug/oneiron" && chmod 755 "$T/target/debug/oneiron"
check() { # check <name> <file> <test>: one unittest, its last lines kept
  ( cd "$ROOT" && CARGO_TARGET_DIR="$T/target" timeout 600 python3 -IB "$2" "$3" ) > "$T/$1.log" 2>&1 \
    || red "$1: $( (grep -m1 -E '^[A-Za-z.]*(Error|Exception|Timeout)' "$T/$1.log" || tail -n 1 "$T/$1.log") | cut -c1-400)"
  echo "passed: $1"
}
check booked tools/review/test_m2_builder.py Builder.test_start_recalls_recent_work_when_filename_only_matches_old_work
check two_results tools/m2/start_recall_current_client.py StartRecallCurrent.test_a_start_by_the_file_name_recalls_every_result_of_the_newest_turn
echo "start_recall_current: green (M2-15's booked check unchanged: the newer plan, decision and result recalled for a start by the file name over an old decision that holds it; a turn's decision and BOTH its results recalled as current by the next start by the file name, over an old decision and eight notes that hold it, and no older result or decision as current)"
