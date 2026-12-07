#!/usr/bin/env bash
# table.sh: "the lane's table lives in the vault" (row m2-table, for the builders' move; no step of M2's grader), as the
# commands of the door on two of our machines.
#   M1_PROGRAM=<oneiron> [M1_NODE=<host-node>] [M1_HOST_B=<ssh name>] bash tools/m2/table.sh [--keep]
# A row of the lane's table is a task of the pack tasks at the vault's place. The verbs at the door:
#   open       tasks.create: its line is the row's id, its brief's objective the piece, its intent the steps it unblocks,
#              its done means the done command and then the expected output, what it waits on the rows it depends on,
#              open to take; then tasks.revise with the row's order as the task's priority (1 first)
#   next       tasks.list with ready_only: the open rows whose every row waited on has a result, in that order
#   take       tasks.take: a try of the taker's (who, when, which try); a second take of a taken row is refused
#              tasks.not_holder as before, and says "taken by <who> at <when> (try n)"
#   hand back  tasks.give_back: the try is closed, the row is open again (its opener's again, when he took it himself)
#   read       tasks.get: state, holder, the open try, the result; tasks.brief: the order; tasks.tries: every try
#              (who, from when, its number) and how it ended, with the words left (a result, a hand-back's reason)
# THE NOTION (for m2-run and m2-row-run): a row taken is a task with a try of the pack tasks, its fact Accepted (who,
# which try, its number; when is the fact's stamp), NOT a Run of core-run: the pack's own NEED[G4] says a person's hold is
# no try of the core's (a kind of work with no runner). The try's id is the one tasks.take answers (Moved.attempt); a
# result (tasks.finish, tasks.fail) closes that try. A row's work id is the task's id, the one tasks.create answers.
# It makes its own vault on A and on B (tools/m1/lib.sh), prints one line, "table green: ..." or "table red: <the first
# answer that was not the expected one>", and stops its hosts. Exit 0 when green, else 1; 2 usage.
set -uo pipefail
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
# shellcheck source=../m1/lib.sh
. "$HERE/../m1/lib.sh"
while [ $# -gt 0 ]; do
  case "$1" in
    --keep) M1_KEEP=1; shift ;;
    *) sed -n '2,${/^#/!q;p}' "$0"; exit 2 ;;
  esac
done
exec < /dev/null
m1_config
M1_PROGRAM=${M1_PROGRAM:-}
case "$M1_PROGRAM" in ""|/*) ;; *) M1_PROGRAM=$PWD/$M1_PROGRAM ;; esac
T=$(mktemp -d /tmp/m2-table.XXXXXX)
trap m1_cleanup EXIT

# ---- the argument texts (pack tasks: CreateArgs, ReviseArgs, ListArgs, TaskRef, NoteArgs)
# open_args <id> <piece> <done command> <expected output> <steps> <waits on: a JSON list of task ids>
open_args() { python3 -I -c '
import json, sys
line, piece, done, expect, steps, waits = sys.argv[1:7]
print(json.dumps({"line": line, "role": "Task",
  "brief": {"objective": piece, "intent": "unblocks step " + steps, "limits": [], "read_first": [], "done_means": [done, expect], "ask_when": []},
  "parent": None, "waits_on": json.loads(waits), "due": None, "type_ref": None, "assignee": None, "open_to_take": True,
  "watch": False, "origin": None, "written_from": []}))' "$@"; }
M2_NEXT='{"asked":null,"origin":null,"role":null,"live_only":true,"count":0,"after":null,"ready_only":true}'
M2_ORDER='{"task":"@TASK@","line":null,"objective":null,"intent":null,"limits":null,"read_first":null,"done_means":null,"ask_when":null,"priority":@ORDER@}'
task_ref() { printf '{"task":"%s"}' "$1"; }
# field <file> <python expression over d, the call's output>: printed bare (a string) or as JSON
field() { python3 -I -c '
import json, sys
d = json.load(open(sys.argv[1])); d = d["output"] if isinstance(d, dict) and "output" in d else d
r = eval(sys.argv[2], {"d": d})
print(r if isinstance(r, str) else json.dumps(r))' "$1" "$2" 2>/dev/null; }

# on <a|b> <out> <verb> <json>: one call at the vault's place, on A as the Owner, on B with the Owner's key there
on() {
  local side=$1 out=$2 verb=$3 args=$4
  if [ "$side" = a ]; then oa call "$verb" --place "$PLACE" "$args" > "$out" 2> "$out.err"
  else ob --as "$TB/ann" call "$verb" --place "$PLACE" "$args" > "$out" 2> "$out.err"; fi
}
# open_row <a|b> <order> <id> <piece> <done> <expect> <steps> <waits>: ROW is the task's id
ROW=""
open_row() {
  local side=$1 order=$2 id=$3; shift 3
  on "$side" "$T/$side.open.$id" tasks.create "$(open_args "$id" "$@")" \
    || { WHY="tasks.create of the row $id on ${side^^} was refused: $(first "$T/$side.open.$id.err" "$T/$side.open.$id")$(missing_of "$T/$side.open.$id.err" "$T/$side.open.$id")"; return 1; }
  ROW=$(field "$T/$side.open.$id" 'd["task"]') && [ -n "$ROW" ] || { WHY="tasks.create of the row $id on ${side^^} answered no task: $(first "$T/$side.open.$id")"; return 1; }
  on "$side" "$T/$side.order.$id" tasks.revise "$(fill "$M2_ORDER" TASK "$ROW" ORDER "$order")" \
    || { WHY="tasks.revise of the row $id on ${side^^} to its order $order was refused: $(first "$T/$side.order.$id.err" "$T/$side.order.$id")"; return 1; }
}
# taken_on <a|b> <task> <secs>: tasks.get on that machine reads the task as Taken, with its holder, within the time; HOLDER
HOLDER=""
taken_on() {
  local side=$1 task=$2 secs=$3 i out=$T/$1.get.$2
  for i in $(seq 1 "$secs"); do
    on "$side" "$out" tasks.get "$(task_ref "$task")"
    [ "$(field "$out" 'd["state"]')" = Taken ] && HOLDER=$(field "$out" 'd["holder"]') && [ -n "$HOLDER" ] && [ "$HOLDER" != null ] && return 0
    sleep 1
  done
  WHY="tasks.get on ${side^^} does not read the row ${task:0:12} as taken in $secs s: $(first "$out.err" "$out")$(missing_of "$out.err" "$out")"; return 1
}

table() {
  need_a && need_pack tasks || return 1
  # a row opened with its piece, its done command, its expected output, its steps and its order; a row that depends on
  # it; and two more open rows, opened out of their order
  local piece="the lane's table lives in the vault" done="bash tools/m2/table.sh" expect="table green"
  open_row a 2 m2-demo-first "$piece" "$done" "$expect" 7 '[]' || return 1; local r1=$ROW
  open_row a 1 m2-demo-after "a row that waits on the first" "true" "" 7 "[\"$r1\"]" || return 1; local r2=$ROW
  open_row a 3 m2-demo-third "a row after the first" "true" "" 7 '[]' || return 1; local r4=$ROW
  open_row a 1 m2-demo-before "a row before the first" "true" "" 7 '[]' || return 1; local r5=$ROW
  on a "$T/a.read1" tasks.get "$(task_ref "$r1")" || { WHY="tasks.get of the row on A was refused: $(first "$T/a.read1.err" "$T/a.read1")"; return 1; }
  [ "$(field "$T/a.read1" 'd["line"]')" = m2-demo-first ] && [ "$(field "$T/a.read1" 'd["brief"]["objective"]')" = "$piece" ] \
    && [ "$(field "$T/a.read1" 'd["brief"]["intent"]')" = "unblocks step 7" ] \
    && [ "$(field "$T/a.read1" 'd["brief"]["done_means"]')" = "$(python3 -I -c 'import json,sys; print(json.dumps(sys.argv[1:]))' "$done" "$expect")" ] \
    || { WHY="tasks.get on A does not give the row as it was opened (its id, piece, steps, done command and expected output): $(first "$T/a.read1")"; return 1; }
  on a "$T/a.brief1" tasks.brief "$(printf '{"task":"%s","revision":0}' "$r1")" && [ "$(field "$T/a.brief1" 'd["priority"]')" = 2 ] \
    || { WHY="tasks.brief on A does not give the row's order 2: $(first "$T/a.brief1.err" "$T/a.brief1")"; return 1; }
  # next lists the open rows in their order, and not the row that depends on the first
  on a "$T/a.next" tasks.list "$M2_NEXT" || { WHY="tasks.list (next) on A was refused: $(first "$T/a.next.err" "$T/a.next")$(missing_of "$T/a.next.err" "$T/a.next")"; return 1; }
  local listed; listed=$(field "$T/a.next" '[t["task"] for (_, t) in d["tasks"]]')
  grep -q "$r1" <<< "$listed" || { WHY="next on A does not list the open row ${r1:0:12}: $(first "$T/a.next")"; return 1; }
  ! grep -q "$r2" <<< "$listed" || { WHY="next on A lists the row ${r2:0:12} that waits on ${r1:0:12}, which has no result: $(first "$T/a.next")"; return 1; }
  [ "$listed" = "[\"$r5\", \"$r1\", \"$r4\"]" ] || { WHY="next on A does not list the open rows in their order (${r5:0:12}, ${r1:0:12}, ${r4:0:12}): $listed"; return 1; }
  # taken on A
  on a "$T/a.take" tasks.take "$(task_ref "$r1")" || { WHY="tasks.take of the open row on A was refused: $(first "$T/a.take.err" "$T/a.take")"; return 1; }
  [ "$(field "$T/a.take" 'd["state"]')" = Taken ] || { WHY="tasks.take on A did not answer the row taken: $(first "$T/a.take")"; return 1; }
  taken_on a "$r1" 5 || return 1; local who=$HOLDER
  # the second machine: B reads the row as taken, and a second take there answers who took it
  need_b || return 1
  taken_on b "$r1" 90 || return 1
  [ "$HOLDER" = "$who" ] || { WHY="B reads the row as taken by $HOLDER, A by $who"; return 1; }
  if on b "$T/b.take" tasks.take "$(task_ref "$r1")"; then WHY="a second take of the taken row on B was done: $(first "$T/b.take")"; return 1; fi
  grep -q "taken by $who" "$T/b.take.err" "$T/b.take" \
    || { WHY="the second take on B did not answer 'taken by $who': $(first "$T/b.take.err" "$T/b.take")"; return 1; }
  local second; second=$(grep -ho "taken by [0-9a-f]* at [0-9]* (try [0-9]*)" "$T/b.take.err" "$T/b.take" | head -1)
  # a row opened and taken on B is read as taken on A
  open_row b 4 m2-demo-on-b "a row taken on the second machine" "true" "" 7 '[]' || return 1; local r3=$ROW
  on b "$T/b.take3" tasks.take "$(task_ref "$r3")" || { WHY="tasks.take on B of the row opened there was refused: $(first "$T/b.take3.err" "$T/b.take3")"; return 1; }
  taken_on a "$r3" 90 || return 1
  # handed back by its taker on A, the first row's try is closed: it reads Open for another taker, or, as here where
  # its opener took it himself, Assigned to him (the pack: an owner's own assignment stands); taken up again, it is
  # a new try
  on a "$T/a.back" tasks.give_back "$(printf '{"task":"%s","text":"handed back"}' "$r1")" \
    || { WHY="tasks.give_back of the taken row on A was refused: $(first "$T/a.back.err" "$T/a.back")"; return 1; }
  local back; back=$(field "$T/a.back" 'd["state"]')
  on a "$T/a.read2" tasks.get "$(task_ref "$r1")" && [ "$(field "$T/a.read2" 'd["holder"]')" = null ] && { [ "$back" = Open ] || [ "$back" = Assigned ]; } \
    || { WHY="the row handed back on A still reads as held ($back): $(first "$T/a.read2.err" "$T/a.read2")"; return 1; }
  local again=tasks.take; [ "$back" = Open ] || again=tasks.accept
  on a "$T/a.take2" "$again" "$(task_ref "$r1")" && [ "$(field "$T/a.take2" 'd["state"]')" = Taken ] \
    && [ "$(field "$T/a.take2" 'd["attempt"]')" != "$(field "$T/a.take" 'd["attempt"]')" ] \
    || { WHY="$again on A of the row handed back did not answer a new try: $(first "$T/a.take2.err" "$T/a.take2")"; return 1; }
  # read with every try and how it ended: the first handed back with its reason, the second open
  on a "$T/a.tries" tasks.tries "$(task_ref "$r1")" \
    && [ "$(field "$T/a.tries" '[(t["number"], t["by"], t["ended"] and (t["ended"]["how"], t["ended"]["text"])) for t in d["tries"]]')" = "[[1, \"$who\", [\"GivenBack\", \"handed back\"]], [2, \"$who\", null]]" ] \
    || { WHY="tasks.tries on A does not give the row's two tries, the first handed back with its reason and the second open: $(first "$T/a.tries.err" "$T/a.tries")"; return 1; }
  WHY="a row was opened with its piece, done command and expected output; next listed it and did not list a row that depends on it; it was taken on A, the second take answered 'taken by ${who:0:12}', B read it as taken, and a row taken on B was read as taken on A [tasks.create and tasks.revise (the order), tasks.list ready_only (three open rows in their order), tasks.take, tasks.get, tasks.give_back and a second try, tasks.tries (both tries, the first with its reason); the second take on B: $second; B ${M1_HOST_B:-on this machine} joined vault $A_VAULT]"
  if [ -z "$M1_HOST_B" ]; then WHY="B is a second host on this machine, not a second machine (M1_HOST_B is not set, nor in $M1_CONF_FILE): $WHY"; return 1; fi
}

WHY=""
if table; then echo "table green: $WHY"; exit 0; else echo "table red: ${WHY:-no answer}"; exit 1; fi
