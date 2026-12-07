#!/usr/bin/env bash
# Crossed case: TEAM3-02 (a landing closes only the try it was handed in under) x TEAM3-06 (a caller lost at acceptance
# leaves its finalization behind). One real task, one head, two tries of the same person.
# The caller ends the moment the door accepts program.land. While the landing's push is held, the Owner reassigns the
# row to the same person and the replacement session accepts try 2. The landing's detached close reads the task after
# the publish. INVARIANTS: it finishes try 1 only -- try 2 stands open, the task stays Taken, the record reads landed at
# the target, and the table is exported after the landing although the finish was refused.
# Scratch vault and local Git; a shim answers the push. No remote is reached.
#   M1_PROGRAM=<oneiron> bash tools/m2/team4_cross_disconnect_try.sh
set -uo pipefail
[ $# -eq 0 ] || { sed -n '2,${/^#/!q;p}' "$0"; exit 2; }
here=$(cd "$(dirname "$0")" && pwd)
eval "$(sed '/^M2_TABLE_EXPORT=/,$d' "$here/team2_lander_disconnect.sh")"
M2_TABLE_EXPORT=$T/export
# THE PUSH IS HELD: try 2 is accepted before the detached close reads the task.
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
oa call tasks.reassign --place "$TABLE" "{\"task\":\"$task\",\"to\":\"$LEAD\"}" > "$T/assign" || exit 2
[ "$(jget "$T/assign" answer)" = done ] || { echo "fixture: the reassignment was refused: $(first "$T/assign")"; exit 2; }
lead_a call tasks.accept --place "$TABLE" "{\"task\":\"$task\"}" > "$T/accept" || exit 2
new=$(jget "$T/accept" attempt) || exit 2
[ -n "$new" ] && [ "$new" != "$old" ] || { echo 'fixture: no second try was accepted'; exit 2; }
: > "$T/push-go"
for i in $(seq 1 900); do
  sc program.landing "\"$task\"" && [ "$(jget "$T/res" reads)" = landed ] && break
  sleep .2
done
[ "$(jget "$T/res" reads)" = landed ] || { echo "fixture: the landing did not land: $(first "$T/res")"; exit 2; }
cp "$T/res" "$T/landing.final"
sc tasks.get "{\"task\":\"$task\"}" || exit 2; cp "$T/res" "$T/task.final"
sc tasks.tries "{\"task\":\"$task\"}" || exit 2; cp "$T/res" "$T/tries.final"
target=$(git -C "$repo" rev-parse main) || exit 2
for i in $(seq 1 100); do
  copies1=$(find "$T/export" -maxdepth 1 -type f -name 'table-*.json' | wc -l)
  [ "$copies1" -gt "$copies0" ] && break
  sleep .1
done
python3 -I - "$T" "$old" "$new" "$target" "$copies0" "$copies1" <<'PY'
import json, sys
from pathlib import Path
T, old, new, target, copies0, copies1 = sys.argv[1:7]
T = Path(T)
def output(name):
    d = json.load(open(T / name))
    return d.get('output', d) if isinstance(d, dict) else d
def ends(tries):
    return {t['attempt']: (t['ended'] or {}).get('how') for t in tries['tries']}
fails = []
lf, tf, trf = output('landing.final'), output('task.final'), output('tries.final')
e = ends(trf)
print('disconnect at accept, try 2 accepted while the push was held: record reads=%r commit=%r; task=%r attempt=%r; try1=%r try2=%r; dated exports=%s (baseline %s)'
      % (lf.get('reads'), (lf.get('commit') or '')[:12], tf.get('state'), tf.get('attempt'), e.get(old), e.get(new), copies1, copies0))
if lf.get('reads') != 'landed' or lf.get('commit') != target:
    fails.append('the landing record does not read landed at the target: %r' % lf)
if e.get(old) != 'GivenBack':
    fails.append('try 1 is not GivenBack: %r' % e.get(old))
if e.get(new) is not None or tf.get('state') != 'Taken' or tf.get('attempt') != new:
    fails.append('the detached close finished try 2 or left the task elsewhere: state=%r attempt=%r try2=%r'
                 % (tf.get('state'), tf.get('attempt'), e.get(new)))
row = json.load(open(T / 'export' / 'table.json'))[0]
print('table row: state=%r branch=%r landed_commit=%r; target=%s' % (row.get('state'), row.get('branch'),
      (row.get('landed_commit') or '')[:12], target[:12]))
if row.get('state') == 'landed':
    fails.append('the table says landed while try 2 is open: %r' % row)
if row.get('branch') != 'topic':
    fails.append('the table does not name the handed-in branch topic: %r' % row)
if int(copies1) <= int(copies0):
    fails.append('no table export followed the landing (%s dated copies, baseline %s)' % (copies1, copies0))
if fails:
    for f in fails:
        print('CROSS disconnect-try FAIL: ' + f)
    sys.exit(3)
print('CROSS disconnect-try PASS: the detached close finished try 1 only; try 2 stands open; the export followed')
PY
