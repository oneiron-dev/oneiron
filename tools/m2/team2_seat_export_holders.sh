#!/usr/bin/env bash
# Read at the shared table only, as in the keyed landing wrapper. The two phases have independent scratch A/B processes on one host.
set -uo pipefail
here=$(cd "$(dirname "$0")" && pwd); carry=$(mktemp -d); trap 'rm -rf "$carry"' EXIT
printf '%s\n' '[{"id":"left","state":"claimed","claimed_by":"b1"},{"id":"right","state":"claimed","claimed_by":"b2"}]' > "$carry/initial"
phase() (
  input=$1; mode=$2; set --
  eval "$(sed '/^team_claim_dep() {/,$d' "$here/team_claim_dep.sh")"
  need_a && need_pack tasks && need_pack program && need_b || exit 2
  PA=$M1_PROGRAM; DOOR_A=$T/a.keys/door; PB=$TB/o; DOOR_B=$TB/b.keys/door; FA=$T; SEAT_A=$T/a.seat; SEAT_B=$TB/b.seat
  lane_builder b1 && lane_builder b2 && lane_import b1 "$input" || { echo "fixture import or attachments failed: $WHY"; exit 2; }
  left=$(task_of left); right=$(task_of right)
  for label in left right; do oa call tasks.get --place "$TABLE" "{\"task\":\"${!label}\"}" > "$T/$label.get" || exit 2; done
  l=$(jget "$T/left.get" state); r=$(jget "$T/right.get" state); [[ $l == Taken && $(jget "$T/left.get" holder) == "$(person_of b1)" ]] || { echo "b1 control did not get its claim"; exit 2; }
  if [[ $mode == source ]]; then
    [[ $r == Taken && $(jget "$T/right.get" holder) == "$(person_of b2)" ]] || exit 2
    lane_export "$carry/owner" || { echo "Owner export failed: $WHY"; exit 2; }
    ( P=$PA; M2_SEAT_TABLE=$TABLE; ONEIRON_AS=$FA/lead-b1; ONEIRON_DOOR=$SEAT_A; seat_inputs b1 && lane_export "$carry/seat" ) || { echo 'two-input export refused'; exit 2; }
    python3 -I - "$carry" <<'PY' || exit 2
import json,sys,pathlib
root=pathlib.Path(sys.argv[1]); names=lambda s: {r['id']:r['claimed_by'] for r in json.load(open(root/s/'table.json'))}
a,b=names('owner'),names('seat');assert a=={'left':'b1','right':'b2'}
print('source: both claims Taken; exported names match Owner: left=%s right=%s' % (a['left']==b['left'],a['right']==b['right']))
PY
  else
    ok=false; [[ $r == Taken && $(jget "$T/right.get" holder) == "$(person_of b2)" ]] && ok=true
    echo "fresh restore, both builders attached: b1=$l b2=$r, b2 owns its original claim=$ok, open_to_take=$(jget "$T/right.get" open_to_take)"
    [[ $ok == true ]]
  fi
)
phase "$carry/initial" source && phase "$carry/seat/table.json" restored
