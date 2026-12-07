#!/usr/bin/env bash
# first_row.sh: THE MOVE'S FIRST ROW (row m2-first-row): a real row of the Engine lane was taken, built, tested, handed in
# and landed by a builder working from inside the lane's own vault (tools/m2/lane.sh). It redoes no work and changes
# nothing: it READS the lane's vault on A (the machine it runs on) and on B (the second machine in the vault's record),
# through the builder's own keyed door alone (the seats' side), and runs the row's done command in this tree.
#   [M1_HOST_B=<ssh name>] [M2_BUILDER=engine] bash tools/m2/first_row.sh
# Green when: the units oneiron-lane run on A and on B; the seats' side of each door answers for the lane's vault,
# carries no call without a key, and the builder's key speaks there; a task at the lane's place ended Done after a try
# of the builder's, its run under the task's id (program.run) read 'done command passed' with the task's own done
# command and expected output, asked by the builder, and its landing (program.landing) reads landed with a commit, handed
# in and landed by the builder; B reads the same task Done and the same landing; a turn of the builder in the lane's room
# was opened by `hook start` and kept by `hook end`, naming a note the builder wrote (as tools/m2/step7.sh counts a
# company's turn), and B reads it; and the task's done command, run in this tree, prints its expected output (what
# landed inside reached the tree this runs from).
# One line: "first_row: green (...)" or "first_row: red: <the first answer that was not the expected one>". Exit 0, 1, 2.
set -uo pipefail
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
ROOT=$(cd "$HERE/../.." && pwd)
[ $# -eq 0 ] || { sed -n '2,${/^#/!q;p}' "$0"; exit 2; }
export M2_VAULT=lane
# shellcheck source=lane.sh
. "$HERE/lane.sh"
exec < /dev/null
m1_config
T=$(mktemp -d /tmp/m2-first-row.XXXXXX)
trap 'rm -rf "$T"' EXIT
BUILDER=${M2_BUILDER:-engine}
M2_LIST_TASKS='{"asked":null,"origin":null,"role":null,"live_only":false,"count":0,"after":null,"ready_only":false}'
WHY=""; TASK=""; LINE=""; COMMIT=""; RAN=""

# fld <file> <python expression over d, the answer's output>: printed bare (a string) or as JSON; nothing when it fails
fld() { python3 -I -c '
import json, sys
d = json.load(open(sys.argv[1])); d = d["output"] if isinstance(d, dict) and "output" in d else d
r = eval(sys.argv[2], {"d": d})
print(r if isinstance(r, str) else json.dumps(r))' "$1" "$2" 2>/dev/null; }
# as_builder <a|b> <out> <verb> <json>: one call at the TABLE'S place (TABLE, where the lane's rows stay; never the
# builder's own place: row t03-04-first-row-grader-true, TEAM-03) with the builder's key at the seats' side
as_builder() { local side=$1 out=$2 verb=$3; M1_CALL_SECS=30 "lead_$side" call "$verb" --place "$TABLE" "$4" > "$out" 2> "$out.err"; }

units_run() {
  local s st
  for s in a b; do
    st=$(on_b_or_a "$s" "systemctl --user is-active oneiron-lane" 2>&1)
    [ "$st" = active ] || { WHY="the unit oneiron-lane on ${s^^} is ${st:-not known}, not active"; return 1; }
  done
}
on_b_or_a() { if [ "$1" = a ]; then bash -c "$2"; else on_b "$2"; fi; }

# the_row: the task at the lane's place that the builder took, ran, handed in and landed (TASK, LINE, COMMIT). In a shared
# lane other builders' rows are Done and landed beside it, in any order: a landing handed in or landed by another builder
# is passed by, and the search goes on to the builder's own row.
# EVERY PAGE of the list is read, following `next` (TEAM-04): the builder's row may stand past the first page.
the_row() {
  local t got="" others=0 n=0 nx="" all=0 done_ids=""
  while :; do
    as_builder a "$T/list" tasks.list "$(python3 -I -c 'import json, sys; d = json.loads(sys.argv[1]); d["after"] = sys.argv[2] or None; print(json.dumps(d, separators=(",", ":")))' "$M2_LIST_TASKS" "$nx")" \
      || { WHY="tasks.list at the table's place on A with the builder's key was refused: $(first "$T/list.err" "$T/list")"; return 1; }
    done_ids="$done_ids $(fld "$T/list" '" ".join(t["task"] for (_, t) in d["tasks"] if t["state"] == "Done")')"
    all=$((all + $(fld "$T/list" 'len(d["tasks"])')))
    nx=$(fld "$T/list" 'd.get("next") or ""')
    [ -n "$nx" ] || break
    n=$((n + 1)); [ "$n" -lt 400 ] || { WHY="tasks.list at the table's place did not end in 400 pages"; return 1; }
  done
  for t in $done_ids; do
    as_builder a "$T/landing" program.landing "\"$t\"" || continue
    [ "$(fld "$T/landing" 'd["reads"]')" = landed ] || continue
    if [ "$(fld "$T/landing" 'd["handed_in_by"]')" != "$LEAD" ] && [ "$(fld "$T/landing" 'd["landed_by"]')" != "$LEAD" ]; then
      others=$((others + 1)); continue
    fi
    got=$t; break
  done
  [ -n "$got" ] || { WHY="no task at the lane's place reads Done with a landing that reads landed and was handed in or landed by the builder ${LEAD:0:12} ($all task(s) there, on $((n + 1)) page(s), $others landed by other builders): no row of the builder's was landed from inside yet"; return 1; }
  TASK=$got
  as_builder a "$T/get" tasks.get "{\"task\":\"$TASK\"}" || { WHY="tasks.get of ${TASK:0:12} on A was refused: $(first "$T/get.err" "$T/get")"; return 1; }
  LINE=$(fld "$T/get" 'd["line"]')
  local done expect; done=$(fld "$T/get" 'd["brief"]["done_means"][0]'); expect=$(fld "$T/get" 'd["brief"]["done_means"][1]')
  [ -n "$done" ] || { WHY="the row $LINE (${TASK:0:12}) names no done command in its brief: $(first "$T/get")"; return 1; }
  as_builder a "$T/tries" tasks.tries "{\"task\":\"$TASK\"}" && [ "$(fld "$T/tries" 'any(t["by"] == "'"$LEAD"'" for t in d["tries"])')" = true ] \
    || { WHY="tasks.tries of the row $LINE on A names no try of the builder ${LEAD:0:12}: $(first "$T/tries.err" "$T/tries")"; return 1; }
  as_builder a "$T/run" program.read "\"$TASK\"" || { WHY="program.read of the row $LINE on A was refused: $(first "$T/run.err" "$T/run")"; return 1; }
  [ "$(fld "$T/run" 'd["reads"]')" = "done command passed" ] && [ "$(fld "$T/run" 'd["who"]')" = "$LEAD" ] \
    && [ "$(fld "$T/run" 'd["command"]')" = "$done" ] && [ "$(fld "$T/run" 'd["expect"]')" = "$expect" ] \
    || { WHY="program.read of the row $LINE on A does not read 'done command passed' for the row's own done command and expected output, asked by the builder: $(first "$T/run")"; return 1; }
  RAN="its done command passed inside in $(fld "$T/run" 'd["seconds"]') s"
  COMMIT=$(fld "$T/landing" 'd["commit"]')
  [[ "$COMMIT" =~ ^[0-9a-f]{40}$ ]] && [ "$(fld "$T/landing" 'd["handed_in_by"]')" = "$LEAD" ] && [ "$(fld "$T/landing" 'd["landed_by"]')" = "$LEAD" ] \
    || { WHY="the landing of the row $LINE on A does not read landed with a commit, handed in and landed by the builder: $(first "$T/landing")"; return 1; }
  # B reads the same row Done and the same landing
  local i
  for i in $(seq 1 90); do
    as_builder b "$T/b.get" tasks.get "{\"task\":\"$TASK\"}" && as_builder b "$T/b.landing" program.landing "\"$TASK\"" \
      && [ "$(fld "$T/b.get" 'd["state"]')" = Done ] && [ "$(fld "$T/b.landing" 'd["reads"]')" = landed ] && [ "$(fld "$T/b.landing" 'd["commit"]')" = "$COMMIT" ] && break
    [ "$i" -lt 90 ] || { WHY="B does not read the row $LINE Done and landed at ${COMMIT:0:12} in 90 s: $(first "$T/b.get.err" "$T/b.get") $(first "$T/b.landing.err" "$T/b.landing")"; return 1; }
    sleep 1
  done
  # what landed inside reached this tree: the row's done command, run here, ends with exit 0 AND prints its expected output
  local code=0
  ( cd "$ROOT" && timeout 600 bash -c "$done" ) > "$T/here" 2> "$T/here.err" || code=$?
  [ "$code" -eq 0 ] || { WHY="the row $LINE's done command, run in this tree, ended with exit $code: $(first "$T/here" "$T/here.err")"; return 1; }
  # THE DONE-COMMAND RULE OF THE PROGRAM (TEAM2-16; packs/pack-program held_against): the expected lines, each without
  # the blanks at its end and blank ones left out, are the LAST lines printed, in their order
  [ -z "$expect" ] || python3 -I -c '
import sys
lines = lambda text: [l.rstrip() for l in text.split("\n") if l.rstrip()]
want, got = lines(sys.argv[1]), lines(open(sys.argv[2], errors="replace").read())
sys.exit(0 if not want or got[-len(want):] == want else 1)' "$expect" "$T/here" \
    || { WHY="the row $LINE's done command, run in this tree, does not end with '$expect': $(first "$T/here" "$T/here.err")"; return 1; }
}

first_row() {
  trial_vault && attached "$BUILDER" && units_run && turn_kept || return 1
  # the table's place, as the record `table` beside the lane's vault names it (read only: nothing is drawn here)
  TABLE=$(head -1 "$FA/table" 2> /dev/null)
  [ -n "$TABLE" ] || { WHY="no record \`table\` beside the lane's vault names the table's place"; return 1; }
  [ -n "$TURN" ] || { WHY="the lane's vault answers on A and on B and the builder $BUILDER is attached with its own key; no turn of the builder is kept in the lane's room yet"; return 1; }
  the_row
}

if first_row; then
  echo "first_row: green (the row $LINE, task ${TASK:0:12} of the lane's vault ${A_VAULT:0:12}, was taken by the builder $BUILDER (${LEAD:0:12}) from inside, $RAN, it was handed in and landed by the builder at ${COMMIT:0:12}, read Done and landed on A and on B ($M1_HOST_B); the builder's turn ${TURN:0:12} was opened by hook start and kept by hook end in the lane's room, naming $WROTE; the row's done command prints its expected output in this tree)"
  exit 0
fi
echo "first_row: red: ${WHY:-no answer}"; exit 1
