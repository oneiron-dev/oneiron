#!/usr/bin/env bash
# No other caller, no other seat: one key's public kit against its own scratch room.
set -uo pipefail
here=$(cd "$(dirname "$0")" && pwd); eval "$(sed '/^turn_sessions() {/,$d' "$here/turn_sessions.sh")"
need_a && need_pack talk && need_pack notes && make_person > /dev/null || { echo 'fixture setup failed'; exit 2; }
python3 -IBu "$here/team2_recall_bytes.py" "$M1_PROGRAM" "$T" "$KA" "$PLACE" "$ROOM"
