#!/usr/bin/env bash
# End only the fixture's lane_land caller, just after the door accepts program.land.
# The scratch host and its operation continue. Git transport is acknowledgement-only.
set -uo pipefail
here=$(cd "$(dirname "$0")" && pwd); . "$here/lane.sh"; eval "$(sed '/^turn_sessions() {/,$d' "$here/turn_sessions.sh")"
mkdir "$T/bin"; cat > "$T/bin/git" <<EOF
#!/bin/sh
if [ "\$1" = push ]; then echo ack >> '$T/acks'; exit 0; fi
exec /usr/bin/git "\$@"
EOF
chmod 700 "$T/bin/git"; export PATH="$T/bin:$PATH" GIT_ALLOW_PROTOCOL=file
need_a && need_pack talk && need_pack tasks && need_pack program && make_person >/dev/null || exit 2
FA=$T; PA=$M1_PROGRAM; SEAT_A=$T/a.seat; TABLE=$(oa id);echo "$TABLE" > "$FA/table"; ln -s "$KA" "$FA/lead-seat"; printf 'person=%s\nplace=%s\nroom=%s\n' "$LEAD" "$PLACE" "$ROOM" > "$FA/lead-seat.made"
printf '%s\n' '[{"id":"r","done":"true"}]' > "$T/input"
lane_import seat "$T/input" || exit 2; task=$(awk '$1=="row" && $2=="r"{print $3;exit}' "$FA/imported");sc() { lead_a call "$1" --place "$TABLE" "$2" > "$T/res" && [ "$(jget "$T/res" answer)" = done ]; }
repo=$T/repo;git init -q -b main "$repo" && git -C "$repo" config user.name fixture && git -C "$repo" config user.email fixture@example.invalid && git -C "$repo" config commit.gpgsign false && git -C "$repo" commit --allow-empty -qm base || exit 2
wt=$T/wt;git -C "$repo" worktree add -qb topic "$wt" main && echo 'A result' > "$wt/output" && git -C "$wt" add . && git -C "$wt" commit -qm topic || exit 2
head=$(git -C "$wt" rev-parse HEAD);sc tasks.take "{\"task\":\"$task\"}" && sc program.run "{\"work\":\"$task\",\"worktree\":\"$wt\",\"command\":\"true\",\"expect\":\"\",\"env\":[]}" || exit 2
for i in $(seq 1 120); do sc program.read "\"$task\"" && [ "$(jget "$T/res" state)" = Ended ] && break; sleep .2; done
[ "$(jget "$T/res" passed)" = true ] && [ "$(jget "$T/res" commit)" = "$head" ] && sc program.hand_in "{\"work\":\"$task\",\"repo\":\"$repo\",\"branch\":\"topic\",\"head\":\"$head\"}" || exit 2
M2_TABLE_EXPORT=$T/export;lane_export || exit 2
(
  eval "$(declare -f lead_a | sed '1s/lead_a/live_lead_a/')"
  lead_a() { if [ "$2" = program.landing ]; then exit 77; fi; live_lead_a "$@"; }
  lane_land seat "$task" main "$T/no-transport" ''
)
[ $? = 77 ] || { echo 'fixture did not lose the caller before polling'; exit 2; }
for i in $(seq 1 120); do sc program.landing "\"$task\"" && [ "$(jget "$T/res" reads)" = landed ] && break; sleep .2; done
[ "$(jget "$T/res" reads)" = landed ] && [ "$(jget "$T/res" commit)" = "$(git -C "$repo" rev-parse main)" ] || { echo 'landing did not move the fixture target'; exit 2; }
sc tasks.get "{\"task\":\"$task\"}" || exit 2
state=$(jget "$T/res" state); saved=$(python3 -I -c 'import json,sys;print(json.load(open(sys.argv[1]))[0]["state"])' "$T/export/table.json");copies=$(find "$T/export" -maxdepth 1 -type f -name 'table-*.json' | wc -l)
echo "caller ended before first poll; program=landed, commit=target, task=$state, latest export=$saved, dated copies=$copies (1 baseline)"
# Explicit rerun distinguishes lost finalization from an irrecoverable repository.
lane_land seat "$task" main "$T/no-transport" '' || { echo "manual retry failed: $WHY"; exit 2; };sc tasks.get "{\"task\":\"$task\"}" || exit 2
echo "after an explicit retry: task=$(jget "$T/res" state), transport acknowledgements=$(wc -l < "$T/acks")"
[ "$state" = Done ] && [ "$saved" = landed ] && [ "$copies" -gt 1 ]
