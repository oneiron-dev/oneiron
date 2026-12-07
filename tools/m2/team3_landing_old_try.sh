#!/usr/bin/env bash
# One task, one person, two tries. Hand in on try 1 and start its real landing. The Owner
# reassigns to the same person and the replacement session accepts BEFORE the landing reads
# the task to finish it. A valid old landing must not complete try 2. Scratch vault and local
# transport acknowledgement only; nothing leaves the fixture.
#   M1_PROGRAM=<oneiron> bash tools/m2/team3_landing_old_try.sh
set -uo pipefail
[ $# -eq 0 ] || { sed -n '2,${/^#/!q;p}' "$0"; exit 2; }
here=$(cd "$(dirname "$0")" && pwd)
eval "$(sed '/^M2_TABLE_EXPORT=/,$d' "$here/team2_lander_disconnect.sh")"
M2_TABLE_EXPORT=$T/export
sc tasks.get "{\"task\":\"$task\"}" || exit 2
old=$(jget "$T/res" attempt) || exit 2
at_table() {
  if [ "$2" = tasks.get ] && [ ! -e "$T/replacement" ]; then
    oa call tasks.reassign --place "$TABLE" "{\"task\":\"$task\",\"to\":\"$LEAD\"}" > "$T/assign" && [ "$(jget "$T/assign" answer)" = done ] || return 1
    lead_a call tasks.accept --place "$TABLE" "{\"task\":\"$task\"}" > "$T/replacement" && [ "$(jget "$T/replacement" answer)" = done ] || return 1
  fi
  oa "$@"
}
rc=0; lane_land seat "$task" main "$T/no-transport" '' || rc=$?
sc program.landing "\"$task\"" && [ "$(jget "$T/res" reads)" = landed ] && [ "$(jget "$T/res" head)" = "$head" ] || exit 2
new=$(jget "$T/replacement" attempt) && [ -n "$new" ] && [ "$old" != "$new" ] || exit 2
sc tasks.tries "{\"task\":\"$task\"}" || exit 2
python3 -I - "$T/res" "$old" "$new" "$rc" <<'PY'
import json,sys
v=json.load(open(sys.argv[1]))['output']; end={t['attempt']: (t['ended'] or {}).get('how') for t in v['tries']};old,new=sys.argv[2:4]
assert end[old]=='GivenBack',end[old]
print(f"handed-in head landed; replacement accepted before close read; wrapper exit={sys.argv[4]}, task={v['state']}, first try={end[old]}, second try={end[new]}")
assert end[new] is None and v['state']=='Taken', 'a landing of the first try finished the second try'
PY
