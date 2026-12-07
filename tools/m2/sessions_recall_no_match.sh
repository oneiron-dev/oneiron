#!/usr/bin/env bash
# sessions_recall_no_match.sh: A START WHOSE WORDS NO NOTE HOLDS STILL READS 64 PRIOR TURNS WHOLE (row t2-17's other side).
#   [M1_PROGRAM=<oneiron>] bash tools/m2/sessions_recall_no_match.sh
# The check seeds 64 Complete turns of 70,000 bytes in one scratch room and runs the start hook with a word no note
# holds. `found_any` is false, so hosts/node/src/hook.rs:866-871 makes every Complete turn a `may_show` candidate and
# :873-879 reads all 64 whole; the start shows none of them. Expected (PAGE 05:21: start about a second and not grow
# with the vault; row t2-17: a start transfers only the turns it shows): a small reply and no prior-turn body. Observed:
# about 13 MB on the wire. One line: "sessions recall no match: green (...)" or "red (<what failed>)".
# Runs no program build and starts no vault but this check's own (tools/m1/lib.sh, a scratch host); no model, no B.
# Exit 0 green, 1 red, 2 usage.
set -uo pipefail
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
# shellcheck source=turn_sessions.sh
eval "$(sed '/^turn_sessions() {/,$d' "$HERE/turn_sessions.sh")"
while [ $# -gt 0 ]; do
  case "$1" in
    --keep) M1_KEEP=1; shift ;;
    *) sed -n '2,${/^#/!q;p}' "$0"; exit 2 ;;
  esac
done
exec < /dev/null
need_a && need_pack notes && need_pack talk && make_person > /dev/null || { echo 'fixture setup failed'; exit 2; }
python3 -IBu "$HERE/sessions_recall_no_match.py" "$M1_PROGRAM" "$T" "$KA" "$PLACE" "$ROOM"
