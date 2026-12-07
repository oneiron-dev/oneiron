#!/usr/bin/env bash
# landing_retry_keeps_commit.sh: A REPEATED LANDING OF AN ALREADY LANDED ROW KEEPS THE FIRST LANDED COMMIT
# (row t18-landing-retry-keeps-commit; the batch read of the TEAM, finding TEAM-18).
#   [M1_PROGRAM=<oneiron>] bash tools/m2/landing_retry_keeps_commit.sh
# The finding's booked check, as written: tools/review/test_team_landing_retry.py
# Retry.test_repeat_command_preserves_the_first_landed_commit, in a throwaway vault of its own (the real program, a real
# repository, a git on the host's PATH that answers a push with an acknowledgement and pushes nothing). A row is run,
# handed in and landed; then program.land is asked again with the same work, target and remote, as after a lost reply.
# Green when the landing still reads landed with the first commit, the local target still stands at it and one push was
# made. With no M1_PROGRAM the program of this tree is built. No ssh, no push, no unit.
# One line: "landing_retry_keeps_commit: green (...)" or "landing_retry_keeps_commit: red: <...>". Exit 0 green, 1 red,
# 2 usage.
set -uo pipefail
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
ROOT=$(cd "$HERE/../.." && pwd)
[ $# -eq 0 ] || { sed -n '2,${/^#/!q;p}' "$0"; exit 2; }
exec < /dev/null
M1_PROGRAM=${M1_PROGRAM:-}
case "$M1_PROGRAM" in ""|/*) ;; *) M1_PROGRAM=$PWD/$M1_PROGRAM ;; esac
T=$(mktemp -d /tmp/m2-landing-retry.XXXXXX)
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
  # the booked check runs $CARGO_TARGET_DIR/debug/oneiron: a folder of its own whose debug/oneiron is the program
  mkdir -p "$T/target/debug" && ln -s "$M1_PROGRAM" "$T/target/debug/oneiron" || { WHY="no folder for the program"; return 1; }
  ( cd "$ROOT" && CARGO_TARGET_DIR=$T/target python3 -IB tools/review/test_team_landing_retry.py \
      Retry.test_repeat_command_preserves_the_first_landed_commit ) > "$T/booked" 2>&1 \
    || { WHY="the booked check of TEAM-18 fails: $(grep -m1 -E '^(AssertionError|[A-Za-z]*Error)|^local target' "$T/booked" | cut -c1-300)"; return 1; }
  local line; line=$(grep -m1 '^local target still at first commit=' "$T/booked")
  [ -n "$line" ] || { WHY="the booked check printed no line of the retry: $(tail -c 300 "$T/booked" | tr '\n' ' ')"; return 1; }
  SAID="the booked check of TEAM-18 as written: $line"
}

if check; then echo "landing_retry_keeps_commit: green ($SAID)"; exit 0; fi
echo "landing_retry_keeps_commit: red: ${WHY:-no answer}"; exit 1
