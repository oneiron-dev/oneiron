#!/usr/bin/env bash
# table_import_true.sh: THE TABLE'S IMPORT KEEPS A HANDED-IN ROW HANDED IN, A CLAIM'S PREREQUISITE AND A PENDING CLAIM
# PENDING (row t17-20-23-import-true; the batch read of the TEAM, findings TEAM-17, TEAM-20 and TEAM-23).
#   [M1_PROGRAM=<oneiron>] bash tools/m2/table_import_true.sh
# The three booked checks of the findings, as written, each with its OWN throwaway vault on this machine (tools/m1/lib.sh;
# no ssh, no unit, no lane or trial folder, no push), the import being lane_import of tools/m2/lane.sh:
#   TEAM-17 tools/m2/team_switch_handed_in.sh: a board of three rows (open, claimed, handed-in as engine_rows.py writes
#           it), read by `lane.sh rows` and imported: the handed-in row is not in the vault's ready list;
#   TEAM-20 tools/m2/team_claim_dep.sh: a claimed row A that depends on an open row B keeps B in its waits_on, the export
#           names it, and after its claimer gives it back A is not ready and a second builder's take is refused;
#   TEAM-23 tools/review/test_team_import_pending.py: a claimer's take answered held (pending) is not recorded as taken,
#           so the import made again makes it.
# With no M1_PROGRAM the program of this tree is built. One line: "table_import_true: green (...)" or
# "table_import_true: red: <the checks that did not hold>". Exit 0 green, 1 red, 2 usage.
set -uo pipefail
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
ROOT=$(cd "$HERE/../.." && pwd)
[ $# -eq 0 ] || { sed -n '2,${/^#/!q;p}' "$0"; exit 2; }
exec < /dev/null
M1_PROGRAM=${M1_PROGRAM:-}
case "$M1_PROGRAM" in ""|/*) ;; *) M1_PROGRAM=$PWD/$M1_PROGRAM ;; esac
T=$(mktemp -d /tmp/m2-table-import-true.XXXXXX)
trap 'rm -rf "$T"' EXIT
WHY=""; SAID=""; RED=""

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

# booked <finding> <out> <command...>: one booked check, run as written from the tree's root; its last line said
booked() {
  local finding=$1 out=$T/$2; shift 2
  ( cd "$ROOT" && env M1_PROGRAM="$M1_PROGRAM" M1_CONFIG=/dev/null M1_HOST_B= M1_MODEL_SERVER= M1_MODEL_ID= "$@" ) > "$out" 2>&1
  local rc=$? last; last=$(grep -v '^\s*$' "$out" | tail -1 | cut -c1-300)
  if [ "$rc" = 0 ]; then SAID="${SAID:+$SAID; }$finding $*: passed"
  else RED="${RED:+$RED; }$finding $* exit $rc: $last"; fi
}

check() {
  build || return 1
  booked TEAM-17 switch bash tools/m2/team_switch_handed_in.sh
  booked TEAM-20 claim_dep bash tools/m2/team_claim_dep.sh
  booked TEAM-23 pending python3 -IB tools/review/test_team_import_pending.py
  [ -z "$RED" ] || { WHY="$RED${SAID:+ (held: $SAID)}"; return 1; }
}

if check; then echo "table_import_true: green ($SAID)"; exit 0; fi
echo "table_import_true: red: ${WHY:-no answer}"; exit 1
