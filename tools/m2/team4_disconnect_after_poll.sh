#!/usr/bin/env bash
# Lose the caller after it receives the first *landed* reply, before it can close the row.
# Its lock was live when the worker finished; the other two disconnect checks cut earlier.
# Read only the fixture's door, exports and local target. No manual retry before inspection.
set -uo pipefail
[ $# = 0 ] || { sed -n '2,${/^#/!q;p}' "$0"; exit 2; }
here=$(cd "$(dirname "$0")" && pwd)
eval "$(sed '/^M2_TABLE_EXPORT=/,$d' "$here/team2_lander_disconnect.sh")"
M2_TABLE_EXPORT=$T/export; lane_export || exit 2
(
  eval "$(declare -f lead_a | sed '1s/lead_a/live_lead_a/')"
  lead_a() {
    if [ "$2" = program.landing ]; then
      live_lead_a "$@" > "$T/poll.reply" || return 1
      cat "$T/poll.reply"
      [ "$(jget "$T/poll.reply" reads)" != landed ] || exit 77
      return 0
    fi
    live_lead_a "$@"
  }
  lane_land seat "$task" main "$T/no-transport" ''
)
[ $? = 77 ] || { echo 'UNRUN: did not disconnect on the landed reply'; exit 2; }
sc program.landing "\"$task\"" && [ "$(jget "$T/res" reads)" = landed ] && [ "$(jget "$T/res" commit)" = "$(git -C "$repo" rev-parse main)" ] || exit 2
for _ in $(seq 1 30); do
  sc tasks.get "{\"task\":\"$task\"}" || exit 2; state=$(jget "$T/res" state)
  saved=$(python3 -I -c 'import json,sys; print(json.load(open(sys.argv[1]))[0]["state"])' "$T/export/table.json") || exit 2
  [[ $state == Done && $saved == landed ]] && break; sleep .2
done
copies=$(find "$T/export" -maxdepth 1 -type f -name 'table-*.json' | wc -l)
printf 'caller held its lock through first landed reply; commit = target; acks=%s, task=%s, latest export=%s, dated copies=%s (one baseline)\n' "$(wc -l < "$T/acks")" "$state" "$saved" "$copies"
[[ $state == Done && $saved == landed && $copies -gt 1 ]]
