#!/usr/bin/env bash
# handback_own_try.sh: A LATE HAND-BACK OF AN EARLIER TRY DOES NOT END THE NEXT TRY UNDER THE SAME BUILDER KEY (row
# t05-handback-own-try; TEAM-05 of the batch read of the team: a builder took a row, the Owner lost contact with that
# session and reassigned the row to the same builder, its second session accepted, and the hand-back the first session
# wrote, delivered only then and naming no try, ended the second try). `tasks.give_back` now ends only the try it was
# written for: its form carries the try (`attempt`, as tasks.accept answered it); with none named it ends the caller's
# open try unless an earlier try of the caller was closed by another's hand, and then it ends nothing and the refusal
# says to name the try (packs/pack-tasks/src/body/moves.rs, `written_for_the_try_that_stands`).
#   [M1_PROGRAM=<oneiron>] bash tools/m2/handback_own_try.sh
# With no M1_PROGRAM, the program of this tree is built (host-node, then host-home's oneiron). It runs TEAM-05's booked
# check, copied unchanged as tools/m2/team_reassigned_attempt.sh: its OWN vault in a temporary folder on this machine
# (tools/m2/turn_sessions.sh's fixture, the seats' side of the door); it touches no trial vault and no vault of the lane.
# One line: "handback_own_try: green (...)" or "handback_own_try: red (<what failed>)". Exit 0 green, 1 red, 2 usage.
set -uo pipefail
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
ROOT=$(cd "$HERE/../.." && pwd)
[ $# -eq 0 ] || { sed -n '2,${/^#/!q;p}' "$0"; exit 2; }
exec < /dev/null
T=$(mktemp -d /tmp/m2-handback-own-try.XXXXXX)
trap 'rm -rf "$T"' EXIT
red() { echo "handback_own_try: red ($1)"; exit 1; }

M1_PROGRAM=${M1_PROGRAM:-}
case "$M1_PROGRAM" in ""|/*) ;; *) M1_PROGRAM=$PWD/$M1_PROGRAM ;; esac
if [ -z "$M1_PROGRAM" ]; then
  ( cd "$ROOT" && PATH=$HOME/.cargo/bin:$PATH && cargo build -q --locked -p host-node && cargo build -q --locked -p host-home --bin oneiron ) > "$T/build.log" 2>&1 \
    || red "the program of this tree does not build: $(grep -m1 -E '^error' "$T/build.log" | cut -c1-200)"
  M1_PROGRAM=$(cd "$ROOT" && PATH=$HOME/.cargo/bin:$PATH && cargo metadata -q --format-version 1 --no-deps 2>/dev/null | python3 -I -c 'import json, sys; print(json.load(sys.stdin)["target_directory"])')/debug/oneiron
fi
[ -x "$M1_PROGRAM" ] || red "no program that runs: ${M1_PROGRAM:-none}"

M1_PROGRAM=$M1_PROGRAM M1_CONFIG=/dev/null M1_HOST_B='' M1_MODEL_SERVER='' M1_MODEL_ID='' bash "$HERE/team_reassigned_attempt.sh" > "$T/booked" 2>&1
code=$?
said=$(grep -m1 '^formerly disconnected session delivered its hand-back' "$T/booked" | cut -c1-200)
if [ "$code" -eq 0 ] && [ -n "$said" ]; then
  echo "handback_own_try: green (TEAM-05's booked check passed as written in its own vault: after the Owner reassigned the row to the same builder and its second session accepted, the first session's late hand-back ended nothing; ${said#formerly disconnected session delivered its hand-back: })"
  exit 0
fi
why=$(grep -m1 -E 'AssertionError|fixture failed|Error' "$T/booked" | cut -c1-200)
red "TEAM-05's booked check exited $code: ${said:+$said; }${why:-$(tail -n 2 "$T/booked" | tr '\n' ' ' | cut -c1-200)}"
