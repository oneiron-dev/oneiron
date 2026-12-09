#!/usr/bin/env bash
# booked.sh: EVERY BOOKED CHECK OF THE BATCH READS ON THIS TREE, IN ONE COMMAND, AND WHICH ARE RED (row
# booked-checks-one-command).
#   bash tools/m2/booked.sh [--read m2|team|team-2] [--only <id>] [--list <file>]
# Reads tools/m2/booked.list (--list: another file of the same form): one line a finding, its id and its booked command as
# the read wrote it. Runs each command from the root of this tree, one at a time, as written (each makes its OWN vault), and
# prints one line a check: "<id> green|RED|absent|none|UNRUN <seconds>". The last line: "booked <read>: G green, R red, A absent,
# of T" (<read> is all with no --read and no --only; ", U unrun" before "of T" when a line read UNRUN). --read runs one read (M2- is m2, TEAM- team, TEAM2- team-2); --only <id> one check
# (and the .1 and .2 of an id with two).
# absent: the check's file is not in this tree, its row has not landed. Its file is a path under tools/ in the command (a
# fixture's tools/m2/<file>); a unittest named after a python file whose file has no such test; a cargo test whose
# --test target has no file under its package's tests/, or which runs no test at all (cargo says green on 0 tests).
# none: the finding's section books no command. Neither runs anything.
# THE READS' ENVIRONMENT, as their Replay's booked() gives it, without the paths of their own staging: M1_CONFIG=/dev/null,
# M1_HOST_B, M1_MODEL_SERVER and M1_MODEL_ID empty (a check's own vault is on this machine and reads no m1.env; a command
# that names M1_HOST_B itself keeps it), GIT_ALLOW_PROTOCOL=file, PYTHONDONTWRITEBYTECODE=1, CARGO_TARGET_DIR: the one given,
# else cargo's own for this tree, and M1_PROGRAM: the one given, else the Replay's first booked line is built once first
# (cargo build --locked -p host-home --bin oneiron --example oneiron_before_pages) and M1_PROGRAM is its oneiron.
# "fixture X.sh" is bash tools/m2/X.sh in that environment.
# A LINE THAT ASKS: the CALLER names the second machine and the model server in its own environment (M1_HOST_B, M1_MODEL_SERVER,
# M1_MODEL_ID; M2_KITS, else ~/.config/oneiron/recovery-kits); a line whose command names one of them gets the caller's value of
# it, no other line does. UNRUN (never green, never RED): a line asks for one the caller gave none of, or for a kits folder
# that is not on this machine; its cause goes to standard error and nothing runs.
# Each check's output is kept in a folder named on standard error, with the cause of each RED and absent (the last lines
# of a RED's output). It edits no booked check, adds no assertion of its own and touches no standing vault or unit.
# Exit 0 only when no check is RED, none absent and none UNRUN; 1 otherwise; 2 usage.
set -uo pipefail
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
ROOT=$(cd "$HERE/../.." && pwd)
usage() { sed -n '2,${/^#/!q;p}' "$0"; exit 2; }
LIST=$HERE/booked.list READ="" ONLY=""
while [ $# -gt 0 ]; do
  case "$1" in
    --read) [ $# -ge 2 ] || usage; READ=$2; shift 2 ;;
    --only) [ $# -ge 2 ] || usage; ONLY=$2; shift 2 ;;
    --list) [ $# -ge 2 ] || usage; LIST=$2; shift 2 ;;
    *) usage ;;
  esac
done
case "$READ" in ""|m2|team|team-2) ;; *) usage ;; esac
case "$LIST" in /*) ;; *) LIST=$PWD/$LIST ;; esac
[ -f "$LIST" ] || { echo "booked: no list $LIST" >&2; exit 2; }
exec < /dev/null

read_of() {  # the read an id belongs to
  case "$1" in M2-*) echo m2 ;; TEAM2-*) echo team-2 ;; TEAM-*) echo team ;; *) echo other ;; esac
}

# the selected lines, in the list's order
IDS=() CMDS=()
while IFS= read -r line || [ -n "$line" ]; do
  case "$line" in ''|'#'*) continue ;; esac
  id=${line%%[[:space:]]*}; cmd=${line#"$id"}; cmd=${cmd#"${cmd%%[![:space:]]*}"}
  [ -z "$READ" ] || [ "$(read_of "$id")" = "$READ" ] || continue
  [ -z "$ONLY" ] || [ "$id" = "$ONLY" ] || [ "${id%.[0-9]}" = "$ONLY" ] || continue
  IDS+=("$id"); CMDS+=("$cmd")
done < "$LIST"
[ ${#IDS[@]} -gt 0 ] || { echo "booked: no check in $LIST for${READ:+ --read $READ}${ONLY:+ --only $ONLY}" >&2; exit 2; }

# absent_why <command>: prints why the check's file is not in this tree; nothing when it is
pkg_dir() {  # the folder of the cargo package named $1
  local f
  for f in "$ROOT"/*/*/Cargo.toml "$ROOT"/*/Cargo.toml; do
    [ -f "$f" ] && grep -qx "name = \"$1\"" "$f" && { dirname "$f"; return 0; }
  done
  return 1
}
absent_why() {
  local -a w; local i n prev="" py="" pkg="" tt="" t f
  read -r -a w <<< "$1"
  n=${#w[@]}
  for ((i = 0; i < n; i++)); do
    t=${w[$i]}; t=${t#[\"\']}; t=${t%[\"\']}
    if [ "$prev" = fixture ]; then f=tools/m2/$t; [ -e "$ROOT/$f" ] || { echo "no $f"; return; }; fi
    case "$t" in tools/*) [ -e "$ROOT/$t" ] || { echo "no $t"; return; }; case "$t" in *.py) [ -n "$py" ] || py=$t ;; esac ;; esac
    if [ -n "$py" ] && [[ "$t" =~ ^[A-Za-z_][A-Za-z0-9_]*\.(test[A-Za-z0-9_]*)$ ]]; then
      grep -Eq "def ${BASH_REMATCH[1]}\\(" "$ROOT/$py" || { echo "$py has no ${BASH_REMATCH[1]}"; return; }
    fi
    [ "$prev" = -p ] && pkg=$t
    [ "$prev" = --test ] && tt=$t
    prev=$t
  done
  if [ -n "$tt" ] && [ -n "$pkg" ]; then
    local d; d=$(pkg_dir "$pkg") || { echo "no package $pkg"; return; }
    [ -f "$d/tests/$tt.rs" ] || [ -f "$d/tests/$tt/main.rs" ] || { echo "no ${d#"$ROOT"/}/tests/$tt.rs"; return; }
  fi
}
is_cargo_test() { [[ " $1 " =~ [[:space:]]cargo[[:space:]]+test[[:space:]] ]]; }

# the caller's own machines, kept before the reads' environment blanks them; handed ONLY to a line that names the variable
ASKABLE=(M1_HOST_B M1_MODEL_SERVER M1_MODEL_ID M2_KITS)
declare -A GIVEN=([M1_HOST_B]=${M1_HOST_B:-} [M1_MODEL_SERVER]=${M1_MODEL_SERVER:-} [M1_MODEL_ID]=${M1_MODEL_ID:-}
  [M2_KITS]=${M2_KITS:-$HOME/.config/oneiron/recovery-kits})
asks() {  # the variables of ASKABLE the command names, one a line
  local v
  for v in "${ASKABLE[@]}"; do [[ "$1" =~ (^|[^A-Za-z0-9_])${v}([^A-Za-z0-9_]|$) ]] && echo "$v"; done
}
unrun_why() {  # what a line that asks lacks; nothing when it lacks nothing
  local v out=""
  for v in $(asks "$1"); do
    case "$v" in
      M2_KITS) [ -d "${GIVEN[M2_KITS]}" ] || out+="${out:+; }no kits folder ${GIVEN[M2_KITS]} on this machine" ;;
      *) [ -n "${GIVEN[$v]}" ] || out+="${out:+; }the caller gave no $v" ;;
    esac
  done
  printf '%s' "$out"
}

LOGS=$(mktemp -d "${TMPDIR:-/tmp}/booked.XXXXXX")
echo "booked: each check's output in $LOGS" >&2
STATE=() WHYS=() NEED_PROGRAM=0
for ((k = 0; k < ${#IDS[@]}; k++)); do
  if [ "${CMDS[$k]}" = none ]; then STATE[$k]=none; WHYS[$k]=""; continue; fi
  WHYS[$k]=$(absent_why "${CMDS[$k]}")
  if [ -n "${WHYS[$k]}" ]; then STATE[$k]=absent; continue; fi
  WHYS[$k]=$(unrun_why "${CMDS[$k]}")
  if [ -n "${WHYS[$k]}" ]; then STATE[$k]=unrun; else STATE[$k]=run; NEED_PROGRAM=1; fi
done

export M1_CONFIG=/dev/null M1_HOST_B="" M1_MODEL_SERVER="" M1_MODEL_ID="" GIT_ALLOW_PROTOCOL=file PYTHONDONTWRITEBYTECODE=1
if [ -z "${CARGO_TARGET_DIR:-}" ] && [ "$NEED_PROGRAM" = 1 ]; then
  CARGO_TARGET_DIR=$(cd "$ROOT" && cargo metadata --format-version 1 --no-deps 2> /dev/null \
    | python3 -c 'import json,sys; print(json.load(sys.stdin)["target_directory"])')
  CARGO_TARGET_DIR=${CARGO_TARGET_DIR:-$ROOT/target}
fi
case "${CARGO_TARGET_DIR:-}" in ""|/*) ;; *) CARGO_TARGET_DIR=$PWD/$CARGO_TARGET_DIR ;; esac
[ -z "${CARGO_TARGET_DIR:-}" ] || export CARGO_TARGET_DIR
if [ -z "${M1_PROGRAM:-}" ] && [ "$NEED_PROGRAM" = 1 ]; then
  ( cd "$ROOT" && cargo build --locked -p host-home --bin oneiron --example oneiron_before_pages ) > "$LOGS/build.log" 2>&1
  rc=$?
  M1_PROGRAM=$CARGO_TARGET_DIR/debug/oneiron
  [ "$rc" = 0 ] || echo "booked: the build of the program exited $rc (its output: $LOGS/build.log)" >&2
fi
case "${M1_PROGRAM:-}" in ""|/*) ;; *) M1_PROGRAM=$PWD/$M1_PROGRAM ;; esac
export M1_PROGRAM

G=0 RED=0 A=0 U=0
for ((k = 0; k < ${#IDS[@]}; k++)); do
  id=${IDS[$k]} cmd=${CMDS[$k]} log=$LOGS/${IDS[$k]}.log
  case "${STATE[$k]}" in
    none) echo "$id none 0"; continue ;;
    absent) A=$((A + 1)); echo "$id absent 0"; echo "  $id absent: ${WHYS[$k]}" >&2; continue ;;
    unrun) U=$((U + 1)); echo "$id UNRUN 0"; echo "  $id UNRUN: ${WHYS[$k]}" >&2; continue ;;
  esac
  t0=$(date +%s)
  ( cd "$ROOT" && for v in $(asks "$cmd"); do export "$v=${GIVEN[$v]}"; done && exec bash -c 'fixture() { bash "tools/m2/$1"; }
'"$cmd" ) > "$log" 2>&1 < /dev/null
  rc=$?
  secs=$(( $(date +%s) - t0 ))
  if is_cargo_test "$cmd" && { grep -q "no test target named" "$log" \
      || { [ "$rc" = 0 ] && ! grep -Eq '^running [1-9]' "$log"; }; }; then
    A=$((A + 1)); echo "$id absent $secs"; echo "  $id absent: cargo ran no test of: $cmd" >&2
  elif [ "$rc" = 0 ]; then
    G=$((G + 1)); echo "$id green $secs"
  else
    RED=$((RED + 1)); echo "$id RED $secs"
    { echo "  $id RED: exit $rc of: $cmd ($log), its last lines:"; tail -n 4 "$log" | cut -c 1-300 | sed 's/^/    /'; } >&2
  fi
done
LABEL=${READ:-all}
[ -z "$ONLY" ] || [ -n "$READ" ] || [ "$(read_of "$ONLY")" = other ] || LABEL=$(read_of "$ONLY")
echo "booked $LABEL: $G green, $RED red, $A absent,$([ "$U" = 0 ] || echo " $U unrun,") of ${#IDS[@]}"
[ "$RED" = 0 ] && [ "$A" = 0 ] && [ "$U" = 0 ]
