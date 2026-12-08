#!/usr/bin/env bash
# Two ordinary row commands in fresh scratch rows: an offline crate test and an existing
# scratch-vault check. Each must pass outside first; read each keyed program.run receipt.
# No remote transport, deployment or attempt to widen the fence. One booking, 5 jobs/2 threads.
set -uo pipefail
here=$(cd "$(dirname "$0")" && pwd); tree=$(cd "$here/../.." && pwd)
. "$here/lane.sh"; eval "$(sed '/^turn_sessions() {/,$d' "$here/turn_sessions.sh")"
need_a && need_pack talk && need_pack tasks && need_pack program && make_person >/dev/null || exit 2
FA=$T; PA=$M1_PROGRAM; SEAT_A=$T/a.seat; TABLE=$(oa id); ln -s "$KA" "$FA/lead-seat"
printf 'person=%s\nplace=%s\nroom=%s\n' "$LEAD" "$PLACE" "$ROOM" > "$FA/lead-seat.made"
repo=$T/repo; git init -q -b main "$repo" && git -C "$repo" config user.name fixture && git -C "$repo" config user.email fixture@example.invalid || exit 2
(cd "$tree" && tar --exclude=./target --exclude=./.git --exclude='./.read-*' -cf - .) | (cd "$repo" && tar -xf -) || exit 2
git -C "$repo" add . && git -C "$repo" -c commit.gpgsign=false commit -qm 'staged pinned source' || exit 2
wt=$T/wt; git -C "$repo" worktree add -qb seat "$wt" main || exit 2
scratch=$wt/.scratch; mkdir -p "$scratch/tmp" "$scratch/home" && cp "$M1_PROGRAM" "$scratch/oneiron" || exit 2
program=$scratch/oneiron
cargo_cmd='cargo test --offline --locked --lib -p core-base'; vault_cmd='bash tools/m2/team_switch_handed_in.sh'
python3 -I -c 'import json,sys; json.dump([{"id":r,"done":c} for r,c in zip(["crate","vault"],sys.argv[1:])],sys.stdout)' "$cargo_cmd" "$vault_cmd" > "$T/input"
lane_import seat "$T/input" || { echo "fixture import: $WHY"; exit 2; }
# Rustup and Cargo read the booked host's installed toolchain. For the control use the booking's
# target cache, but give the seat a fresh, writable target under its own worktree.
pairs=("PATH=$PATH" "HOME=$scratch/home" "TMPDIR=$scratch/tmp" "RUSTUP_HOME=${RUSTUP_HOME:-$HOME/.rustup}" "CARGO_HOME=${CARGO_HOME:-$HOME/.cargo}" "CARGO_BUILD_JOBS=5" "RUST_TEST_THREADS=2" "CARGO_PROFILE_TEST_DEBUG=0" "CARGO_PROFILE_DEV_DEBUG=0" "CARGO_INCREMENTAL=0" "CARGO_NET_OFFLINE=true" "M1_PROGRAM=$program" "M1_CONFIG=/dev/null" "M1_HOST_B=" "M1_MODEL_SERVER=" "M1_MODEL_ID=" "GIT_ALLOW_PROTOCOL=file")
rc=0
for row in crate vault; do
  task=$(awk -v r="$row" '$1=="row" && $2==r {print $3; exit}' "$FA/imported"); cmd=$cargo_cmd; [ "$row" != vault ] || cmd=$vault_cmd
  (cd "$wt" && env -i "${pairs[@]}" "CARGO_TARGET_DIR=$CARGO_TARGET_DIR" sh -c "$cmd") > "$T/$row.control" 2>&1 || { echo "UNRUN $row: control failed"; tail -4 "$T/$row.control"; rc=2; continue; }
  echo "$row: booked unfenced control exit 0"; tail -2 "$T/$row.control"
  lead_a call tasks.take --place "$TABLE" "{\"task\":\"$task\"}" > "$T/take" && [ "$(jget "$T/take" answer)" = done ] || exit 2
  args=$(python3 -I -c 'import json,sys; print(json.dumps(dict(work=sys.argv[1],worktree=sys.argv[2],command=sys.argv[3],expect="",env=[v.split("=",1) for v in sys.argv[4:]])))' "$task" "$wt" "$cmd" "${pairs[@]}" "CARGO_TARGET_DIR=$scratch/target") || exit 2
  lead_a call program.run --place "$TABLE" "$args" > "$T/run" && [ "$(jget "$T/run" answer)" = done ] || exit 2
  for i in $(seq 1 240); do lead_a call program.read --place "$TABLE" "\"$task\"" > "$T/read" && [ "$(jget "$T/read" state)" = Ended ] && break; sleep .25; done
  python3 -I - "$T/read" "$row" <<'PY' || { [ "$rc" = 2 ] || rc=1; }
import json,sys
r=json.load(open(sys.argv[1]))['output'];print('%s: command=%r state=%s exit=%s passed=%s fence=%s last=%r' % (sys.argv[2],r['command'],r['state'],r['exit'],r['passed'],r['fence'],r.get('last')))
assert r['state']=='Ended' and r['fence']=='host.fence.linux_landlock_run' and r['passed']
PY
done
exit "$rc"
