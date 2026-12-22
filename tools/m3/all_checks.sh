#!/usr/bin/env bash
# all_checks.sh: EVERY LANDED CHECK OF M3 RUNS ON THE HEAD IN ONE COMMAND THAT COUNTS THE GREEN ONES (row
# m3-every-landed-check-on-the-head). The m3 rows landed one by one, each green alone at its own landing; this is the one
# honest count of all of them on one head.
#   bash tools/m3/all_checks.sh [--list] [--self] [--only <name>]
# THE LIST comes from this tree, never from a table: a check is a script that the tree's two runners already count,
# pieces.sh (its "# M3 piece: <n>" and "# M3 whole: <name>" header lines, and the one check it takes from tools/m2,
# ../m2/seat_sandbox.sh) and seams.sh (the scripts pieces.sh leaves unplaced whose usage line needs no argument). A helper
# is a name in HELPERS below, the one list apart (the runners, the commands the checks call, the clients and fillers in
# Python); a helper is never run here, and a name in HELPERS wins over seams.sh's rule (company_asks.sh and company_wake.sh
# are read-out commands that seams.sh's rule takes for checks). A file of this folder that is in neither stops the runner
# by name before anything runs: "m3 all checks: stopped: <file> is neither a check nor a helper ..." (exit 1); so does a
# helper with a piece or whole header line.
# THE RUN: the checks run ONE at a time, in pieces.sh's order then seams.sh's, with bash from the root of this tree and no
# seat's variables (each starts with a clean environment of named variables, CLEAN below), and no
# input, each making its OWN scratch vault as it already does, each under a time limit of its own: ALL_CHECKS_LIMIT seconds
# (1800 when unset), and 3600 for a seam whose header says "# M3 seam: over ten minutes"; past it the check's process group
# is stopped and the check is red (exit 124). Each one's output is kept in a folder named on standard error. One line a
# check: "check <name>: green, <s> s", "check <name>: red (exit <rc>: <its last line>), <s> s", or "check <name>: not
# measured (<its last line>), <s> s" for a check that exits non-zero saying UNRUN or "not measured" (what a builder may not
# use: the model lock, a second machine not set); not measured is counted apart, never as green. The last line: "m3 all
# checks: <g> of <m> green, <r> red, <n> not measured at <short sha>" (M3_AT names it where the tree has no .git). No check is edited, skipped or weakened here.
# --list runs nothing: "check <name> (<limit> s)" a line, then "helpers apart: <k>". --only <name> runs that one check.
# --self is the runner's short proof: the list is whole (as above, and it prints it), a throwaway folder of stand-ins
# (green, red, UNRUN, over its limit, a stray file) gives the lines and the stop above, and the two fastest checks of the
# head (FASTEST, with their measured seconds) run through the runner, a line each; the last line is
# "m3 all checks: the runner is whole" (exit 0) or "m3 all checks: the runner is not whole: <what>" (exit 1).
# Exit 0 when no check is red and none stopped the runner; 1 otherwise; 2 usage. M3_DIR=<folder> reads another folder.
set -uo pipefail
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
ROOT=$(cd "$HERE/../.." && pwd)
SELF=$HERE/$(basename "${BASH_SOURCE[0]}")
usage() { sed -n '2,${/^#/!q;p}' "$SELF"; exit 2; }
# HELPERS: the one list of the folder's scripts that are not checks.
HELPERS=(
  all_checks.sh pieces.sh seams.sh
  carrier.sh company_asks.sh company_wake.sh move_company_back.sh move_company_in.sh move_resident_back.sh move_resident_in.sh
  move_resident_to_machine.sh definition_move.sh
  fill_history.py fill_lane_acts.py seat_kits_client.py stand_in_reader.py
  notes_find_flat.py notes_reads_flat.py talk_other_verbs_flat.py talk_turn_plan_flat.py hook_start_flat.py
  paired_pass.py
  PIECE-5-CLOCKS.md
)
# FASTEST: the two fastest checks of the whole run on the head (code_mode_start.sh 5 s, code_workspace.sh 7 s, the program built).
FASTEST=(code_mode_start.sh code_workspace.sh)
LIST="" SELFRUN="" ONLY=""
while [ $# -gt 0 ]; do
  case "$1" in
    --list) LIST=1; shift ;;
    --self) SELFRUN=1; shift ;;
    --only) [ $# -ge 2 ] || usage; ONLY=$2; shift 2 ;;
    *) usage ;;
  esac
done
exec < /dev/null
DIR=${M3_DIR:-$HERE}
LIMIT=${ALL_CHECKS_LIMIT:-1800}
case "$LIMIT" in ""|*[!0-9]*) usage ;; esac

# sha: the head counted; a copy with no .git (the build host's) is told it by M3_AT=<short sha>
sha() { git -C "$ROOT" rev-parse --short HEAD 2> /dev/null || echo "${M3_AT:-no-commit}"; }
is_helper() { local h; for h in "${HELPERS[@]}"; do [ "$h" = "$1" ] && return 0; done; return 1; }
lastline() { grep -v '^[[:space:]]*$' "$1" | tail -n 1 | head -c 300; }

# make_list: CHECKS (names relative to DIR) and LIMITS, or STOP with the reason
CHECKS=() LIMITS=() STOP="" NHELP=0
make_list() {
  local pl sl line n s f base
  # M3_DIR only when the caller set it: pieces.sh takes ../m2/seat_sandbox.sh into piece 4 only in its own folder
  pl=$(bash "$HERE/pieces.sh" --list 2> /dev/null) || { STOP="pieces.sh --list failed"; return 1; }
  sl=$(bash "$HERE/seams.sh" --list 2> /dev/null) || { STOP="seams.sh --list failed"; return 1; }
  local -A seen=()
  while read -r line; do
    case "$line" in
      "piece "*": absent") continue ;;
      "piece "*|"whole "*) for s in ${line#*): }; do
          is_helper "$s" && { STOP="$s is a named helper with a piece or whole header line"; return 1; }
          CHECKS+=("$s"); LIMITS+=("$LIMIT"); seen[$s]=1
        done ;;
    esac
  done <<< "$pl"
  while read -r line; do
    case "$line" in
      "seam "*) s=${line#seam }; n=$LIMIT
        case "$s" in *" (over ten minutes)") s=${s% (over ten minutes)}; n=3600 ;; esac
        is_helper "$s" && continue
        CHECKS+=("$s"); LIMITS+=("$n"); seen[$s]=1 ;;
    esac
  done <<< "$sl"
  for f in "$DIR"/*; do
    [ -f "$f" ] || continue
    base=$(basename "$f")
    if is_helper "$base"; then NHELP=$((NHELP + 1)); continue; fi
    [ -n "${seen[$base]:-}" ] && continue
    STOP="$base is neither a check nor a helper (give it a check's header, or name it in HELPERS of tools/m3/all_checks.sh)"
    return 1
  done
  return 0
}

# CLEAN: EACH CHECK STARTS WITH A CLEAN ENVIRONMENT OF NAMED VARIABLES (row seat-sandbox-green-on-the-head): a runner
# started from a builder's seat hands nothing of that seat (ONEIRON_AS, ONEIRON_DOOR, the kit's P and TABLE, or anything
# else it set) to a check, which makes its OWN vault; only the names below and the prefixes LC_, CARGO_, M1_, M2_, M3_ and
# ALL_CHECKS_ pass, with the values they have here
CLEAN_NAMES=(PATH HOME USER LOGNAME SHELL LANG TERM TZ TMPDIR XDG_RUNTIME_DIR DBUS_SESSION_BUS_ADDRESS SSH_AUTH_SOCK
  GIT_ALLOW_PROTOCOL PYTHONDONTWRITEBYTECODE RUST_TEST_THREADS RUSTUP_HOME RUSTUP_TOOLCHAIN)
CLEAN=()
while IFS= read -r name; do
  case "$name" in LC_*|CARGO_*|M1_*|M2_*|M3_*|ALL_CHECKS_*) CLEAN+=("$name=${!name}") ;; esac
done < <(compgen -e)
for name in "${CLEAN_NAMES[@]}"; do [ -z "${!name+x}" ] || CLEAN+=("$name=${!name}"); done

# run_one <name> <limit> <out folder>: one line; sets SAID to green, red or unmeasured
SAID=""
run_one() {
  local s=$1 lim=$2 o; o="$3/$(basename "$1").out"
  local t0 rc sec last; t0=$(date +%s)
  ( cd "$ROOT" && exec env -i "${CLEAN[@]}" timeout -k 30 "$lim" bash "$DIR/$s" ) > "$o" 2>&1; rc=$?
  sec=$(( $(date +%s) - t0 )); last=$(lastline "$o")
  if [ "$rc" = 0 ]; then echo "check $s: green, $sec s"; SAID=green
  elif [ "$rc" = 124 ] || [ "$rc" = 137 ]; then echo "check $s: red (exit $rc: over its limit of $lim s; its last line: $last), $sec s"; SAID=red
  elif grep -qiE 'UNRUN|not measured' <<< "$last"; then echo "check $s: not measured ($last), $sec s"; SAID=unmeasured
  else echo "check $s: red (exit $rc: $last), $sec s"; SAID=red; fi
}

# run_list <name>...: runs them, prints the count line; exit 0 when none is red
run_list() {
  local out i s g=0 r=0 u=0 m=0 lim
  out=$(mktemp -d "${TMPDIR:-/tmp}/m3-all-checks.XXXXXX") || { echo "m3 all checks: no folder for the outputs"; return 1; }
  echo "all checks: each check's output in $out" >&2
  for s in "$@"; do
    lim=$LIMIT
    for i in "${!CHECKS[@]}"; do [ "${CHECKS[$i]}" = "$s" ] && lim=${LIMITS[$i]}; done
    run_one "$s" "$lim" "$out"; m=$((m + 1))
    case "$SAID" in green) g=$((g + 1)) ;; red) r=$((r + 1)) ;; *) u=$((u + 1)) ;; esac
  done
  echo "m3 all checks: $g of $m green, $r red, $u not measured at $(sha)"
  [ "$r" = 0 ]
}

self_test() {
  local d out rc fails="" want
  d=$(mktemp -d /tmp/m3-all-self.XXXXXX) || { echo "no throwaway folder"; return 1; }
  printf '#!/usr/bin/env bash\n# green.sh: a stand-in that passes.\n# M3 piece: 1\necho "stand-in green"\n' > "$d/green.sh"
  printf '#!/usr/bin/env bash\n# red.sh: a stand-in that fails.\n# M3 piece: 2\necho "stand-in red: its last line"\nexit 3\n' > "$d/red.sh"
  printf '#!/usr/bin/env bash\n# unrun.sh: a stand-in with no second machine.\necho "stand-in: UNRUN, no second machine"\nexit 1\n' > "$d/unrun.sh"
  printf '#!/usr/bin/env bash\n# slow.sh: a stand-in past its limit.\necho "still running"\nsleep 60\n' > "$d/slow.sh"
  printf '#!/usr/bin/env bash\n# cmd.sh: a stand-in command.\n#   bash tools/m3/cmd.sh <name>\necho "a command"\n' > "$d/cmd.sh"
  out=$(M3_DIR=$d TMPDIR=$d ALL_CHECKS_LIMIT=3 bash "$SELF" 2> /dev/null); rc=$?
  want="m3 all checks: stopped: cmd.sh is neither a check nor a helper (give it a check's header, or name it in HELPERS of tools/m3/all_checks.sh)"
  { [ "$out" = "$want" ] && [ "$rc" = 1 ]; } || fails="$fails; a stray command does not stop the runner by name before a run"
  rm -f "$d/cmd.sh"
  out=$(M3_DIR=$d TMPDIR=$d ALL_CHECKS_LIMIT=3 bash "$SELF" 2> /dev/null); rc=$?
  grep -qE '^check green\.sh: green, [0-9]+ s$' <<< "$out" || fails="$fails; green.sh is not green"
  grep -qE '^check red\.sh: red \(exit 3: stand-in red: its last line\), [0-9]+ s$' <<< "$out" || fails="$fails; red.sh is not red with its last line"
  grep -qE '^check unrun\.sh: not measured \(stand-in: UNRUN, no second machine\), [0-9]+ s$' <<< "$out" || fails="$fails; unrun.sh is not 'not measured'"
  grep -qE '^check slow\.sh: red \(exit 124: over its limit of 3 s; its last line: still running\), [0-9]+ s$' <<< "$out" || fails="$fails; slow.sh is not stopped at its limit"
  want="m3 all checks: 1 of 4 green, 2 red, 1 not measured at $(sha)"
  { [ "$(tail -n 1 <<< "$out")" = "$want" ] && [ "$rc" = 1 ]; } || fails="$fails; the count line is not '$want' with exit 1"
  rm -rf "$d"
  [ -z "$fails" ] && return 0
  echo "${fails#; }"; return 1
}

make_list || { echo "m3 all checks: stopped: $STOP"; exit 1; }

if [ -n "$LIST" ]; then
  for i in "${!CHECKS[@]}"; do echo "check ${CHECKS[$i]} (${LIMITS[$i]} s)"; done
  echo "helpers apart: $NHELP"
  exit 0
fi

if [ -n "$SELFRUN" ]; then
  why=""
  echo "the list: ${#CHECKS[@]} checks: ${CHECKS[*]}"
  echo "helpers apart: $NHELP, none in the list"
  st=$(self_test) || why="$why; the stand-ins: $st"
  [ -n "$why" ] || echo "the stand-ins: green, red, not measured, over its limit and a stray file give their lines"
  for s in "${FASTEST[@]}"; do
    [ -n "$(for c in "${CHECKS[@]}"; do [ "$c" = "$s" ] && echo y; done)" ] || why="$why; $s of FASTEST is not in the list"
  done
  if [ -z "$why" ]; then run_list "${FASTEST[@]}" || why="$why; a fastest check is red"; fi
  if [ -z "$why" ]; then echo "m3 all checks: the runner is whole"; exit 0; fi
  echo "m3 all checks: the runner is not whole: ${why#; }"; exit 1
fi

if [ -n "$ONLY" ]; then
  [ -n "$(for c in "${CHECKS[@]}"; do [ "$c" = "$ONLY" ] && echo y; done)" ] || { echo "m3 all checks: $ONLY is not a check of the list"; exit 2; }
  run_list "$ONLY"; exit
fi
run_list "${CHECKS[@]}"
