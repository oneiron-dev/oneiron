#!/usr/bin/env bash
# stop_unread_transcript.sh: A STOP THAT COULD NOT READ THE TRANSCRIPT DOES NOT MARK THE TURN COMPLETE (row
# hole-stop-unread-transcript; M2-27 of the batch read of M2: Antigravity's Stop, through the kit's adapter, caught the
# transcript's read error, handed `hook end` an empty answer and the turn read Complete, its end lost and looking done).
#   [M1_PROGRAM=<oneiron>] bash tools/m2/stop_unread_transcript.sh
# With no M1_PROGRAM, the program of this tree is built as tools/m2/idle.sh builds it. Each part in its OWN vault, made
# in a fresh folder on this machine and stopped after it (no trial vault, not the lane's vault, no second host):
# 1. the finding's booked check, copied unchanged into tools/review/test_m2_builder.py, passes as written:
#    Builder.test_anti_stop_does_not_silently_certify_an_unreadable_transcript;
# 2. the seat's side (tools/m2/stop_unread_transcript_client.py), the adapter the kit prints given Antigravity's payloads:
#    an unreadable transcript keeps the turn NOT Complete with the reason and says so on the standard error, exit 0;
#    the next start tells the seat so; the next Stop, whose transcript reads, completes its own turn and leaves the
#    unread one as it was; a start after a Complete turn no longer names it; a broken transcript line is not read either.
# One line: "stop_unread_transcript: green (...)" or "stop_unread_transcript: red (<the first answer not expected>)";
# lines "passed: ..." come before it. Exit 0 green, 1 red, 2 usage.
set -uo pipefail
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
ROOT=$(cd "$HERE/../.." && pwd)
[ $# -eq 0 ] || { sed -n '2,${/^#/!q;p}' "$0"; exit 2; }
exec < /dev/null
M1_PROGRAM=${M1_PROGRAM:-}
case "$M1_PROGRAM" in ""|/*) ;; *) M1_PROGRAM=$PWD/$M1_PROGRAM ;; esac
T=$(mktemp -d /tmp/m2-stop-unread-transcript.XXXXXX)
WHY=""
BOOKED=Builder.test_anti_stop_does_not_silently_certify_an_unreadable_transcript

# build: M1_PROGRAM, the program of this tree (as tools/m2/idle.sh builds it), when none is named
build() {
  [ -z "$M1_PROGRAM" ] || return 0
  local pkg="" bin=""
  read -r pkg bin < <(python3 -I -c 'import sys, tomllib; t = tomllib.load(open(sys.argv[1], "rb")); p = t["package"]["name"]; b = [x.get("name", p) for x in t.get("bin", [])]; print(p, b[0] if b else p)' "$ROOT/hosts/home/Cargo.toml" 2>/dev/null)
  [ -n "$pkg" ] || { WHY="no M1_PROGRAM, and this tree has no program of hosts/home to build"; return 1; }
  ( cd "$ROOT" && PATH=$HOME/.cargo/bin:$PATH && cargo build -q -p host-node && cargo build -q -p "$pkg" ) > "$T/build.log" 2>&1 \
    || { WHY="the program of this tree does not build: $(grep -m1 -E '^error' "$T/build.log" | cut -c1-200)"; return 1; }
  M1_PROGRAM=${CARGO_TARGET_DIR:-$ROOT/target}/debug/$bin
  [ -x "$M1_PROGRAM" ] || { WHY="the build left no program $M1_PROGRAM"; return 1; }
}

# booked: the finding's check, as booked (it runs <CARGO_TARGET_DIR>/debug/oneiron: here, the program named or built)
booked() {
  mkdir -p "$T/target/debug" && ln -sf "$M1_PROGRAM" "$T/target/debug/oneiron"
  ( cd "$ROOT" && CARGO_TARGET_DIR=$T/target timeout 300 python3 -IB tools/review/test_m2_builder.py "$BOOKED" ) > "$T/booked.log" 2>&1 \
    || { WHY="the booked check $BOOKED is red: $(grep -m1 -E 'Error|assert|FAIL' "$T/booked.log" | cut -c1-250)"; return 1; }
  echo "passed: the booked check $BOOKED, as written"
}

# seat: the seat's side, through the adapter the kit prints
seat() {
  local last
  timeout 300 python3 -IB "$HERE/stop_unread_transcript_client.py" "$M1_PROGRAM" "$HERE/attach.sh" > "$T/seat.out" 2>&1
  grep '^passed: ' "$T/seat.out"
  last=$(tail -1 "$T/seat.out")
  [[ "$last" == green:* ]] || { WHY="the seat's side: ${last:-no line ($(tail -c 250 "$T/seat.out" | tr '\n' ' '))}"; WHY=${WHY:0:900}; return 1; }
  WHY="the booked check of M2-27 passes as written; through the kit's Antigravity adapter, each in its own vault: an unreadable transcript keeps the turn not Complete with the reason and says so (exit 0), the next start tells the seat so, a transcript that reads completes its own turn alone, a broken line is not read either: ${last#green: }"
}

check() {
  build || return 1
  booked || return 1
  seat || return 1
}

if check; then rm -rf "$T"; echo "stop_unread_transcript: green ($WHY)"; exit 0; else echo "stop_unread_transcript: red ($WHY; the lines in $T)"; exit 1; fi
