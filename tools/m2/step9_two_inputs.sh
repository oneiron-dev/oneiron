#!/usr/bin/env bash
# step9_two_inputs.sh: STEP 9 RUNS WITH THE TWO INPUTS A BUILDER IS HANDED (row t14-step9-two-inputs; the batch read of the
# TEAM, finding TEAM-14). tools/m2/BUILDER.md hands a builder ONLY its key folder and the seats' path, and every command,
# step 9's `lane.sh land` too, runs with those two alone. First the booked check as written (test_team_landing.py
# AfterLanding.test_the_landing_wrapper_runs_from_the_owners_side_not_the_builders_two_inputs). Then its OWN vault on A
# and B (tools/m1/lib.sh, the seats' side of each door: tools/m2/seat.sh; with no M1_PROGRAM the program of this tree is
# built): a builder named engine attached as the lane attaches one (lane_builder of tools/m2/lane.sh), one row r01
# imported at the table's place, taken, its head of the check's own small git repository run through the Engine
# (program.run, read passed) and handed in, all as the builder. Then step 9 as BUILDER.md writes it, in a session that
# holds the builder's two inputs and the kit's lines alone: `env -i PATH=/usr/bin:/bin HOME=<an empty folder> P=<program>
# ONEIRON_DOOR=<seats> ONEIRON_AS=<key folder> ONEIRON_PLACE=<its place> ONEIRON_ROOM=<its room> TABLE=<the table's place>
# M2_TABLE_EXPORT=<a folder> bash tools/m2/lane.sh land engine <task> main <remote> <private patterns>` (no record beside
# the vault, no Owner's door, no ssh). Green when it reads "lane land green" with the landing, the row done and the table
# exported, and, read on their own at the Owner's door: the task is Done with "landed at <commit> from row/r01", the
# check's remote main is that commit with r01's change, and the export holds r01 landed at it. One line:
# "step9_two_inputs: green (...)" or "step9_two_inputs: red: <...>". Exit 0, 1, 2 (usage).
set -uo pipefail
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
ROOT=$(cd "$HERE/../.." && pwd)
[ $# -eq 0 ] || { sed -n '2,${/^#/!q;p}' "$0"; exit 2; }
# shellcheck source=attach.sh
. "$HERE/attach.sh"
# shellcheck source=seat.sh
. "$HERE/seat.sh"
# shellcheck source=lane.sh
. "$HERE/lane.sh"
exec < /dev/null
m1_config
M1_PROGRAM=${M1_PROGRAM:-}
case "$M1_PROGRAM" in ""|/*) ;; *) M1_PROGRAM=$PWD/$M1_PROGRAM ;; esac
T=$(mktemp -d /tmp/m2-step9-two.XXXXXX)
trap m1_cleanup EXIT
WHY=""; SAID=""

build() {
  [ -z "$M1_PROGRAM" ] || return 0
  local pkg="" bin=""
  read -r pkg bin < <(python3 -I -c 'import sys, tomllib; t = tomllib.load(open(sys.argv[1], "rb")); p = t["package"]["name"]; b = [x.get("name", p) for x in t.get("bin", [])]; print(p, b[0] if b else p)' "$ROOT/hosts/home/Cargo.toml" 2>/dev/null)
  [ -n "$pkg" ] || { WHY="no M1_PROGRAM, and this tree has no program of hosts/home to build"; return 1; }
  ( cd "$ROOT" && PATH=$HOME/.cargo/bin:$PATH && cargo build -q -p host-node && cargo build -q -p "$pkg" ) > "$T/build.log" 2>&1 \
    || { WHY="the program of this tree does not build: $(grep -m1 -E '^error' "$T/build.log" | cut -c1-200)"; return 1; }
  M1_PROGRAM=$ROOT/target/debug/$bin
  [ -x "$M1_PROGRAM" ] || { WHY="the build left no program target/debug/$bin"; return 1; }
}

# the booked check of TEAM-14, as written (it reads CARGO_TARGET_DIR when it is loaded; AfterLanding runs no program)
booked() {
  ( cd "$ROOT" && CARGO_TARGET_DIR=${CARGO_TARGET_DIR:-$ROOT/target} python3 -IB tools/review/test_team_landing.py \
      AfterLanding.test_the_landing_wrapper_runs_from_the_owners_side_not_the_builders_two_inputs ) > "$T/booked" 2>&1 \
    || { WHY="the booked check of TEAM-14 fails: $(grep -m1 -E '^(AssertionError|[A-Za-z]*Error)' "$T/booked" | cut -c1-300)"; return 1; }
}

# the vault of the check: A and B, the packs tasks and program, the builder engine attached with the table's place
vault() {
  build && need_a && need_pack tasks && need_pack program && need_b || return 1
  PA=$M1_PROGRAM; DOOR_A=$T/a.keys/door; PB=$TB/o; DOOR_B=$TB/b.keys/door; FA=$T; SEAT_A=$T/a.seat; SEAT_B=$TB/b.seat
  lane_builder engine && attached engine || return 1
}

# the table: one row in the lane's sqlite form
make_table() {
  python3 -I - "$T/table.sqlite" <<'PY'
import sqlite3, sys
c = sqlite3.connect(sys.argv[1])
c.execute("create table rows (id text primary key, kind text, position real, steps text, piece text, done_cmd text, done_expect text, "
          "take_first text, depends_on text, state text, claimed_by text, attempts integer, branch text, landed_commit text, question text, "
          "about text, default_meanwhile text, answer text)")
c.execute("insert into rows values ('r01','build',1,'9','the piece of r01: a change landed from inside','true','','','','open','',0,'','','','','','')")
c.commit()
PY
}

# make_repo: the check's own small git repository on A (main), its bare remote beside it, the branch row/r01, and the
# check's own file of private patterns (a made-up name)
REPO=$T/git/repo; REMOTE=$T/git/remote.git; PRIVATE=$T/git/private-patterns
make_repo() {
  (
    set -e
    mkdir -p "$T/git"; git init -q --bare "$REMOTE"; git init -q -b main "$REPO"; cd "$REPO"
    git config user.name builder; git config user.email builder@example.invalid; git config commit.gpgsign false
    printf '%s\n' "the first line" > README; git add README; git commit -q -m "the base"; git push -q "$REMOTE" main
    git checkout -q -b row/r01 main; printf 'the change of r01\n' > r01.txt; git add r01.txt; git commit -q -m r01
    git checkout -q main
    printf '%s\n' '# this machine'"'"'s own names, never in a repository' '\bquillmoor\b' > "$PRIVATE"
  ) > "$T/repo.log" 2>&1 || { WHY="the check's small git repository on A was not made: $(first "$T/repo.log")"; return 1; }
}

step9() {
  booked && vault && make_table && bash "$HERE/lane.sh" rows "$T/table.sqlite" > "$T/rows.json" 2> "$T/rows.err" \
    || { [ -n "$WHY" ] || WHY="lane.sh rows did not read the table: $(first "$T/rows.err")"; return 1; }
  WHY=""; lane_import engine "$T/rows.json" || { WHY="the import of the row: $WHY"; return 1; }
  make_repo || return 1
  local task head wt=$T/git/wt-r01 i
  task=$(sed -n 's/^row r01 \([^ ]*\) .*/\1/p' "$FA/imported" | tail -1); head=$(git -C "$REPO" rev-parse row/r01)
  [ -n "$task" ] || { WHY="the import recorded no task for r01"; return 1; }
  # steps 3, 7 and 8 as the builder (its key at the seats' side)
  ask "tasks.take of r01 as engine" "$T/take" lead_a call tasks.take --place "$TABLE" "{\"task\":\"$task\"}" || return 1
  git -C "$REPO" worktree add -q --detach "$wt" row/r01 > "$T/wt" 2>&1 || { WHY="no worktree of row/r01: $(first "$T/wt")"; return 1; }
  ask "program.run of row/r01's head as engine" "$T/run" lead_a call program.run --place "$TABLE" \
    "{\"work\":\"$task\",\"worktree\":\"$wt\",\"command\":\"true\",\"expect\":\"\",\"env\":[]}" || return 1
  for i in $(seq 1 120); do
    lead_a call program.read --place "$TABLE" "\"$task\"" > "$T/read" 2> "$T/read.err"
    [ "$(jget "$T/read" passed 2> /dev/null)" = true ] && break
    [ "$(jget "$T/read" state 2> /dev/null)" = Ended ] && break; sleep 1
  done
  [ "$(jget "$T/read" passed 2> /dev/null)" = true ] || { WHY="the run of row/r01's head does not read passed: $(first "$T/read.err" "$T/read")"; return 1; }
  ask "program.hand_in of row/r01 as engine" "$T/hand" lead_a call program.hand_in --place "$TABLE" \
    "{\"work\":\"$task\",\"repo\":\"$REPO\",\"branch\":\"row/r01\",\"head\":\"$head\"}" || return 1
  # STEP 9 with the two inputs and the kit's lines alone: an empty HOME (no record beside a vault, no ssh), no Owner's door
  mkdir -p "$T/builder-home" "$T/export"
  ( cd "$ROOT" && env -i PATH=/usr/bin:/bin HOME="$T/builder-home" P="$PA" ONEIRON_DOOR="$SEAT_A" ONEIRON_AS="$KA" \
      ONEIRON_PLACE="$COMPANY" ONEIRON_ROOM="$ROOM" TABLE="$TABLE" M2_TABLE_EXPORT="$T/export" M2_LAND_SECS=300 \
      bash tools/m2/lane.sh land engine "$task" main "$REMOTE" "$PRIVATE" ) > "$T/land.out" 2>&1
  local line; line=$(tail -1 "$T/land.out")
  case "$line" in "lane land green: $task landed at "*"; its row is done; the table exported whole to $T/export/table-"*".json (1 rows)") ;;
    *) WHY="step 9 with the two inputs alone: ${line:-no line} $(grep -v '^lane land' "$T/land.out" | head -3 | tr '\n' ' ' | cut -c1-200)"; return 1 ;; esac
  # read on their own, at the Owner's door: the row Done with its landing, the remote's main, the export
  local commit; commit=$(sed -n "s/^lane land green: $task landed at \([0-9a-f]*\) from row\/r01.*/\1/p" <<< "$line")
  [ -n "$commit" ] && [ "$(git --git-dir="$REMOTE" rev-parse main 2> /dev/null)" = "$commit" ] \
    && [ "$(git --git-dir="$REMOTE" show "main:r01.txt" 2> /dev/null)" = "the change of r01" ] \
    || { WHY="the check's remote main ($(git --git-dir="$REMOTE" rev-parse main 2> /dev/null)) is not the landed commit ${commit:-(none on the line)} with row/r01's change"; return 1; }
  ask "tasks.get of r01 at the Owner's door (the check's own read)" "$T/own.get" oa call tasks.get --place "$TABLE" "{\"task\":\"$task\"}" || return 1
  [ "$(jget "$T/own.get" state)" = Done ] || { WHY="r01 reads $(jget "$T/own.get" state) at the Owner's door after the landing, not Done"; return 1; }
  [ "$(python3 -I -c 'import json, sys; d = json.load(open(sys.argv[1])); d = d.get("output", d); print((d.get("result") or {}).get("text") or "")' "$T/own.get")" = "landed at $commit from row/r01" ] \
    || { WHY="r01's result is not 'landed at $commit from row/r01': $(first "$T/own.get")"; return 1; }
  python3 -I - "$T/export/table.json" "$commit" > "$T/export.why" 2>&1 <<'PY' || { WHY="the export: $(first "$T/export.why")"; return 1; }
import json, sys
rows = json.load(open(sys.argv[1]))
r = [x for x in rows if x.get("id") == "r01"]
if len(rows) != 1 or not r: print("it holds %r, not the one row r01" % [x.get("id") for x in rows]); sys.exit(1)
r = r[0]
if (r["state"], r["landed_commit"], r["branch"], r["claimed_by"]) != ("landed", sys.argv[2], "row/r01", ""):
    print("r01 reads %r" % {k: r[k] for k in ("state", "landed_commit", "branch", "claimed_by")}); sys.exit(1)
PY
  SAID="the booked check of TEAM-14 as written; in its own vault ${A_VAULT:0:12} (B ${M1_HOST_B:-on this machine}) \`lane.sh land\` ran with the builder's key folder, the seats' path and the kit's P and TABLE alone (an empty HOME, no Owner's door, no ssh): ${line#lane land green: }; read at the Owner's door the row is Done (landed at ${commit:0:12} from row/r01), the remote's main is that commit with r01's change, and the export holds r01 landed at it"
}

if step9; then echo "step9_two_inputs: green ($SAID)"; exit 0; fi
echo "step9_two_inputs: red: ${WHY:-no answer}"; exit 1
