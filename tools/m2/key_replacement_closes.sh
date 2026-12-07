#!/usr/bin/env bash
# key_replacement_closes.sh: A LOST KEY'S REPLACEMENT REQUEST CLOSES ONCE THE OWNER HAS ANSWERED ITS ASK (row
# t27-key-replacement-closes; TEAM-27 of the batch read of the team: after a seat's last device key was ended, the
# Owner's request to enrol a fresh key for the same person was held on the keys guard, the Owner answered that ask,
# and the same call told again still answered held with no reason, while the ask was gone from his open asks).
#   [M1_PROGRAM=<oneiron>] bash tools/m2/key_replacement_closes.sh
# With no M1_PROGRAM, the program of this tree is built (host-node, then host-home's oneiron). It runs TEAM-27's booked
# check, copied unchanged as tools/m2/seat_key_recovery.sh: its OWN vault in a temporary folder on this machine (the
# seats' side of the door open); it touches no trial vault and no vault of the lane. No key is printed.
# One line: "key_replacement_closes: green (...)" or "key_replacement_closes: red (<what failed>)". Exit 0 green, 1 red,
# 2 usage.
set -uo pipefail
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
ROOT=$(cd "$HERE/../.." && pwd)
[ $# -eq 0 ] || { sed -n '2,${/^#/!q;p}' "$0"; exit 2; }
exec < /dev/null
T=$(mktemp -d /tmp/m2-key-replacement.XXXXXX)
trap 'rm -rf "$T"' EXIT
red() { echo "key_replacement_closes: red ($1)"; exit 1; }

M1_PROGRAM=${M1_PROGRAM:-}
case "$M1_PROGRAM" in ""|/*) ;; *) M1_PROGRAM=$PWD/$M1_PROGRAM ;; esac
if [ -z "$M1_PROGRAM" ]; then
  ( cd "$ROOT" && PATH=$HOME/.cargo/bin:$PATH && cargo build -q --locked -p host-node && cargo build -q --locked -p host-home --bin oneiron ) > "$T/build.log" 2>&1 \
    || red "the program of this tree does not build: $(grep -m1 -E '^error' "$T/build.log" | cut -c1-200)"
  M1_PROGRAM=$(cd "$ROOT" && PATH=$HOME/.cargo/bin:$PATH && cargo metadata -q --format-version 1 --no-deps 2>/dev/null | python3 -I -c 'import json, sys; print(json.load(sys.stdin)["target_directory"])')/debug/oneiron
fi
[ -x "$M1_PROGRAM" ] || red "no program that runs: ${M1_PROGRAM:-none}"

( cd "$ROOT" && M1_PROGRAM=$M1_PROGRAM M1_CONFIG=/dev/null M1_HOST_B='' M1_MODEL_SERVER='' M1_MODEL_ID='' bash "$HERE/seat_key_recovery.sh" ) > "$T/booked" 2>&1
code=$?
line=$(grep -m1 '^seat key recovery: ' "$T/booked")
if [ "$code" -eq 0 ] && [[ "$line" == "seat key recovery: green ("* ]]; then
  said=${line#seat key recovery: green (}
  echo "key_replacement_closes: green (TEAM-27's booked check passed as written in its own vault: ${said%)})"
  exit 0
fi
red "TEAM-27's booked check exited $code: ${line:-$(tail -n 2 "$T/booked" | tr '\n' ' ' | cut -c1-300)}"
