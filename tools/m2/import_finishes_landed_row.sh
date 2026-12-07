#!/usr/bin/env bash
# import_finishes_landed_row.sh: A ROW THE RECORD HAS LANDED READS DONE IN THE VAULT AFTER THE NEXT IMPORT (row
# landed-row-done-in-vault). In its OWN scratch vault on this machine (tools/m1/lib.sh, the fixture of
# tools/m2/import_carried.sh: no trial vault, no lane's vault, no board), a seat attached as the claimer. Three rows:
#   landed-taken    claimed on the table at the first import: the import takes it for its claimer's seat (as the
#                   three rows that stood Taken in the lane's vault were taken); then the table lands it
#   claimed-taken   open at the first import, taken by the seat inside the vault (a stage-1 claim); the table then
#                   says claimed
#   landed-done     open at the first import, taken by the seat inside and finished by it (the drain's done verb);
#                   the table then lands it
# The table is imported again with those states: landed-taken is finished by its holder, the seat (the done verb of
# the lane's seats), its result "landed at <commit> from <branch>" and its one try, the claimer's, kept as Done;
# claimed-taken stays Taken by the seat with its try open; landed-done stays Done with its result and try as they were.
# A second import of the same table changes nothing: it opens, moves and revises nothing, the record `imported` stays
# as it was, and each task reads the same.
#   [M1_PROGRAM=<oneiron>] bash tools/m2/import_finishes_landed_row.sh
# With no M1_PROGRAM, the program of this tree is built as tools/m2/turn_sessions.sh builds it. Lines "passed: ..." and
# one last line "import finishes landed row: green: ..." or "import finishes landed row: red (...)". Exit 0 green, 1
# red, 2 usage or setup.
set -uo pipefail
[ $# -eq 0 ] || { sed -n '2,${/^#/!q;p}' "$0"; exit 2; }
here=$(cd "$(dirname "$0")" && pwd)
. "$here/lane.sh"; eval "$(sed '/^turn_sessions() {/,$d' "$here/turn_sessions.sh")"
red() { echo "import finishes landed row: red ($1)"; exit "${2:-1}"; }
build && need_a && need_pack talk && need_pack tasks && need_pack program && make_person > /dev/null || red "the scratch vault did not come up: $WHY" 2
FA=$T; PA=$M1_PROGRAM; SEAT_A=$T/a.seat; TABLE=$(oa id); ln -s "$T/lead" "$T/lead-seat"
printf 'person=%s\nplace=%s\nroom=%s\n' "$LEAD" "$PLACE" "$ROOM" > "$FA/lead-seat.made"
C=$T/check; mkdir -p "$C"   # the check's own files (the import writes its own under T)
COMMIT=8eaca869bb; BRANCH=row/landed-taken
# rows <file> <state of landed-taken> <of claimed-taken> <of landed-done>: the table's three rows as lane.sh rows gives them
rows() {
  python3 -I - "$@" "$COMMIT" <<'PY'
import json, sys
f, states, commit = sys.argv[1], sys.argv[2:5], sys.argv[5]
def row(n, rid, state):
    return {"id": rid, "kind": "build", "state": state, "order": n + 1, "piece": "A row of the landed row's check.", "steps": "7",
            "done": "true", "expect": "", "depends_on": "", "attempts": 0 if state == "open" else 1,
            "branch": "row/" + rid if state != "open" else "", "claimed_by": "seat" if state != "open" else "",
            "landed_commit": commit if state == "landed" else "", "question": "", "about": "", "default": "", "answer": "",
            "waits_outside": []}
json.dump([row(n, rid, s) for n, (rid, s) in enumerate(zip(("landed-taken", "claimed-taken", "landed-done"), states))], open(f, "w"), indent=1)
PY
}
# task_of <row>: the row's task, as the import's record names it
task_of() { sed -n "s/^row $1 \([^ ]*\) .*/\1/p" "$FA/imported" | tail -1; }
seat_move() {  # <verb> <row> [<json fields>]: the seat's own call at the seats' side, answered done
  local args="{\"task\":\"$(task_of "$2")\"${3:+,$3}}"
  as_lead call "tasks.$1" --place "$TABLE" "$args" > "$C/move" 2> "$C/move.err" && [ "$(jget "$C/move" answer)" = done ] \
    || red "the seat's tasks.$1 of $2 was not done: $(first "$C/move.err" "$C/move")"
}
# seen <out>: "<row> <state> holder=<seat|owner|-> result=<text>|by=<seat|owner|-> tries=<by>:<number>:<end>,..." a line,
# each task as the Owner reads it (tasks.get and tasks.tries at the table's place)
seen() {
  local r
  for r in landed-taken claimed-taken landed-done; do
    oa call tasks.get --place "$TABLE" "{\"task\":\"$(task_of "$r")\"}" > "$C/get.$r" 2> "$C/get.$r.err" || red "tasks.get of $r: $(first "$C/get.$r.err" "$C/get.$r")"
    oa call tasks.tries --place "$TABLE" "{\"task\":\"$(task_of "$r")\"}" > "$C/tries.$r" 2> "$C/tries.$r.err" || red "tasks.tries of $r: $(first "$C/tries.$r.err" "$C/tries.$r")"
    python3 -I - "$r" "$LEAD" <(unwrap < "$C/get.$r") <(unwrap < "$C/tries.$r") <<'PY' || red "the reads of $r are not a task and its tries: $(first "$C/get.$r" "$C/tries.$r")"
import json, sys
rid, seat, get, tries = sys.argv[1], sys.argv[2], json.load(open(sys.argv[3])), json.load(open(sys.argv[4]))
who = lambda p: "-" if not p else "seat" if p == seat else "owner" if p == get.get("owner") else p[:12]
res = get.get("result") or {}
ended = lambda t: (t.get("ended") or {}).get("how") or "open"
print(rid, get["state"], "holder=" + who(get.get("holder")), "result=%s|by=%s" % (res.get("text") or "-", who(res.get("by"))),
      "tries=" + ",".join("%s:%s:%s%s" % (who(t["by"]), t["number"], ended(t), ":result" if res and res.get("attempt") == t["attempt"] else "") for t in tries["tries"] or []))
PY
  done > "$1"
}

rows "$C/first.json" claimed open open
lane_import seat "$C/first.json" || red "the first import: $WHY"
passed "the first import: landed-taken taken by its claimer's seat, the other two open: $WHY"
seat_move take claimed-taken
seat_move take landed-done
seat_move finish landed-done "\"attempt\":null,\"result\":\"landed at $COMMIT from row/landed-done\",\"behind\":null,\"judged\":null"
seen "$C/before"
want="landed-taken Taken holder=seat result=-|by=- tries=seat:1:open
claimed-taken Taken holder=seat result=-|by=- tries=seat:1:open
landed-done Done holder=- result=landed at $COMMIT from row/landed-done|by=seat tries=seat:1:Done:result"
[ "$(cat "$C/before")" = "$want" ] || red "the vault before the landing's import is not the fixture's: $(tr '\n' ';' < "$C/before")"
passed "before the import: $(tr '\n' ';' < "$C/before")"

rows "$C/landed.json" landed claimed landed
lane_import seat "$C/landed.json" || red "the import of the table that landed landed-taken: $WHY"
passed "the import of the table with landed-taken landed: $WHY"
seen "$C/after"
want="landed-taken Done holder=- result=landed at $COMMIT from row/landed-taken|by=seat tries=seat:1:Done:result
claimed-taken Taken holder=seat result=-|by=- tries=seat:1:open
landed-done Done holder=- result=landed at $COMMIT from row/landed-done|by=seat tries=seat:1:Done:result"
[ "$(cat "$C/after")" = "$want" ] || red "after the import the vault reads $(tr '\n' ';' < "$C/after") where it should read $(tr '\n' ';' <<< "$want")"
passed "after the import: $(tr '\n' ';' < "$C/after")"

cp "$FA/imported" "$C/imported.before"
lane_import seat "$C/landed.json" || red "the second import of the same table: $WHY"
again=$WHY
case "$again" in *" 0 row(s) opened now, 0 found standing by their row id, 3 opened before, 0 done or taken now, 0 ordered or wired now, 0 reported blocked again now;"*) ;;
  *) red "the second import of the same table changed something: $again" ;; esac
cmp -s "$C/imported.before" "$FA/imported" || red "the second import of the same table changed the record imported: $(diff "$C/imported.before" "$FA/imported" | head -c 300 | tr '\n' ' ')"
seen "$C/again"
cmp -s "$C/after" "$C/again" || red "after the second import the vault reads $(tr '\n' ';' < "$C/again"), not as after the first"
passed "a second import of the same table changes nothing: $again"
echo "import finishes landed row: green: the three cases: landed and Taken in the vault is finished by its holder seat (result 'landed at $COMMIT from row/landed-taken', the claimer's try kept as Done); claimed and Taken stays Taken by the seat; landed and already Done stays as it was; a second import changes nothing"
