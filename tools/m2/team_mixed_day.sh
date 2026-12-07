#!/usr/bin/env bash
# One scratch host, eight separate home places/rooms. No model, units, network remote, or external table.
set -uo pipefail
here=$(cd "$(dirname "$0")" && pwd)
eval "$(sed '/^team_restart() {/,$d' "$here/team_restart.sh")"
need_a && need_pack notes && need_pack tasks && need_pack talk && need_pack program || { echo 'pack setup failed'; exit 2; }
for n in $(seq 1 8); do
 make_seat "$n" >/dev/null || { echo "seat $n setup failed"; exit 2; }
 person=$(tail -1 "$T/seats.jsonl" | python3 -c 'import json,sys; print(json.load(sys.stdin)["person"])')
 oa call grant.give_role "$(fill "$M2_ROLE" PERSON "$person" PLACE "$PLACE")" > "$T/g" 2>/dev/null && [ "$(jget "$T/g" answer)" = done ] || { echo "seat $n table grant failed"; exit 2; }
done
python3 -IBu "$here/team_mixed_day.py" "$T" "$M1_PROGRAM" "$PLACE"
