#!/usr/bin/env bash
# team4_receipt_bound_to_required_test.sh: THE LANDING MOVES A BRANCH ONLY ON A FENCED PASS OF THE TASK'S REQUIRED TEST
# (row bind-landing-receipt-to-the-required-test; TEAM4-06 of the fourth read). Its OWN scratch vault on A (this
# machine) and B (a second host on this machine; no ssh), one builder attached as the lane attaches one, a small git
# repository and a bare scratch remote of its own beside it (never a public remote), no unit, no lane or trial folder,
# no key printed. One row is imported whose brief names the required test 'sh test.sh' expecting 'bound: ok'; the
# builder takes it, commits row/bound and hands that head in once. Then:
#   1. other     its only pass is a fenced run of ANOTHER command at the handed-in head ('echo ready', expecting
#                'ready'): program.land is refused by name, program.not_the_required_test, the hand-in still reads
#                handed-in and the remote's main does not move;
#   2. required  after a fenced pass of the required test at the same head, the SAME hand-in lands: it reads landed,
#                names that run's receipt, and the remote's main is its commit.
#   [M1_PROGRAM=<oneiron>] bash tools/m2/team4_receipt_bound_to_required_test.sh [--keep]
# One line a case, "case <n> <name>: green (...)"; or one line "team4 receipt bound: red, <the first answer not
# expected>". Exit 0 green, 1 red, 2 usage (an argument other than --keep).
set -uo pipefail
here=$(cd "$(dirname "$0")" && pwd)
eval "$(sed -e '/^team_claim_dep() {/,$d' -e "s|^HERE=.*|HERE=$here|" "$here/team_claim_dep.sh")"
# the vault's own setup is kept, not printed: one line a case
passed() { M1_ENROL="${M1_ENROL:+$M1_ENROL; }$1"; }
red() { echo "team4 receipt bound: red, $1"; exit 1; }
case "${1:-}" in "") ;; --keep) M1_KEEP=1 ;; *) sed -n '2,/^[^#]/{/^#/p}' "$0"; exit 2 ;; esac
export GIT_ALLOW_PROTOCOL=file
build || red "$WHY"
need_a && need_pack tasks && need_pack program && need_b || red "$WHY"
PA=$M1_PROGRAM; DOOR_A=$T/a.keys/door; PB=$TB/o; DOOR_B=$TB/b.keys/door; FA=$T; SEAT_A=$T/a.seat; SEAT_B=$TB/b.seat
lane_builder b1 2> "$T/attach.err" || red "the builder was not attached: $WHY $(first "$T/attach.err")"
b=b1
DONE_CMD="sh test.sh"; EXPECT="bound: ok"

# THE ROW: its brief's done_means is the required test
printf '%s\n' "[{\"id\":\"bound\",\"piece\":\"the landing takes only the required test's pass\",\"done\":\"$DONE_CMD\",\"expect\":\"$EXPECT\",\"state\":\"open\"}]" > "$T/input"
lane_import b1 "$T/input" || red "the import of the row: $WHY"
task=$(task_of bound); [ -n "$task" ] || red "the import recorded no task for the row: $(first "$FA/imported")"

repo=$T/repo; remote=$T/remote.git
(
  git init -q --bare "$remote" && git init -q -b main "$repo" && cd "$repo" && git config user.name fixture && git config user.email fixture@example.invalid \
    && git config commit.gpgsign false && printf 'the base\n' > README && git add README && git commit -qm base && git push -q "$remote" main \
    && git checkout -qb row/bound main && printf 'echo "%s"\n' "$EXPECT" > test.sh && printf 'bound\n' > bound.txt \
    && git add test.sh bound.txt && git commit -qm "bound: the work and its test" && git checkout -q main
) > "$T/repo.log" 2>&1 || red "the check's repository was not made: $(first "$T/repo.log")"
wt=$T/wt-bound
git -C "$repo" worktree add -q --detach "$wt" row/bound > "$T/wt.log" 2>&1 || red "no worktree of row/bound: $(first "$T/wt.log")"
head=$(git -C "$wt" rev-parse HEAD)
at_remote() { git --git-dir="$remote" rev-parse main 2> /dev/null; }
c0=$(at_remote)

sc() { as_builder "$b" call "$1" --place "$TABLE" "$2" > "$T/res" 2> "$T/res.err" && [ "$(jget "$T/res" answer)" = done ]; }
# out <file> <field>: a field of the answer's output (the call's own "receipt" is the Gate's, not the run's)
out() { python3 -I -c 'import json, sys; d = json.load(open(sys.argv[1])); d = d.get("output", d); v = d.get(sys.argv[2]); print("" if v is None else v)' "$@" 2> /dev/null; }
js() { python3 -I -c 'import json, sys; it = iter(sys.argv[1:]); print(json.dumps({k: v for k, v in zip(it, it)}))' "$@"; }
# ran <command> <expect>: b1's program.run under the row's task at the handed-in head, read until it ended; it passed
# there, behind a fence; RECEIPT and FENCE are its receipt and fence
ran() {
  local i
  sc program.run "$(python3 -I -c 'import json, sys; print(json.dumps({"work": sys.argv[1], "worktree": sys.argv[2], "command": sys.argv[3], "expect": sys.argv[4], "env": []}))' "$task" "$wt" "$1" "$2")" \
    || red "b1's program.run of '$1': $(first "$T/res.err" "$T/res")"
  for i in $(seq 1 150); do sc program.read "\"$task\"" && [ "$(jget "$T/res" state)" = Ended ] && break; sleep .2; done
  RECEIPT=$(out "$T/res" receipt); FENCE=$(out "$T/res" fence)
  [ "$(jget "$T/res" passed)" = true ] && [ "$(jget "$T/res" commit)" = "$head" ] && [ -n "$FENCE" ] && [ -n "$RECEIPT" ] \
    || red "b1's run of '$1' did not pass behind a fence at ${head:0:10}: $(first "$T/res")"
}

sc tasks.take "$(js task "$task")" || red "b1's take of the row: $(first "$T/res.err" "$T/res")"
ran "echo ready" "ready"; other=$RECEIPT; other_fence=$FENCE
sc program.hand_in "$(js work "$task" repo "$repo" branch row/bound head "$head")" && [ "$(jget "$T/res" reads)" = handed-in ] \
  || red "b1's hand-in of row/bound: $(first "$T/res.err" "$T/res")"

# 1. OTHER: the only pass is of another command: refused by name, nothing moves
LAND=$(js work "$task" target main remote "$remote" private "")
if sc program.land "$LAND"; then red "the landing of a hand-in whose only pass is of another command was taken: $(first "$T/res")"; fi
cp "$T/res" "$T/land1"; cp "$T/res.err" "$T/land1.err"
grep -qF program.not_the_required_test "$T/land1" "$T/land1.err" \
  || red "the landing on another command's pass was not refused program.not_the_required_test: $(first "$T/land1.err" "$T/land1")"
grep -qF "$DONE_CMD" "$T/land1" "$T/land1.err" || red "the refusal does not name the required test '$DONE_CMD': $(first "$T/land1.err" "$T/land1")"
sleep "${M1_TURN_SECS:-2}"
[ "$(at_remote)" = "$c0" ] || red "after the refused landing the remote holds main at $(at_remote), not ${c0:0:10}: the branch moved"
sc program.landing "\"$task\"" && [ "$(jget "$T/res" reads)" = handed-in ] || red "after the refused landing the hand-in does not read handed-in: $(first "$T/res.err" "$T/res")"
echo "case 1 other: green (the only pass at ${head:0:10}, run ${other:0:12} of 'echo ready' behind $other_fence, is not the brief's '$DONE_CMD' expecting '$EXPECT': program.land refused program.not_the_required_test; the hand-in reads handed-in; the remote stays at ${c0:0:10})"

# 2. REQUIRED: after a fenced pass of the required test, the same hand-in lands
ran "$DONE_CMD" "$EXPECT"; required=$RECEIPT
sc program.land "$LAND" || red "the landing after a pass of the required test was refused: $(first "$T/res.err" "$T/res")"
for i in $(seq 1 90); do
  sc program.landing "\"$task\"" && cp "$T/res" "$T/landing"; reads=$(jget "$T/res" reads)
  [ -n "$reads" ] && [ "$reads" != landing ] && break; sleep 1
done
[ "$(jget "$T/landing" reads)" = landed ] || red "the hand-in does not read landed after a pass of the required test: $(first "$T/landing")"
commit=$(out "$T/landing" commit); taken=$(out "$T/landing" receipt)
[ "$taken" = "$required" ] || red "the landing took the receipt ${taken:-none}, not the required test's run $required"
[ -n "$commit" ] && [ "$(at_remote)" = "$commit" ] || red "the remote holds main at $(at_remote), not the landed ${commit:-commit}"
git --git-dir="$remote" show main:bound.txt 2> /dev/null | grep -qx bound || red "the remote's main does not hold row/bound's change"
echo "case 2 required: green (after run ${required:0:12} of '$DONE_CMD' expecting '$EXPECT' passed behind $FENCE at ${head:0:10}, the same hand-in landed on that receipt; the remote moved ${c0:0:10} -> ${commit:0:10})"
