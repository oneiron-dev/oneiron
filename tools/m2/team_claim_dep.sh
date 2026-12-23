#!/usr/bin/env bash
# team_claim_dep.sh: A CLAIMED ROW'S DEPENDENCY, AN ANSWERED QUESTION AND A GIVE-BACK (team read, 7 Dec 2026).
# Its OWN scratch vault on A (this machine) and B (a second host on this machine; no ssh): tools/m1/lib.sh, the seats'
# side of each door (tools/m2/seat.sh), two builders attached as the lane attaches one (tools/m2/lane.sh), no unit, no
# lane or trial folder, no key printed. A small table, four rows, so every observation is read before the red line:
#   Q  a question, answered (about B, default and answer set)
#   A  a build row, claimed by b1, depends_on B
#   B  a build row, open
#   L  a build row, landed with a commit
# It prints one line per observation and only then one red line naming all that did not hold:
#   1. tasks.get A names B's task in waits_on (the claim path keeps its dependency);
#   2. the export names Q as kind question, state answered, with its question, about, default and answer;
#   3. the export names A's depends_on B;
#   4. the export keeps L kind build, state landed and its commit (the control);
#   5. after b1 gives A back, A reads Open, ready=false while B is open, and b2's take of A is refused.
# The table's record `lane-table-export` says every row names its depends, questions and answers; `lane-table-import`
# says a row is ready only when every row it depends on is landed. This check reads both through the ordinary program.
#
#   [M1_PROGRAM=<oneiron>] bash tools/m2/team_claim_dep.sh [--keep]
# Every observation is printed as "OBSERVED ..." or "passed: ..." BEFORE the final red line, so the first failure does
# not hide the later ones (the export checks run before the give-back, and the give-back runs even when an export check
# failed).
# Exit 0 when every observation held; 1 with the red line; 2 usage.
set -uo pipefail
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
ROOT=$(cd "$HERE/../.." && pwd)
while [ $# -gt 0 ]; do
  case "$1" in
    --keep) M1_KEEP=1; shift ;;
    *) sed -n '2,${/^#/!q;p}' "$0"; exit 2 ;;
  esac
done
# shellcheck source=attach.sh
. "$HERE/attach.sh"
# shellcheck source=seat.sh
. "$HERE/seat.sh"
# shellcheck source=lane.sh
. "$HERE/lane.sh"
exec < /dev/null
m1_config
M1_HOST_B=""
M1_PROGRAM=${M1_PROGRAM:-}
case "$M1_PROGRAM" in ""|/*) ;; *) M1_PROGRAM=$PWD/$M1_PROGRAM ;; esac
T=$(mktemp -d /tmp/m2-team-export.XXXXXX)
trap m1_cleanup EXIT
WHY=""; FAIL=""; METRICS=""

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

make_table() {
  python3 -I - "$1" <<'PY'
import sqlite3, sys
c = sqlite3.connect(sys.argv[1])
c.execute("create table rows (id text primary key, kind text, position real, steps text, piece text, done_cmd text, done_expect text, "
          "take_first text, depends_on text, state text, claimed_by text, landed_commit text, question text, about text, "
          "default_meanwhile text, answer text)")
def row(rid, kind, pos, piece, done, expect, depends, state, claimed, commit, question, about, default, answer):
    c.execute("insert into rows values (?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)",
              (rid, kind, float(pos), "7", piece, done, expect, "", depends, state, claimed, commit, question, about, default, answer))
row("Q", "question", 1, "the piece of Q", "", "", "", "answered", "", "", "is the ledger closed?", "B", "carry on", "yes: it is")
row("A", "build", 2, "the piece of A", "true", "", "B", "claimed", "b1", "", "", "", "", "")
row("B", "build", 3, "the piece of B", "true", "", "", "open", "", "", "", "", "", "")
row("L", "build", 4, "the piece of L", "true", "", "", "landed", "", "0123456789abcdef0123456789abcdef01234567", "", "", "", "")
c.commit()
PY
}

as_builder() {
  local b=$1; shift
  ( cd "$T" && env -i PATH=/usr/bin:/bin ${ONEIRON_REPLY_VIEW:+ONEIRON_REPLY_VIEW="$ONEIRON_REPLY_VIEW"} ONEIRON_DOOR="$SEAT_A" timeout "${M1_CALL_SECS:-60}" "$PA" --as "$FA/lead-$b" "$@" )
}
person_of() { sed -n 's/^person=//p' "$FA/lead-$1.made" | head -1; }
task_of() { sed -n "s/^row $1 \([^ ]*\) .*/\1/p" "$FA/imported" | tail -1; }
rowfield() { python3 -I -c 'import json,sys; rows=json.load(open(sys.argv[1])); r=next(x for x in rows if x["id"]==sys.argv[2]); v=r.get(sys.argv[3]); print("" if v is None else v)' "$@"; }

team_claim_dep() {
  local ta tb export_file got state ready by_dead by_next
  build || return 1
  need_a && need_pack tasks && need_pack program && need_pack notes && need_pack talk && need_b || return 1
  PA=$M1_PROGRAM; DOOR_A=$T/a.keys/door; PB=$TB/o; DOOR_B=$TB/b.keys/door; FA=$T; SEAT_A=$T/a.seat; SEAT_B=$TB/b.seat
  lane_builder b1 || { WHY="attaching b1: $WHY"; return 1; }
  lane_builder b2 || { WHY="attaching b2: $WHY"; return 1; }
  passed "two builders attached to the vault ${A_VAULT:0:12}; the table's place is ${TABLE:0:12}"

  make_table "$T/table.sqlite" || { WHY="the four-row table was not made"; return 1; }
  bash "$HERE/lane.sh" rows "$T/table.sqlite" > "$T/rows.json" 2> "$T/rows.err" \
    || { WHY="lane.sh rows did not read the table: $(first "$T/rows.err")"; return 1; }
  lane_import b1 "$T/rows.json" || { WHY="the four-row import: $WHY"; return 1; }
  passed "the four rows imported: $WHY"
  ta=$(task_of A); tb=$(task_of B)
  [ -n "$ta" ] && [ -n "$tb" ] || { WHY="the import recorded no task for A or B"; return 1; }

  # 1. the claimed row's waits_on, read before anything else
  oa call tasks.get --place "$TABLE" "{\"task\":\"$ta\"}" > "$T/get.a" 2> "$T/get.a.err" || { WHY="tasks.get of A: $(first "$T/get.a.err" "$T/get.a")"; return 1; }
  got=$(python3 -I -c 'import json,sys; d=json.load(open(sys.argv[1])); d=d.get("output",d); print(" ".join(d.get("waits_on") or []))' "$T/get.a")
  if [ "$got" = "$tb" ]; then
    passed "the claimed row A kept its dependency: waits_on names B's task"
  else
    echo "OBSERVED claimed row A: tasks.get waits_on=[$got], not B's task $tb (the table says A depends_on B)"
    FAIL="${FAIL}tasks.get of the claimed row A names waits_on [$got], not B's task $tb (the table says A depends_on B); "
  fi

  # 2. the export: Q, A, L
  lane_export "$T/export" || { WHY="lane.sh export: $WHY"; return 1; }
  export_file=$(ls -1 "$T/export"/table-*.json 2>/dev/null | sort | tail -1)
  [ -n "$export_file" ] || { WHY="the export wrote no table-*.json"; return 1; }
  local qkind qstate qquestion qabout qdefault qanswer adep lkind lstate lcommit
  qkind=$(rowfield "$export_file" Q kind); qstate=$(rowfield "$export_file" Q state)
  qquestion=$(rowfield "$export_file" Q question); qabout=$(rowfield "$export_file" Q about)
  qdefault=$(rowfield "$export_file" Q default); qanswer=$(rowfield "$export_file" Q answer)
  if [ "$qkind" = question ] && [ "$qstate" = answered ] && [ "$qquestion" = "is the ledger closed?" ] \
     && [ "$qabout" = B ] && [ "$qdefault" = "carry on" ] && [ "$qanswer" = "yes: it is" ]; then
    passed "the export keeps the answered question Q: kind question, state answered, its question, about B, default and answer"
  else
    echo "OBSERVED export Q: kind=$qkind state=$qstate question=[$qquestion] about=[$qabout] default=[$qdefault] answer=[$qanswer]"
    FAIL="${FAIL}the export gives the answered question Q kind=$qkind state=$qstate question=[$qquestion] about=[$qabout] default=[$qdefault] answer=[$qanswer], not kind question, state answered with its question/about/default/answer; "
  fi
  adep=$(rowfield "$export_file" A depends_on)
  if [ "$adep" = B ]; then
    passed "the export keeps A's depends_on B"
  else
    echo "OBSERVED export A: depends_on=[$adep], not B (lane-table-export: every row names its depends)"
    FAIL="${FAIL}the export gives A depends_on [$adep], not B (lane-table-export: every row names its depends); "
  fi
  lkind=$(rowfield "$export_file" L kind); lstate=$(rowfield "$export_file" L state); lcommit=$(rowfield "$export_file" L landed_commit)
  if [ "$lkind" = build ] && [ "$lstate" = landed ] && [ "$lcommit" = "0123456789abcdef0123456789abcdef01234567" ]; then
    passed "the export keeps the landed row L: kind build, state landed, its commit"
  else
    echo "OBSERVED export L: kind=$lkind state=$lstate commit=[$lcommit] (the control)"
    FAIL="${FAIL}the export gives the landed row L kind=$lkind state=$lstate commit=[$lcommit], not kind build, state landed, its commit (the control does not hold either, so the export read may be wrong more broadly); "
  fi

  # 3. b1 gives A back; A must stay unready while B is open, and b2's take refused
  as_builder b1 call tasks.give_back --place "$TABLE" "{\"task\":\"$ta\",\"text\":\"the seat that held it stopped\"}" > "$T/give" 2> "$T/give.err" \
    || { WHY="b1 could not give back the claimed row A: $(first "$T/give.err" "$T/give")"; return 1; }
  [ "$(jget "$T/give" answer)" = done ] || { WHY="b1's give-back of A was not done: $(first "$T/give")"; return 1; }
  oa call tasks.get --place "$TABLE" "{\"task\":\"$ta\"}" > "$T/get.a2" 2> "$T/get.a2.err" || { WHY="tasks.get of A after the give-back: $(first "$T/get.a2.err" "$T/get.a2")"; return 1; }
  state=$(jget "$T/get.a2" state); ready=$(jget "$T/get.a2" ready)
  if [ "$state" = Open ] && [ "$ready" = false ]; then
    passed "after b1's give-back, A reads Open and ready=false while B stands open"
  else
    echo "OBSERVED give-back: A reads state=$state ready=$ready while B stands open"
    FAIL="${FAIL}after b1's give-back, A reads state=$state ready=$ready while B stands open, not Open and not ready; "
  fi
  if as_builder b2 call tasks.take --place "$TABLE" "{\"task\":\"$ta\"}" > "$T/take.b2" 2> "$T/take.b2.err"; then
    echo "OBSERVED give-back: b2's take of A answered done while B stands open"
    FAIL="${FAIL}after b1's give-back, b2's take of A answered done while B stands open; "
  else
    passed "after b1's give-back, b2's take of A is refused while B stands open"
  fi

  if [ -n "$FAIL" ]; then
    WHY="the import/export round-trip does not hold: $FAIL"
    return 1
  fi
  METRICS='{"rows":4,"question":"Q","claimed":"A","depends_on":"B","landed":"L"}'
  return 0
}

if team_claim_dep; then
  echo "METRICS $METRICS"
  echo "team_claim_dep: green (the claimed row kept waits_on B, the export kept the answered question and both dependencies, and after the give-back A stayed unready while B was open)"
  exit 0
fi
echo "METRICS ${METRICS:-{}}"
echo "team_claim_dep: red: ${WHY:-no answer}"
exit 1
