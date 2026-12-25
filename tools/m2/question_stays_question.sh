#!/usr/bin/env bash
# question_stays_question.sh: AN ANSWERED QUESTION STAYS AN ANSWERED QUESTION AND NEVER BECOMES A CLOSED BUILD ROW
# (row t13-question-stays-question; the batch read of the TEAM, finding TEAM-13).
#   [M1_PROGRAM=<oneiron>] bash tools/m2/question_stays_question.sh
# The finding's booked check, as written: tools/m2/team_restore.sh (a table of five rows, among them the question "Which
# bearing?" about the row parts, default steel, answered ceramic, imported by lane_import of tools/m2/lane.sh into a
# throwaway vault of its own, exported by lane_export, imported into a second new vault and exported again; no ssh,
# no push, no unit). With no M1_PROGRAM the program of this tree is built. Green when its line for the question reads
# PASS: the export gives the row back as a question, answered ceramic, about parts. Its other lines are the findings
# TEAM-10 to TEAM-12 (the row t10-12-table-restore-true) and are shown, not judged here.
# One line: "question_stays_question: green (...)" or "question_stays_question: red: <...>". Exit 0 green, 1 red, 2 usage.
set -uo pipefail
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
ROOT=$(cd "$HERE/../.." && pwd)
# shellcheck source=../m1/trees_program.sh
. "$HERE/../m1/trees_program.sh"
[ $# -eq 0 ] || { sed -n '2,${/^#/!q;p}' "$0"; exit 2; }
exec < /dev/null
M1_PROGRAM=${M1_PROGRAM:-}
case "$M1_PROGRAM" in ""|/*) ;; *) M1_PROGRAM=$PWD/$M1_PROGRAM ;; esac
T=$(mktemp -d /tmp/m2-question-stays.XXXXXX)
trap 'rm -rf "$T"' EXIT
WHY=""; SAID=""

build() {
  trees_program M1_PROGRAM oneiron
}

check() {
  build || return 1
  ( cd "$ROOT" && env M1_PROGRAM="$M1_PROGRAM" M1_CONFIG=/dev/null M1_HOST_B= M1_MODEL_SERVER= M1_MODEL_ID= bash "$HERE/team_restore.sh" ) > "$T/restore" 2>&1
  local line; line=$(grep -m1 '^question: ' "$T/restore")
  [ -n "$line" ] || { WHY="tools/m2/team_restore.sh gave no line for the question: $(tail -c 300 "$T/restore" | tr '\n' ' ')"; return 1; }
  [[ "$line" == "question: PASS: "* ]] || { WHY="tools/m2/team_restore.sh: $line"; return 1; }
  SAID="tools/m2/team_restore.sh, $line; its other lines: $(grep -E '^(waiting|handin|attempts|away): ' "$T/restore" | cut -d: -f1,2 | tr '\n' ' ')"
}

if check; then echo "question_stays_question: green ($SAID)"; exit 0; fi
echo "question_stays_question: red: ${WHY:-no answer}"; exit 1
