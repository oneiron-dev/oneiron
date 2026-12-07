#!/usr/bin/env bash
# team2_restore_states.sh: AN EXPORT AND A RESTORE CARRY A ROW THAT IS NOT OPEN, TAKEN OR DONE
# (batch read of the team, 7 Dec 2026; the table's export and restore, states beyond open/claimed/handed-in/landed/closed).
#   [M1_PROGRAM=<oneiron>] bash tools/m2/team2_restore_states.sh
# Its OWN two scratch vaults on this machine (tools/m1/lib.sh; no ssh, no unit, no lane or trial folder, no push):
# one table of four rows imported (lane_import), then acted on by the Owner at the table's place (tasks.cancel,
# tasks.fail, tasks.assign to the attached seat's person) so that the table holds a cancelled row, a failed row and
# an assigned row beside an open control; exported (lane_export); imported into a fresh vault as the same seat
# attached; exported again; and both ready lists read at the door.
# Green when the restored table keeps what the source table held: the cancelled row is not on the restored ready
# list, the failed row is not, and the assigned row is not (its assignee is kept). The states the table's export
# names are printed first as OBSERVED lines, so the first failure does not hide the others.
# With no M1_PROGRAM the program of this tree is built. One line: "team2_restore_states: green (...)" or
# "team2_restore_states: red: <the checks that did not hold>". Exit 0 green, 1 red, 2 usage.
set -uo pipefail
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
ROOT=$(cd "$HERE/../.." && pwd)
[ $# -eq 0 ] || { sed -n '2,14p' "$0"; exit 2; }
exec < /dev/null
M1_PROGRAM=${M1_PROGRAM:-}
case "$M1_PROGRAM" in ""|/*) ;; *) M1_PROGRAM=$PWD/$M1_PROGRAM ;; esac
serial=$(mktemp -d /tmp/m2-team2-restore-states.XXXXXX)
trap 'rm -rf "$serial"' EXIT
WHY=""; SAID=""; FAIL=""

build() {
  [ -z "$M1_PROGRAM" ] || return 0
  local pkg="" bin=""
  read -r pkg bin < <(python3 -I -c 'import sys, tomllib; t = tomllib.load(open(sys.argv[1], "rb")); p = t["package"]["name"]; b = [x.get("name", p) for x in t.get("bin", [])]; print(p, b[0] if b else p)' "$ROOT/hosts/home/Cargo.toml" 2>/dev/null)
  [ -n "$pkg" ] || { WHY="no M1_PROGRAM, and this tree has no program of hosts/home to build"; return 1; }
  ( cd "$ROOT" && PATH=$HOME/.cargo/bin:$PATH && cargo build -q -p host-node && cargo build -q -p "$pkg" ) > "$serial/build.log" 2>&1 \
    || { WHY="the program of this tree does not build: $(grep -m1 -E '^error' "$serial/build.log" | cut -c1-200)"; return 1; }
  M1_PROGRAM=$ROOT/target/debug/$bin
  [ -x "$M1_PROGRAM" ] || { WHY="the build left no program target/debug/$bin"; return 1; }
}

# phase <rows.json> <name>: one vault of its own; the four rows imported and acted on (source) or the export
# imported (restored); the table exported to $serial/<name> and its ready list read there.
phase() (
  local input=$1 name=$2; set --
  . "$HERE/lane.sh"; eval "$(sed '/^turn_sessions() {/,$d' "$HERE/turn_sessions.sh")"
  need_a && need_pack talk && need_pack tasks && need_pack program && make_person > /dev/null || { echo 'vault setup failed'; exit 2; }
  FA=$T; PA=$M1_PROGRAM; SEAT_A=$T/a.seat; TABLE=$(oa id); export GIT_CONFIG_NOSYSTEM=1
  ln -s "$T/lead" "$T/lead-seat"; printf 'person=%s\nplace=%s\nroom=%s\n' "$LEAD" "$PLACE" "$ROOM" > "$FA/lead-seat.made"
  lane_import seat "$input" || { echo "import: $WHY"; exit 2; }
  task() { awk -v id="$1" '$1=="row" && $2==id{print $3;exit}' "$FA/imported"; }
  # source: the Owner's own acts at the table's place make the three states a day holds beside open work
  if [ "$name" = source ]; then
    local t
    for what in cancel fail assign; do
      t=$(task "$what")
      [ -n "$t" ] || { echo "the import recorded no task for $what"; exit 2; }
      case "$what" in
        cancel) oa call tasks.cancel --place "$TABLE" "{\"task\":\"$t\",\"text\":\"superseded by a later row\"}" > "$T/$what" ;;
        fail)   oa call tasks.fail --place "$TABLE" "{\"task\":\"$t\",\"text\":\"its check cannot pass\"}" > "$T/$what" ;;
        assign) oa call tasks.assign --place "$TABLE" "{\"task\":\"$t\",\"to\":\"$LEAD\"}" > "$T/$what" ;;
      esac
      [ "$(jget "$T/$what" answer)" = done ] || { echo "the Owner's $what answered not done: $(first "$T/$what")"; exit 2; }
      oa call tasks.get --place "$TABLE" "{\"task\":\"$t\"}" > "$T/$what.get"
    done
    [ "$(jget "$T/cancel.get" state)" = Cancelled ] && [ "$(jget "$T/fail.get" state)" = Failed ] && [ "$(jget "$T/assign.get" state)" = Assigned ] \
      || { echo "the fixture did not make Cancelled/Failed/Assigned: $(jget "$T/cancel.get" state) $(jget "$T/fail.get" state) $(jget "$T/assign.get" state)"; exit 2; }
  fi
  lane_export "$serial/$name" || { echo "export: $WHY"; exit 2; }
  oa call tasks.list --place "$TABLE" '{"asked":null,"origin":null,"role":null,"live_only":true,"count":0,"after":null,"ready_only":true}' > "$serial/$name/ready" || { echo 'the ready list was not read'; exit 2; }
)

check() {
  build || return 1
  printf '%s\n' '[{"id":"control","piece":"open work","done":"true","expect":"","state":"open"},
 {"id":"cancel","piece":"a row the Owner dropped","done":"true","expect":"","state":"open"},
 {"id":"fail","piece":"a row that cannot pass","done":"true","expect":"","state":"open"},
 {"id":"assign","piece":"a row given to one seat","done":"true","expect":"","state":"open"}]' > "$serial/input"
  phase "$serial/input" source || return 1
  phase "$serial/source/table.json" restored || return 1
  python3 -IB - "$serial" <<'PY'
import json, pathlib, sys
p = pathlib.Path(sys.argv[1])
tables = {t: {r['id']: r for r in json.load(open(p / t / 'table.json'))} for t in ('source', 'restored')}
ready = {t: {r[1]['line'] for r in json.load(open(p / t / 'ready'))['output']['tasks']} for t in ('source', 'restored')}
a, b = tables['source'], tables['restored']
fails = []
# the source control: the open row is ready in both, and the three held rows are not ready in the source
if 'control' not in ready['source'] or 'control' not in ready['restored']:
    fails.append('control: the open row is not ready in the source and the restored table (%s / %s)' % ('control' in ready['source'], 'control' in ready['restored']))
for rid in ('cancel', 'fail', 'assign'):
    if rid in ready['source']:
        fails.append('%s: the source table offered a row that was %s' % (rid, a[rid]['state']))
print('OBSERVED source states:', {k: (v['state'], v['claimed_by']) for k, v in sorted(a.items())})
print('OBSERVED restored states:', {k: (v['state'], v['claimed_by']) for k, v in sorted(b.items())})
print('OBSERVED restored ready:', sorted(ready['restored']))
for rid, what in (('cancel', 'a cancelled row'), ('fail', 'a failed row'), ('assign', 'an assigned row')):
    if rid in ready['restored']:
        fails.append('%s: %s is on the restored ready list (source export state=%r, restored claimed_by=%r)'
                     % (rid, what, a[rid]['state'], b[rid]['claimed_by']))
if not fails:
    print('the restored table holds the cancelled, failed and assigned rows off the ready list')
    sys.exit(0)
print('FAIL: ' + '; '.join(fails))
sys.exit(1)
PY
  rc=$?
  if [ "$rc" = 0 ]; then SAID="the open control is ready in both tables; the cancelled, failed and assigned rows are not on the restored ready list and keep their claims"; return 0; fi
  WHY="the restored table does not carry its states: see the FAIL line above"; return 1
}

if check; then echo "team2_restore_states: green ($SAID)"; exit 0; fi
echo "team2_restore_states: red: ${WHY:-no answer}"; exit 1
