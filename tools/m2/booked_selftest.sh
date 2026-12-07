#!/usr/bin/env bash
# booked_selftest.sh: THE CHECK OF tools/m2/booked.sh (row booked-checks-one-command).
#   bash tools/m2/booked_selftest.sh
# A list of three made-up checks, run from this tree's root: one passes (true), one fails (false), and one names a file
# this tree does not hold (bash tools/m2/<no such file>.sh). booked.sh --list on it must print "SELF-1 green <s>",
# "SELF-2 RED <s>" and "SELF-3 absent 0", the last line "booked all: 1 green, 1 red, 1 absent, of 3", and exit non-zero;
# --only SELF-1 must print its one line, "booked all: 1 green, 0 red, 0 absent, of 1" and exit 0. The made-up checks run no
# program, so M1_PROGRAM is set to true and CARGO_TARGET_DIR to a scratch folder: nothing is built. Runs no program of the
# tree and starts no vault.
# One line: "booked selftest: green" or "booked selftest: red (<the first answer not expected>)". Exit 0 green, 1 red,
# 2 usage.
set -uo pipefail
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
[ $# -eq 0 ] || { sed -n '2,${/^#/!q;p}' "$0"; exit 2; }
exec < /dev/null
T=$(mktemp -d /tmp/booked-selftest.XXXXXX)
trap 'rm -rf "$T"' EXIT
WHY=""
MISSING=tools/m2/booked_selftest_no_such_check_$$.sh

selftest() {
  [ ! -e "$HERE/../../$MISSING" ] || { WHY="$MISSING is in the tree"; return 1; }
  printf '# three made-up checks\nSELF-1 true\nSELF-2 false\n\nSELF-3 bash %s\n' "$MISSING" > "$T/list"
  local out rc want
  out=$(M1_PROGRAM=/bin/true CARGO_TARGET_DIR=$T/target TMPDIR=$T bash "$HERE/booked.sh" --list "$T/list" 2> "$T/err"); rc=$?
  [ "$rc" != 0 ] || { WHY="booked.sh exited 0 with a RED and an absent check: $out"; return 1; }
  [ "$rc" = 1 ] || { WHY="booked.sh exited $rc, not 1: $out $(tail -n 2 "$T/err")"; return 1; }
  [ "$(printf '%s\n' "$out" | wc -l)" = 4 ] || { WHY="not four lines: $out"; return 1; }
  [[ "$(sed -n 1p <<< "$out")" =~ ^SELF-1\ green\ [0-9]+$ ]] || { WHY="line 1 is not 'SELF-1 green <s>': $out"; return 1; }
  [[ "$(sed -n 2p <<< "$out")" =~ ^SELF-2\ RED\ [0-9]+$ ]] || { WHY="line 2 is not 'SELF-2 RED <s>': $out"; return 1; }
  [ "$(sed -n 3p <<< "$out")" = "SELF-3 absent 0" ] || { WHY="line 3 is not 'SELF-3 absent 0': $out"; return 1; }
  want="booked all: 1 green, 1 red, 1 absent, of 3"
  [ "$(sed -n 4p <<< "$out")" = "$want" ] || { WHY="the last line is not '$want': $out"; return 1; }
  grep -q "SELF-3 absent: no $MISSING" "$T/err" || { WHY="the absent check's cause is not named: $(cat "$T/err")"; return 1; }
  out=$(M1_PROGRAM=/bin/true CARGO_TARGET_DIR=$T/target TMPDIR=$T bash "$HERE/booked.sh" --list "$T/list" --only SELF-1 2> "$T/err"); rc=$?
  [ "$rc" = 0 ] || { WHY="--only SELF-1 exited $rc: $out"; return 1; }
  want=$(printf 'SELF-1 green 0\nbooked all: 1 green, 0 red, 0 absent, of 1')
  [ "$(sed 's/ green [0-9]*$/ green 0/' <<< "$out")" = "$want" ] || { WHY="--only SELF-1 printed: $out"; return 1; }
}

if selftest; then echo "booked selftest: green"; exit 0; fi
echo "booked selftest: red ($WHY)"; exit 1
