#!/usr/bin/env bash
# table_export.sh: THE LANE'S TABLE EXPORTED OUTSIDE THE VAULT AFTER EVERY LANDING (row lane-table-export; the page's ruling
# on M2-03: no program can take the only copy of the table). Its OWN vault on A and on B (tools/m1/lib.sh, the seats' side
# of each door: tools/m2/seat.sh); with no M1_PROGRAM the program of this tree is built. A builder named engine is attached
# as the lane attaches one (lane_builder of tools/m2/lane.sh). A table of three rows in the lane's form (r01 open; r02 open,
# waiting on r01; q01 an open question about r02) is imported at the table's place (lane_import). The destination of the
# export, the setting M2_TABLE_EXPORT, is an ssh target on B (<B>:<a folder of the check's own there>). Two landings at the
# door (`lane.sh land`, lane_land): the builder takes r01, runs its head through the Engine (program.run, read passed),
# hands in its branch of the check's own small git repository and lands it (program.land: merged, scanned, pushed to the check's own bare remote); then r02 the same. Green when: each
# landing says the table exported whole; after each, the newest export (table.json at the destination) equals the door's
# read of the table row for row, read here on its own (tasks.list at the table's place, program.landing of each landed row:
# its state, piece, done and expect, depends, claim, branch and commit); after the second, the first export still stands
# unchanged under its time beside it; and `lane.sh import` of the newest export into a fresh vault (this check run again
# with M2_TABLE_EXPORT_FRESH: its own vault, the import, the export of its door's read) gives the same table.
# One line: "table_export: green (...)" or "table_export: red: <...>". Exit 0, 1, 2 (usage).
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
FRESH=${M2_TABLE_EXPORT_FRESH:-}   # set: this run is the fresh vault of the round trip (the export to import; its read goes to FRESH_OUT)
FRESH_OUT=${M2_TABLE_EXPORT_FRESH_OUT:-}
T=$(mktemp -d /tmp/m2-table-export.XXXXXX)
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

# the vault of the check: A and B, the packs tasks and program, the builder engine attached with the table's place
vault() {
  build && need_a && need_pack tasks && need_pack program && need_b || return 1
  PA=$M1_PROGRAM; DOOR_A=$T/a.keys/door; PB=$TB/o; DOOR_B=$TB/b.keys/door; FA=$T; SEAT_A=$T/a.seat; SEAT_B=$TB/b.seat
  [ -n "$M1_HOST_B" ] || { WHY="B is a second host on this machine, not a second machine (M1_HOST_B is not set)"; return 1; }
  lane_builder engine && attached engine || return 1
}

# the table: three rows in the lane's sqlite form
make_table() {
  python3 -I - "$T/table.sqlite" <<'PY'
import sqlite3, sys
c = sqlite3.connect(sys.argv[1])
c.execute("create table rows (id text primary key, kind text, position real, steps text, piece text, done_cmd text, done_expect text, "
          "take_first text, depends_on text, state text, claimed_by text, attempts integer, branch text, landed_commit text, question text, "
          "about text, default_meanwhile text, answer text)")
c.execute("insert into rows values ('r01','build',1,'5','the piece of r01: the first change','sh r01.sh','r01: green','','','open','',0,'','','','','','')")
c.execute("insert into rows values ('r02','build',2,'5,7','the piece of r02: the change after it','sh r02.sh','r02: green','','r01','open','',0,'','','','','','')")
c.execute("insert into rows values ('q01','question',3,'','','','','','','open','',0,'','','does r02 wait on the owner''s word?','r02','r02 goes on','')")
c.commit()
PY
}

# make_repo: the check's own small git repository on A (main), its bare remote beside it, a branch a row, and the check's
# own file of private patterns (a made-up name)
REPO=$T/git/repo; REMOTE=$T/git/remote.git; PRIVATE=$T/git/private-patterns
make_repo() {
  (
    set -e
    mkdir -p "$T/git"; git init -q --bare "$REMOTE"; git init -q -b main "$REPO"; cd "$REPO"
    git config user.name builder; git config user.email builder@example.invalid; git config commit.gpgsign false
    printf '%s\n' "the first line" > README; git add README; git commit -q -m "the base"; git push -q "$REMOTE" main
    for r in r01 r02; do git checkout -q -b "row/$r" main; printf 'the change of %s\n' "$r" > "$r.txt"; printf 'echo "%s: green"\n' "$r" > "$r.sh"; git add "$r.txt" "$r.sh"; git commit -q -m "$r"; done
    git checkout -q main
    printf '%s\n' '# this machine'"'"'s own names, never in a repository' '\bquillmoor\b' > "$PRIVATE"
  ) > "$T/repo.log" 2>&1 || { WHY="the check's small git repository on A was not made: $(first "$T/repo.log")"; return 1; }
}

task_of() { sed -n "s/^row $1 \([^ ]*\) .*/\1/p" "$FA/imported" | tail -1; }

# door_holds <export file> <landed rows...>: the export equals the door's read of the table row for row, read here on
# its own: tasks.list at the table's place (all pages) and program.landing of each landed row's task
door_holds() {
  local file=$1; shift
  local after=null n=0 nx r
  rm -f "$T/own.list."*
  while :; do
    ask "tasks.list at the table's place on A (the check's own read)" "$T/own.list.$n" oa call tasks.list --place "$TABLE" "{\"asked\":null,\"origin\":null,\"role\":null,\"live_only\":false,\"count\":0,\"after\":$after,\"ready_only\":false}" || return 1
    nx=$(python3 -I -c 'import json, sys; d = json.load(open(sys.argv[1])); d = d.get("output", d); print(d.get("next") or "")' "$T/own.list.$n")
    [ -n "$nx" ] || break; after="\"$nx\""; n=$((n + 1)); [ "$n" -lt 20 ] || { WHY="tasks.list did not end in 20 pages"; return 1; }
  done
  for r in r01 r02 q01; do
    ask "tasks.get of $r on A (the check's own read)" "$T/own.get.$r" oa call tasks.get --place "$TABLE" "{\"task\":\"$(task_of "$r")\"}" || return 1
  done
  for r in "$@"; do
    ask "program.landing of $r on A (the check's own read)" "$T/own.landing.$r" oa call program.landing --place "$TABLE" "\"$(task_of "$r")\"" || return 1
  done
  WHY=$(python3 -I - "$file" "$T" "$LEAD" "$@" <<'PY'
import glob, json, sys
file, t, lead, landed = sys.argv[1], sys.argv[2], sys.argv[3], sys.argv[4:]
def out(f):
    d = json.load(open(f)); return d.get("output", d)
try: rows = json.load(open(file))
except Exception as e: print("the export is not a JSON list: %s" % e); sys.exit(1)
tasks = {x["line"]: x for f in (f for f in glob.glob(t + "/own.list.*") if f.rsplit(".", 1)[1].isdigit()) for (_, x) in out(f)["tasks"]}
for r in tasks: tasks[r]["brief"] = out(t + "/own.get." + r).get("brief") or {}
line = {x["task"]: x["line"] for x in tasks.values()}
ids = [r.get("id") for r in rows]
if sorted(ids) != sorted(tasks) or len(set(ids)) != len(ids):
    print("the export holds the rows %s, and the door %s" % (sorted(ids), sorted(tasks))); sys.exit(1)
want_piece = {"r01": "the piece of r01: the first change", "r02": "the piece of r02: the change after it"}
for r in rows:
    x = tasks[r["id"]]; b = x.get("brief") or {}; means = b.get("done_means") or []
    def bad(what, got, want):
        print("the export's row %s has %s %r, and the door %r" % (r["id"], what, got, want)); sys.exit(1)
    if r["id"] == "q01":
        if r["kind"] != "question": bad("the kind", r["kind"], "question")
        if r["question"] != b.get("objective") or r["question"] != "does r02 wait on the owner's word?": bad("the question", r["question"], b.get("objective"))
        if [r["default"], r["answer"]] != means: bad("the default and the answer", [r["default"], r["answer"]], means)
        if r["about"] != "r02": bad("about", r["about"], "r02")
        if r["state"] != ("answered" if x["state"] == "Done" else "open"): bad("the state", r["state"], x["state"])
        continue
    if r["kind"] != "build": bad("the kind", r["kind"], "build")
    if r["piece"] != b.get("objective") or r["piece"] != want_piece[r["id"]]: bad("the piece", r["piece"], b.get("objective"))
    if [r["done"], r["expect"]] != means: bad("done and expect", [r["done"], r["expect"]], means)
    deps = ",".join(line.get(w, w) for w in x.get("waits_on") or [])
    if r["depends_on"] != deps: bad("depends", r["depends_on"], deps)
    if r["id"] == "r02" and r["depends_on"] != "r01": bad("depends", r["depends_on"], "r01")
    if r["id"] in landed:
        land = out(t + "/own.landing." + r["id"])
        if x["state"] != "Done": bad("the door's state", x["state"], "Done after its landing")
        if r["state"] != "landed": bad("the state", r["state"], "landed")
        if r["landed_commit"] != land.get("commit") or len(r["landed_commit"]) != 40: bad("the commit", r["landed_commit"], land.get("commit"))
        if r["branch"] != land.get("branch") or r["branch"] != "row/" + r["id"]: bad("the branch", r["branch"], land.get("branch"))
        if r["attempts"] != 1: bad("attempts", r["attempts"], 1)
        if r["claimed_by"]: bad("a claim", r["claimed_by"], "")
    else:
        want = {"Taken": "claimed", "Done": "landed"}.get(x["state"], "open")
        if r["state"] != want: bad("the state", r["state"], x["state"])
        if r["landed_commit"] or r["branch"]: bad("a commit or branch", r["landed_commit"] + r["branch"], "")
        if r["order"] is None: bad("no order", r["order"], "its priority")
print("%d rows, %s landed" % (len(rows), ",".join(landed) or "none"))
PY
) || return 1
}

# land_row <row>: the builder takes the row, hands in its branch, and `lane.sh land` lands it at the door and exports
land_row() {
  local r=$1 task head
  task=$(task_of "$r"); head=$(git -C "$REPO" rev-parse "row/$r")
  ask "tasks.take of $r as engine on A" "$T/take.$r" lead_a call tasks.take --place "$TABLE" "{\"task\":\"$task\"}" || return 1
  # the head run through the Engine first (a landing takes only a passed run of exactly the handed-in head: row-run-receipt),
  # of the row's own done command and expected output (a landing takes only a run of the task's required test: TEAM4-06)
  local wt=$T/git/wt-$r i
  git -C "$REPO" worktree add -q --detach "$wt" "row/$r" > "$T/wt.$r" 2>&1 || { WHY="no worktree of row/$r for its run: $(first "$T/wt.$r")"; return 1; }
  ask "program.run of row/$r's head as engine on A" "$T/run.$r" lead_a call program.run --place "$TABLE" \
    "{\"work\":\"$task\",\"worktree\":\"$wt\",\"command\":\"sh $r.sh\",\"expect\":\"$r: green\",\"env\":[]}" || return 1
  for i in $(seq 1 120); do
    lead_a call program.read --place "$TABLE" "\"$task\"" > "$T/read.$r" 2> "$T/read.$r.err"
    [ "$(jget "$T/read.$r" passed 2> /dev/null)" = true ] && break
    [ "$(jget "$T/read.$r" state 2> /dev/null)" = Ended ] && i=999 && break; sleep 1
  done
  [ "$(jget "$T/read.$r" passed 2> /dev/null)" = true ] || { WHY="the run of row/$r's head does not read passed: $(first "$T/read.$r.err" "$T/read.$r")"; return 1; }
  ask "program.hand_in of row/$r as engine on A" "$T/hand.$r" lead_a call program.hand_in --place "$TABLE" \
    "{\"work\":\"$task\",\"repo\":\"$REPO\",\"branch\":\"row/$r\",\"head\":\"$head\"}" || return 1
  WHY=""; lane_land engine "$task" main "$REMOTE" "$PRIVATE" || { WHY="the landing of $r at the door: $WHY"; return 1; }
  LAND_LINE=$WHY
  [[ "$LAND_LINE" == *"; the table exported whole to $M2_TABLE_EXPORT/table-"*".json (3 rows)" ]] \
    || { WHY="the landing of $r did not say the table exported whole to the destination: $LAND_LINE"; return 1; }
  [[ "$LAND_LINE" != *"EXPORT FAILED"* ]] || { WHY="the landing of $r: $LAND_LINE"; return 1; }
}

# fetch <n>: the newest export at the destination on B (table.json) to $T/export.<n>.json; FILES: the exports there
fetch() {
  on_b "cat $XB/table.json" > "$T/export.$1.json" 2> "$T/fetch.err" || { WHY="table.json at the destination on B does not read: $(first "$T/fetch.err")"; return 1; }
  FILES=$(on_b "cd $XB && ls table-*.json" 2> /dev/null | tr '\n' ' '); NEWEST=$(on_b "readlink $XB/table.json" 2> /dev/null)
}

table_export() {
  vault && make_table && bash "$HERE/lane.sh" rows "$T/table.sqlite" > "$T/rows.json" 2> "$T/rows.err" \
    || { [ -n "$WHY" ] || WHY="lane.sh rows did not read the table: $(first "$T/rows.err")"; return 1; }
  WHY=""; lane_import engine "$T/rows.json" || { WHY="the import of the three rows: $WHY"; return 1; }
  make_repo || return 1
  XB=$TB/table-export; export M2_TABLE_EXPORT=$M1_HOST_B:$XB
  # the first landing, and the export after it
  land_row r01 || return 1
  local line1=$LAND_LINE
  fetch 1 || return 1
  local first=$NEWEST sum1; sum1=$(sha256sum < "$T/export.1.json" | cut -c1-64)
  [ "$(wc -w <<< "$FILES")" = 1 ] && [ "$FILES" = "$first " ] || { WHY="after the first landing the destination holds '$FILES', table.json links '$first'"; return 1; }
  door_holds "$T/export.1.json" r01 || { WHY="after the first landing: $WHY"; return 1; }
  local held1=$WHY
  # the second landing
  land_row r02 || return 1
  fetch 2 || return 1
  [ "$NEWEST" != "$first" ] && [ "$(wc -w <<< "$FILES")" = 2 ] && [[ " $FILES" == *" $first "* ]] && [[ " $FILES" == *" $NEWEST "* ]] \
    || { WHY="after the second landing the destination holds '$FILES', table.json links '$NEWEST' (the first was $first)"; return 1; }
  door_holds "$T/export.2.json" r01 r02 || { WHY="after the second landing: $WHY"; return 1; }
  local held2=$WHY
  # the first export still stands, unchanged under its time
  [ "$(on_b "sha256sum < $XB/$first" 2> /dev/null | cut -c1-64)" = "$sum1" ] || { WHY="the first export $first does not stand unchanged after the second landing"; return 1; }
  cmp -s "$T/export.1.json" "$T/export.2.json" && { WHY="the second export is the same as the first"; return 1; }
  # the round trip: the newest export imported into a fresh vault gives the same table
  M1_PROGRAM=$M1_PROGRAM M2_TABLE_EXPORT_FRESH=$T/export.2.json M2_TABLE_EXPORT_FRESH_OUT=$T/fresh.json M2_TABLE_EXPORT= bash "$0" > "$T/fresh.out" 2>&1
  grep -q '^table_export fresh: green' "$T/fresh.out" || { WHY="the fresh vault: $(tail -1 "$T/fresh.out" | cut -c1-300)"; return 1; }
  python3 -I -c 'import json, sys; sys.exit(0 if json.load(open(sys.argv[1])) == json.load(open(sys.argv[2])) else 1)' "$T/export.2.json" "$T/fresh.json" \
    || { WHY="the table imported from the newest export into a fresh vault differs: $(diff <(python3 -m json.tool "$T/export.2.json") <(python3 -m json.tool "$T/fresh.json") | head -6 | tr '\n' ' ' | cut -c1-300)"; return 1; }
  SAID="3 rows imported into the vault ${A_VAULT:0:12}; two landings at the door (${line1%%;*}; then r02), each exported whole to an ssh target on B as table-<time>.json; after each the export equals the door's read row for row ($held1; then $held2); the first export $first still stands unchanged beside $NEWEST; the newest imported into a fresh vault gives the same table; B $M1_HOST_B"
}

# the fresh vault of the round trip: its own vault, the import of the export, its door's read written to FRESH_OUT
fresh() {
  vault || return 1
  WHY=""; lane_import engine "$FRESH" || { WHY="the import of the export: $WHY"; return 1; }
  lane_read_table "$FRESH_OUT" || return 1
  SAID="the export imported into the fresh vault ${A_VAULT:0:12} and read back at its door"
}

if [ -n "$FRESH" ]; then
  if fresh; then echo "table_export fresh: green ($SAID)"; exit 0; fi
  echo "table_export fresh: red: ${WHY:-no answer}"; exit 1
fi
if table_export; then echo "table_export: green ($SAID)"; exit 0; fi
echo "table_export: red: ${WHY:-no answer}"; exit 1
