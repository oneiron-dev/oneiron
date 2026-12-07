#!/usr/bin/env bash
# run_receipt.sh: A LANDING INSIDE TAKES ONLY A PASSED RUN OF THE VERY HEAD THAT IS HANDED IN (row row-run-receipt; M2-21,
# M2-22 and M2-23 of the batch read of M2). Host A is the machine it runs on, in its OWN vault (tools/m1/lib.sh); it
# touches no trial vault and no vault of the lane.
#   [M1_PROGRAM=<oneiron>] [M1_HOST_B=<ssh name>] bash tools/m2/run_receipt.sh [--keep]
# With no M1_PROGRAM, the program of this tree is built as tools/m2/doc_replace.sh builds it. The Owner installs tasks and
# program and opens a task whose done command is `sh check.sh` with the expected line "receipt: green". The check's own
# small git repository (a bare remote beside it, never a public one) has the row's branch out in a worktree. A RED run:
# the commit prints the expected line and exits 7; program.run under the task reads 'exited 7', not passed, with that
# commit. Its hand-in is refused at program.land by the word program.no_passed_run. A MENDED commit and a GREEN run under
# the SAME task: run 2, its own receipt, reads 'done command passed' with the new commit; program.receipts keeps both. A
# head ONE COMMIT PAST the green one is refused by name too; the remote has not moved. The green head lands: the record
# reads landed with a commit the remote holds, and names the green run's receipt. Then tools/m2/row_run.sh runs with the
# same program and stays green. One line: "run_receipt: green (...)" or "run_receipt: red (<the first answer not
# expected>)". --keep leaves the folders. Exit 0 green, 1 red, 2 usage.
set -uo pipefail
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
ROOT=$(cd "$HERE/../.." && pwd)
# shellcheck source=../m1/lib.sh
. "$ROOT/tools/m1/lib.sh"
KEEP_FLAG=()
while [ $# -gt 0 ]; do
  case "$1" in
    --keep) M1_KEEP=1; KEEP_FLAG=(--keep); shift ;;
    *) sed -n '2,${/^#/!q;p}' "$0"; exit 2 ;;
  esac
done
exec < /dev/null
m1_config
M1_PROGRAM=${M1_PROGRAM:-}
case "$M1_PROGRAM" in ""|/*) ;; *) M1_PROGRAM=$PWD/$M1_PROGRAM ;; esac
T=$(mktemp -d /tmp/m2-run-receipt.XXXXXX)
trap m1_cleanup EXIT
EXPECT="receipt: green"; DONE="sh check.sh"; STAMP=$(date +%s)
REPO=$T/rr/repo; REMOTE=$T/rr/remote.git; WT=$T/rr/wt; BRANCH=row/receipt-$STAMP
TASK=""; RED=""; GREEN=""; PAST=""; R1=""; R2=""

# build: M1_PROGRAM, the program of this tree, when none is named
build() {
  [ -z "$M1_PROGRAM" ] || return 0
  local pkg="" bin=""
  read -r pkg bin < <(python3 -I -c 'import sys, tomllib; t = tomllib.load(open(sys.argv[1], "rb")); p = t["package"]["name"]; b = [x.get("name", p) for x in t.get("bin", [])]; print(p, b[0] if b else p)' "$ROOT/hosts/home/Cargo.toml" 2>/dev/null)
  [ -n "$pkg" ] || { WHY="no M1_PROGRAM, and this tree has no program of hosts/home to build"; return 1; }
  ( cd "$ROOT" && PATH=$HOME/.cargo/bin:$PATH && cargo build -q -p host-node && cargo build -q -p "$pkg" ) > "$T/build.log" 2>&1 \
    || { WHY="the program of this tree does not build: $(grep -m1 -E '^error' "$T/build.log" | cut -c1-200)"; return 1; }
  M1_PROGRAM=${CARGO_TARGET_DIR:-$ROOT/target}/debug/$bin
  [ -x "$M1_PROGRAM" ] || { WHY="the build left no program $M1_PROGRAM"; return 1; }
}

# field <file> <python expression over d, the call's output>: printed bare (a string) or as JSON; nothing when it fails
field() { python3 -I -c '
import json, sys
d = json.load(open(sys.argv[1])); d = d["output"] if isinstance(d, dict) and "output" in d else d
r = eval(sys.argv[2], {"d": d})
print(r if isinstance(r, str) else json.dumps(r))' "$1" "$2" 2>/dev/null; }
# call <out> <verb> <json>: the Owner's call at A's door
call() { oa call "$2" --place "$PLACE" "$3" > "$1" 2> "$1.err"; }
g() { git -C "$WT" -c commit.gpgsign=false -c user.name=builder -c user.email=builder@example.invalid "$@"; }
# commit_check <script line> <message>: check.sh in the row's worktree says that line; committed; the head printed
commit_check() { printf '%s\n' "$1" > "$WT/check.sh" && g add check.sh && g commit -q -m "$2" && g rev-parse HEAD; }

make_repo() {
  (
    set -e
    mkdir -p "$T/rr"; git init -q --bare "$REMOTE"; git init -q -b main "$REPO"; cd "$REPO"
    git config user.name builder; git config user.email builder@example.invalid; git config commit.gpgsign false
    printf '%s\n' "the base" > README; git add README; git commit -q -m "the base"; git push -q "$REMOTE" main
    git worktree add -q -b "$BRANCH" "$WT" main
  ) > "$T/repo.log" 2>&1 || { WHY="the check's small git repository was not made: $(first "$T/repo.log")"; return 1; }
}

# open_task: a task whose done command and expected output are the row's
open_task() {
  local args; args=$(python3 -I -c '
import json, sys
print(json.dumps({"line": "receipt-" + sys.argv[1], "role": "Task",
  "brief": {"objective": "a landing takes a passed run of its head", "intent": "", "limits": [], "read_first": [], "done_means": [sys.argv[2], sys.argv[3]], "ask_when": []},
  "parent": None, "waits_on": [], "due": None, "type_ref": None, "assignee": None, "open_to_take": True,
  "watch": False, "origin": None, "written_from": []}))' "$STAMP" "$DONE" "$EXPECT")
  call "$T/task" tasks.create "$args" || { WHY="tasks.create on A was refused: $(first "$T/task.err" "$T/task")"; return 1; }
  TASK=$(field "$T/task" 'd["task"]'); [ -n "$TASK" ] || { WHY="tasks.create on A answered no task: $(first "$T/task")"; return 1; }
}

# run <n>: program.run of the task's done command in the worktree, under the task's id; then program.read until Ended
run() {
  local n=$1 out=$T/run.$1 r=$T/read.$1 i st=""
  call "$out" program.run "$(python3 -I -c 'import json, sys; print(json.dumps({"work": sys.argv[1], "worktree": sys.argv[2], "command": sys.argv[3], "expect": sys.argv[4], "env": []}))' "$TASK" "$WT" "$DONE" "$EXPECT")" \
    || { WHY="program.run $n under the task ${TASK:0:12} was refused: $(first "$out.err" "$out")"; return 1; }
  for i in $(seq 1 90); do
    call "$r" program.read "\"$TASK\""; st=$(field "$r" 'd["state"]')
    [ "$st" = Ended ] && [ "$(field "$r" 'd["number"]')" = "$n" ] && return 0; sleep 1
  done
  WHY="program.read of the task does not give run $n Ended in 90 s (last ${st:-none}): $(first "$r.err" "$r")"; return 1
}

# hand_in <head>: program.hand_in of the branch at that head
hand_in() {
  call "$T/hand.$1" program.hand_in "{\"work\":\"$TASK\",\"repo\":\"$REPO\",\"branch\":\"$BRANCH\",\"head\":\"$1\"}" && [ "$(field "$T/hand.$1" 'd["reads"]')" = handed-in ] \
    || { WHY="program.hand_in at ${1:0:12} did not read handed-in: $(first "$T/hand.$1.err" "$T/hand.$1")"; return 1; }
}
LAND_ARGS() { printf '{"work":"%s","target":"main","remote":"%s","private":""}' "$TASK" "$REMOTE"; }
# refused <head> <what>: program.land of that hand-in is refused by the word program.no_passed_run; the remote holds main
refused() {
  local out=$T/land.$1 at
  hand_in "$1" || return 1
  if call "$out" program.land "$(LAND_ARGS)"; then WHY="program.land of $2 (${1:0:12}) was not refused: $(first "$out")"; return 1; fi
  grep -q 'program.no_passed_run' "$out.err" "$out" || { WHY="program.land of $2 (${1:0:12}) was refused, not by program.no_passed_run: $(first "$out.err" "$out")"; return 1; }
  at=$(git --git-dir="$REMOTE" rev-parse main); [ "$at" = "$BASE" ] || { WHY="after the refused landing of $2 the remote holds main at $at, not $BASE"; return 1; }
  passed "the landing of $2 was refused: $(first "$out.err" | cut -c1-160)"
}

receipt_check() {
  build && need_a && need_pack tasks && need_pack program && make_repo && open_task || return 1
  BASE=$(git -C "$REPO" rev-parse main)
  # RED: the expected line printed, exit 7
  RED=$(commit_check "echo '$EXPECT'; exit 7" "the red check") || { WHY="the red commit was not made"; return 1; }
  run 1 || return 1
  [ "$(field "$T/read.1" '[d["exit"], d["reads"], d["passed"], d["printed"], d["commit"], d["changed"]]')" = "[7, \"exited 7\", false, true, \"$RED\", false]" ] \
    || { WHY="the red run (expected line printed, exit 7) does not read exit 7, 'exited 7', not passed, at the red commit ${RED:0:12}: $(first "$T/read.1")"; return 1; }
  R1=$(field "$T/read.1" 'd["receipt"]')
  passed "run 1 at ${RED:0:12}: exited 7, not passed"
  refused "$RED" "the red head" || return 1
  # MENDED: a commit that passes, run again under the same task
  GREEN=$(commit_check "echo '$EXPECT'" "the mended check") || { WHY="the mended commit was not made"; return 1; }
  run 2 || return 1
  [ "$(field "$T/read.2" '[d["exit"], d["reads"], d["passed"], d["commit"], d["changed"]]')" = "[0, \"done command passed\", true, \"$GREEN\", false]" ] \
    || { WHY="the green run under the same task does not read exit 0, 'done command passed', passed, at the mended commit ${GREEN:0:12}: $(first "$T/read.2")"; return 1; }
  R2=$(field "$T/read.2" 'd["receipt"]')
  [ -n "$R1" ] && [ -n "$R2" ] && [ "$R1" != "$R2" ] || { WHY="the two runs are not each their own receipt ($R1, $R2)"; return 1; }
  call "$T/receipts" program.receipts "\"$TASK\"" && [ "$(field "$T/receipts" '[[r["number"], r["receipt"], r["passed"], r["commit"]] for r in d]')" = "[[1, \"$R1\", false, \"$RED\"], [2, \"$R2\", true, \"$GREEN\"]]" ] \
    || { WHY="program.receipts of the task does not keep the red run and the green run, each its own: $(first "$T/receipts.err" "$T/receipts")"; return 1; }
  passed "run 2 at ${GREEN:0:12}: done command passed; both receipts kept"
  # ONE COMMIT PAST the green head: refused; then the branch goes back to the green head
  printf '%s\n' "one more line" >> "$WT/README"; g add README && g commit -q -m "one past the green run" || { WHY="the commit past the green head was not made"; return 1; }
  PAST=$(g rev-parse HEAD)
  refused "$PAST" "a head one commit past the green run" || return 1
  g reset -q --hard "$GREEN" || { WHY="the branch does not go back to the green head"; return 1; }
  # GREEN lands, and its record names the receipt
  hand_in "$GREEN" || return 1
  call "$T/land" program.land "$(LAND_ARGS)" || { WHY="program.land of the green head was refused: $(first "$T/land.err" "$T/land")"; return 1; }
  [ "$(field "$T/land" 'd["receipt"]')" = "$R2" ] || { WHY="program.land of the green head does not name the green run's receipt $R2: $(first "$T/land")"; return 1; }
  local i reads="" commit at
  for i in $(seq 1 90); do
    call "$T/landing" program.landing "\"$TASK\""; reads=$(field "$T/landing" 'd["reads"]')
    [ -n "$reads" ] && [ "$reads" != landing ] && break; sleep 1
  done
  commit=$(field "$T/landing" 'd["commit"]')
  [ "$reads" = landed ] && [[ "$commit" =~ ^[0-9a-f]{40}$ ]] && [ "$(field "$T/landing" 'd["receipt"]')" = "$R2" ] && [ "$(field "$T/landing" 'd["head"]')" = "$GREEN" ] \
    || { WHY="the landing of the green head does not read landed with a commit and the green run's receipt $R2: $(first "$T/landing.err" "$T/landing")"; return 1; }
  at=$(git --git-dir="$REMOTE" rev-parse main); [ "$at" = "$commit" ] || { WHY="the remote holds main at $at, not the landed commit $commit"; return 1; }
  passed "the green head landed at ${commit:0:12} naming receipt ${R2:0:12}"
  # row_run.sh, with the same program, stays green
  M1_PROGRAM="$M1_PROGRAM" bash "$HERE/row_run.sh" "${KEEP_FLAG[@]}" > "$T/row_run.out" 2>&1
  grep -q '^row-run green' "$T/row_run.out" || { WHY="row_run.sh is not green: $(grep -m1 '^row-run' "$T/row_run.out" | cut -c1-300)"; return 1; }
  WHY="task ${TASK:0:12}: run 1 at ${RED:0:12} exited 7 with the expected line and was no pass; its landing and that of ${PAST:0:12}, one commit past the green run, were refused by program.no_passed_run; run 2 at ${GREEN:0:12} passed as its own receipt ${R2:0:12}; the green head landed at ${commit:0:12} and its record names that receipt; row_run.sh green"
}

WHY=""
if receipt_check; then echo "run_receipt: green ($WHY)"; exit 0; fi
echo "run_receipt: red (${WHY:-no answer})"; exit 1
