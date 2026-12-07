#!/usr/bin/env bash
# call_seat_key.sh: AN ORDINARY CALL USES THE ATTACHED SEAT'S EXPORTED KEY VARIABLE (row t09-call-seat-key; TEAM-09 of
# the batch read of the team). docs/ops/attach.md says `ONEIRON_AS` and `--as` are alternatives; a plain `call` read
# neither the variable nor anything but `--as`, so at the seats' side of the door it was refused
# host.door_not_the_owners_side when the key came by the variable alone.
#   [M1_PROGRAM=<oneiron of this tree>] bash tools/m2/call_seat_key.sh
# With no M1_PROGRAM, the program of this tree is built as tools/m2/idle.sh builds it. Its OWN vault on this machine;
# it touches no trial vault and no second host. It checks, in order:
# 1. the finding's booked check tools/m2/team_cli_env.sh, copied unchanged, passes (exit 0): a person with its own key,
#    at the seats' side, reads people.read with `--as <folder>`, then with the same folder in ONEIRON_AS alone;
# 2. both reads answered, with the same answer and output (the same caller, proved by the same key);
# 3. with neither `--as` nor ONEIRON_AS, the same call at the seats' side is still refused
#    host.door_not_the_owners_side (the variable is a key folder, not a way around the proof).
# One line: "call_seat_key: green (...)" or "call_seat_key: red (<the first answer not expected>)". Exit 0, 1, 2.
set -uo pipefail
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
ROOT=$(cd "$HERE/../.." && pwd)
[ $# = 0 ] || { sed -n '2,${/^#/!q;p}' "$0"; exit 2; }
exec < /dev/null
M1_PROGRAM=${M1_PROGRAM:-}
case "$M1_PROGRAM" in ""|/*) ;; *) M1_PROGRAM=$PWD/$M1_PROGRAM ;; esac
T=$(mktemp -d /tmp/m2-call-seat-key.XXXXXX)
K=""; WHY=""
cleanup() { rm -rf "$T"; [ -n "$K" ] && rm -rf "$K"; }
trap cleanup EXIT
first() { cat "$@" 2>/dev/null | head -c 300 | tr '\n\t' '  '; }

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

check() {
  build || return 1
  # 1. the booked check, as booked, its folder kept for what follows (its host is stopped when it ends)
  ( cd "$ROOT" && M1_PROGRAM=$M1_PROGRAM M1_CONFIG=/dev/null M1_HOST_B= M1_MODEL_SERVER= M1_MODEL_ID= M1_KEEP=1 \
      timeout -k 10 600 bash "$HERE/team_cli_env.sh" ) > "$T/booked.out" 2> "$T/booked.err"
  local rc=$?
  K=$(sed -n 's/^kept: A in \([^,]*\),.*/\1/p' "$T/booked.err" | tail -1)
  [ "$rc" = 0 ] || { WHY="the booked check tools/m2/team_cli_env.sh exited $rc: $(first "$T/booked.out") $(first "$T/booked.err")"; return 1; }
  [ -n "$K" ] && [ -d "$K" ] || { WHY="the booked check kept no folder: $(first "$T/booked.err")"; return 1; }
  # 2. the two reads: by --as, and by ONEIRON_AS alone; both answered, the same
  python3 -I -c '
import json, sys
a, b = (json.load(open(p)) for p in sys.argv[1:3])
bad = [n for n, d in (("--as", a), ("ONEIRON_AS", b)) if not isinstance(d, dict) or "error" in d]
if bad: print("the read by " + bad[0] + " answered an error"); sys.exit(1)
if (a.get("answer"), a.get("output")) != (b.get("answer"), b.get("output")): print("the read by ONEIRON_AS answered otherwise than the read by --as"); sys.exit(1)' "$K/ok" "$K/read" > "$T/same" 2>&1 \
    || { WHY="$(first "$T/same"): --as $(first "$K/ok") / ONEIRON_AS $(first "$K/read")"; return 1; }
  # 3. neither: the seats' side still carries no unproved call (the booked check's vault, started again)
  ( cd "$K" && exec "$M1_PROGRAM" run "$K/a.data" "$K/a.keys" --seats "$K/a.seat" ) >> "$T/run.log" 2>&1 & local pid=$!
  local i up=no
  for i in $(seq 1 120); do
    [ -S "$K/a.keys/door" ] && [ -S "$K/a.seat" ] && ONEIRON_DOOR=$K/a.keys/door timeout 10 "$M1_PROGRAM" status > /dev/null 2>&1 && { up=yes; break; }
    kill -0 "$pid" 2>/dev/null || break; sleep 0.25
  done
  if [ "$up" = yes ]; then
    ( cd "$K" && env -i PATH=/usr/bin:/bin ONEIRON_DOOR="$K/a.seat" ONEIRON_AS= timeout 20 "$M1_PROGRAM" call people.read null ) > "$T/nokey" 2>&1
  fi
  ONEIRON_DOOR=$K/a.keys/door timeout 20 "$M1_PROGRAM" stop > /dev/null 2>&1
  for i in $(seq 1 80); do kill -0 "$pid" 2>/dev/null || break; sleep 0.25; done
  kill "$pid" 2>/dev/null; wait "$pid" 2>/dev/null
  [ "$up" = yes ] || { WHY="the booked check's vault did not open its door again in 30 s: $(first "$T/run.log")"; return 1; }
  grep -q 'host.door_not_the_owners_side' "$T/nokey" \
    || { WHY="a call with neither --as nor ONEIRON_AS at the seats' side was not refused host.door_not_the_owners_side: $(first "$T/nokey")"; return 1; }
  WHY="the booked team_cli_env.sh passes; at the seats' side the read by ONEIRON_AS alone answers as the read by --as, and with neither it is refused host.door_not_the_owners_side"
}

if check; then echo "call_seat_key: green ($WHY)"; exit 0
else echo "call_seat_key: red (${WHY:-no answer})"; exit 1; fi
