#!/usr/bin/env bash
# pieces.sh: ONE COMMAND RUNS EVERY CHECK OF M3 AND COUNTS ITS SEVEN PIECES (row m3-checks-one-command).
#   bash tools/m3/pieces.sh [--only <n>] [--list] [--self-test]
# The seven pieces are this script's own table: 1 code as rows, 2 code-mode, 3 a worktree through the git bridge, 4 the
# test in the sandbox runner, 5 a build task dispatched to a seated builder, 6 the landing as an act, 7 the second reading
# as dispatched work. Every other script (*.sh) in tools/m3/ is placed by its header line "# M3 piece: <n>": a new check
# joins by that line alone, no list is shared. Each is run once, one at a time, with bash from the root of this tree; its
# output is kept in a folder named on standard error. One line a piece: "piece <n> (<name>): green (<scripts>)" when every
# script of the piece exits 0, "red (<script> exit <rc>: <its last line>)", or "absent" when no script names it. A script
# with no piece line is printed "unplaced <script>" and counts for nothing. The last line: "M3: <g> of 7 pieces green at
# <short sha>" (with --only: "M3: piece <n> green|red|absent at <short sha>").
# M3'S WHOLE (row m3-one-row-built-inside): a script whose header line is "# M3 whole: <name>" is no piece; it runs after
# the seven, one line "whole (<name>): green (<script>)" or "red (<script> exit <rc>: <its last line>)", and the last line
# says it: "M3: <g> of 7 pieces green, the whole green|red at <short sha>". --only whole runs it alone ("M3: the whole
# green|red|absent at <short sha>"). With no such script the lines are as above.
# ONE CHECK FROM OUTSIDE THIS FOLDER (row seat-sandbox-green-behind-fence): tools/m2/seat_sandbox.sh (a seat's program.run
# behind the fence reaches no key, data, host or unit, and commits in its worktree and speaks at the seats' side of the
# door) is one more check of piece 4, run as it stands; a folder named by M3_DIR has none.
# --only <n> runs one piece; --list runs nothing and prints the placing; --self-test runs this script on a throwaway folder
# with a green, a red and an unplaced stand-in script and checks its lines and its exit: "pieces self-test green" or
# "pieces self-test red: <what>". M3_DIR=<folder> reads the scripts of another folder (the self-test's). Starts no vault.
# Exit 0 only at 7 of 7 and the whole green when there is one (--only: that piece or the whole green; --list and a green
# self-test: 0); 1 otherwise; 2 usage.
set -uo pipefail
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
ROOT=$(cd "$HERE/../.." && pwd)
SELF=$HERE/$(basename "${BASH_SOURCE[0]}")
usage() { sed -n '2,${/^#/!q;p}' "$0"; exit 2; }
ONLY="" LIST="" SELFTEST=""
while [ $# -gt 0 ]; do
  case "$1" in
    --only) [ $# -ge 2 ] || usage; ONLY=$2; shift 2 ;;
    --list) LIST=1; shift ;;
    --self-test) SELFTEST=1; shift ;;
    *) usage ;;
  esac
done
case "$ONLY" in ""|[1-7]|whole) ;; *) usage ;; esac
exec < /dev/null
NAMES=("" "code as rows" "code-mode" "a worktree through the git bridge" "the test in the sandbox runner"
  "a build task dispatched to a seated builder" "the landing as an act" "the second reading as dispatched work")

sha() { git -C "$ROOT" rev-parse --short HEAD 2> /dev/null || echo no-commit; }
# piece_of <script>: the n of its header line "# M3 piece: <n>" (1 to 7), else nothing
piece_of() { sed -n '2,${/^#/!q;p}' "$1" | sed -n 's/^# M3 piece: *\([1-7]\) *$/\1/p' | head -n 1; }
# whole_of <script>: the name of its header line "# M3 whole: <name>", else nothing
whole_of() { sed -n '2,${/^#/!q;p}' "$1" | sed -n 's/^# M3 whole: *\(.*[^ ]\) *$/\1/p' | head -n 1; }

self_test() {
  local d out rc want n fails=""
  d=$(mktemp -d /tmp/m3-pieces-self.XXXXXX) || { echo "pieces self-test red: no throwaway folder"; return 1; }
  printf '#!/usr/bin/env bash\n# green.sh: a stand-in that passes.\n# M3 piece: 2\necho "stand-in green"\n' > "$d/green.sh"
  printf '#!/usr/bin/env bash\n# red.sh: a stand-in that fails.\n# M3 piece: 5\necho "first line"\necho "stand-in red: its last line"\nexit 3\n' > "$d/red.sh"
  printf '#!/usr/bin/env bash\n# loose.sh: a stand-in with no piece line.\necho "never counted"\n' > "$d/loose.sh"
  out=$(M3_DIR=$d bash "$SELF" 2> /dev/null); rc=$?
  printf '%s\n' "$out"
  grep -qx 'piece 2 (code-mode): green (green.sh)' <<< "$out" || fails="$fails; piece 2 is not green (green.sh)"
  grep -qx 'piece 5 (a build task dispatched to a seated builder): red (red.sh exit 3: stand-in red: its last line)' <<< "$out" \
    || fails="$fails; piece 5 is not red with red.sh's last line"
  for n in 1 3 4 6 7; do grep -qxF "piece $n (${NAMES[$n]}): absent" <<< "$out" || fails="$fails; piece $n is not absent"; done
  [ "$(grep -c ': absent$' <<< "$out")" = 5 ] || fails="$fails; not five absent"
  { grep -qx 'unplaced loose.sh' <<< "$out" && [ "$(grep -c '^unplaced ' <<< "$out")" = 1 ]; } || fails="$fails; loose.sh is not the one unplaced"
  want="M3: 1 of 7 pieces green at $(sha)"
  [ "$(tail -n 1 <<< "$out")" = "$want" ] || fails="$fails; the last line is not '$want'"
  [ "$rc" = 1 ] || fails="$fails; exit $rc at 1 of 7, not 1"
  { out=$(M3_DIR=$d bash "$SELF" --only 2 2> /dev/null) && [ "$(tail -n 1 <<< "$out")" = "M3: piece 2 green at $(sha)" ]; } \
    || fails="$fails; --only 2 is not green with exit 0"
  { out=$(M3_DIR=$d bash "$SELF" --list 2> /dev/null) && grep -qx 'piece 5 (a build task dispatched to a seated builder): red.sh' <<< "$out" \
    && ! grep -q 'stand-in' <<< "$out"; } || fails="$fails; --list does not place red.sh at piece 5 without running it"
  printf '#!/usr/bin/env bash\n# whole.sh: a stand-in of the whole that passes.\n# M3 whole: the stand-in whole\necho "whole green"\n' > "$d/whole.sh"
  out=$(M3_DIR=$d bash "$SELF" 2> /dev/null); rc=$?
  grep -qx 'whole (the stand-in whole): green (whole.sh)' <<< "$out" || fails="$fails; the whole is not green (whole.sh)"
  grep -q '^unplaced whole.sh' <<< "$out" && fails="$fails; the whole is unplaced"
  want="M3: 1 of 7 pieces green, the whole green at $(sha)"
  { [ "$(tail -n 1 <<< "$out")" = "$want" ] && [ "$rc" = 1 ]; } || fails="$fails; with a whole the last line is not '$want' with exit 1"
  { out=$(M3_DIR=$d bash "$SELF" --only whole 2> /dev/null) && [ "$(tail -n 1 <<< "$out")" = "M3: the whole green at $(sha)" ] \
    && ! grep -q '^piece ' <<< "$out"; } || fails="$fails; --only whole does not run the whole alone, green with exit 0"
  rm -rf "$d"
  if [ -z "$fails" ]; then echo "pieces self-test green"; return 0; fi
  echo "pieces self-test red: ${fails#; }"; return 1
}

if [ -n "$SELFTEST" ]; then self_test; exit; fi

DIR=${M3_DIR:-$HERE}
AT=("" "" "" "" "" "" "" "")
UNPLACED=()
WHOLE="" WHOLE_NAME=""
for f in "$DIR"/*.sh; do
  [ -f "$f" ] || continue
  [ "$(cd "$(dirname "$f")" && pwd)/$(basename "$f")" = "$SELF" ] && continue
  w=$(whole_of "$f")
  if [ -n "$w" ] && [ -z "$WHOLE" ]; then WHOLE=$(basename "$f"); WHOLE_NAME=$w; continue; fi
  n=$(piece_of "$f")
  if [ -n "$n" ]; then AT[$n]="${AT[$n]:+${AT[$n]} }$(basename "$f")"; else UNPLACED+=("$(basename "$f")"); fi
done
[ -n "${M3_DIR:-}" ] || AT[4]="${AT[4]:+${AT[4]} }../m2/seat_sandbox.sh"

if [ -n "$LIST" ]; then
  for n in 1 2 3 4 5 6 7; do echo "piece $n (${NAMES[$n]}): ${AT[$n]:-absent}"; done
  [ -z "$WHOLE" ] || echo "whole ($WHOLE_NAME): $WHOLE"
  for f in ${UNPLACED[@]+"${UNPLACED[@]}"}; do echo "unplaced $f"; done
  exit 0
fi

OUT=$(mktemp -d /tmp/m3-pieces.XXXXXX) || { echo "pieces: no folder for the outputs" >&2; exit 1; }
echo "pieces: each check's output in $OUT" >&2
green=0 said=""
# run_whole: the whole's line; WHOLE_SAID green or red
WHOLE_SAID=absent
run_whole() {
  [ -n "$WHOLE" ] || return 0
  ( cd "$ROOT" && bash "$DIR/$WHOLE" ) > "$OUT/$WHOLE.out" 2>&1; local rc=$?
  if [ "$rc" = 0 ]; then echo "whole ($WHOLE_NAME): green ($WHOLE)"; WHOLE_SAID=green
  else echo "whole ($WHOLE_NAME): red ($WHOLE exit $rc: $(grep -v '^[[:space:]]*$' "$OUT/$WHOLE.out" | tail -n 1))"; WHOLE_SAID=red; fi
}
if [ "$ONLY" = whole ]; then
  run_whole; echo "M3: the whole $WHOLE_SAID at $(sha)"; [ "$WHOLE_SAID" = green ]; exit
fi
for n in 1 2 3 4 5 6 7; do
  [ -z "$ONLY" ] || [ "$ONLY" = "$n" ] || continue
  if [ -z "${AT[$n]}" ]; then echo "piece $n (${NAMES[$n]}): absent"; said=absent; continue; fi
  red=""
  for s in ${AT[$n]}; do
    o="$OUT/$(basename "$s").out"
    ( cd "$ROOT" && bash "$DIR/$s" ) > "$o" 2>&1; rc=$?
    if [ "$rc" != 0 ] && [ -z "$red" ]; then red="$s exit $rc: $(grep -v '^[[:space:]]*$' "$o" | tail -n 1)"; fi
  done
  if [ -z "$red" ]; then echo "piece $n (${NAMES[$n]}): green (${AT[$n]})"; green=$((green + 1)); said=green
  else echo "piece $n (${NAMES[$n]}): red ($red)"; said=red; fi
done
if [ -z "$ONLY" ]; then
  run_whole
  for f in ${UNPLACED[@]+"${UNPLACED[@]}"}; do echo "unplaced $f"; done
  if [ -n "$WHOLE" ]; then echo "M3: $green of 7 pieces green, the whole $WHOLE_SAID at $(sha)"; [ "$green" = 7 ] && [ "$WHOLE_SAID" = green ]
  else echo "M3: $green of 7 pieces green at $(sha)"; [ "$green" = 7 ]; fi
else
  echo "M3: piece $ONLY $said at $(sha)"
  [ "$said" = green ]
fi
