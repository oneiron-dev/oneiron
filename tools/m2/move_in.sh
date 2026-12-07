#!/usr/bin/env bash
# move_in.sh: THE TEST OF M2 ("one company moves in") on two of our machines: it runs each step's own check, tools/m2/stepN.sh,
# and prints its one line. Host A is the machine it runs on; host B is reached by ssh at M1_HOST_B, as in tools/m1.
#   M1_PROGRAM=<oneiron or host-node> [M1_NODE=<host-node>] [M1_HOST_B=<ssh name>] bash tools/m2/move_in.sh [--steps 1,..,7]
# For each step asked, in order, one line: the step file's own "step N green: ..." or "step N red: ...". A step file that is not
# there is "step N red: tools/m2/stepN.sh is not written (row <id>)"; one that prints no step line, or more than one, is red with
# its first line of error. Then "M2: k of n steps green" (n the steps asked, 7 by default). The step files are run from the
# tree's root, one after the other, each with M1_PROGRAM, M1_NODE, M1_HOST_B, M1_CONFIG and the model's variables of m1.env
# (read as tools/m1/lib.sh reads them), and each for at most M2_STEP_SECS seconds (default 3600: no step is longer than an hour).
# What a step file prints besides its step line, and its standard error, go to standard error. Exit 0 when it ran, whatever the
# colours; 2 usage.
set -uo pipefail
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
ROOT=$(cd "$HERE/../.." && pwd)
# shellcheck source=../m1/lib.sh
. "$ROOT/tools/m1/lib.sh"

ROW=(- m2-builder-key m2-mcp m2-ask m2-hooks m2-memory m2-own-seat m2-company-turn)
STEPS=1,2,3,4,5,6,7
while [ $# -gt 0 ]; do
  case "$1" in
    --steps) STEPS=${2:-}; shift 2 ;;
    *) sed -n '2,${/^#/!q;p}' "$0"; exit 2 ;;
  esac
done
[ -n "$STEPS" ] || { echo "--steps takes 1 to 7" >&2; exit 2; }
for s in ${STEPS//,/ }; do case "$s" in [1-7]) ;; *) echo "--steps takes 1 to 7" >&2; exit 2 ;; esac; done
# No input of its own: an ssh to B in a step file would read the caller's (the grader feeds its script to `bash -s`).
exec < /dev/null
m1_config
M1_PROGRAM=${M1_PROGRAM:-}; M1_NODE=${M1_NODE:-}
# a program named relative to where this was started is still found from the tree's root, where the step files run
case "$M1_PROGRAM" in ""|/*) ;; *) M1_PROGRAM=$PWD/$M1_PROGRAM ;; esac
case "$M1_NODE" in ""|/*) ;; *) M1_NODE=$PWD/$M1_NODE ;; esac
M1_CONFIG=$M1_CONF_FILE
export M1_PROGRAM M1_NODE M1_HOST_B M1_CONFIG M1_MODEL_SERVER M1_MODEL_ID
SECS=${M2_STEP_SECS:-3600}
O=$(mktemp -d /tmp/m2-move-in.XXXXXX)
trap 'rm -rf "$O"' EXIT

asked=0 green=0
for s in ${STEPS//,/ }; do
  asked=$((asked + 1)) f=$HERE/step$s.sh line=""
  if [ ! -f "$f" ]; then
    line="step $s red: tools/m2/step$s.sh is not written (row ${ROW[$s]})"
  else
    ( cd "$ROOT" && timeout -k 30 "$SECS" bash "$f" ) > "$O/$s.out" 2> "$O/$s.err"; rc=$?
    grep -vE '^step [0-9]+ (green|red)' "$O/$s.out" >&2; cat "$O/$s.err" >&2
    n=$(grep -cE '^step [0-9]+ (green|red)' "$O/$s.out")
    one=$(grep -m1 -E '^step [0-9]+ (green|red)' "$O/$s.out")
    why=$(grep -m1 . "$O/$s.err" || grep -m1 -vE '^step [0-9]+ (green|red)' "$O/$s.out" || echo "nothing on standard error")
    why=$(cut -c1-300 <<< "$why")
    case "$rc" in 124|137) ended="cut after $SECS s" ;; *) ended="exit $rc" ;; esac
    if [ "$n" = 1 ] && [[ "$one" =~ ^step\ $s\ (green|red) ]]; then line=$one
    elif [ "$n" = 1 ]; then line="step $s red: tools/m2/step$s.sh printed the line of another step ($ended): $(cut -c1-200 <<< "$one")"
    elif [ "$n" = 0 ]; then line="step $s red: tools/m2/step$s.sh printed no step line ($ended): $why"
    else line="step $s red: tools/m2/step$s.sh printed $n step lines, not one ($ended): $why"
    fi
  fi
  echo "$line"
  case "$line" in "step $s green"*) green=$((green + 1)) ;; esac
done
echo "M2: $green of $asked steps green"
exit 0
