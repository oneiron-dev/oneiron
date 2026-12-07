#!/usr/bin/env bash
# The old landing wrapper is still alive. Its task read sees try 1, the Owner reassigns to the same
# person, then the wrapper's previously prepared finish reaches the door. Only one valid landing.
set -uo pipefail
here=$(cd "$(dirname "$0")" && pwd);eval "$(sed '/^M2_TABLE_EXPORT=/,$d' "$here/team2_lander_disconnect.sh")"
M2_TABLE_EXPORT=$T/export
at_table() {
  oa "$@" || return 1
  if [ "$2" = tasks.get ] && [ ! -e "$T/second-try" ]; then
     oa call tasks.reassign --place "$TABLE" "{\"task\":\"$task\",\"to\":\"$LEAD\"}" > "$T/reassigned" && [ "$(jget "$T/reassigned" answer)" = done ] || return 1
     lead_a call tasks.accept --place "$TABLE" "{\"task\":\"$task\"}" > "$T/second-try" && [ "$(jget "$T/second-try" answer)" = done ] || return 1
  fi
}
rc=0; lane_land seat "$task" main "$T/no-transport" '' || rc=$?
sc tasks.tries "{\"task\":\"$task\"}" || exit 2
python3 -I - "$T" "$rc" <<'PY'
import json,sys,pathlib
d=pathlib.Path(sys.argv[1]);out=lambda name:json.load(open(d/name))['output'];old=out('land.task')['attempt'];new=out('second-try')['attempt']; assert old and new and old!=new
tries=out('res'); byid={t['attempt']: t['ended'] and t['ended']['how'] for t in tries['tries']}; print('wrapper read try 1, new session accepted try 2; wrapper exit=%s; final state=%s; try ends: old=%s new=%s' % (sys.argv[2],tries['state'],byid[old],byid[new]));assert byid[new] is None and tries['state']=='Taken', 'the old landing marked the replacement session’s try Done'
PY
