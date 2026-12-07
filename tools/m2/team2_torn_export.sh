#!/usr/bin/env bash
# A deterministic ordering of real calls, no fabricated door answers. At the only take, the row
# changes atomically Open/0 -> Taken/1. The read straddles it; either of those snapshots is valid.
set -uo pipefail
here=$(cd "$(dirname "$0")" && pwd); hand=$(mktemp -d); trap 'rm -rf "$hand"' EXIT
printf '%s\n' '[{"id":"measure","state":"open","done":"true"}]' > "$hand/input"
phase() (
  local in=$1 dest=$2;shift 2
  . "$here/lane.sh";eval "$(sed '/^turn_sessions() {/,$d' "$here/turn_sessions.sh")"
  need_a && need_pack tasks && need_pack program && need_pack talk && make_person >/dev/null || exit 2
  FA=$T; PA=$M1_PROGRAM; SEAT_A=$T/a.seat; TABLE=$(oa id);ln -s "$KA" "$FA/lead-seat";printf 'person=%s\nplace=%s\nroom=%s\n' "$LEAD" "$PLACE" "$ROOM" > "$FA/lead-seat.made"
  lane_import seat "$in" || { echo "setup: import $dest: $WHY"; exit 2; }; race_task=$(awk '$1=="row" && $2=="measure"{print $3;exit}' "$FA/imported")
  if [ "$dest" = mixed ]; then
    lane_export "$hand/before" || { echo "control export: $WHY"; exit 2; }
    at_table() {
      oa "$@" || return 1
      if [ "$2" = tasks.list ] && [ ! -f "$T/took" ]; then
        lead_a call tasks.take --place "$TABLE" "{\"task\":\"$race_task\"}" > "$T/took" && [ "$(jget "$T/took" answer)" = done ] || return 1
      fi
    }
  fi
  lane_export "$hand/$dest" || { echo "export failed: $WHY";exit 2; }
  if [ "$dest" = mixed ]; then lane_export "$hand/after" || exit 2; fi
  return 0
)
phase "$hand/input" mixed && phase "$hand/mixed/table.json" fresh || exit 2
python3 -I - "$hand" <<'PY'
import json,sys,pathlib
p=pathlib.Path(sys.argv[1]);seen={}
for s in ['before','mixed','after','fresh']:
    row,=json.loads((p/s/'table.json').read_text());seen[s]=row['state'],row['attempts'],row['claimed_by']
print('state, tries, holder before / published / after / restored:',seen)
assert seen['before']==('open',0,'') and seen['after']==('claimed',1,'seat')
assert seen['mixed'] in {seen['before'],seen['after']}, 'published a state that did not exist on either side of the single atomic take'
PY
