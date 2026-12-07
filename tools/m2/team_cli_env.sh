#!/usr/bin/env bash
# A documented, authorized own-role read; the same keyed seat in both calls.
set -uo pipefail
here=$(cd "$(dirname "$0")" && pwd)
eval "$(sed '/^turn_sessions() {/,$d' "$here/turn_sessions.sh")"
need_a && need_pack talk && make_person >/dev/null || exit 2
export ONEIRON_DOOR="$T/a.seat" ONEIRON_AS="$KA" ONEIRON_PLACE="$PLACE"
"$M1_PROGRAM" --as "$KA" call people.read --place "$PLACE" null > "$T/ok" 2>/dev/null || exit 2
"$M1_PROGRAM" call people.read --place "$PLACE" null > "$T/read" 2>"$T/err" || { grep -o 'host.door_not_the_owners_side' "$T/read" "$T/err" | head -1; echo 'same seat read was refused with its key supplied as ONEIRON_AS'; exit 1; }
