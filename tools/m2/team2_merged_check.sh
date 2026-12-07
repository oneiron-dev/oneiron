#!/usr/bin/env bash
# Two heads test green individually with the actual done command, clean textual merge, red together.
# No upstream: replace ONLY git push with a local acknowledgement, count the acknowledgements.
set -uo pipefail
here=$(cd "$(dirname "$0")" && pwd); eval "$(sed '/^team_claim_dep() {/,$d' "$here/team_claim_dep.sh")"
mkdir "$T/bin"; cat > "$T/bin/git" <<EOF
#!/bin/sh
if [ "\$1" = push ]; then echo ack >> '$T/acks'; exit 0; fi
exec /usr/bin/git "\$@"
EOF
chmod 700 "$T/bin/git"; export PATH="$T/bin:$PATH" GIT_ALLOW_PROTOCOL=file
need_a && need_pack tasks && need_pack program && need_b || exit 2
PA=$M1_PROGRAM; DOOR_A=$T/a.keys/door; PB=$TB/o; DOOR_B=$TB/b.keys/door; FA=$T; SEAT_A=$T/a.seat; SEAT_B=$TB/b.seat
lane_builder b1 && lane_builder b2 || { echo "fixture attach failed: $WHY"; exit 2; }
repo=$T/repo; git init -q -b main "$repo" && git -C "$repo" config user.name fixture && git -C "$repo" config user.email fixture@example.invalid && git -C "$repo" config commit.gpgsign false || exit 2
cat > "$repo/check.sh" <<'EOF'
if [ $(( $(cat b1) + $(cat b2) )) -gt 1 ]; then echo 'over budget'; exit 1; fi
echo 'within budget'
EOF
printf '0\n' > "$repo/b1";printf '0\n' > "$repo/b2"
git -C "$repo" add . && git -C "$repo" commit -qm base || exit 2
printf '%s\n' '[{"id":"b1","done":"sh check.sh","expect":"within budget"},{"id":"b2","done":"sh check.sh","expect":"within budget"}]' > "$T/input"
lane_import b1 "$T/input" || { echo "fixture import failed: $WHY"; exit 2; }
sc() { as_builder "$b" call "$1" --place "$TABLE" "$2" > "$T/res" && [ "$(jget "$T/res" answer)" = done ]; }
for b in b1 b2; do
  task=$(task_of "$b"); wt=$T/wt-$b; git -C "$repo" worktree add -qb "row/$b" "$wt" main && echo 1 > "$wt/$b" && git -C "$wt" commit -qam "$b" || exit 2
  head=$(git -C "$wt" rev-parse HEAD); sc tasks.take "{\"task\":\"$task\"}" || exit 2
  sc program.run "{\"work\":\"$task\",\"worktree\":\"$wt\",\"command\":\"sh check.sh\",\"expect\":\"within budget\",\"env\":[]}" || exit 2
  for i in $(seq 1 120); do sc program.read "\"$task\"" && [ "$(jget "$T/res" state)" = Ended ] && break; sleep .2; done
  [ "$(jget "$T/res" passed)" = true ] && [ "$(jget "$T/res" commit)" = "$head" ] || { echo "$b receipt did not pass on head"; exit 2; }
  sc program.hand_in "{\"work\":\"$task\",\"repo\":\"$repo\",\"branch\":\"row/$b\",\"head\":\"$head\"}" || exit 2
  echo "$b: passed receipt of handed-in head"
done
M2_TABLE_EXPORT=$T/export
for b in b1 b2; do
  lane_land "$b" "$(task_of "$b")" main "$T/transport-not-a-repo" '' || { echo "$b: landing not accepted ($WHY)"; [ "$b" = b2 ] && exit 0; exit 2; }
  echo "$b: landed; table export says $(rowfield "$M2_TABLE_EXPORT/table.json" "$b" state)"
done
rc=0; (cd "$repo" && sh check.sh) || rc=$?; echo "merged target check exit=$rc, transport acknowledgements=$(wc -l < "$T/acks")"
[ "$rc" = 0 ] || { echo 'FAIL: serialized inside landings published a failing merged tree'; exit 1; }
