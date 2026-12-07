#!/usr/bin/env bash
# import_carried.sh: THE IMPORT CARRIES A ROW'S TRIES WITHOUT COUNTING THE VAULT'S OWN TWICE (row import-carries-vault-tries).
# In its OWN scratch vault on this machine (tools/m1/lib.sh, the fixture of tools/m2/team_switch_handed_in.sh: no trial
# vault, no lane's vault, no board), a seat attached as the claimer. The table's three rows are imported open; inside the
# vault the seat then claims them:
#   once-inside    taken once                                         the table then: claimed, 1 attempt
#   twice-inside   taken, given back, taken again                     the table then: claimed, 2 attempts
#   tried-before   1 attempt on the table before the import, taken    the table then: claimed, 2 attempts
#                  once inside
# The table's rows are imported again as claimed with those attempts, and the export is read: each row exports the
# table's attempts (1, 2 and 2), the carried tries being the table's attempts less the tries the vault holds, never below
# 0. A second import of the same table changes nothing: it opens, moves and revises nothing, the record `imported` stays
# as it was, and the export reads the same.
#   [M1_PROGRAM=<oneiron>] bash tools/m2/import_carried.sh
# With no M1_PROGRAM, the program of this tree is built as tools/m2/turn_sessions.sh builds it. Lines "passed: ..." and
# one last line "import carried: green (...)" or "import carried: red (...)". Exit 0 green, 1 red, 2 usage or setup.
set -uo pipefail
[ $# -eq 0 ] || { sed -n '2,${/^#/!q;p}' "$0"; exit 2; }
here=$(cd "$(dirname "$0")" && pwd)
. "$here/lane.sh"; eval "$(sed '/^turn_sessions() {/,$d' "$here/turn_sessions.sh")"
red() { echo "import carried: red ($1)"; exit "${2:-1}"; }
build && need_a && need_pack talk && need_pack tasks && need_pack program && make_person > /dev/null || red "the scratch vault did not come up: $WHY" 2
FA=$T; PA=$M1_PROGRAM; SEAT_A=$T/a.seat; TABLE=$(oa id); ln -s "$T/lead" "$T/lead-seat"
printf 'person=%s\nplace=%s\nroom=%s\n' "$LEAD" "$PLACE" "$ROOM" > "$FA/lead-seat.made"
C=$T/check; mkdir -p "$C"   # the check's own files (the import writes its own under T)
# rows <file> <state> <attempts of once-inside> <of twice-inside> <of tried-before>: the table's three rows as lane.sh rows
# gives them
rows() {
  python3 -I - "$@" <<'PY'
import json, sys
f, state, att = sys.argv[1], sys.argv[2], [int(a) for a in sys.argv[3:6]]
json.dump([{"id": rid, "kind": "build", "state": state, "order": n + 1, "piece": "A row of the carried tries' check.", "steps": "7",
            "done": "true", "expect": "", "depends_on": "", "attempts": att[n], "branch": "",
            "claimed_by": "seat" if state == "claimed" else "", "landed_commit": "", "question": "", "about": "", "default": "",
            "answer": "", "waits_outside": []}
           for n, rid in enumerate(("once-inside", "twice-inside", "tried-before"))], open(f, "w"), indent=1)
PY
}
# task_of <row>: the row's task, as the import's record names it
task_of() { sed -n "s/^row $1 \([^ ]*\) .*/\1/p" "$FA/imported" | tail -1; }
seat_move() {  # <verb> <row> [<text>]: the seat's own call at the seats' side, answered done
  local args="{\"task\":\"$(task_of "$2")\"}"
  [ $# -lt 3 ] || args="{\"task\":\"$(task_of "$2")\",\"text\":\"$3\"}"
  as_lead call "tasks.$1" --place "$TABLE" "$args" > "$C/move" 2> "$C/move.err" && [ "$(jget "$C/move" answer)" = done ] \
    || red "the seat's tasks.$1 of $2 was not done: $(first "$C/move.err" "$C/move")"
}
# exported <dir>: "<row> <state> <claimed_by> <attempts>" a line, from the export's table.json
exported() { python3 -I -c 'import json, sys; [print(r["id"], r["state"], r["claimed_by"] or "-", r["attempts"]) for r in json.load(open(sys.argv[1] + "/table.json"))]' "$1"; }

rows "$C/open.json" open 0 0 1
lane_import seat "$C/open.json" || red "the import of the open rows: $WHY"
passed "the table's three rows imported open: $WHY"
seat_move take once-inside
seat_move take twice-inside; seat_move give_back twice-inside "the first claim inside ends"; seat_move take twice-inside
seat_move take tried-before
for r in once-inside twice-inside tried-before; do
  as_lead call tasks.tries --place "$TABLE" "{\"task\":\"$(task_of "$r")\"}" > "$C/tries.$r" || red "tasks.tries of $r: $(first "$C/tries.$r")"
done
held=$(for r in once-inside twice-inside tried-before; do printf '%s %s; ' "$r" "$(unwrap < "$C/tries.$r" | python3 -I -c 'import json, sys; print(len(json.load(sys.stdin)["tries"]))')"; done)
[ "$held" = "once-inside 1; twice-inside 2; tried-before 1; " ] || red "the tries the vault holds are not the fixture's: $held"
passed "the seat claimed inside the vault; the vault holds the tries ${held%; }"

rows "$C/claimed.json" claimed 1 2 2
lane_import seat "$C/claimed.json" || red "the import of the claimed rows: $WHY"
passed "the table's rows imported as claimed by the seat (attempts 1, 2, 2): $WHY"
lane_export "$C/first" > /dev/null || red "the export after the import: $WHY"
got=$(exported "$C/first" | tr '\n' ';')
passed "the export reads: $got"
want="once-inside claimed seat 1;twice-inside claimed seat 2;tried-before claimed seat 2;"
[ "$got" = "$want" ] || red "the export after the import is not the table's attempts: it reads $got, the table says $want"

cp "$FA/imported" "$C/imported.before"
lane_import seat "$C/claimed.json" || red "the second import of the same table: $WHY"
again=$WHY
case "$again" in *" 0 row(s) opened now, 0 found standing by their row id, 3 opened before, 0 done or taken now, 0 ordered or wired now, 0 reported blocked again now;"*) ;;
  *) red "the second import of the same table changed something: $again" ;; esac
cmp -s "$C/imported.before" "$FA/imported" || red "the second import of the same table changed the record imported: $(diff "$C/imported.before" "$FA/imported" | head -c 300 | tr '\n' ' ')"
lane_export "$C/second" > /dev/null || red "the export after the second import: $WHY"
python3 -I -c 'import json, sys; sys.exit(0 if json.load(open(sys.argv[1])) == json.load(open(sys.argv[2])) else 1)' "$C/first/table.json" "$C/second/table.json" \
  || red "the export after the second import differs from the first: $(diff <(exported "$C/first") <(exported "$C/second") | head -c 300 | tr '\n' ' ')"
passed "a second import of the same table changes nothing: $again"
echo "import carried: green (the carried tries are the table's attempts minus the vault's own in all four cases: claimed once inside exports 1, claimed twice inside exports 2, 2 on the table and one claim inside exports 2, a second import changes nothing)"
