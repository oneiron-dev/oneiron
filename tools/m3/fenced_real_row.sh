#!/usr/bin/env bash
# fenced_real_row.sh: A REAL ROW'S DONE COMMAND PASSES THROUGH THE FENCE OF A SEAT'S RUN (row
# fence-carries-real-done-command). Its OWN scratch vault on A (this machine) and B (a second host on this machine; no
# ssh, never the second machine), one builder b1 attached as the lane attaches one, no model and never the lock of the M1 model
# server, no network from the fence, no unit, no lane or trial folder, no key printed. The repository is THIS tree's
# files (target aside) committed in a scratch repository; b1 takes a worktree of it through the git bridge.
#   admit     the Owner sets program.run.admit at the table's place (the vault's): the toolchain and cargo's home to
#             read, this tree's built programs to read, a target to write, a scratch folder as the run's own /tmp, and
#             local sockets; b1's own setting.set of it (asking for more) is refused;
#   cargo     b1's program.run of `cargo test -p leaf-temporal --offline` in its worktree runs behind the fence: the
#             receipt names host.fence.linux_landlock_run and the admitted set, and passes;
#   check     b1's program.run of tools/m2/sessions_recall_no_match.sh (a check that starts a vault of its own) runs
#             behind the fence: the receipt names the fence and the set, and passes;
#   stopped   b1's program.run of a done command that writes into cargo's home (read, not written) is stopped by the
#             fence: the file is not there, and the receipt names the fence and fails.
# With no M1_PROGRAM it builds this tree's program first (cargo).
#   [M1_PROGRAM=<oneiron>] bash tools/m3/fenced_real_row.sh [--keep]
# One line a case, then the last line: "fenced real row: green: cargo test of leaf-temporal passed behind <fence>, the
# check tools/m2/sessions_recall_no_match.sh passed behind it with a vault of its own, the write to <file> was stopped
# (...)" or "fenced real row: red, <first unexpected answer>"; exit 0, 1, 2 (an argument other than --keep: this usage).
set -uo pipefail
here=$(cd "$(dirname "$0")" && pwd); m2=$(cd "$here/../m2" && pwd)
eval "$(sed -e '/^team_claim_dep() {/,$d' -e "s|^HERE=.*|HERE=$m2|" "$m2/team_claim_dep.sh")"
red() { echo "fenced real row: red, $1"; exit 1; }
case "${1:-}" in "") ;; --keep) M1_KEEP=1 ;; *) sed -n '2,/^[^#]/{/^#/p}' "$0"; exit 2 ;; esac
export GIT_ALLOW_PROTOCOL=file
build || red "$WHY"
need_a && need_pack tasks && need_pack program && need_pack notes && need_pack talk && need_pack git && need_b || red "$WHY"
PA=$M1_PROGRAM; DOOR_A=$T/a.keys/door; PB=$TB/o; DOOR_B=$TB/b.keys/door; FA=$T; SEAT_A=$T/a.seat; SEAT_B=$TB/b.seat
lane_builder b1 || red "b1 was not attached: $WHY"
P1=$(person_of b1)
[ -n "$P1" ] || red "the builder has no person"
o() { oa call "$2" --place "$3" "$4" > "$T/$1" 2> "$T/$1.err"; }
b() { as_builder b1 call "$2" --place "$3" "$4" > "$T/$1" 2> "$T/$1.err"; }
isdone() { [ "$(jget "$T/$1" answer)" = done ]; }
js() { python3 -I -c 'import json, sys; it = iter(sys.argv[1:]); print(json.dumps({k: json.loads(v) for k, v in zip(it, it)}))' "$@"; }
q() { python3 -I -c 'import json, sys; print(json.dumps(sys.argv[1]))' "$1"; }
pairs() { python3 -I -c 'import json, sys; print(json.dumps([a.split("=", 1) for a in sys.argv[1:]]))' "$@"; }
field() { python3 -I -c '
import json, sys
d = json.load(open(sys.argv[1])); d = d["output"] if isinstance(d, dict) and "output" in d else d
r = eval(sys.argv[2], {"d": d})
print(r if isinstance(r, str) else json.dumps(r))' "$1" "$2" 2>/dev/null; }

# THE REPOSITORY: this tree's files (its build folder aside), one commit on main
repo=$T/repo
( mkdir -p "$repo" && tar -C "$ROOT" --exclude=./target --exclude=./.git -cf - . | tar -C "$repo" -xf - && cd "$repo" && git init -q -b main \
    && git config user.name owner && git config user.email owner@example.invalid && git config commit.gpgsign false \
    && git add -A && git commit -qm "this tree, for the fenced run" ) > "$T/repo.log" 2>&1 || red "the check's repository was not made: $(first "$T/repo.log")"
MAIN=$(git -C "$repo" rev-parse main)

# THE WORKTREE through the git bridge, b1's, given git.worktree by the Owner
ask "pack.list_verbs on A" "$T/verbs" oa call pack.list_verbs null || red "$WHY"
powers=$(python3 -I -c '
import json, sys
d = json.load(open(sys.argv[1])); verbs = d["output"] if isinstance(d, dict) and "output" in d else d
by = {v["name"]: v["power"] for v in verbs if isinstance(v, dict) and "name" in v and "power" in v}
print(json.dumps(sorted({by[n] for n in ["git.worktree", "git.worktree.read"]}), separators=(",", ":")))' "$T/verbs" 2> "$T/verbs.err") \
  || red "pack.list_verbs on A does not give git.worktree and git.worktree.read: $(first "$T/verbs.err" "$T/verbs")"
give='{"holder":{"kind":"Person","id":"@PERSON@"},"role":"member","powers":@POWERS@,"reach":"Vault","kind":"Ordinary","line_maxima":{},"widens":null}'
ask "grant.give of $powers to b1" "$T/give" oa call grant.give "$(fill "$give" PERSON "$P1" POWERS "$powers")" || red "$WHY"
wt=$T/wt
as_builder b1 call git.worktree "$(js repository "$(q "$repo")" branch '"row/fenced"' worktree "$(q "$wt")" base '"main"')" > "$T/wt.out" 2> "$T/wt.err" \
  || red "b1's git.worktree was refused: $(first "$T/wt.err" "$T/wt.out")"
st=""
for _ in $(seq 1 180); do
  as_builder b1 call git.worktree.read "$(q "$wt")" > "$T/wtr" 2> "$T/wtr.err"
  st=$(field "$T/wtr" 'd["state"]'); [ -n "$st" ] && [ "$st" != Making ] && break; sleep 1
done
[ "$st" = Made ] && [ "$(field "$T/wtr" 'd["commit"]')" = "$MAIN" ] || red "b1's worktree does not read Made at main's commit (last ${st:-none}): $(first "$T/wtr.err" "$T/wtr")"
echo "worktree: green (b1 took a worktree of this tree's repository through the git bridge, Made at ${MAIN:0:10})"

# ADMIT: the Owner's setting at the table's place; b1's own request for more is refused
S=$T/scratch; mkdir -p "$S/target" "$S/tmp"
TC=$(cd "$ROOT" && PATH=$HOME/.cargo/bin:$PATH rustc --print sysroot 2> "$T/tc.err") && [ -d "$TC/bin" ] || red "this tree's toolchain was not found: $(first "$T/tc.err")"
CH=${CARGO_HOME:-$HOME/.cargo}
ADMIT="read:$CH read:$(dirname "$TC") read:$(dirname "$PA") write:$S/target tmp:$S/tmp sockets:local"
ask "setting.set of program.run.admit by the Owner" "$T/admit" oa call setting.set "$(js key '"program.run.admit"' place '"Vault"' value "{\"Text\":$(q "$ADMIT")}")" \
  && isdone admit || red "the Owner's setting.set of program.run.admit: ${WHY:-$(first "$T/admit")}"
as_builder b1 call setting.set "$(js key '"program.run.admit"' place '"Vault"' value '{"Text":"write:/"}')" > "$T/seat-admit" 2> "$T/seat-admit.err"
isdone seat-admit && red "b1's own setting.set of program.run.admit (write:/) was taken: $(first "$T/seat-admit")"
SEAT_REFUSED=$(cat "$T/seat-admit" "$T/seat-admit.err" | grep -o '"word":"[^"]*"\|^[a-z_]*\.[a-z_]*:' | head -1)
echo "admit: green (the Owner set program.run.admit at the table's place: $ADMIT; b1's own setting.set of it was refused ${SEAT_REFUSED:-by name})"

# run <name> <command> <expect> <pairs...>: b1's program.run in its worktree, read until it ended
run() {
  local name=$1 command=$2 expect=$3 i; shift 3
  b "run.$name" program.run "$TABLE" "$(js work "$(q "fenced-$name")" worktree "$(q "$wt")" command "$(q "$command")" expect "$(q "$expect")" env "$(pairs "$@")")" && isdone "run.$name" \
    || { WHY="b1's program.run of $name: $(first "$T/run.$name.err" "$T/run.$name")"; return 1; }
  for i in $(seq 1 1200); do b "read.$name" program.read "$TABLE" "$(q "fenced-$name")" && [ "$(jget "$T/read.$name" state)" = Ended ] && return 0; sleep .5; done
  WHY="b1's run of $name did not end in 600 s: $(first "$T/read.$name")"; return 1
}
receipt() { field "$T/read.$1" '"fence %s, admitted %s, exit %s, passed %s, last line: %s" % (d.get("fence"), d.get("admitted"), d.get("exit"), d.get("passed"), d.get("last"))'; }
FENCE=host.fence.linux_landlock_run
fenced_with_set() { [ "$(field "$T/read.$1" 'd.get("fence")')" = "$FENCE" ] && [ "$(field "$T/read.$1" 'd.get("admitted")')" = "$ADMIT" ]; }
base=("PATH=$TC/bin:/usr/bin:/bin" "LD_LIBRARY_PATH=$TC/lib" "HOME=/tmp" "TMPDIR=/tmp")

# CARGO: one small crate's tests, offline, behind the fence
CRATE=leaf-temporal
cargo_cmd="cargo test -p $CRATE --offline > /tmp/cargo-test.log 2>&1; rc=\$?; grep '^test result' /tmp/cargo-test.log | tail -1 | sed 's/; finished in .*//'; exit \$rc"
run cargo "$cargo_cmd" "test result: ok. 20 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out" "${base[@]}" "CARGO_HOME=$CH" "CARGO_TARGET_DIR=$S/target" CARGO_BUILD_JOBS=4 CARGO_TERM_COLOR=never || red "$WHY"
RC=$(receipt cargo)
[ "$(jget "$T/read.cargo" passed)" = true ] && fenced_with_set cargo && [ "$(jget "$T/read.cargo" commit)" = "$MAIN" ] \
  || red "cargo test of $CRATE did not pass behind the fence with the admitted set: ${RC:-no receipt}: $(first "$T/read.cargo")"
echo "cargo: green (b1's run of 'cargo test -p $CRATE --offline' at ${MAIN:0:10}: $RC)"

# CHECK: one existing check that starts a vault of its own, behind the fence
CHECK=tools/m2/sessions_recall_no_match.sh
run check "bash $CHECK" "the start read headers alone: no 64-turn body transfer" "${base[@]}" "M1_PROGRAM=$PA" || red "$WHY"
RK=$(receipt check)
[ "$(jget "$T/read.check" passed)" = true ] && fenced_with_set check || red "$CHECK did not pass behind the fence with the admitted set: ${RK:-no receipt}: $(first "$T/read.check")"
echo "check: green (b1's run of '$CHECK', a vault of its own: $RK)"

# STOPPED: a done command that writes outside its worktree and its scratch (into cargo's home, read and not written)
ESCAPE=$CH/fenced-real-row-escape-$(basename "$T")
run stopped "echo escaped > '$ESCAPE' && echo 'wrote outside'" "wrote outside" "${base[@]}" || red "$WHY"
RS=$(receipt stopped)
[ ! -e "$ESCAPE" ] || { rm -f "$ESCAPE"; red "the fence let the write to $ESCAPE through: $RS"; }
[ "$(jget "$T/read.stopped" passed)" = false ] && fenced_with_set stopped && [ "$(field "$T/read.stopped" 'd.get("exit")')" != 0 ] \
  || red "the write outside did not fail behind the fence: ${RS:-no receipt}: $(first "$T/read.stopped")"
echo "stopped: green (b1's run of a write to $ESCAPE: no file there; $RS)"

echo "fenced real row: green: cargo test of $CRATE passed behind $FENCE ($(field "$T/read.cargo" 'd.get("last")')), the check $CHECK passed behind it with a vault of its own, the write to $ESCAPE was stopped (its receipt failed: $(field "$T/read.stopped" 'd.get("last")')); admitted by the Owner at the table's place: $ADMIT"
