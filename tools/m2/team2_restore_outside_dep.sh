#!/usr/bin/env bash
# team2_restore_outside_dep.sh: A RESTORED CLAIM KEEPS ITS PREREQUISITE OUTSIDE THE TABLE, ALSO AFTER A GIVE-BACK
# (batch read of the team, 7 Dec 2026; the table's export and restore; TEAM-20's claimed-row prerequisite, outside case).
#   [M1_PROGRAM=<oneiron>] bash tools/m2/team2_restore_outside_dep.sh
# Its OWN two scratch vaults on this machine (tools/m1/lib.sh; no ssh, no unit, no lane or trial folder, no push):
# a table of one row, claimed by the attached seat, whose dependency is not a row of this table (waits_outside);
# imported (lane_import), exported (lane_export), imported into a fresh vault as the same seat attached. Then, in
# the restored vault only, the seat gives its own row back; the row must not become ready: the row it waits on is
# not in this table and has no result here. The source export is printed beside the restored one.
# Green when the restored row, after the give-back, reads Open and is not on the ready list (it waits on the row
# the table does not hold). With no M1_PROGRAM the program of this tree is built. One line:
# "team2_restore_outside_dep: green (...)" or "team2_restore_outside_dep: red: <...>". Exit 0 green, 1 red, 2 usage.
set -uo pipefail
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
ROOT=$(cd "$HERE/../.." && pwd)
[ $# -eq 0 ] || { sed -n '2,12p' "$0"; exit 2; }
exec < /dev/null
M1_PROGRAM=${M1_PROGRAM:-}
case "$M1_PROGRAM" in ""|/*) ;; *) M1_PROGRAM=$PWD/$M1_PROGRAM ;; esac
serial=$(mktemp -d /tmp/m2-team2-restore-outside.XXXXXX)
trap 'rm -rf "$serial"' EXIT
WHY=""; SAID=""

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

# phase <rows.json> <name> <give-back yes|no>: one vault of its own, the row imported, exported; in the restored
# vault the seat gives its own row back and the row and the ready list are read.
phase() (
  local input=$1 name=$2 back=$3; set --
  . "$HERE/lane.sh"; eval "$(sed '/^turn_sessions() {/,$d' "$HERE/turn_sessions.sh")"
  need_a && need_pack talk && need_pack tasks && need_pack program && make_person > /dev/null || { echo 'vault setup failed'; exit 2; }
  FA=$T; PA=$M1_PROGRAM; SEAT_A=$T/a.seat; TABLE=$(oa id); export GIT_CONFIG_NOSYSTEM=1
  ln -s "$T/lead" "$T/lead-seat"; printf 'person=%s\nplace=%s\nroom=%s\n' "$LEAD" "$PLACE" "$ROOM" > "$FA/lead-seat.made"
  lane_import seat "$input" || { echo "import: $WHY"; exit 2; }
  local task; task=$(awk '$1=="row" && $2=="a"{print $3;exit}' "$FA/imported")
  [ -n "$task" ] || { echo 'the import recorded no task for a'; exit 2; }
  oa call tasks.get --place "$TABLE" "{\"task\":\"$task\"}" > "$T/get.before" || exit 2
  [ "$(jget "$T/get.before" state)" = Taken ] || { echo "the source row is not taken by seat: $(first "$T/get.before")"; exit 2; }
  lane_export "$serial/$name" || { echo "export: $WHY"; exit 2; }
  if [ "$back" = yes ]; then
    lead_a call tasks.give_back --place "$TABLE" "{\"task\":\"$task\",\"text\":\"the seat stopped before the row it waits on landed\"}" > "$T/back" 2> "$T/back.err" \
      || { echo "the give-back was refused: $(first "$T/back.err" "$T/back")"; exit 2; }
    [ "$(jget "$T/back" answer)" = done ] || { echo "the give-back answered not done: $(first "$T/back")"; exit 2; }
    oa call tasks.get --place "$TABLE" "{\"task\":\"$task\"}" > "$T/get" || exit 2
    oa call tasks.list --place "$TABLE" '{"asked":null,"origin":null,"role":null,"live_only":true,"count":0,"after":null,"ready_only":true}' > "$serial/$name/ready" || exit 2
    jget "$T/get" state > "$serial/$name/state"; jget "$T/get" ready > "$serial/$name/ready.flag"
  fi
)

check() {
  build || return 1
  printf '%s\n' '[{"id":"a","piece":"a row that waits on a row of another table","done":"true","expect":"","state":"claimed","claimed_by":"seat","depends_on":"outside-row","waits_outside":["outside-row"]}]' > "$serial/input"
  phase "$serial/input" source no || return 1
  phase "$serial/source/table.json" restored yes || return 1
  python3 -IB - "$serial" <<'PY'
import json, pathlib, sys
p = pathlib.Path(sys.argv[1])
source, = json.load(open(p / 'source' / 'table.json'))
restored, = json.load(open(p / 'restored' / 'table.json'))
state = (p / 'restored' / 'state').read_text().strip()
flag = (p / 'restored' / 'ready.flag').read_text().strip()
ready = [r[1]['line'] for r in json.load(open(p / 'restored' / 'ready'))['output']['tasks']]
print('OBSERVED source export: state=%r claimed_by=%r depends_on=%r waits_outside=%r' % (source['state'], source['claimed_by'], source['depends_on'], source['waits_outside']))
print('OBSERVED restored export: state=%r claimed_by=%r depends_on=%r waits_outside=%r' % (restored['state'], restored['claimed_by'], restored['depends_on'], restored['waits_outside']))
print('OBSERVED after the give-back: state=%r ready=%r ready list=%r' % (state, flag, ready))
fails = []
if state != 'Open':
    fails.append('the restored row reads %r after the claimer gave it back, not Open' % state)
if 'a' in ready:
    fails.append('the restored row is on the ready list while the row it waits on (outside-row, not in this table) has no result')
if flag == 'true':
    fails.append('the restored row reads ready=true while its outside prerequisite has no result')
if not fails:
    print('the restored row keeps its outside prerequisite: Open, not ready, off the ready list')
    sys.exit(0)
print('FAIL: ' + '; '.join(fails))
sys.exit(1)
PY
  rc=$?
  if [ "$rc" = 0 ]; then SAID="the restored row kept its outside prerequisite after the give-back: Open, ready=false, off the ready list"; return 0; fi
  WHY="the restore dropped the row's outside prerequisite: see the FAIL line above"; return 1
}

if check; then echo "team2_restore_outside_dep: green ($SAID)"; exit 0; fi
echo "team2_restore_outside_dep: red: ${WHY:-no answer}"; exit 1
