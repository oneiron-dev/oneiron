#!/usr/bin/env bash
# go_landing_inside.sh: A HANDED-IN ROW IS LANDED FROM INSIDE THE VAULT (row m3-go-landing-from-inside; the owner's line 1,
# move the builders in; the GO for stage 2: stage 2 is ON at the first landing made from inside). After
# m3-go-vault-table-is-the-record the vault's table is the lane's record: the landing takes a row's hand-in FROM it (its
# branch and its done command), runs what the landing runs (program.land: the scan before the push, the gate on the
# merged tree, the merge; packs/pack-program/src/land.sh) and writes landed with the commit INTO the vault's table first;
# the mirror follows by the export. Its OWN scratch vault on this machine (tools/m1/lib.sh, the seats' side of the door;
# no ssh, no unit, no lane or trial folder, no key printed), one seat b1 in it named at the table by the Owner (lane.sh
# roster_note), THE GO beside it (the record `table-record` reads `vault`), and a repository of its own with a bare
# remote beside it, both in its own folder under /tmp (never a real remote). Nothing is imported into the vault.
#   handed   the Owner adds g1 in the vault alone, its done command in its brief (tasks.steer Add); b1 claims it
#            (tasks.take), runs that done command at its branch's head (program.run: passed) and hands it in
#            (program.hand_in);
#   landed   THE LANDING, `lane.sh land b1 g1 main <remote> ''` with b1's two inputs, M2_TABLE_RECORD=vault and the
#            mirror's folder (M2_TABLE_EXPORT): green, its line says the row was taken from the vault's table with its
#            branch and done command; the remote's main holds g1's commit once; the vault's row reads landed with that
#            commit (tasks.list: Done, "landed at <commit> from row/g1"; program.landing: landed at it);
#   mirror   the mirror written by that landing's own export reads g1 landed with the commit and its branch; the next
#            way out (`lane.sh export`, b1's two inputs) is green, names no row the mirror differed in, and says the same;
#   cut      k1 added, claimed, run and handed in as g1; its landing is started and its host A (this check's own, never a
#            unit) is stopped while k1's done command runs on the merged tree (it waits there, in the landing's worktree
#            only, until a time set at its add), and started again: the landing is taken up again (sent again by the
#            host's start, or said cut with a line that says why and landed by the next `lane.sh land`) and lands ONCE:
#            the remote's main holds k1's commit once, on g1's; the vault's row and then the mirror read k1 landed with
#            it; no lock of the turn is held and no landing's worktree is left;
#   back     tools/m3/table_way_back.sh, run unedited at the end with the same M1_PROGRAM, is green; its output is
#            printed as it is.
#   [M1_PROGRAM=<oneiron>] bash tools/m3/go_landing_inside.sh [--keep]
# With no M1_PROGRAM it builds this tree's program first (cargo); with one it builds nothing and hands it on unchanged.
# One line a case, then the last line: "go landing inside: green: ..." or "go landing inside: red, <the first that did
# not hold>"; exit 0, 1, 2 (usage).
# M3 piece: 6
set -uo pipefail
here=$(cd "$(dirname "$0")" && pwd); m2=$(cd "$here/../m2" && pwd); ROOT=$(cd "$here/../.." && pwd)
case "${1:-}" in ""|--keep) ;; *) sed -n '2,${/^#/!q;p}' "$0"; exit 2 ;; esac
[ $# -le 1 ] || { sed -n '2,${/^#/!q;p}' "$0"; exit 2; }
exec < /dev/null
W=$(mktemp -d /tmp/m3-go-landing-inside.XXXXXX)
[ "${1:-}" = --keep ] && echo "kept: $W" >&2 || trap 'rm -rf "$W"' EXIT
red() { echo "go landing inside: red, $1"; exit 1; }
first() { cat "$@" 2>/dev/null | head -c 300 | tr '\n\t' '  '; }
GIVEN=${M1_PROGRAM:-}
M1_PROGRAM=${M1_PROGRAM:-}
case "$M1_PROGRAM" in ""|/*) ;; *) M1_PROGRAM=$PWD/$M1_PROGRAM ;; esac
if [ -z "$M1_PROGRAM" ]; then
  read -r pkg bin < <(python3 -I -c 'import sys, tomllib; t = tomllib.load(open(sys.argv[1], "rb")); p = t["package"]["name"]; b = [x.get("name", p) for x in t.get("bin", [])]; print(p, b[0] if b else p)' "$ROOT/hosts/home/Cargo.toml" 2>/dev/null)
  [ -n "${pkg:-}" ] || red "no M1_PROGRAM, and this tree has no program of hosts/home to build"
  ( cd "$ROOT" && PATH=$HOME/.cargo/bin:$PATH && cargo build -q -p host-node && cargo build -q -p "$pkg" ) > "$W/build.log" 2>&1 \
    || red "the program of this tree does not build: $(grep -m1 -E '^error' "$W/build.log" | cut -c1-200)"
  M1_PROGRAM=$ROOT/target/debug/$bin
fi
[ -x "$M1_PROGRAM" ] || red "no program at $M1_PROGRAM"
export M1_PROGRAM GIT_ALLOW_PROTOCOL=file

# the repository the rows are handed in from, its bare remote, and a branch for each row in a worktree of its own
REPO=$W/repo; REMOTE=$W/remote.git
git_() { git -C "$REPO" -c user.name=fixture -c user.email=fixture@example.invalid -c commit.gpgsign=false "$@"; }
( git init -q --bare "$REMOTE" && git init -q -b main "$REPO" && printf 'the base\n' > "$REPO/README" && git_ add README \
  && git_ commit -qm base && git_ push -q "$REMOTE" main \
  && for x in g1 k1; do
    git_ worktree add -qb "row/$x" "$W/wt-$x" main && printf 'the line %s brings\n' "$x" > "$W/wt-$x/$x.txt" \
      && git_ -C "$W/wt-$x" add "$x.txt" && git_ -C "$W/wt-$x" commit -qm "$x: the work" || exit 1
  done ) > "$W/git.log" 2>&1 || red "the repository was not made: $(first "$W/git.log")"
BASE=$(git --git-dir="$REMOTE" rev-parse main)

# THE VAULT: one seat b1 named at the table, and the GO beside it; the whole run in a subshell, its lines in a log
landing_inside() (
  . "$m2/lane.sh"; eval "$(sed -e '/^turn_sessions() {/,$d' -e "s|^HERE=.*|HERE=$m2|" "$m2/turn_sessions.sh")"
  need_a && need_pack talk && need_pack tasks && need_pack program && need_pack notes && make_person > /dev/null || { echo "the scratch vault: $WHY"; exit 2; }
  FA=$T; PA=$M1_PROGRAM; SEAT_A=$T/a.seat; TABLE=$(oa id); ln -s "$T/lead" "$T/lead-b1"
  printf '%s\n' "$TABLE" > "$FA/table"; printf '%s\n' "$TABLE" > "$FA/places"   # the record of the table's place (lane.sh table_place)
  printf 'person=%s\nplace=%s\nroom=%s\n' "$LEAD" "${PLACE:-}" "${ROOM:-}" > "$FA/lead-b1.made"
  roster_note b1 || { echo "the Owner's note naming b1: $WHY"; exit 2; }
  printf 'vault\n' > "$FA/table-record"   # THE GO: the vault's table is the record, the outside table its mirror
  b() { local out=$1; shift; lead_a call "$1" --place "$TABLE" "$2" > "$T/$out" 2> "$T/$out.err"; }
  o() { local out=$1; shift; oa call "$1" --place "$TABLE" "$2" > "$T/$out" 2> "$T/$out.err"; }
  must() { [ "$(jget "$T/$1" answer 2> /dev/null)" = done ] || { echo "$2: $(first "$T/$1.err" "$T/$1")"; exit 1; }; }
  # add <row> <done command>: the Owner adds the row in the vault alone, its done command and expected output its brief's
  # done_means; TASK, its task
  add() {
    o "add.$1" tasks.steer "$(python3 -I -c 'import json, sys; print(json.dumps({"Add": {"line": sys.argv[1], "brief": {"objective": "the piece of " + sys.argv[1],
      "intent": "unblocks step 7", "limits": [], "read_first": [], "done_means": [sys.argv[2], "ready"], "ask_when": []}, "waits_on": [], "open_to_take": True}}))' "$1" "$2")"
    must "add.$1" "the Owner's add of $1"; TASK=$(jget "$T/add.$1" task)
    [ -n "$TASK" ] || { echo "the add of $1 answered no task: $(first "$T/add.$1")"; exit 1; }
  }
  # hand <row> <task> <done command>: b1 claims it, runs its done command at its branch's head (passed), hands it in
  hand() {
    local x=$1 task=$2 head i
    head=$(git -C "$W/wt-$x" rev-parse HEAD)
    b "take.$x" tasks.take "{\"task\":\"$task\"}"; must "take.$x" "b1's claim of $x"
    b "run.$x" program.run "$(python3 -I -c 'import json, sys; print(json.dumps({"work": sys.argv[1], "worktree": sys.argv[2], "command": sys.argv[3], "expect": "ready", "env": []}))' "$task" "$W/wt-$x" "$3")"
    must "run.$x" "b1's run of $x"
    for i in $(seq 1 150); do b "read.$x" program.read "\"$task\"" && [ "$(jget "$T/read.$x" state)" = Ended ] && break; sleep .2; done
    [ "$(jget "$T/read.$x" passed)" = true ] && [ "$(jget "$T/read.$x" commit)" = "$head" ] || { echo "b1's run of $x did not pass at its head: $(first "$T/read.$x")"; exit 1; }
    b "hand.$x" program.hand_in "{\"work\":\"$task\",\"repo\":\"$REPO\",\"branch\":\"row/$x\",\"head\":\"$head\"}"
    [ "$(jget "$T/hand.$x" reads)" = handed-in ] || { echo "b1's hand-in of $x: $(first "$T/hand.$x.err" "$T/hand.$x")"; exit 1; }
  }
  # landing <row> <n>: THE LANDING, `lane.sh land` of the row by its id as the lane names it, with b1's two inputs, the
  # vault as the record and the mirror's folder; its whole output in land.<row>.<n>
  landing() { ( cd "$T" && env -i PATH="$PATH" HOME="$HOME" TMPDIR="${TMPDIR:-/tmp}" GIT_ALLOW_PROTOCOL=file ONEIRON_AS="$FA/lead-b1" ONEIRON_DOOR="$SEAT_A" \
    P="$PA" TABLE="$TABLE" M2_TABLE_EXPORT="$W/out" M2_TABLE_RECORD=vault bash "$m2/lane.sh" land b1 "$1" main "$REMOTE" '' ) > "$W/land.$1.$2" 2>&1; }
  green_land() { case "$(tail -n 1 "$W/land.$1.$2")" in "lane land green: "*) return 0 ;; *) return 1 ;; esac; }
  # wayout <n>: the next way out, `lane.sh export` with b1's two inputs and the vault as the record
  wayout() { ( cd "$T" && env -i PATH="$PATH" HOME="$HOME" ONEIRON_AS="$FA/lead-b1" ONEIRON_DOOR="$SEAT_A" P="$PA" TABLE="$TABLE" \
    M2_TABLE_EXPORT="$W/out" M2_TABLE_RECORD=vault bash "$m2/lane.sh" export ) > "$W/way.$1" 2>&1; }
  # on_remote <task>: the commits of the remote's main that land that task, one a line
  on_remote() { git --git-dir="$REMOTE" log --format='%H %s' main 2> /dev/null | sed -n "s/^\([0-9a-f]*\) $1: landed\$/\1/p"; }
  # vault_reads <row> <task> <commit>: the vault's row, as the Owner's door lists it, Done with the landing's result,
  # and the landing kept under its work id landed at that commit
  vault_reads() {
    o "list.$1" tasks.list '{"asked":null,"origin":null,"role":null,"live_only":false,"count":0,"after":null,"ready_only":false}' \
      && python3 -I -c '
import json, sys
d = json.load(open(sys.argv[1])); d = d.get("output", d)
t = next((t for _, t in d["tasks"] if t["task"] == sys.argv[2]), None)
want = "landed at %s from row/%s" % (sys.argv[3], sys.argv[4])
if t is None: print("no task " + sys.argv[2][:12]); sys.exit(1)
got = (t.get("result") or {}).get("text")
if t.get("state") != "Done" or got != want: print("it reads %s, %r, not Done, %r" % (t.get("state"), got, want)); sys.exit(1)' "$T/list.$1" "$2" "$3" "$1" > "$W/vault.$1" 2>&1 \
      || { echo "the vault's row $1 does not read landed with the commit ${3:0:12}: $(first "$W/vault.$1" "$T/list.$1.err")"; exit 1; }
    o "landing.$1" program.landing "\"$2\""
    [ "$(jget "$T/landing.$1" reads)" = landed ] && [ "$(jget "$T/landing.$1" commit)" = "$3" ] \
      || { echo "the landing kept in the vault under $1 does not read landed at ${3:0:12}: $(first "$T/landing.$1.err" "$T/landing.$1")"; exit 1; }
  }
  # mirror_reads <row> <commit>: table.json in the mirror's folder reads the row landed at that commit from its branch
  mirror_reads() {
    python3 -I -c '
import json, sys
r = {r["id"]: r for r in json.load(open(sys.argv[1]))}.get(sys.argv[2])
want = {"kind": "build", "state": "landed", "landed_commit": sys.argv[3], "branch": "row/" + sys.argv[2]}
if r is None: print(sys.argv[2] + " is not in it"); sys.exit(1)
bad = ["%s reads %r, not %r" % (k, r.get(k), v) for k, v in want.items() if r.get(k) != v]
if bad: print("; ".join(bad)); sys.exit(1)' "$W/out/table.json" "$1" "$2" > "$W/mirror.$1" 2>&1
  }
  # clean: no lock of the turn held, no number left, no landing's worktree left in the repository
  clean() {
    local f
    for f in "$REPO"/.git/oneiron-land/*/[0-9]*; do
      [ -e "$f" ] && [[ "${f##*/}" =~ ^[0-9]+$ ]] || continue   # a number of the turn (a duty's file is named in hex)
      flock -n "$f" true || { echo "the turn's number $(basename "$f") is still locked"; return 1; }
      echo "the turn's number $(basename "$f") is left in the repository"; return 1
    done
    ! git -C "$REPO" worktree list --porcelain | grep -q '^worktree .*oneiron-land\.' || { echo "a landing's worktree is left: $(git -C "$REPO" worktree list | grep oneiron-land | head -1)"; return 1; }
  }

  # handed and landed: g1, in the vault alone, landed from inside by its row id
  G_CMD='test -f g1.txt && echo ready'
  add g1 "$G_CMD"; G1=$TASK
  hand g1 "$G1" "$G_CMD"
  echo "handed: green (the Owner added g1 ${G1:0:12} in the vault alone with its done command; b1 claimed it, ran it at row/g1's head, passed, and handed it in; nothing imported)"
  landing g1 1; green_land g1 1 || { echo "the landing of g1: $(tail -n 1 "$W/land.g1.1")"; exit 1; }
  LINE=$(tail -n 1 "$W/land.g1.1")
  grep -qF "the row g1 taken from the vault's table (task ${G1:0:12}): its hand-in on row/g1 at $(git -C "$W/wt-g1" rev-parse HEAD | cut -c1-12)" <<< "$LINE" \
    && grep -qF "its done command \"$G_CMD\" expecting \"ready\"" <<< "$LINE" || { echo "the landing of g1 does not say it took the row from the vault's table: $LINE"; exit 1; }
  C1=$(on_remote "$G1")
  [ "$(wc -l <<< "$C1")" = 1 ] && [ -n "$C1" ] || { echo "the remote's main holds g1's landing $(grep -c . <<< "$C1") times, not once"; exit 1; }
  [ "$(git --git-dir="$REMOTE" rev-parse main)" = "$C1" ] && [ "$(git --git-dir="$REMOTE" rev-parse "$C1^")" = "$BASE" ] || { echo "the remote's main is not g1's commit on the base"; exit 1; }
  vault_reads g1 "$G1" "$C1"
  echo "landed: green (lane.sh land b1 g1, from inside with b1's two inputs: the row taken from the vault's table, its branch row/g1 and its done command; the remote's main holds ${C1:0:12} once; the vault's row reads Done, landed at it from row/g1)"
  mirror_reads g1 "$C1" || { echo "the mirror written by g1's landing does not read it landed: $(cat "$W/mirror.g1")"; exit 1; }
  wayout 1; last=$(tail -n 1 "$W/way.1")
  [ "${last:0:17}" = "lane export green" ] || { echo "the way out after g1's landing: $last"; exit 1; }
  ! grep -qF "THE MIRROR DIFFERED" <<< "$last" || { echo "the mirror the landing wrote differed from the vault: $last"; exit 1; }
  mirror_reads g1 "$C1" || { echo "the mirror after the way out does not read g1 landed: $(cat "$W/mirror.g1")"; exit 1; }
  echo "mirror: green (the landing's own export wrote table.json with g1 landed at ${C1:0:12} from row/g1; the next way out green, no row differed, the same)"

  # cut: k1's landing stopped with its host while its done command runs on the merged tree, and taken up again
  STAMP=$(date +%s)$$; UNTIL=$(( $(date +%s) + 100 ))
  K_CMD="case \"\$PWD\" in *oneiron-land*) : > held-$STAMP; while [ \"\$(date +%s)\" -lt $UNTIL ]; do sleep 1; done ;; esac; test -f k1.txt && echo ready"
  add k1 "$K_CMD"; K1=$TASK
  hand k1 "$K1" "$K_CMD"
  landing k1 1 & LANDER=$!
  placed=""
  for _ in $(seq 1 300); do
    for f in "${TMPDIR:-/tmp}"/oneiron-land.*/"held-$STAMP"; do [ -e "$f" ] && placed=1; done
    [ -z "$placed" ] && kill -0 "$LANDER" 2> /dev/null || break; sleep .2
  done
  [ -n "$placed" ] && [ "$(date +%s)" -lt $(( UNTIL - 45 )) ] || { echo "the stop could not be placed in k1's test of the merged tree (${placed:+reached too late}${placed:-not reached}): $(tail -n 1 "$W/land.k1.1")"; exit 1; }
  stop_a
  [ -z "$A_PID" ] || { echo "A did not stop"; exit 1; }
  for _ in $(seq 1 50); do grep -lsx "LAND_WORK=$K1" /proc/[0-9]*/environ > /dev/null 2>&1 || break; sleep .2; done
  for e in /proc/[0-9]*/environ; do tr '\0' '\n' < "$e" 2> /dev/null | grep -qx "LAND_WORK=$K1" && { echo "a landing program of k1 outlived its host's stop: ${e%/environ}"; exit 1; }; done
  [ "$(git --git-dir="$REMOTE" rev-parse main)" = "$C1" ] || { echo "the remote's main moved while k1 was in its test: something was published before its check passed"; exit 1; }
  m1_start_a "${A_FLAGS[@]}" || { echo "A did not start again: $WHY"; exit 1; }
  for _ in $(seq 1 450); do kill -0 "$LANDER" 2> /dev/null || break; sleep 1; done
  ! kill -0 "$LANDER" 2> /dev/null || { kill "$LANDER" 2> /dev/null; echo "the landing of k1 did not end 450 s after the start: $(tail -n 1 "$W/land.k1.1")"; exit 1; }
  wait "$LANDER" 2> /dev/null
  how="taken up again by the host's start ($(grep -o 'sent again after[^;)]*' "$W/land.k1.1" | head -1)) and landed by the same lane.sh land"
  if ! green_land k1 1; then
    grep -qE "reads (cut|handed-in|failed)" "$W/land.k1.1" || { echo "the landing of k1 after the start: $(tail -n 1 "$W/land.k1.1")"; exit 1; }
    how="said why after the start ($(tail -n 1 "$W/land.k1.1" | sed 's/^lane land red: //' | cut -c1-120)), and the next lane.sh land landed it"
    landing k1 2; green_land k1 2 || { echo "the next landing of k1: $(tail -n 1 "$W/land.k1.2")"; exit 1; }
  fi
  C2=$(on_remote "$K1")
  [ "$(wc -l <<< "$C2")" = 1 ] && [ -n "$C2" ] || { echo "the remote's main holds k1's landing $(grep -c . <<< "$C2") times, not once"; exit 1; }
  [ "$(git --git-dir="$REMOTE" rev-parse main)" = "$C2" ] && [ "$(git --git-dir="$REMOTE" rev-parse "$C2^")" = "$C1" ] || { echo "the remote's main is not k1's commit on g1's: a second commit came between"; exit 1; }
  vault_reads k1 "$K1" "$C2"
  mirror_reads k1 "$C2" || { echo "the mirror written by k1's landing does not read it landed: $(cat "$W/mirror.k1")"; exit 1; }
  clean > "$W/clean" || { echo "after k1's landing: $(cat "$W/clean")"; exit 1; }
  echo "cut: green (k1's landing stopped with its host A in its test of the merged tree, A started again; $how; the remote holds ${C2:0:12} once, on g1's; the vault's row and then the mirror read k1 landed at it; no lock of the turn held, no landing's worktree left)"
  wayout 2; last=$(tail -n 1 "$W/way.2")
  [ "${last:0:17}" = "lane export green" ] && ! grep -qF "THE MIRROR DIFFERED" <<< "$last" || { echo "the way out after k1's landing: $last"; exit 1; }
  mirror_reads g1 "$C1" && mirror_reads k1 "$C2" || { echo "the mirror after the last way out: $(cat "$W/mirror.g1" "$W/mirror.k1")"; exit 1; }
  [ ! -e "$FA/imported" ] || { echo "a row came into the vault by import: $(first "$FA/imported")"; exit 1; }
  exit 0
)

landing_inside > "$W/inside.log" 2>&1 || red "$(tail -n 1 "$W/inside.log")"
cat "$W/inside.log"

# back: the way back, run unedited with the program this check was given
M1_PROGRAM=${GIVEN:-$M1_PROGRAM} bash "$here/table_way_back.sh" > "$W/back.log" 2>&1; rc=$?
cat "$W/back.log"
[ "$rc" = 0 ] && [[ "$(grep -v '^$' "$W/back.log" | tail -n 1)" == 'table way back: green: '* ]] || red "back: tools/m3/table_way_back.sh ended $rc: $(tail -n 1 "$W/back.log")"
echo "back: green (tools/m3/table_way_back.sh, unedited, green: no row lost on the way back)"

echo "go landing inside: green: a row handed in by a seat in the vault alone, landed from inside by its row id (its branch and done command taken from the vault's table; the scan, the gate and the merge as program.land runs them), landed with its commit in the vault's table first and in the mirror by the export; a landing cut with its host in its test taken up again and landed once; the way back green"
