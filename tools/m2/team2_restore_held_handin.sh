#!/usr/bin/env bash
# team2_restore_held_handin.sh: A PENDING HAND-IN SURVIVES A RESTORE THAT HAPPENS BEFORE ITS CLAIMER IS ATTACHED
# (batch read of the team, 7 Dec 2026; the table's export and restore; TEAM-11's handed-in head, claimer absent).
#   [M1_PROGRAM=<oneiron>] bash tools/m2/team2_restore_held_handin.sh
# Three of its OWN scratch vaults on this machine (tools/m1/lib.sh; no ssh, no unit, no lane or trial folder, no push):
#   source:   a table of one row handed in with repo, branch and head by the attached seat; exported.
#   held:     the source export imported with NO seat attached: the claimer is outside, so the row is held. Exported
#             again, as another landing would write it. What does that second copy still know of the hand-in?
#   after:    the same seat attached, the held copy imported again (the way TEAM-28 recovers an outside claim). Does
#             the pending hand-in come back with the row, so that program.landing still reads handed-in?
# Green when the row's hand-in metadata (state handed_in, branch, head) is kept in the held copy and the row is
# handed in again after the claimer is attached. The three exports are printed as OBSERVED lines first.
# With no M1_PROGRAM the program of this tree is built. One line: "team2_restore_held_handin: green (...)" or
# "team2_restore_held_handin: red: <the checks that did not hold>". Exit 0 green, 1 red, 2 usage.
set -uo pipefail
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
ROOT=$(cd "$HERE/../.." && pwd)
[ $# -eq 0 ] || { sed -n '2,14p' "$0"; exit 2; }
exec < /dev/null
M1_PROGRAM=${M1_PROGRAM:-}
case "$M1_PROGRAM" in ""|/*) ;; *) M1_PROGRAM=$PWD/$M1_PROGRAM ;; esac
serial=$(mktemp -d /tmp/m2-team2-restore-held-handin.XXXXXX)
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

# phase <in|-> <name> <seat yes|no>: one vault of its own. seat yes: the fixture person and its record, make
# <name> the importer; seat no: only an importer record (person fixture-importer), so the row's claimed_by
# (seat) has no record here and the row is held. Exports to $serial/<name>; with a task, reads program.landing.
phase() (
  local input=$1 name=$2 seat=$3; set --
  . "$HERE/lane.sh"; eval "$(sed '/^turn_sessions() {/,$d' "$HERE/turn_sessions.sh")"
  need_a && need_pack talk && need_pack tasks && need_pack program || { echo 'vault setup failed'; exit 2; }
  FA=$T; PA=$M1_PROGRAM; SEAT_A=$T/a.seat; export GIT_CONFIG_NOSYSTEM=1
  if [ "$seat" = yes ]; then
    make_person > /dev/null || { echo 'the fixture person failed'; exit 2; }
    TABLE=$(oa id)
    ln -s "$T/lead" "$T/lead-seat"; printf 'person=%s\nplace=%s\nroom=%s\n' "$LEAD" "$PLACE" "$ROOM" > "$FA/lead-seat.made"
    lane_import seat "$input" || { echo "import as seat: $WHY"; exit 2; }
  else
    TABLE=$(oa id); PLACE=$TABLE
    printf 'person=fixture-importer\nplace=%s\nroom=fixture-room\n' "$PLACE" > "$FA/lead-importer.made"
    lane_import importer "$input" || { echo "import as importer: $WHY"; exit 2; }
  fi
  lane_export "$serial/$name" || { echo "export: $WHY"; exit 2; }
  local task; task=$(awk '$1=="row" && $2=="submitted"{print $3;exit}' "$FA/imported")
  if [ -n "$task" ]; then
    oa call tasks.get --place "$TABLE" "{\"task\":\"$task\"}" > "$T/get" || exit 2
    jget "$T/get" state > "$serial/$name/task.state"
    oa call program.landing --place "$TABLE" "\"$task\"" > "$T/landing" 2> "$T/landing.err"
    jget "$T/landing" reads > "$serial/$name/landing.reads" || : > "$serial/$name/landing.reads"
  fi
)

check() {
  build || return 1
  # the source hand-in: a real repository, an empty commit, the seat hands it in through lane_import
  python3 -IB - "$serial" <<'PY'
import json, pathlib, sys
p = pathlib.Path(sys.argv[1])
p.joinpath('rows.json').write_text(json.dumps([{"id": "submitted", "kind": "build", "state": "handed_in", "claimed_by": "seat",
    "piece": "a row handed in before its seat was restored", "done": "true", "expect": "", "branch": "topic", "head": "", "repo": ""}]))
PY
  local repo head
  repo=$serial/topic; git init -q -b topic "$repo" && git -C "$repo" -c user.name=fixture -c user.email=fixture@example.invalid -c commit.gpgsign=false commit --allow-empty -qm example || { WHY="the fixture repository failed"; return 1; }
  head=$(git -C "$repo" rev-parse HEAD) || return 1
  python3 -IB - "$serial/rows.json" "$repo" "$head" <<'PY'
import json, sys
p = sys.argv[1]; rows = json.load(open(p)); rows[0]['repo'] = sys.argv[2]; rows[0]['head'] = sys.argv[3]
json.dump(rows, open(p, 'w'))
PY
  phase "$serial/rows.json" source yes || return 1
  phase "$serial/source/table.json" held no || return 1
  phase "$serial/held/table.json" after yes || return 1
  python3 -IB - "$serial" <<'PY'
import json, pathlib, sys
p = pathlib.Path(sys.argv[1])
def row(name):
    rows = json.load(open(p / name / 'table.json')); return rows[0]
def state(name):
    f = p / name / 'task.state'; return f.read_text().strip() if f.exists() else ''
def reads(name):
    f = p / name / 'landing.reads'; return f.read_text().strip() if f.exists() else ''
s, h, a = row('source'), row('held'), row('after')
print('OBSERVED source export: state=%r branch=%r head=%r' % (s['state'], s['branch'], s['head'][:12]))
print('OBSERVED held export:   state=%r branch=%r head=%r claimed_by=%r' % (h['state'], h['branch'], h['head'][:12], h['claimed_by']))
print('OBSERVED after attach:  state=%r branch=%r head=%r task=%r program.landing=%r' % (a['state'], a['branch'], a['head'][:12], state('after'), reads('after')))
fails = []
if (s['state'], s['branch']) != ('handed_in', 'topic'):
    fails.append('the source export does not carry the hand-in: %r %r' % (s['state'], s['branch']))
if (h['state'], h['branch']) != ('handed_in', 'topic') or h['head'] != s['head']:
    fails.append('the held copy lost the pending hand-in: state=%r branch=%r head=%r (source head=%r)' % (h['state'], h['branch'], h['head'], s['head']))
if (a['state'], a['branch']) != ('handed_in', 'topic') or a['head'] != s['head']:
    fails.append('after the claimer attached and the held copy was imported, the row is %r branch=%r head=%r, not handed_in with its branch and head' % (a['state'], a['branch'], a['head']))
if reads('after') != 'handed-in':
    fails.append('after the claimer attached, program.landing reads %r, not handed-in (the pending hand-in cannot be resumed)' % reads('after'))
if not fails:
    print('the pending hand-in survived the restore before the claimer and is resumed by the repeat import')
    sys.exit(0)
print('FAIL: ' + '; '.join(fails))
sys.exit(1)
PY
  rc=$?
  if [ "$rc" = 0 ]; then SAID="the held copy kept state handed_in with branch and head, and after the seat attached the repeat import handed it in again (program.landing reads handed-in)"; return 0; fi
  WHY="the restore before the claimer dropped the pending hand-in: see the FAIL line above"; return 1
}

if check; then echo "team2_restore_held_handin: green ($SAID)"; exit 0; fi
echo "team2_restore_held_handin: red: ${WHY:-no answer}"; exit 1
