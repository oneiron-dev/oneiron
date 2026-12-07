#!/usr/bin/env bash
# Restore board rows before all seat kits have been restored; then restore the expected seat and re-run import.
set -uo pipefail
here=$(cd "$(dirname "$0")" && pwd)
. "$here/lane.sh"; eval "$(sed '/^turn_sessions() {/,$d' "$here/turn_sessions.sh")"
need_a && need_pack talk && need_pack tasks || exit 2
FA=$T; PA=$M1_PROGRAM; SEAT_A=$T/a.seat; TABLE=$PLACE
# The import itself is the Owner's act. In phase 1 the existing import attachment is used only for its place record.
printf 'person=fixture-importer\nplace=%s\nroom=fixture\n' "$PLACE" > "$FA/lead-importer.made"
printf '[{"id":"one","state":"claimed","claimed_by":"later","piece":"sampling","done":"true"}]\n' > "$T/rows"
lane_import importer "$T/rows" || { echo 'initial import failed'; exit 2; }
task=$(awk '$1=="row" && $2=="one"{print $3}' "$FA/imported"); ref="{\"task\":\"$task\"}"
oa call tasks.get --place "$TABLE" "$ref" > "$T/source" && [ "$(jget "$T/source" state)" = Open ] && [ "$(jget "$T/source" open_to_take)" = false ] || exit 2
make_person >/dev/null || exit 2; ln -s "$T/lead" "$T/lead-later"; printf 'person=%s\nplace=%s\nroom=%s\n' "$LEAD" "$PLACE" "$ROOM" > "$FA/lead-later.made"
lane_import later "$T/rows"; result=$?; detail=$WHY
oa call tasks.get --place "$TABLE" "$ref" > "$T/final" || exit 2
printf 'reimport rc=%s after claimer attached; state=%s, open_to_take=%s; %s\n' "$result" "$(jget "$T/final" state)" "$(jget "$T/final" open_to_take)" "$detail"
[ "$result" = 0 ] && [ "$(jget "$T/final" holder)" = "$LEAD" ] || exit 1
