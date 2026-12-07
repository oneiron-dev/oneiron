#!/usr/bin/env bash
# team2_restore_landing.sh: A LANDED ROW THAT WAS NOT CLOSED KEEPS ITS LANDING ACROSS AN EXPORT AND A RESTORE
# (batch read of the team, 7 Dec 2026; the table's export and restore; TEAM-15's landed-but-finish-refused state).
#   [M1_PROGRAM=<oneiron>] bash tools/m2/team2_restore_landing.sh
# Its OWN two scratch vaults on this machine (tools/m1/lib.sh; no ssh, no unit, no lane or trial folder, no push;
# the git transport is an acknowledgement only, as in tools/review/test_team_landing.py: local commits, worktree
# merges and the branch fast-forward are real, no push leaves the machine).
#   source:   one row taken by the seat, run to a passed receipt, handed in and landed; the row is NOT finished,
#             as TEAM-15's refused finish leaves it. Exported: state claimed, its branch and landed commit.
#   restored: the export imported as the same seat attached; exported again. Does the second copy still name the
#             landed branch and commit, and does program.landing still read the landing the first copy named?
# Green when the restored table carries the landing (branch and landed_commit) and program.landing reads landed.
# The two exports are printed as OBSERVED lines first.
# With no M1_PROGRAM the program of this tree is built. One line: "team2_restore_landing: green (...)" or
# "team2_restore_landing: red: <the checks that did not hold>". Exit 0 green, 1 red, 2 usage.
set -uo pipefail
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
ROOT=$(cd "$HERE/../.." && pwd)
[ $# -eq 0 ] || { sed -n '2,14p' "$0"; exit 2; }
exec < /dev/null
M1_PROGRAM=${M1_PROGRAM:-}
case "$M1_PROGRAM" in ""|/*) ;; *) M1_PROGRAM=$PWD/$M1_PROGRAM ;; esac
base=$(mktemp -d /tmp/m2-team2-restore-landing.XXXXXX)
trap 'rm -rf "$base"' EXIT
WHY=""; SAID=""
printf '%s\n' '[{"id":"landed","piece":"a row whose landing stands but whose finish was refused","done":"true","expect":"","state":"open"}]' > "$base/board"

build() {
  [ -z "$M1_PROGRAM" ] || return 0
  local pkg="" bin=""
  read -r pkg bin < <(python3 -I -c 'import sys, tomllib; t = tomllib.load(open(sys.argv[1], "rb")); p = t["package"]["name"]; b = [x.get("name", p) for x in t.get("bin", [])]; print(p, b[0] if b else p)' "$ROOT/hosts/home/Cargo.toml" 2>/dev/null)
  [ -n "$pkg" ] || { WHY="no M1_PROGRAM, and this tree has no program of hosts/home to build"; return 1; }
  ( cd "$ROOT" && PATH=$HOME/.cargo/bin:$PATH && cargo build -q -p host-node && cargo build -q -p "$pkg" ) > "$base/build.log" 2>&1 \
    || { WHY="the program of this tree does not build: $(grep -m1 -E '^error' "$base/build.log" | cut -c1-200)"; return 1; }
  M1_PROGRAM=$ROOT/target/debug/$bin
  [ -x "$M1_PROGRAM" ] || { WHY="the build left no program target/debug/$bin"; return 1; }
}

# phase <rows.json> <name>: one vault of its own; source runs and lands the row without finishing it; both export
# to $base/<name> and, with a task, read program.landing into $base/<name>/landing.reads.
phase() (
  local input=$1 tag=$2; set --
  . "$HERE/lane.sh"; eval "$(sed '/^turn_sessions() {/,$d' "$HERE/turn_sessions.sh")"
  mkdir "$T/bin"; printf '#!/bin/sh\nif [ "$1" = push ]; then echo ack >> "$TRANSPORT_LOG"; exit 0; fi\nexec /usr/bin/git "$@"\n' > "$T/bin/git"; chmod 700 "$T/bin/git"
  export PATH="$T/bin:$PATH" TRANSPORT_LOG=$T/acks GIT_CONFIG_NOSYSTEM=1 GIT_CONFIG_GLOBAL=/dev/null
  need_a && need_pack talk && need_pack tasks && need_pack program && make_person > /dev/null || { echo 'vault setup failed'; exit 2; }
  FA=$T; PA=$M1_PROGRAM; SEAT_A=$T/a.seat; TABLE=$(oa id); export M2_TABLE_EXPORT=$base/$tag
  ln -s "$T/lead" "$FA/lead-seat"; printf 'person=%s\nplace=%s\nroom=%s\n' "$LEAD" "$PLACE" "$ROOM" > "$FA/lead-seat.made"
  lane_import seat "$input" || { echo "import: $WHY"; exit 2; }
  local task; task=$(awk '$1=="row" && $2=="landed"{print $3;exit}' "$FA/imported")
  [ -n "$task" ] || { echo 'the import recorded no task for landed'; exit 2; }
  if [ "$tag" = source ]; then
    repo=$T/repo; git init -q -b main "$repo" && git -C "$repo" config user.name fixture && git -C "$repo" config user.email fixture@example.invalid && git -C "$repo" config commit.gpgsign false && git -C "$repo" commit --allow-empty -qm base || { echo 'fixture repo failed'; exit 2; }
    sc() { lead_a call "$1" --place "$TABLE" "$2" > "$T/r" && [ "$(jget "$T/r" answer)" = done ]; }
    sc tasks.take "{\"task\":\"$task\"}" || { echo "the seat's take: $(first "$T/r")"; exit 2; }
    wt=$T/wt; br=row/landed
    git -C "$repo" worktree add -qb "$br" "$wt" main && echo 'a measured result' > "$wt/result" && git -C "$wt" add . && git -C "$wt" commit -qm landed || { echo 'fixture worktree failed'; exit 2; }
    head=$(git -C "$wt" rev-parse HEAD) || exit 2
    sc program.run "{\"work\":\"$task\",\"worktree\":\"$wt\",\"command\":\"true\",\"expect\":\"\",\"env\":[]}" || { echo "program.run: $(first "$T/r")"; exit 2; }
    for ((i = 0; i < 120; i++)); do sc program.read "\"$task\"" && [ "$(jget "$T/r" reads)" = 'done command passed' ] && break; sleep 0.1; done
    [ "$(jget "$T/r" reads)" = 'done command passed' ] && [ "$(jget "$T/r" commit)" = "$head" ] || { echo "the run did not pass at the head: $(first "$T/r")"; exit 2; }
    sc program.hand_in "{\"work\":\"$task\",\"repo\":\"$repo\",\"branch\":\"$br\",\"head\":\"$head\"}" || { echo "hand_in: $(first "$T/r")"; exit 2; }
    lead_a call program.land --place "$TABLE" "{\"work\":\"$task\",\"target\":\"main\",\"remote\":\"fixture-no-transport\",\"private\":\"\"}" > "$T/land" 2> "$T/land.err" \
      || { echo "program.land: $(first "$T/land.err" "$T/land")"; exit 2; }
    local i reads
    for ((i = 0; i < 600; i++)); do
      lead_a call program.landing --place "$TABLE" "\"$task\"" > "$T/landing" 2> /dev/null
      reads=$(jget "$T/landing" reads 2> /dev/null); [ -n "$reads" ] && [ "$reads" != landing ] && break; sleep 0.1
    done
    [ "$reads" = landed ] || { echo "the landing reads ${reads:-nothing}: $(first "$T/land.err")"; exit 2; }
    jget "$T/landing" commit > "$base/source.commit"; jget "$T/landing" branch > "$base/source.branch"
    oa call tasks.get --place "$TABLE" "{\"task\":\"$task\"}" > "$T/get" || exit 2
    [ "$(jget "$T/get" state)" = Taken ] || { echo "the row is $(jget "$T/get" state) after the landing, not Taken (the finish must not run in this fixture)"; exit 2; }
  fi
  lane_export || { echo "export: $WHY"; exit 2; }
  oa call program.landing --place "$TABLE" "\"$task\"" > "$T/landing2" 2> /dev/null
  jget "$T/landing2" reads > "$base/$tag/landing.reads" 2> /dev/null || : > "$base/$tag/landing.reads"
)

check() {
  build || return 1
  phase "$base/board" source || return 1
  phase "$base/source/table.json" restored || return 1
  python3 -IB - "$base" <<'PY'
import json, pathlib, sys
p = pathlib.Path(sys.argv[1])
def row(tag):
    rows = json.load(open(p / tag / 'table.json')); return rows[0]
def reads(tag):
    f = p / tag / 'landing.reads'; return f.read_text().strip() if f.exists() else ''
commit = (p / 'source.commit').read_text().strip(); branch = (p / 'source.branch').read_text().strip()
s, r = row('source'), row('restored')
print('OBSERVED source export: state=%r branch=%r landed_commit=%r program.landing=%r' % (s['state'], s['branch'], s['landed_commit'][:12], reads('source')))
print('OBSERVED restored export: state=%r branch=%r landed_commit=%r program.landing=%r' % (r['state'], r['branch'], r['landed_commit'][:12], reads('restored')))
print('OBSERVED landed commit from the source landing: %s on %s' % (commit[:12], branch))
fails = []
if (s['state'], s['branch'], s['landed_commit']) != ('claimed', branch, commit):
    fails.append('the source export does not carry the landed-unclosed row: state=%r branch=%r landed_commit=%r' % (s['state'], s['branch'], s['landed_commit']))
if (r['branch'], r['landed_commit']) != (branch, commit):
    fails.append('the restored table lost the landing: branch=%r landed_commit=%r (source %r / %r)' % (r['branch'], r['landed_commit'], branch, commit))
if reads('restored') != 'landed':
    fails.append('after the restore program.landing reads %r, not landed' % reads('restored'))
if not fails:
    print('the landed-unclosed row kept its landing across the restore')
    sys.exit(0)
print('FAIL: ' + '; '.join(fails))
sys.exit(1)
PY
  rc=$?
  if [ "$rc" = 0 ]; then SAID="the landed but unclosed row kept its branch and landed commit in the restored table, and program.landing reads landed"; return 0; fi
  WHY="the restore dropped a landing that stands: see the FAIL line above"; return 1
}

if check; then echo "team2_restore_landing: green ($SAID)"; exit 0; fi
echo "team2_restore_landing: red: ${WHY:-no answer}"; exit 1
