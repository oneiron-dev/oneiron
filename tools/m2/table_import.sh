#!/usr/bin/env bash
# table_import.sh: THE LANE'S TABLE IMPORTED INTO A VAULT THAT STANDS (row lane-table-import; M2-24, M2-25, M2-26, M2-30).
# Its OWN vault on A and on B (tools/m1/lib.sh, the seats' side of each door: tools/m2/seat.sh); with no M1_PROGRAM the
# program of this tree is built. A builder named engine is attached as the lane attaches one (lane_builder of
# tools/m2/lane.sh: a place and a room of its own, a member at the table's place). A table of 40 rows in the lane's
# form (eight landed, one claimed by engine, one open question, thirty open, some with dependencies, some opened before
# the row they depend on) is read by `lane.sh rows` and imported at the table's place by lane_import; the first import is cut
# at row 17 (its create made inside, its answer lost), then the whole import runs again, and once more. Green when: the
# cut import says red and the next says green, the last finds nothing to do; 40 tasks stand at the table's place, one a row; the
# landed rows read Done; the claimed row is held by engine and a second seat's take is refused 'taken by'; the ready
# rows, read by the builder page by page (3 a page, after the page's next), are the table's next rows (open, every
# dependency landed) in its order, and a row turns ready only once its prerequisite has a result; and tools/m2/table.sh
# stays green. One line: "table_import: green (...)" or "table_import: red: <...>". Exit 0, 1, 2 (usage).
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
T=$(mktemp -d /tmp/m2-table-import.XXXXXX)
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

# the table: 40 rows in the lane's sqlite form, and NEXT, its next rows in its order (open, every dependency landed)
make_table() {
  python3 -I - "$T/table.sqlite" "$T/next" <<'PY'
import sqlite3, sys
c = sqlite3.connect(sys.argv[1])
c.execute("create table rows (id text primary key, kind text, position real, steps text, piece text, done_cmd text, done_expect text, "
          "take_first text, depends_on text, state text, claimed_by text, landed_commit text, question text, about text, "
          "default_meanwhile text, answer text)")
deps = {5: [2], 9: [1], 12: [30], 13: [3], 14: [9], 16: [17], 17: [4], 18: [35, 6], 20: [19], 22: [21, 5], 25: [40], 27: [26],
        31: [10], 36: [37], 38: [2]}
rows = []
for n in range(1, 41):
    rid = "r%02d" % n
    kind, state, claimed, question = "build", "open", "", ""
    if n <= 8: state = "landed"
    elif n == 9: state, claimed = "claimed", "engine"
    elif n == 10: kind, question = "question", "does r31 wait on the owner's word?"
    rows.append(rid)
    c.execute("insert into rows values (?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)",
              (rid, kind, n, "7", "the piece of " + rid, "true", "", "", ",".join("r%02d" % d for d in deps.get(n, [])), state, claimed,
               "%040x" % n if state == "landed" else "", question, "r31" if question else "", "carry on" if question else "", ""))
c.commit()
state = dict(c.execute("select id, state from rows"))
nxt = [r for (r, k, s, d) in c.execute("select id, kind, state, depends_on from rows order by position")
       if k == "build" and s == "open" and all(state[x] in ("landed", "closed") for x in d.split(",") if x)]
open(sys.argv[2], "w").write(" ".join(nxt) + "\n")
PY
}

# lines_of <file>: the lines (row ids) of the tasks a list answer gives, in its order
lines_of() { python3 -I -c 'import json, sys; d = json.load(open(sys.argv[1])); d = d.get("output", d); print(" ".join(t["line"] for (_, t) in d["tasks"]))' "$1"; }
next_of() { python3 -I -c 'import json, sys; d = json.load(open(sys.argv[1])); d = d.get("output", d); print(d.get("next") or "")' "$1"; }
# every_task: all tasks at the place, page after page (ALL: their lines)
every_task() {
  local after=null n=0 nx; ALL=""
  while :; do
    ask "tasks.list at the place on A" "$T/all.$n" oa call tasks.list --place "$TABLE" "{\"asked\":null,\"origin\":null,\"role\":null,\"live_only\":false,\"count\":0,\"after\":$after,\"ready_only\":false}" || return 1
    ALL="$ALL $(lines_of "$T/all.$n")"; nx=$(next_of "$T/all.$n"); [ -n "$nx" ] || break
    after="\"$nx\""; n=$((n + 1)); [ "$n" -lt 50 ] || { WHY="tasks.list did not end in 50 pages"; return 1; }
  done
}
# ready_pages: the ready rows as the builder reads them, 3 a page, each page after the last one's next (READY)
ready_pages() {
  local after=null n=0 nx; READY=""; PAGES=0
  while :; do
    M1_CALL_SECS=30 ask "tasks.list ready_only (page $n) with the builder's key on A" "$T/ready.$n" lead_a call tasks.list --place "$TABLE" \
      "{\"asked\":null,\"origin\":null,\"role\":null,\"live_only\":true,\"count\":3,\"after\":$after,\"ready_only\":true}" || return 1
    READY="$READY $(lines_of "$T/ready.$n")"; PAGES=$((PAGES + 1)); nx=$(next_of "$T/ready.$n"); [ -n "$nx" ] || break
    after="\"$nx\""; n=$((n + 1)); [ "$n" -lt 30 ] || { WHY="the ready read did not end in 30 pages"; return 1; }
  done
  READY=$(echo $READY)
}
task_of() { sed -n "s/^row $1 \([^ ]*\) .*/\1/p" "$FA/imported" | tail -1; }

table_import() {
  build && need_a && need_pack tasks && need_b || return 1
  PA=$M1_PROGRAM; DOOR_A=$T/a.keys/door; PB=$TB/o; DOOR_B=$TB/b.keys/door; FA=$T; SEAT_A=$T/a.seat; SEAT_B=$TB/b.seat
  [ -n "$M1_HOST_B" ] || { WHY="B is a second host on this machine, not a second machine (M1_HOST_B is not set)"; return 1; }
  lane_builder engine || return 1
  make_table && bash "$HERE/lane.sh" rows "$T/table.sqlite" > "$T/rows.json" 2> "$T/rows.err" \
    || { WHY="lane.sh rows did not read the table: $(first "$T/rows.err")"; return 1; }
  [ "$(python3 -I -c 'import json, sys; print(len(json.load(open(sys.argv[1]))))' "$T/rows.json")" = 40 ] || { WHY="lane.sh rows gave not the 40 rows: $(first "$T/rows.json")"; return 1; }
  # the first import, cut at row 17: its create is made inside and its answer lost
  eval "oa_real() $(declare -f oa | tail -n +2)"
  oa() { oa_real "$@"; local rc=$?; [ "$2" = tasks.create ] && [[ "$5" == *'"line": "r17"'* ]] && return 1; return $rc; }
  if lane_import engine "$T/rows.json"; then WHY="the import cut at row 17 said green: $WHY"; return 1; fi
  eval "oa() $(declare -f oa_real | tail -n +2)"
  grep -q '^row r16 ' "$FA/imported" && ! grep -q '^row r17 ' "$FA/imported" || { WHY="the cut import did not stop at row 17: $(grep -c '^row ' "$FA/imported") rows recorded"; return 1; }
  WHY=""; lane_import engine "$T/rows.json" || { WHY="the import run again after the cut said red: $WHY"; return 1; }
  local second=$WHY
  [[ "$second" == *" 1 found standing by their row id"* ]] || { WHY="the import run again did not find row 17's task by its row id: $second"; return 1; }
  WHY=""; lane_import engine "$T/rows.json" || { WHY="the third import said red: $WHY"; return 1; }
  [[ "$WHY" == *": 0 row(s) opened now, 0 found standing by their row id, 40 opened before, 0 done or taken now, 0 ordered or wired now, 0 reported blocked again now;"* ]] \
    || { WHY="the third import of the same table did something: $WHY"; return 1; }
  # 40 tasks inside, one a row
  every_task || return 1
  local lines; lines=$(tr ' ' '\n' <<< "$ALL" | grep '^r[0-9][0-9]$' | sort)
  [ "$(wc -l <<< "$lines")" = 40 ] && [ "$(sort -u <<< "$lines" | wc -l)" = 40 ] \
    || { WHY="the place holds $(wc -l <<< "$lines") tasks of the table's rows ($(sort -u <<< "$lines" | wc -l) distinct), not 40, one a row"; return 1; }
  # the landed rows are Done; the claimed row is held by engine, and refused to a second seat
  local r out
  for r in r01 r02 r03 r04 r05 r06 r07 r08; do
    ask "tasks.get of $r on A" "$T/get.$r" oa call tasks.get --place "$TABLE" "{\"task\":\"$(task_of $r)\"}" || return 1
    [ "$(jget "$T/get.$r" state)" = Done ] || { WHY="the landed row $r reads $(jget "$T/get.$r" state), not Done"; return 1; }
  done
  ask "tasks.get of the claimed r09 on A" "$T/get.r09" oa call tasks.get --place "$TABLE" "{\"task\":\"$(task_of r09)\"}" || return 1
  [ "$(jget "$T/get.r09" state)" = Taken ] && [ "$(jget "$T/get.r09" holder)" = "$LEAD" ] \
    || { WHY="the claimed row r09 is not held by its claimer engine (${LEAD:0:12}): $(first "$T/get.r09")"; return 1; }
  if ob --as "$TB/ann" call tasks.take --place "$TABLE" "{\"task\":\"$(task_of r09)\"}" > "$T/take2" 2>&1; then WHY="a second seat took the claimed row r09: $(first "$T/take2")"; return 1; fi
  grep -q "taken by $LEAD" "$T/take2" || { WHY="the second seat's take of r09 on B was not refused 'taken by' its claimer: $(first "$T/take2")"; return 1; }
  # the ready rows page by page are the table's next rows in its order
  ready_pages || return 1
  local want; want=$(cat "$T/next")
  [ "$READY" = "$want" ] || { WHY="the ready rows read page by page are '$READY', and the table's next rows '$want'"; return 1; }
  # a prerequisite done: the row that waited on it turns ready at its place in the order, and not before
  [[ " $READY " != *" r12 "* ]] || { WHY="r12 is ready before its prerequisite r30"; return 1; }
  ask "tasks.take of r30 on A" "$T/t30" oa call tasks.take --place "$TABLE" "{\"task\":\"$(task_of r30)\"}" \
    && ask "tasks.finish of r30 on A" "$T/f30" oa call tasks.finish --place "$TABLE" "{\"task\":\"$(task_of r30)\",\"attempt\":null,\"result\":\"landed\",\"behind\":null,\"judged\":null}" || return 1
  local before=$READY pages=$PAGES; ready_pages || return 1
  want=$(python3 -I -c 'import sys; w = sys.argv[1].split(); w.remove("r30"); w.append("r12"); print(" ".join(sorted(w)))' "$before")
  [ "$READY" = "$want" ] || { WHY="with r30 done, the ready rows are '$READY', not '$want'"; return 1; }
  # table.sh stays green
  M1_PROGRAM=$M1_PROGRAM bash "$HERE/table.sh" > "$T/table.out" 2>&1
  grep -q '^table green' "$T/table.out" || { WHY="tools/m2/table.sh: $(tail -1 "$T/table.out" | cut -c1-300)"; return 1; }
  SAID="40 rows imported into the vault ${A_VAULT:0:12} at the table's place, the first import cut at row 17 (red), the next found row 17's task by its row id and ended green, the third made nothing; 40 tasks stand, one a row; r01-r08 Done, r09 held by engine and a take on B refused '$(grep -o 'taken by [0-9a-f]\{12\}' "$T/take2" | head -1)...'; the ready rows in $pages pages of 3 are the table's next rows in order ($(wc -w <<< "$before")), r12 ready only after r30's result; table.sh green; B $M1_HOST_B"
}

if table_import; then echo "table_import: green ($SAID)"; exit 0; fi
echo "table_import: red: ${WHY:-no answer}"; exit 1
