#!/usr/bin/env bash
# End only the scratch caller as soon as the door accepts program.land. This is earlier
# than losing the first poll: no caller-side operation after receipt delivery is assured.
# The real effect must finish, the task close and an export follow even then (PAGE 11:33,
# 13:36). Retry is a control only and is not used to produce the first readback.
#   M1_PROGRAM=<oneiron> bash tools/m2/team3_disconnect_at_accept.sh
set -uo pipefail
[ $# -eq 0 ] || { sed -n '2,${/^#/!q;p}' "$0"; exit 2; }
here=$(cd "$(dirname "$0")" && pwd)
eval "$(sed '/^M2_TABLE_EXPORT=/,$d' "$here/team2_lander_disconnect.sh")"
M2_TABLE_EXPORT=$T/export; lane_export || exit 2
(
  eval "$(declare -f lead_a | sed '1s/lead_a/connected_lead_a/')"
  lead_a() {
    if [ "$2" = program.land ]; then
      connected_lead_a "$@" > "$T/accepted" || exit 2
      [ "$(jget "$T/accepted" answer)" = done ] && [ "$(jget "$T/accepted" reads)" = landing ] || exit 2
      exit 77
    fi
    connected_lead_a "$@"
  }
  lane_land seat "$task" main "$T/no-transport" ''
)
[ $? = 77 ] || { echo 'caller did not disconnect at acceptance'; exit 2; }
for i in $(seq 1 150); do sc program.landing "\"$task\"" && [ "$(jget "$T/res" reads)" = landed ] && break; sleep .2; done
[ "$(jget "$T/res" reads)" = landed ] && [ "$(jget "$T/res" commit)" = "$(git -C "$repo" rev-parse main)" ] || { echo 'landing effect not observed'; exit 2; }
# Allow an independent finalizer time to close this one-row table after publication.
for i in $(seq 1 25); do
  sc tasks.get "{\"task\":\"$task\"}" || exit 2
  state=$(jget "$T/res" state); saved=$(python3 -I -c 'import json,sys; print(json.load(open(sys.argv[1]))[0]["state"])' "$T/export/table.json") || exit 2
  [[ $state == Done && $saved == landed ]] && break; sleep .2
done
printf 'accepted, caller gone; effect landed at target; task=%s, latest export=%s, dated copies=%s, transport acks=%s\n' "$state" "$saved" "$(find "$T/export" -maxdepth 1 -type f -name 'table-*.json' | wc -l)" "$(wc -l < "$T/acks")"
[[ $state == Done && $saved == landed ]]
