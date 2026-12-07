#!/usr/bin/env bash
# landing_two_inputs_export.sh: A BUILDER'S STEP-9 LANDING IS HANDED NO TABLE-EXPORT DESTINATION
# The movement's page (PAGE.md 11:33, M2-03 (b)): "from the switch on, the table is exported to a file outside the
# vault after every landing, so no program can take the only copy". BUILDERS.md step 9 tells a builder to run lane.sh
# land with the two inputs it is handed (its key folder and the seats' path) and "P and TABLE as above"; landed, "THE
# TABLE IS EXPORTED whole outside the vault (row lane-table-export: table-<time>.json at the setting M2_TABLE_EXPORT,
# else the record table-export beside the vault)". tools/m2/lane.sh:466 reads exactly those two sources; a seat-mode
# caller (lane.sh:518) sets FA="" (no record beside the vault is its to read) and the kit (lane.sh:140, attach.sh's
# kit()) hands no M2_TABLE_EXPORT. This test asks that the environment the kit and BUILDER.md hand a builder name an
# export destination, or that the landing with those inputs export the table. It reads the sources and the kit's own
# printed lines; no vault, no unit, no program, no key is touched.
# One line: "landing_two_inputs_export: green (...)" or "landing_two_inputs_export: red: <...>". Exit 0, 1, 2.
set -uo pipefail
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
ROOT=$(cd "$HERE/../.." && pwd)
[ $# -eq 0 ] || { sed -n '2,17p' "$0"; exit 2; }
exec < /dev/null
T=$(mktemp -d /tmp/m2-two-inputs-export.XXXXXX)
trap 'rm -rf "$T"' EXIT
red() { echo "landing_two_inputs_export: red: $*"; exit 1; }

# the kit's own lines, as attach.sh prints them for a builder: the exported variables a harness is handed
( cd "$ROOT" && env -i PATH=/usr/bin:/bin HOME="$T" bash -c '
set -uo pipefail
. tools/m2/lane.sh
T=$(mktemp -d); trap "rm -rf $T" EXIT
PA=/bin/true; KA=/tmp/key-engine; KB=/tmp/key-engine-b; SEAT_A=/tmp/lane.seats; COMPANY=place-own; ROOM=room-own
LEAD=0123456789abcdef0123456789abcdef01234567; OWNER=owner; A_VAULT=0123456789ab; DOOR_A=/tmp/door; M1_HOST_B=
HARNESS=claude-code
kit engine > "$T/kit" || exit 9
cat "$T/kit"
' > "$T/kit" 2> "$T/kit.err" ) || red "the kit's lines were not printed: $(head -c 300 "$T/kit.err")"
# 1. the kit the builder is handed names no destination of the table's export
if grep -q 'M2_TABLE_EXPORT' "$T/kit"; then
  echo "passed: the kit names the table's export destination"
else
  red "the kit attach.sh prints for a builder $(sed -n '140p' "$ROOT/tools/m2/lane.sh") names no M2_TABLE_EXPORT (the only setting lane_export_to reads besides the vault's record, lane.sh:466), and a seat-mode landing has FA=\"\" (lane.sh:518) so it cannot read the record beside the vault either; with the two inputs BUILDER.md hands it, step 9's landing cannot export the table"
fi
# 2. the environment line BUILDER.md hands the builder names no destination either
line=$(grep -m1 'Every command below runs with those two alone' "$ROOT/tools/m2/BUILDER.md")
[ -n "$line" ] || red "BUILDER.md no longer carries the two-input environment line (the check is stale)"
case "$line" in *'M2_TABLE_EXPORT='*) echo "passed: BUILDER.md's environment line names the table's export destination";; \
  *) red "BUILDER.md:10-12 hands a builder P, ONEIRON_DOOR, ONEIRON_AS, ONEIRON_PLACE, ONEIRON_ROOM and TABLE, and no export destination; step 9 (BUILDER.md:27-34) promises 'Landed, THE TABLE IS EXPORTED whole outside the vault'";; esac
echo "landing_two_inputs_export: green (the kit and BUILDER.md's two-input environment name a table-export destination, so a builder's step-9 landing can export the table outside the vault)"
