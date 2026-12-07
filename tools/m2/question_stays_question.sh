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
[ $# -eq 0 ] || { sed -n '2,${/^#/!q;p}' "$0"; exit 2; }
exec < /dev/null
M1_PROGRAM=${M1_PROGRAM:-}
case "$M1_PROGRAM" in ""|/*) ;; *) M1_PROGRAM=$PWD/$M1_PROGRAM ;; esac
T=$(mktemp -d /tmp/m2-question-stays.XXXXXX)
trap 'rm -rf "$T"' EXIT
WHY=""; SAID=""

build() {
  [ -z "$M1_PROGRAM" ] || return 0
  local pkg="" bin=""
  read -r pkg bin < <(python3 -I -c 'import sys, tomllib; t = tomllib.load(open(sys.argv[1], "rb")); p = t["package"]["name"]; b = [x.get("name", p) for x in t.get("bin", [])]; print(p, b[0] if b else p)' "$ROOT/hosts/home/Cargo.toml" 2>/dev/null)
  [ -n "$pkg" ] || { WHY="no M1_PROGRAM, and this tree has no program of hosts/home to build"; return 1; }
  ( cd "$ROOT" && PATH=$HOME/.cargo/bin:$PATH && cargo build -q -p host-node && cargo build -q -p "$pkg" ) > "$T/build.log" 2>&1 \
    || { WHY="the program of this tree does not build: $(grep -m1 -E '^error' "$T/build.log" | cut -c1-200)"; return 1; }
  M1_PROGRAM=$ROOT/target/debug/$bin
  [ -x "$M1_PROGRAM" ] || { WHY="the build left no program target/debug/$bin"; return 1; }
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
