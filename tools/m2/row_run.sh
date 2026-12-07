#!/usr/bin/env bash
# row_run.sh: "a builder runs its row's done command from inside and the run is read on the row" (row m2-row-run, for the
# builders' move; no step of M2's grader), as the commands of the door on two of our machines. A is this machine; B is
# reached by ssh at M1_HOST_B (unset: a second host on this machine, and the check stays red), as in tools/m1.
#   M1_PROGRAM=<oneiron> [M1_NODE=<host-node>] [M1_HOST_B=<ssh name>] bash tools/m2/row_run.sh [--keep]
# It joins m2-table and m2-run as they landed, composed at the door; no new pack and no new verb:
#   a row      a task of the pack tasks at the vault's place (m2-table): tasks.create, its brief's done means the done
#              command and then the expected output; its work id is the task's id
#   take       tasks.take, as the builder (a try of the builder's: who, when, which try)
#   run        the builder asks the Engine at the door of the machine it names (A or B): tasks.get reads the row's done
#              command and expected output, and program.run (m2-run) runs that command in the builder's worktree on that
#              machine with that expected output, kept under the row's id (work = the task's id)
#   read       the row read on A and on B: tasks.get and tasks.tries (the row, who holds it, every try) beside program.read
#              of the row's id (each run: who ran it and where, exit, seconds, last lines, and 'done command passed' or
#              'did not print what it should' with the line that differs)
# The Owner makes the vault and joins B, makes a builder as run.sh does (an agent let in, the role member, both machines
# named for it, its own key enrolled and copied to B) and opens two rows: one whose done command prints the expected line,
# one whose does not. The builder takes both, runs the first on A and the second on B, and reads each row on A and on B.
# The check makes a small git repository of its own on each machine with two one-line programs; it compiles nothing of
# ours. One line, "row-run green: ..." or "row-run red: <first unexpected answer>"; its hosts stopped; exit 0, 1, 2.
set -uo pipefail
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
# shellcheck source=../m1/lib.sh
. "$HERE/../m1/lib.sh"
# shellcheck source=seat.sh
. "$HERE/seat.sh"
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
T=$(mktemp -d /tmp/m2-row-run.XXXXXX)
trap m1_cleanup EXIT

# ---- THE ARGUMENT TEXTS (step 1's people forms; the pack tasks' CreateArgs and ReviseArgs; the pack program's RunArgs)
NAME=${M2_BUILDER_NAME:-wren}
M2_INVITE='{"kind":"Agent","label":"@NAME@","lasts":86400000,"by_link":false,"asks_account":false}'
M2_ACCEPT='{"invitation":"@INVITATION@"}'
M2_ROLE='{"holder":{"kind":"Person","id":"@PERSON@"},"role":"member","reach":"Vault"}'
M2_NAME_AGENT='{"agent":"@PERSON@","machine":"@MACHINE@","moved_from":null}'
M2_ORDER='{"task":"@TASK@","line":null,"objective":null,"intent":null,"limits":null,"read_first":null,"done_means":null,"ask_when":null,"priority":@ORDER@}'
EXPECTED="the done command's line: 7 of 7 green"; WRONG="the done command's line: 6 of 7 green"
STAMP=$(date +%s)
BUILDER=""; KA=""; KB=""
# open_args <line> <piece> <done command> <expected output>
open_args() { python3 -I -c '
import json, sys
line, piece, done, expect = sys.argv[1:5]
print(json.dumps({"line": line, "role": "Task",
  "brief": {"objective": piece, "intent": "unblocks the builders move", "limits": [], "read_first": [], "done_means": [done, expect], "ask_when": []},
  "parent": None, "waits_on": [], "due": None, "type_ref": None, "assignee": None, "open_to_take": True,
  "watch": False, "origin": None, "written_from": []}))' "$@"; }
# run_args <work> <worktree> <tasks.get answer>: program.run's arguments, the command and the expected output read from the row
run_args() { python3 -I -c '
import json, sys
work, wt, got = sys.argv[1:4]
d = json.load(open(got)); d = d["output"] if isinstance(d, dict) and "output" in d else d
done = d["brief"]["done_means"]
print(json.dumps({"work": work, "worktree": wt, "command": done[0], "expect": done[1] if len(done) > 1 else "",
  "env": [["CARGO_BUILD_JOBS", "3"], ["RUST_TEST_THREADS", "2"]]}))' "$@" 2>/dev/null; }
task_ref() { printf '{"task":"%s"}' "$1"; }
# field <file> <python expression over d, the call's output>: printed bare (a string) or as JSON
field() { python3 -I -c '
import json, sys
d = json.load(open(sys.argv[1])); d = d["output"] if isinstance(d, dict) and "output" in d else d
r = eval(sys.argv[2], {"d": d})
print(r if isinstance(r, str) else json.dumps(r))' "$1" "$2" 2>/dev/null; }

# as_a / as_b <args...>: the program, in a session that holds only the builder's key folder and the path of the seats'
# side of the door (tools/m2/seat.sh): a call there is carried only when the builder's own key proves it
as_a() { ( cd "$T" && env -i PATH=/usr/bin:/bin ONEIRON_DOOR="$T/a.seat" timeout "${M1_CALL_SECS:-60}" "$M1_PROGRAM" --as "$KA" "$@" ); }
as_b() {
  local q; q=$(printf '%q ' "$@")
  on_b "cd $TB && env -i PATH=/usr/bin:/bin ONEIRON_DOOR=$TB/b.seat timeout ${M1_CALL_SECS:-60} $TB/o --as $KB $q"
}
# as <a|b> <out> <verb> <json>: one call of the builder's at the vault's place on that machine
as() {
  local side=$1 out=$2 verb=$3 args=$4
  if [ "$side" = a ]; then as_a call "$verb" --place "$PLACE" "$args" > "$out" 2> "$out.err"
  else as_b call "$verb" --place "$PLACE" "$args" > "$out" 2> "$out.err"; fi
}
# actor <file>: the id of the person the printed answer's receipt names as its actor
actor() { python3 -I -c '
import json, sys
a = json.load(open(sys.argv[1]))["receipt"]["actor"]
if a.get("kind") != "Person": sys.exit(1)
print(a["id"])' "$1" 2>/dev/null; }

# make_builder: the Owner's acts at A's door, as in run.sh: the agent invited and let in, its role, both machines named
# for it, its key made and enrolled, the key folder copied to B
make_builder() {
  ask "people.invite of an agent on A" "$T/inv" oa call people.invite "$(fill "$M2_INVITE" NAME "$NAME")" || return 1
  local inv; inv=$(unwrap < "$T/inv" > "$T/inv.json" && jget "$T/inv.json" invitation) || { WHY="people.invite on A answered no invitation: $(first "$T/inv")"; return 1; }
  BUILDER=$(jget "$T/inv.json" person) || { WHY="people.invite on A answered no person: $(first "$T/inv")"; return 1; }
  ask "people.accept of the agent's invitation on A" "$T/acc" oa call people.accept "$(fill "$M2_ACCEPT" INVITATION "$inv")" || return 1
  [ "$(jget "$T/acc" answer)" = done ] && [ "$(unwrap < "$T/acc" | tr -d '"')" = "$BUILDER" ] || { WHY="people.accept on A did not answer done with the person $BUILDER: $(first "$T/acc")"; return 1; }
  ask "grant.give_role of member to the builder on A" "$T/role" oa call grant.give_role "$(fill "$M2_ROLE" PERSON "$BUILDER")" || return 1
  [ "$(jget "$T/role" answer)" = done ] || { WHY="grant.give_role of member to the builder on A did not answer done: $(first "$T/role")"; return 1; }
  local m; for m in "$A_MACHINE" "$B_MACHINE"; do
    ask "machine.name_agent of the builder for machine ${m:0:12} on A" "$T/named.$m" oa call machine.name_agent "$(fill "$M2_NAME_AGENT" PERSON "$BUILDER" MACHINE "$m")" || return 1
    [ "$(jget "$T/named.$m" answer)" = done ] || { WHY="machine.name_agent of the builder for machine ${m:0:12} on A did not answer done: $(first "$T/named.$m")"; return 1; }
  done
  KA=$T/builder
  ask "\`key new <folder> --person <builder>\` on A" "$T/key" oa key new "$KA" --person "$BUILDER" || return 1
  local enrol; enrol=$(jget "$T/key" args_raw) || { WHY="\`key new --person\` on A printed no args_raw: $(first "$T/key")"; return 1; }
  local call; call="m2-builder-enrol-$(basename "$T")"
  oa call people.enrol_key --call "$call" --args-raw "$enrol" > "$T/a.enrol" 2> "$T/a.enrol.err" || { WHY="people.enrol_key of the builder's key on A was refused: $(first "$T/a.enrol.err" "$T/a.enrol")"; return 1; }
  case "$(jget "$T/a.enrol" answer)" in
    done) passed "people.enrol_key of the builder's key on A answered done at once" ;;
    held) owners_confirm "$call" "$enrol" || return 1 ;;
    *) WHY="people.enrol_key of the builder's key on A answered neither done nor held: $(first "$T/a.enrol")"; return 1 ;;
  esac
  KB=$TB/builder
  if [ -n "$M1_HOST_B" ]; then scp -q -r -o BatchMode=yes "$KA" "$M1_HOST_B:$KB" 2> "$T/kb.err" || { WHY="the builder's key folder does not copy to B: $(first "$T/kb.err")"; return 1; }; else cp -a "$KA" "$KB"; fi
}
# speaks_b: the builder's door on A and on B (the seats' side) carries no call without a key; people.read as the builder
# on B is answered as the builder, once the enrolment has travelled there
speaks_b() {
  local out=$T/b.speaks i who
  own_key_only a && own_key_only b || return 1
  for i in $(seq 1 120); do M1_CALL_SECS=10 as_b call people.read null > "$out" 2> "$out.err" && break
    grep -q 'people.key_not_bound' "$out.err" "$out" || { WHY="people.read on B with the builder's key file alone was refused: $(first "$out.err" "$out")"; return 1; }; sleep 0.5; done
  who=$(actor "$out"); [ "$who" = "$BUILDER" ] || { WHY="people.read on B with the builder's key file alone was answered as ${who:-nobody}, not the builder $BUILDER: $(first "$out")"; return 1; }
}
# make_repos: the check's own small git repository on A ($T/repo) and on B ($TB/repo), with two one-line programs and a
# worktree for each row, <repo>/../wt-<line> on the branch row/<line>
make_repos() {
  cat > "$T/make-repo.sh" <<MAKER
#!/usr/bin/env bash
set -eu; repo=\$1; base=\$(dirname "\$repo")
mkdir -p "\$repo"; git init -q "\$repo"
printf 'echo "%s"\n' "$EXPECTED" > "\$repo/pass.sh"
printf 'echo "%s"\n' "$WRONG" > "\$repo/fail.sh"
git -C "\$repo" add pass.sh fail.sh && git -C "\$repo" -c user.name=builder -c user.email=builder@example.invalid commit -q -m "the check programs"
for line in $ROW_PASS $ROW_FAIL; do git -C "\$repo" worktree add -q -b "row/\$line" "\$base/wt-\$line"; done
MAKER
  bash "$T/make-repo.sh" "$T/repo" > "$T/repo-a.log" 2>&1 || { WHY="the small git repository and its worktrees on A ($T/repo) were not made: $(first "$T/repo-a.log")"; return 1; }
  if [ -n "$M1_HOST_B" ]; then scp -q -o BatchMode=yes "$T/make-repo.sh" "$M1_HOST_B:$TB/make-repo.sh" 2> "$T/repo-b-copy.err" || { WHY="the maker of the small git repository does not copy to B: $(first "$T/repo-b-copy.err")"; return 1; }; else cp -a "$T/make-repo.sh" "$TB/make-repo.sh"; fi
  on_b "bash $TB/make-repo.sh $TB/repo" > "$T/repo-b.log" 2>&1 || { WHY="the small git repository and its worktrees on B ($TB/repo) were not made: $(first "$T/repo-b.log")"; return 1; }
}

# open_row <order> <line> <piece> <done> <expect>: the Owner opens a row on A; ROW is the task's id
ROW=""
open_row() {
  local order=$1 line=$2; shift 2
  oa call tasks.create --place "$PLACE" "$(open_args "$line" "$@")" > "$T/open.$line" 2> "$T/open.$line.err" \
    || { WHY="tasks.create of the row $line on A was refused: $(first "$T/open.$line.err" "$T/open.$line")$(missing_of "$T/open.$line.err" "$T/open.$line")"; return 1; }
  ROW=$(field "$T/open.$line" 'd["task"]') && [ -n "$ROW" ] || { WHY="tasks.create of the row $line on A answered no task: $(first "$T/open.$line")"; return 1; }
  oa call tasks.revise --place "$PLACE" "$(fill "$M2_ORDER" TASK "$ROW" ORDER "$order")" > "$T/order.$line" 2> "$T/order.$line.err" \
    || { WHY="tasks.revise of the row $line on A to its order $order was refused: $(first "$T/order.$line.err" "$T/order.$line")"; return 1; }
}
# take_row <a|b> <task> <line>: the builder takes the row on that machine (on B, once the row has travelled there)
take_row() {
  local side=$1 task=$2 line=$3 i out=$T/$1.take.$3
  for i in $(seq 1 90); do
    as "$side" "$out" tasks.take "$(task_ref "$task")" && break
    grep -q 'not_found\|no_such\|not_shown\|unknown' "$out.err" "$out" 2>/dev/null || break
    sleep 1
  done
  [ "$(field "$out" 'd["state"]')" = Taken ] || { WHY="tasks.take of the row $line by the builder on ${side^^} did not answer it taken: $(first "$out.err" "$out")$(missing_of "$out.err" "$out")"; return 1; }
  local who; who=$(actor "$out"); [ "$who" = "$BUILDER" ] || { WHY="tasks.take of the row $line on ${side^^} was answered as ${who:-nobody}, not the builder $BUILDER: $(first "$out")"; return 1; }
}
# run_row <a|b> <task> <line> <worktree>: the builder asks the Engine on that machine to run the row's done command: the
# row read there (tasks.get: its done command and expected output), then program.run of that command in the worktree,
# kept under the row's id
run_row() {
  local side=$1 task=$2 line=$3 wt=$4 got=$T/$1.row.$3 out=$T/$1.run.$3 args who
  as "$side" "$got" tasks.get "$(task_ref "$task")" || { WHY="tasks.get of the row $line by the builder on ${side^^} was refused: $(first "$got.err" "$got")"; return 1; }
  [ "$(field "$got" 'd["holder"]')" = "$BUILDER" ] || { WHY="the row $line on ${side^^} is not held by the builder $BUILDER, who runs its done command: $(first "$got")"; return 1; }
  args=$(run_args "$task" "$wt" "$got") && [ -n "$args" ] || { WHY="the row $line read on ${side^^} gives no done command and expected output: $(first "$got")"; return 1; }
  as "$side" "$out" program.run "$args" || { WHY="program.run of the row $line's done command on ${side^^} was refused: $(first "$out.err" "$out")$(missing_of "$out.err" "$out")"; return 1; }
  [ "$(jget "$out" answer)" = done ] && [ "$(field "$out" 'd["work"]')" = "$task" ] && [ "$(field "$out" 'd["state"]')" = Running ] \
    || { WHY="program.run of the row $line's done command on ${side^^} did not answer done with the row's id Running: $(first "$out")"; return 1; }
  who=$(actor "$out"); [ "$who" = "$BUILDER" ] || { WHY="program.run of the row $line on ${side^^} was answered as ${who:-nobody}, not the builder $BUILDER: $(first "$out")"; return 1; }
}
# read_row <a|b> <task> <line> <machine> <worktree> <command> <pass|fail>: the row read on that machine, at most 90 s
# for its run to have ended and travelled there: tasks.get (held by the builder), tasks.tries (its try), and
# program.read of the row's id: who ran it and where, the exit code, the seconds, the last lines and how it reads
SEEN=""
read_row() {
  local side=$1 task=$2 line=$3 machine=$4 wt=$5 cmdline=$6 kind=$7 i st="" r=$T/$1.read.$3 g=$T/$1.get.$3 tr=$T/$1.tries.$3
  local asked="the row $line read by the builder on ${side^^}"
  for i in $(seq 1 90); do
    as "$side" "$r" program.read "\"$task\""; st=$(field "$r" 'd["state"]')
    [ "$st" = Ended ] && break; sleep 1
  done
  [ "$st" = Ended ] || { WHY="$asked: program.read of its id does not give its run Ended in 90 s (last ${st:-none}): $(first "$r.err" "$r")"; return 1; }
  as "$side" "$g" tasks.get "$(task_ref "$task")" && [ "$(field "$g" 'd["state"]')" = Taken ] && [ "$(field "$g" 'd["holder"]')" = "$BUILDER" ] \
    || { WHY="$asked: tasks.get does not give it taken by the builder $BUILDER: $(first "$g.err" "$g")"; return 1; }
  as "$side" "$tr" tasks.tries "$(task_ref "$task")" && [ "$(field "$tr" '[(t["number"], t["by"], t["ended"]) for t in d["tries"]]')" = "[[1, \"$BUILDER\", null]]" ] \
    || { WHY="$asked: tasks.tries does not give its one open try by the builder: $(first "$tr.err" "$tr")"; return 1; }
  [ "$(field "$r" 'd["work"]')" = "$task" ] && [ "$(field "$r" 'd["who"]')" = "$BUILDER" ] && [ "$(field "$r" 'd["machine"]')" = "$machine" ] \
    && [ "$(field "$r" 'd["worktree"]')" = "$wt" ] && [ "$(field "$r" 'd["command"]')" = "$cmdline" ] && [ "$(field "$r" 'd["expect"]')" = "$EXPECTED" ] \
    || { WHY="$asked: its run does not keep who ran what and where (the builder $BUILDER, machine ${machine:0:12}, $wt, $cmdline, the row's expected output): $(first "$r")"; return 1; }
  [ "$(field "$r" 'd["exit"]')" = 0 ] && [ -n "$(field "$r" 'd["seconds"]')" ] && [ "$(field "$r" 'd["seconds"]')" != null ] \
    || { WHY="$asked: its run does not keep exit 0 and its seconds: $(first "$r")"; return 1; }
  if [ "$kind" = pass ]; then
    [ "$(field "$r" 'd["last_lines"]')" = "[\"$EXPECTED\"]" ] && [ "$(field "$r" 'd["reads"]')" = "done command passed" ] \
      || { WHY="$asked: its run does not keep the expected line as its last line and read 'done command passed': $(first "$r")"; return 1; }
  else
    [ "$(field "$r" 'd["last_lines"]')" = "[\"$WRONG\"]" ] && [ "$(field "$r" 'd["reads"]')" = "did not print what it should" ] \
      || { WHY="$asked: its run does not keep the printed line as its last line and read 'did not print what it should': $(first "$r")"; return 1; }
    [ "$(field "$r" '[d["differs"]["line"], d["differs"]["expected"], d["differs"]["printed"]]')" = "[1, \"$EXPECTED\", \"$WRONG\"]" ] \
      || { WHY="$asked: its run does not give the line that differs (line 1, expected '$EXPECTED', printed '$WRONG'): $(first "$r")"; return 1; }
  fi
  SEEN="$line on ${side^^}: exit $(field "$r" 'd["exit"]'), $(field "$r" 'd["millis"]') ms, '$(field "$r" 'd["reads"]')'"
}

ROW_PASS="m2-rr-pass-$STAMP"; ROW_FAIL="m2-rr-fail-$STAMP"
row_run() {
  need_a && need_pack notes && need_pack tasks && need_pack program && need_b || return 1
  make_builder || return 1; make_repos || return 1
  # the Owner opens two rows, each with its done command and expected output
  open_row 1 "$ROW_PASS" "a row whose done command prints the expected line" "sh pass.sh" "$EXPECTED" || return 1; local rp=$ROW
  open_row 2 "$ROW_FAIL" "a row whose done command prints another line" "sh fail.sh" "$EXPECTED" || return 1; local rf=$ROW
  # the builder takes the first on A and the second on B, and has the Engine run each row's done command there
  speaks_b || return 1
  take_row a "$rp" "$ROW_PASS" || return 1
  take_row b "$rf" "$ROW_FAIL" || return 1
  run_row a "$rp" "$ROW_PASS" "$T/wt-$ROW_PASS" || return 1
  run_row b "$rf" "$ROW_FAIL" "$TB/wt-$ROW_FAIL" || return 1
  # each row read on A and on B with its run
  local seen=()
  read_row a "$rp" "$ROW_PASS" "$A_MACHINE" "$T/wt-$ROW_PASS" "sh pass.sh" pass || return 1; seen+=("$SEEN")
  read_row b "$rp" "$ROW_PASS" "$A_MACHINE" "$T/wt-$ROW_PASS" "sh pass.sh" pass || return 1; seen+=("$SEEN")
  read_row b "$rf" "$ROW_FAIL" "$B_MACHINE" "$TB/wt-$ROW_FAIL" "sh fail.sh" fail || return 1; seen+=("$SEEN")
  read_row a "$rf" "$ROW_FAIL" "$B_MACHINE" "$TB/wt-$ROW_FAIL" "sh fail.sh" fail || return 1; seen+=("$SEEN")
  [ -n "$M1_HOST_B" ] || { WHY="the rows ran on two hosts ON THIS MACHINE; no second machine: M1_HOST_B is not set (nor in $M1_CONF_FILE)"; return 1; }
  local IFS=';'
  WHY="builder $NAME, person ${BUILDER:0:12}; rows ${rp:0:12} ($ROW_PASS, run on A) and ${rf:0:12} ($ROW_FAIL, run on B), each kept under the row's id [tasks.create, tasks.take, tasks.get then program.run, program.read beside tasks.get and tasks.tries]; read: ${seen[*]}; B is $M1_HOST_B, joined vault ${A_VAULT:0:12}"
}

WHY=""
if row_run; then echo "row-run green: two rows were opened, each with a done command and its expected output, and taken; the taker had the Engine run each row's done command, one on A and one on B; each run is read on its row, on A and on B, with its exit code, seconds and last lines; the row whose program printed the expected line read 'done command passed' and the other 'did not print what it should' with the line that differs ($WHY)"; exit 0; else echo "row-run red: ${WHY:-no answer}"; exit 1; fi
