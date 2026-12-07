#!/usr/bin/env bash
# Crossed case: TEAM3-01 (a hand-in replaced while a landing is in flight) x TEAM3-06 (the caller is lost at
# acceptance). One real task, two legitimate heads of the same try.
# H1 is handed in; the caller ends the moment the door accepts its landing; while H1's push is held the holder hands
# in H2 under the same try. H1 lands. The detached close (left by the lost caller) reads the task, which still holds
# try 1, and finishes it at H1. INVARIANT: the table copy and the vault's landing record must agree. A row whose
# landing record reads handed-in may not read landed, and a landed row may not pair the replacement hand-in's branch
# with the first landing's commit. Scratch vault and local Git; a shim answers the push. No remote is reached.
#   M1_PROGRAM=<oneiron> bash tools/m2/team4_cross_disconnect_replace.sh
set -uo pipefail
[ $# -eq 0 ] || { sed -n '2,${/^#/!q;p}' "$0"; exit 2; }
here=$(cd "$(dirname "$0")" && pwd)
eval "$(sed '/^M2_TABLE_EXPORT=/,$d' "$here/team2_lander_disconnect.sh")"
M2_TABLE_EXPORT=$T/export
# THE PUSH IS HELD: the replacement hand-in is made while H1 is in flight and its caller is already gone.
cat > "$T/bin/git" <<EOF
#!/bin/sh
if [ "\$1" = push ]; then
  : > '$T/push-started'
  i=0
  while [ ! -e '$T/push-go' ] && [ "\$i" -lt 1200 ]; do i=\$((i+1)); sleep 0.1; done
  echo ack >> '$T/acks'
  exit 0
fi
exec /usr/bin/git "\$@"
EOF
chmod 700 "$T/bin/git"
lane_export || exit 2
copies0=$(find "$T/export" -maxdepth 1 -type f -name 'table-*.json' | wc -l)
sc tasks.get "{\"task\":\"$task\"}" || exit 2
old=$(jget "$T/res" attempt) || exit 2
base=$(git -C "$repo" rev-parse main) || exit 2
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
[ $? = 77 ] || { echo 'fixture: the caller did not disconnect at acceptance'; exit 2; }
for i in $(seq 1 600); do [ -e "$T/push-started" ] && break; sleep 0.1; done
[ -e "$T/push-started" ] || { echo 'fixture: the landing never reached its push'; exit 2; }
wt2=$T/wt2
git -C "$repo" worktree add -qb two "$wt2" main && echo 'B result' > "$wt2/two.txt" \
  && git -C "$wt2" add . && git -C "$wt2" commit -qm two || exit 2
head2=$(git -C "$wt2" rev-parse HEAD) || exit 2
sc program.run "{\"work\":\"$task\",\"worktree\":\"$wt2\",\"command\":\"true\",\"expect\":\"\",\"env\":[]}" || exit 2
for i in $(seq 1 120); do sc program.read "\"$task\"" && [ "$(jget "$T/res" state)" = Ended ] && break; sleep .2; done
[ "$(jget "$T/res" passed)" = true ] && [ "$(jget "$T/res" commit)" = "$head2" ] \
  || { echo 'fixture: the replacement run did not pass on its head'; exit 2; }
run2=$(python3 -I -c 'import json,sys; d=json.load(open(sys.argv[1])); o=d.get("output",d); print(o.get("receipt") or "")' "$T/res")
[ -n "$run2" ] || { echo 'fixture: the replacement run has no receipt'; exit 2; }
sc program.hand_in "{\"work\":\"$task\",\"repo\":\"$repo\",\"branch\":\"two\",\"head\":\"$head2\"}" || exit 2
[ "$(jget "$T/res" reads)" = handed-in ] || { echo 'fixture: the replacement hand-in was not accepted'; exit 2; }
: > "$T/push-go"
for i in $(seq 1 900); do
  main1=$(git -C "$repo" rev-parse main)
  copies1=$(find "$T/export" -maxdepth 1 -type f -name 'table-*.json' | wc -l)
  [ "$main1" != "$base" ] && [ "$copies1" -gt "$copies0" ] && break
  sleep .2
done
[ "$main1" != "$base" ] && [ "$copies1" -gt "$copies0" ] \
  || { echo "fixture: H1 did not land and export (target $main1, exports $copies1/$copies0)"; exit 2; }
sc program.landing "\"$task\"" || exit 2; cp "$T/res" "$T/landing.final"
sc tasks.get "{\"task\":\"$task\"}" || exit 2; cp "$T/res" "$T/task.final"
python3 -I - "$T" "$old" "$head2" "$run2" "$main1" "$copies0" "$copies1" <<'PY'
import json, subprocess, sys
from pathlib import Path
T, old, head2, run2, target, copies0, copies1 = sys.argv[1:8]
T = Path(T)
def output(name):
    d = json.load(open(T / name))
    return d.get('output', d) if isinstance(d, dict) else d
fails = []
lf, tf = output('landing.final'), output('task.final')
row = json.load(open(T / 'export' / 'table.json'))[0]
two = subprocess.run(['/usr/bin/git', '-C', str(T / 'repo'), 'show', '%s:two.txt' % target], capture_output=True, text=True)
print('disconnect at accept + replacement H2 in flight: record reads=%r head=%r branch=%r attempt=%r commit=%r; task=%r result=%r; target=%s two.txt-on-target=%s; table row state=%r branch=%r landed_commit=%r; exports=%s (baseline %s)'
      % (lf.get('reads'), lf.get('head'), lf.get('branch'), lf.get('attempt'), lf.get('commit'),
         tf.get('state'), tf.get('result'), target[:12], two.returncode == 0,
         row.get('state'), row.get('branch'), (row.get('landed_commit') or '')[:12], copies1, copies0))
# the replacement hand-in must stand in the record: H1's outcome did not overwrite it
if lf.get('reads') != 'handed-in' or lf.get('head') != head2 or lf.get('branch') != 'two' or lf.get('commit'):
    fails.append('the replacement hand-in does not stand after H1 landed: %r' % lf)
if two.returncode == 0:
    fails.append('H2 was published by H1\'s landing; the fixture did not measure the case')
# THE TABLE MUST NOT CONTRADICT THE RECORD
if lf.get('reads') == 'handed-in' and row.get('state') == 'landed':
    fails.append('the table says landed while the landing record reads handed-in (branch %r, landed_commit %r)'
                 % (row.get('branch'), (row.get('landed_commit') or '')[:12]))
if row.get('state') == 'landed' and (row.get('branch') != 'topic' or row.get('landed_commit') != target):
    fails.append('the landed row pairs branch %r with landed_commit %r, not H1\'s branch (topic) and commit'
                 % (row.get('branch'), (row.get('landed_commit') or '')[:12]))
if int(copies1) <= int(copies0):
    fails.append('no table export followed the landing (%s dated copies, baseline %s)' % (copies1, copies0))
if fails:
    for f in fails:
        print('CROSS disconnect-replace FAIL: ' + f)
    sys.exit(3)
print('CROSS disconnect-replace PASS: the table copy and the landing record agree')
PY
