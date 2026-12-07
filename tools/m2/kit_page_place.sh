#!/usr/bin/env bash
# kit_page_place.sh: THE BUILDER KIT READS THE SHARED PAGE AT THE PLACE WHERE IT LISTS IT (row t08-kit-page-place; TEAM-08
# of the batch read of the team: tools/m2/BUILDER.md step 4 listed the notes with tcall, at the table, then read the note
# PAGE.md with call, at the builder's own place, and a note is read at its own place: notes.no_such_note). On ONE machine,
# its OWN scratch vault.
#   [M1_PROGRAM=<oneiron>] bash tools/m2/kit_page_place.sh
# With no M1_PROGRAM, the program of this tree is built (cargo build -p host-home --bin oneiron). The booked check of the
# batch read, unchanged (tools/review/test_team_kit_day.py Team.test_read_the_page_using_the_builder_kit): a note titled
# PAGE.md at the table, listed there; the command step 4 of BUILDER.md names for its brief view (tcall or call, read from
# the page itself) answers the same brief as at the table. One line: "kit_page_place: green (...)" or
# "kit_page_place: red (<what failed>)". Exit 0 green, 1 red, 2 usage.
set -uo pipefail
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
ROOT=$(cd "$HERE/../.." && pwd)
[ $# -eq 0 ] || { sed -n '2,${/^#/!q;p}' "$0"; exit 2; }
exec < /dev/null
T=$(mktemp -d /tmp/m2-kit-page-place.XXXXXX)
trap 'rm -rf "$T"' EXIT
red() { echo "kit_page_place: red ($1)"; exit 1; }
M1_PROGRAM=${M1_PROGRAM:-}
case "$M1_PROGRAM" in ""|/*) ;; *) M1_PROGRAM=$PWD/$M1_PROGRAM ;; esac
if [ -z "$M1_PROGRAM" ]; then
  ( cd "$ROOT" && PATH=$HOME/.cargo/bin:$PATH && cargo build -q -p host-home --bin oneiron ) > "$T/build.log" 2>&1 \
    || red "the program of this tree does not build: $(grep -m1 -E '^error' "$T/build.log" | cut -c1-200)"
  M1_PROGRAM=${CARGO_TARGET_DIR:-$ROOT/target}/debug/oneiron
  case "$M1_PROGRAM" in /*) ;; *) M1_PROGRAM=$ROOT/$M1_PROGRAM ;; esac
fi
[ -x "$M1_PROGRAM" ] || red "no program at $M1_PROGRAM"
# the booked check finds the program as <CARGO_TARGET_DIR>/debug/oneiron
mkdir -p "$T/target/debug" && ln -s "$M1_PROGRAM" "$T/target/debug/oneiron"
( cd "$ROOT" && CARGO_TARGET_DIR="$T/target" timeout 600 python3 -IB tools/review/test_team_kit_day.py Team.test_read_the_page_using_the_builder_kit ) > "$T/booked.log" 2>&1 \
  || red "TEAM-08's booked check: $( (grep -m1 -E '^[A-Za-z.]*(Error|Exception|Timeout)' "$T/booked.log" || tail -n 1 "$T/booked.log") | cut -c1-400)"
op=$(sed -n '/^4\. /,/^5\. /p' "$ROOT/tools/m2/BUILDER.md" | grep -o -m1 -E '\b(tcall|call) notes\.brief\.view')
echo "kit_page_place: green (TEAM-08's booked check unchanged: a note titled PAGE.md listed at the table reads back the same brief with step 4's own command, $op)"
