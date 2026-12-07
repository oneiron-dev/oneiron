#!/usr/bin/env bash
# rehearsals_true.sh: THE BUILDER REHEARSALS SPEAK THROUGH THE BUILDER'S KEYED DOOR AND FOLLOW ONLY THEIR OWN ROW (row
# rehearsals-true; findings M2-31 and M2-38 of the batch read of M2).
#   [M1_PROGRAM=<oneiron>] [M1_HOST_B=<ssh name>] bash tools/m2/rehearsals_true.sh
# With no M1_PROGRAM, the program of this tree is built as tools/m2/lane_attach.sh builds it. It checks, in order:
# 1. the two findings' booked checks, copied unchanged into tools/review/test_m2_kit_evidence.py, pass as written:
#    Kit.test_builder_rehearsals_use_same_keyed_door_as_the_documented_builder (M2-31: the builder's client of run.sh,
#    row_run.sh, run_beside.sh and land_inside.sh holds no Owner-side socket) and
#    Kit.test_first_row_finds_this_builders_row_beside_another_landing (M2-38: tools/m2/first_row.sh follows its own
#    row past another builder's landing);
# 2. the four builder rehearsals, each in its OWN vault on A and on B (tools/m1/lib.sh, each host started with the seats'
#    side of its door, tools/m2/seat.sh; no trial vault, not the lane's vault): run.sh, row_run.sh, run_beside.sh and
#    land_inside.sh, the builder speaking with its own key at the seats' side alone (which each first proves carries no
#    call without a key), each to its own green line, every assertion as it was.
# One line: "rehearsals_true: green (...)" or "rehearsals_true: red (<the first answer not expected>)"; the lines of each
# rehearsal are kept in a folder named in the line. Exit 0 green, 1 red, 2 usage.
set -uo pipefail
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
ROOT=$(cd "$HERE/../.." && pwd)
# shellcheck source=../m1/lib.sh
. "$ROOT/tools/m1/lib.sh"
[ $# -eq 0 ] || { sed -n '2,${/^#/!q;p}' "$0"; exit 2; }
exec < /dev/null
m1_config
M1_PROGRAM=${M1_PROGRAM:-}
case "$M1_PROGRAM" in ""|/*) ;; *) M1_PROGRAM=$PWD/$M1_PROGRAM ;; esac
T=$(mktemp -d /tmp/m2-rehearsals-true.XXXXXX)
WHY=""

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

# booked: the findings' two checks, as booked
booked() {
  local t
  for t in Kit.test_builder_rehearsals_use_same_keyed_door_as_the_documented_builder Kit.test_first_row_finds_this_builders_row_beside_another_landing; do
    ( cd "$ROOT" && timeout 120 python3 -IB tools/review/test_m2_kit_evidence.py "$t" ) > "$T/$t.log" 2>&1 \
      || { WHY="the booked check $t is red: $(grep -m1 -E 'Error|assert|FAIL' "$T/$t.log" | cut -c1-250)"; return 1; }
  done
}

# rehearse <script> <its green line's start>: the rehearsal in its own vault, to its green line
GREENS=""
rehearse() {
  local s=$1 want=$2 out=$T/${1%.sh}.out last secs t0=$SECONDS
  M1_PROGRAM=$M1_PROGRAM M1_HOST_B=$M1_HOST_B timeout 1800 bash "$HERE/$s" > "$out" 2>&1
  last=$(grep -E "^(run|row-run|beside|land inside)(:)? (green|red)" "$out" | tail -1)
  secs=$((SECONDS - t0))
  [[ "$last" == "$want"* ]] || { WHY="tools/m2/$s through the builder's keyed door: ${last:-no line of its own ($(tail -c 250 "$out" | tr '\n' ' '))}"; WHY=${WHY:0:900}; return 1; }
  GREENS="${GREENS:+$GREENS; }$s green in ${secs} s"
}

check() {
  booked || return 1
  build || return 1
  [ -n "$M1_HOST_B" ] || { WHY="no second machine: M1_HOST_B is not set (nor in $M1_CONF_FILE); each rehearsal needs it"; return 1; }
  rehearse run.sh "run green:" || return 1
  rehearse row_run.sh "row-run green:" || return 1
  rehearse run_beside.sh "beside green:" || return 1
  rehearse land_inside.sh "land inside: green," || return 1
  WHY="the booked checks of M2-31 and M2-38 pass as written; each builder rehearsal, in its own vault on A and on B ($M1_HOST_B), spoke as the builder with its own key at the seats' side of the door alone, which carried no call without a key: $GREENS; their lines in $T"
}

if check; then echo "rehearsals_true: green ($WHY)"; exit 0; else echo "rehearsals_true: red ($WHY; the lines in $T)"; exit 1; fi
