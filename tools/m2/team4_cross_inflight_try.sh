#!/usr/bin/env bash
# Crossed case: TEAM3-01 (a hand-in replaced while the first head is in flight) x TEAM3-02 (a landing closes only the
# try it was handed in under) x TEAM3-06's promise that every landing gets a table copy.
# One real task and two legitimate sessions of one builder. H1 is handed in on try 1; its landing is held at the push.
# The Owner reassigns the row to the same person; the replacement session accepts (try 2) and hands in H2 under try 2.
# The waiting caller is parked in its program.landing poll, so it holds the close's caller lock through H1's
# publication -- the case "the caller is still waiting when the record is replaced". H1 lands.
# INVARIANTS: (1) the standing record reads H2 handed in, not H1's commit with H2's head/branch; (2) every landing has
# a copy of the table after it: H1's own dated export stands and reads the replacement handed-in; (3) after H2 lands,
# try 1 is GivenBack, try 2 Done, the record names H2's commit and receipt, and the table says landed on H2's branch.
# Scratch vault and local Git; a shim answers the push. No remote is reached.
#   M1_PROGRAM=<oneiron> bash tools/m2/team4_cross_inflight_try.sh
set -uo pipefail
[ $# -eq 0 ] || { sed -n '2,${/^#/!q;p}' "$0"; exit 2; }
here=$(cd "$(dirname "$0")" && pwd)
eval "$(sed '/^M2_TABLE_EXPORT=/,$d' "$here/team2_lander_disconnect.sh")"
M2_TABLE_EXPORT=$T/export
# THE PUSH IS HELD: the ordinary next move (reassign, accept, hand in again) is made while H1 is in flight.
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
  # THE CALLER WAITS THROUGH H1'S PUBLICATION: its first program.landing poll is parked until release-poll, so the
  # close's caller lock is still held when the landing reaches its after step (a live caller, not a disconnected one).
  eval "$(declare -f lead_a | sed '1s/lead_a/live_lead_a/')"
  lead_a() {
    if [ "$2" = program.landing ] && [ ! -e "$T/release-poll" ]; then
      : > "$T/poll-blocked"
      i=0
      while [ ! -e "$T/release-poll" ] && [ "$i" -lt 9000 ]; do i=$((i+1)); sleep 0.1; done
    fi
    live_lead_a "$@"
  }
  lane_land seat "$task" main "$T/no-transport" ''
) > "$T/inflight.out" 2>&1 &
land1=$!
for i in $(seq 1 600); do [ -e "$T/push-started" ] && break; sleep 0.1; done
[ -e "$T/push-started" ] || { echo 'fixture: the first landing never reached its push'; exit 2; }
for i in $(seq 1 600); do [ -e "$T/poll-blocked" ] && break; sleep 0.1; done
[ -e "$T/poll-blocked" ] || { echo 'fixture: the waiting caller did not park on its first poll'; exit 2; }
oa call tasks.reassign --place "$TABLE" "{\"task\":\"$task\",\"to\":\"$LEAD\"}" > "$T/assign" || exit 2
[ "$(jget "$T/assign" answer)" = done ] || { echo "fixture: the reassignment was refused: $(first "$T/assign")"; exit 2; }
lead_a call tasks.accept --place "$TABLE" "{\"task\":\"$task\"}" > "$T/accept" || exit 2
new=$(jget "$T/accept" attempt) || exit 2
[ -n "$new" ] && [ "$new" != "$old" ] || { echo 'fixture: no second try was accepted'; exit 2; }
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
# H1'S PUBLICATION IS READ FROM THE TARGET, NOT FROM THE CALLER'S EXIT (the caller is parked and still holds its lock).
base_same=1
for i in $(seq 1 900); do
  main1=$(git -C "$repo" rev-parse main)
  [ "$main1" != "$base" ] && { base_same=0; break; }
  sleep .2
done
[ "$base_same" = 0 ] || { echo 'fixture: H1 was not published within 180 s'; exit 2; }
# THE COPY AFTER H1, FROM ITS OWN IMMUTABLE DATED FILE (table.json may later link H2's export).
copies_h1=$(find "$T/export" -maxdepth 1 -type f -name 'table-*.json' | wc -l)
h1_export=""
if [ "$copies_h1" -gt "$copies0" ]; then
  h1_export=$(find "$T/export" -maxdepth 1 -type f -name 'table-*.json' | LC_ALL=C sort | tail -1)
fi
sc program.landing "\"$task\"" || exit 2; cp "$T/res" "$T/landing.after-h1"
sc tasks.tries "{\"task\":\"$task\"}" || exit 2; cp "$T/res" "$T/tries.after-h1"
sc tasks.get "{\"task\":\"$task\"}" || exit 2; cp "$T/res" "$T/task.after-h1"
: > "$T/release-poll"
wait "$land1"; rc1=$?
lane_land seat "$task" main "$T/no-transport" '' > "$T/land2.out" 2>&1 \
  || { echo "fixture: the replacement landing did not land: $(tail -3 "$T/land2.out" | tr '\n' ' ')"; exit 2; }
sc program.landing "\"$task\"" || exit 2; cp "$T/res" "$T/landing.final"
sc tasks.get "{\"task\":\"$task\"}" || exit 2; cp "$T/res" "$T/task.final"
sc tasks.tries "{\"task\":\"$task\"}" || exit 2; cp "$T/res" "$T/tries.final"
target=$(git -C "$repo" rev-parse main) || exit 2
copies1=$(find "$T/export" -maxdepth 1 -type f -name 'table-*.json' | wc -l)
python3 -I - "$T" "$old" "$new" "$head2" "$run2" "$base" "$main1" "$target" "$copies0" "$copies_h1" "$copies1" "$h1_export" "$rc1" <<'PY'
import json, subprocess, sys
from pathlib import Path
(T, old, new, head2, run2, base, main1, target, copies0, copies_h1, copies1, h1_export, rc1) = sys.argv[1:14]
T = Path(T)
def output(name):
    d = json.load(open(T / name))
    return d.get('output', d) if isinstance(d, dict) else d
def ends(tries):
    return {t['attempt']: (t['ended'] or {}).get('how') for t in tries['tries']}
fails = []
lh, th, tk = output('landing.after-h1'), output('tries.after-h1'), output('task.after-h1')
e = ends(th)
print('after H1 publication: record reads=%r head=%r branch=%r attempt=%r commit=%r; task=%r; try1=%r try2=%r; main1=%s'
      % (lh.get('reads'), lh.get('head'), lh.get('branch'), lh.get('attempt'), lh.get('commit'),
         tk.get('state'), e.get(old), e.get(new), main1[:12]))
# THE H1 TREE IS READ AT ITS SAVED COMMIT, NOT AT main (which H2 moves later).
one = subprocess.run(['/usr/bin/git', '-C', str(T / 'repo'), 'show', '%s:output' % main1], capture_output=True, text=True)
two = subprocess.run(['/usr/bin/git', '-C', str(T / 'repo'), 'show', '%s:two.txt' % main1], capture_output=True, text=True)
if one.stdout.strip() != 'A result' or two.returncode == 0:
    fails.append('the H1 commit does not hold H1 (output) alone: output=%r two.txt-exit=%d'
                 % (one.stdout.strip(), two.returncode))
if lh.get('reads') != 'handed-in' or lh.get('head') != head2 or lh.get('branch') != 'two' \
        or lh.get('attempt') != new or lh.get('commit'):
    fails.append('the replacement hand-in did not stand after H1 landed: %r' % lh)
if e.get(old) != 'GivenBack' or e.get(new) is not None or th.get('state') != 'Taken':
    fails.append('the tries after H1 landed are not try 1 GivenBack and try 2 open: %r' % e)
# THE COPY AFTER H1'S PUBLICATION: its own immutable dated file, read at the H1 moment.
if not h1_export:
    fails.append('no table export followed H1\'s publication: dated copies %s, baseline %s '
                 '(the caller was still waiting; the landing has no copy of its own)' % (copies_h1, copies0))
else:
    h1row = json.load(open(h1_export))[0]
    print('H1 post-publication copy %s: state=%r branch=%r landed_commit=%r'
          % (Path(h1_export).name, h1row.get('state'), h1row.get('branch'),
             (h1row.get('landed_commit') or '')[:12]))
    if h1row.get('state') != 'handed_in' or h1row.get('branch') != 'two':
        fails.append('the copy after H1 does not read the replacement handed in: %r' % h1row)
    if h1row.get('state') == 'landed':
        fails.append('the copy after H1 says landed while the record reads handed-in: %r' % h1row)
lf, tf, trf = output('landing.final'), output('task.final'), output('tries.final')
ef = ends(trf)
print('after H2 landed: record reads=%r commit=%r head=%r branch=%r receipt=%r attempt=%r; task=%r; try1=%r try2=%r'
      % (lf.get('reads'), (lf.get('commit') or '')[:12], lf.get('head'), lf.get('branch'), lf.get('receipt'),
         lf.get('attempt'), tf.get('state'), ef.get(old), ef.get(new)))
if lf.get('reads') != 'landed' or lf.get('commit') != target or lf.get('head') != head2 \
        or lf.get('branch') != 'two' or lf.get('receipt') != run2 or lf.get('attempt') != new:
    fails.append('H2 did not land as try 2 its own receipt and head: %r' % lf)
if tf.get('state') != 'Done':
    fails.append('the task did not close after H2 landed: %r' % tf.get('state'))
if ef.get(old) != 'GivenBack' or ef.get(new) != 'Done':
    fails.append('the try ends after H2 landed are not GivenBack/Done: %r' % ef)
row = json.load(open(T / 'export' / 'table.json'))[0]
print('final table row: state=%r branch=%r landed_commit=%r claimed_by=%r; dated exports=%s (baseline %s)'
      % (row.get('state'), row.get('branch'), (row.get('landed_commit') or '')[:12], row.get('claimed_by'),
         copies1, copies0))
if row.get('state') != 'landed' or row.get('branch') != 'two' or row.get('landed_commit') != target:
    fails.append('the exported row does not name H2 the landed row: %r' % row)
if int(copies1) <= int(copies0):
    fails.append('no table export followed the landings (%s dated copies, baseline %s)' % (copies1, copies0))
if fails:
    for f in fails:
        print('CROSS inflight-try FAIL: ' + f)
    sys.exit(3)
print('CROSS inflight-try PASS: H1 in flight did not claim the replacement; H2 landed as try 2\'s own; every landing has its copy')
PY
