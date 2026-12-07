#!/usr/bin/env bash
# seams.sh: ONE COMMAND RUNS EVERY SEAM CHECK OF M3 AND COUNTS THEM (row m3-seams-one-command).
#   bash tools/m3/seams.sh [--all] [--list]
# A seam check is a check script (*.sh) of tools/m3/ that pieces.sh does not run: the scripts its own listing
# (pieces.sh --list) prints as "unplaced", found anew at each run (no list is kept by hand). A new check joins by
# landing in this folder with no "# M3 piece: <n>" or "# M3 whole: <name>" header line. Not a check: this script, and a
# command whose usage line (the header's "bash tools/m3/<name>.sh ...") names an argument outside brackets (it is run by
# a check, not on its own: e.g. move_company_in.sh). Each check makes its OWN scratch vault (tools/m1/lib.sh); they are
# run one at a time, with bash from the root of this tree and no input; each one's output is kept in a folder named on
# standard error. One line a check: "seam <name>: green, <s> s" or "seam <name>: red (exit <rc>: <its last line>), <s> s";
# a check whose header says "# M3 seam: over ten minutes" runs only with --all and is otherwise "seam <name>: not run
# (over ten minutes; --all runs it)". The last line: "M3 seams: <g> of <m> green" (m the checks run), with
# ", <k> not run (over ten minutes)" when some were not run. pieces.sh and its seven lines are not touched.
# --list prints the names and runs nothing ("seam <name>", "seam <name> (over ten minutes)", "command <name>: not a
# check"). M3_DIR=<folder> reads the scripts of another folder (as pieces.sh does).
# Exit 0 only when every check run is green and at least one ran (--list: 0); 1 otherwise; 2 usage.
set -uo pipefail
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
ROOT=$(cd "$HERE/../.." && pwd)
SELF=$(basename "${BASH_SOURCE[0]}")
usage() { sed -n '2,${/^#/!q;p}' "$0"; exit 2; }
ALL="" LIST=""
while [ $# -gt 0 ]; do
  case "$1" in
    --all) ALL=1; shift ;;
    --list) LIST=1; shift ;;
    *) usage ;;
  esac
done
exec < /dev/null
DIR=${M3_DIR:-$HERE}

header() { sed -n '2,${/^#/!q;p}' "$1"; }
# needs_args <script>: its usage line names an argument outside brackets (a command, not a check)
needs_args() {
  local base; base=$(basename "$1")
  header "$1" | grep -F "bash tools/m3/$base" | head -n 1 | sed -e "s|.*bash tools/m3/$base||" -e 's/\[[^]]*\]//g' | grep -q '<'
}
# long <script>: its header says it needs over ten minutes
long() { header "$1" | grep -qx '# M3 seam: over ten minutes'; }

listing=$(M3_DIR=$DIR bash "$HERE/pieces.sh" --list 2> /dev/null) || { echo "seams: pieces.sh --list failed"; exit 1; }
SEAMS=() LONG=() COMMANDS=()
while read -r f; do
  [ -n "$f" ] && [ "$f" != "$SELF" ] && [ -f "$DIR/$f" ] || continue
  if needs_args "$DIR/$f"; then COMMANDS+=("$f")
  elif long "$DIR/$f"; then LONG+=("$f"); SEAMS+=("$f")
  else SEAMS+=("$f"); fi
done < <(sed -n 's/^unplaced \(.*\.sh\)$/\1/p' <<< "$listing")
is_long() { local l; for l in ${LONG[@]+"${LONG[@]}"}; do [ "$l" = "$1" ] && return 0; done; return 1; }

if [ -n "$LIST" ]; then
  for f in ${SEAMS[@]+"${SEAMS[@]}"}; do if is_long "$f"; then echo "seam $f (over ten minutes)"; else echo "seam $f"; fi; done
  for f in ${COMMANDS[@]+"${COMMANDS[@]}"}; do echo "command $f: not a check"; done
  exit 0
fi

OUT=$(mktemp -d /tmp/m3-seams.XXXXXX) || { echo "seams: no folder for the outputs" >&2; exit 1; }
echo "seams: each check's output in $OUT" >&2
green=0 ran=0 notrun=0
for f in ${SEAMS[@]+"${SEAMS[@]}"}; do
  if is_long "$f" && [ -z "$ALL" ]; then echo "seam $f: not run (over ten minutes; --all runs it)"; notrun=$((notrun + 1)); continue; fi
  o="$OUT/$f.out"; t0=$(date +%s)
  ( cd "$ROOT" && bash "$DIR/$f" ) > "$o" 2>&1; rc=$?
  s=$(( $(date +%s) - t0 )); ran=$((ran + 1))
  if [ "$rc" = 0 ]; then echo "seam $f: green, $s s"; green=$((green + 1))
  else echo "seam $f: red (exit $rc: $(grep -v '^[[:space:]]*$' "$o" | tail -n 1 | head -c 300)), $s s"; fi
done
last="M3 seams: $green of $ran green"
[ "$notrun" = 0 ] || last="$last, $notrun not run (over ten minutes)"
echo "$last"
[ "$ran" -gt 0 ] && [ "$green" = "$ran" ]
