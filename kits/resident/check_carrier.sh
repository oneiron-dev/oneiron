#!/usr/bin/env bash
# [M1_PROGRAM=<oneiron>] bash kits/resident/check_carrier.sh
# A moved resident, its carrier and two local hosts in a fresh scratch vault.
set -uo pipefail
umask 077
red() { echo "resident carrier: red: $1" >&2; exit 1; }
unset CDPATH M2_VAULT M2_ALSO_AT INTO MEMORY_DIRS VAULT_HOST
unset ONEIRON_DOOR ONEIRON_AS ONEIRON_PLACE ONEIRON_ROOM ONEIRON_SESSION ONEIRON_TABLE ONEIRON_MODEL ONEIRON_HARNESS
M1_CONFIG=/dev/null M1_KEEP=0 M1_MODEL_SERVER='' M1_MODEL_ID=''
HERE=$(cd "$(dirname "$0")/../../tools/m2" && pwd) || exit 1
m3=$(cd "$HERE/../m3" && pwd) || exit 1
if [[ -z ${M1_PROGRAM:-} ]]; then
  cd "$HERE/../.." && cargo build --offline --locked -q -p host-node -p host-home || red "could not build oneiron"
  M1_PROGRAM=${CARGO_TARGET_DIR:-target}/debug/oneiron
fi
# Use the same setup and EXIT cleanup as carrier_seat.sh, not the team table test.
. <(sed '/^HERE=/d; /^build() {/,$d' "$HERE/team_claim_dep.sh") || red "scratch setup failed"
. "$m3/move_resident_in.sh" || red "could not load move_resident_in"
. "$m3/carrier.sh" || red "could not load carrier_make"
need_a && need_pack notes && need_pack talk && need_b || red "$WHY"
PA=$M1_PROGRAM; DOOR_A=$T/a.keys/door; PB=$TB/o; DOOR_B=$TB/b.keys/door; FA=$T; SEAT_A=$T/a.seat; SEAT_B=$TB/b.seat

resident=cedar
mkdir "$T/folder" && printf '# State\nThe cedar inventory needs a count.\n' > "$T/folder/STATE.md" || red "resident fixture"
CLAUDE_CONFIG_DIR=$T/config move_resident_in "$resident" "$T/folder" > "$T/move" 2>&1 || red "move: $WHY $(first "$T/move")"
grep -Eq '^moved_at=[0-9]+$' "$FA/lead-$resident.made" || red "no resident move recorded"
carrier_make "$resident" > "$T/make" 2>&1 || red "make: $WHY $(first "$T/make")"
[[ -n $CARRIER && -n $CGRANT && $CARRIER != "$LEAD" && $CARRIER != "$OWNER" ]] || red "expected a distinct carrier and its Grant"
[[ $CK == "$FA/carrier-$resident" && -d $CK && ! $CK -ef $KA ]] || red "expected a separate carrier key"
first_person=$CARRIER first_grant=$CGRANT

# The three read/take powers are separate from carrier.sh's two turn writes.
# No other power (including any notes power) belongs in this Grant.
python3 -I -c '
import json, sys
powers = set(json.loads(sys.argv[1]))
carrier = {"talk.wake.read", "talk.wake.take", "talk.read.place_asks"}
writes = {"talk.turn.job_end", "talk.turn.carry_answer"}
sys.exit(not (carrier <= powers <= carrier | writes))' "$CPOWERS" || red "unexpected carrier powers: $CPOWERS"

# Each invocation has just the named key, at the seats' side of the door.
as_seat() (
  key=$1; shift
  cd "$T" && env -i PATH=/usr/bin:/bin ONEIRON_PROGRAM="$PA" ONEIRON_DOOR="$SEAT_A" ONEIRON_AS="$key" "$@"
)
reason='count the cedar inventory'
as_seat "$KA" bash "$m3/company_wake.sh" set "$COMPANY" "$(( $(date +%s) - 1 ))" "$reason" > "$T/set" || red "resident could not set a wake"
wake=$(as_seat "$CK" bash "$m3/company_wake.sh" read "$COMPANY" "$ROOM" "$LEAD") || red "carrier could not read the wake"
[[ $wake == "due now: the wake the lead set: $reason" ]] || red "unexpected wake: $wake"
echo "resident wake: $wake"

question='May I share the cedar inventory?'
asked=$(as_seat "$KA" bash "$m3/company_asks.sh" ask "$COMPANY" "$ROOM" "$OWNER" "$question") || red "resident could not ask the Owner"
[[ $asked =~ ^asked:\ ([[:xdigit:]]+)$ ]] || red "no turn ID: $asked"
turn=${BASH_REMATCH[1]}
open=$(as_seat "$CK" bash "$m3/company_asks.sh" read "$COMPANY" "$ROOM") || red "carrier could not read the asks"
[[ $open =~ ^"$turn"$'\task\t'[0-9]+$'\t'"$question"$ ]] || red "expected the resident's open ask $turn, got: $open"
echo "resident ask: $open"

# An unknown verb is not evidence of a missing power. Test the pack's actual
# list verb (also used by move_resident_in) as well as the name in the row.
refused() {
  local verb=$1 expected=$2
  as_seat "$CK" "$PA" call "$verb" --place "$COMPANY" "$M2_NOTES" > "$T/list" 2> "$T/list.err" && red "carrier could call $verb"
  [[ $(jget "$T/list" word) == "$expected" ]] || red "$verb: expected $expected, got $(first "$T/list.err" "$T/list")"
  echo "resident carrier: $verb refused: $expected"
}
refused notes.read.list gate.no_such_verb
refused notes.list grant.missing_power

# Clear the outputs so a no-op that fails to return the IDs cannot pass.
CARRIER='' CGRANT=''
carrier_make "$resident" > "$T/remake" 2>&1 || red "remake: $WHY $(first "$T/remake")"
[[ $CARRIER == "$first_person" ]] || red "remake changed the carrier person"
[[ $CGRANT == "$first_grant" ]] || red "remake changed the Grant"
echo "resident carrier: green: remake returned the same person and Grant"
