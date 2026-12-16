#!/usr/bin/env bash
# code_mode_start.sh: A CODE-MODE START RUNS IN THE FENCED RUNNER INSTEAD OF BEING REFUSED (row m3-code-mode-start-runs;
# M3 piece 2). Host A is the machine it runs on; it needs no second host.
#   [M1_PROGRAM=<oneiron>] bash tools/m3/code_mode_start.sh [--keep]
# With no M1_PROGRAM, the program of this tree is built as tools/m3/sandbox_run.sh builds it. It runs alone, in its own
# vault on A by tools/m1/lib.sh, and stops its host. It touches no trial vault. The host admits the sandbox runner's
# Landlock fence for code mode's guests (python3 behind host.fence.linux_landlock_run with a run's folder of its own,
# proved at the host's start, else no runner). The cases, one line each:
#   1. a start runs inside the fence: the Owner installs codemode, turns codemode.outside_code.review off for this
#      scratch vault (the program comes through the door) and calls codemode.execute with a small program this
#      script makes (it prints two lines); the run answers Finished with the program's output, and the host's log says
#      its runner is python3 behind host.fence.linux_landlock_run;
#   2. its receipt (state and last line) is a row: codemode.status reads the run Finished, and codemode.result.read
#      reads its output back from the run's result row;
#   3. a start with no fence admitted (the host run with --code-fence none) is refused by name (gate.not_available_here:
#      the host handed no runner), and no run is Finished.
# The last line: "code mode start: green (...)" or "code mode start: red (<the first answer not expected>)". --keep
# leaves the host's folder. Exit 0 green, 1 red, 2 usage.
# M3 piece: 2
set -uo pipefail
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
ROOT=$(cd "$HERE/../.." && pwd)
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
M1_HOST_B=""
M1_PROGRAM=${M1_PROGRAM:-}
case "$M1_PROGRAM" in ""|/*) ;; *) M1_PROGRAM=$PWD/$M1_PROGRAM ;; esac
T=$(mktemp -d /tmp/m3-code-mode-start.XXXXXX)
trap m1_cleanup EXIT

# build: M1_PROGRAM, the program of this tree, when none is named
build() {
  [ -z "$M1_PROGRAM" ] || return 0
  local pkg="" bin=""
  read -r pkg bin < <(python3 -I -c 'import sys, tomllib; t = tomllib.load(open(sys.argv[1], "rb")); p = t["package"]["name"]; b = [x.get("name", p) for x in t.get("bin", [])]; print(p, b[0] if b else p)' "$ROOT/hosts/home/Cargo.toml" 2>/dev/null)
  [ -n "$pkg" ] || { WHY="no M1_PROGRAM, and this tree has no program of hosts/home to build"; return 1; }
  ( cd "$ROOT" && PATH=$HOME/.cargo/bin:$PATH && cargo build -q -p "$pkg" ) > "$T/build.log" 2>&1 \
    || { WHY="the program of this tree does not build: $(grep -m1 -E '^error' "$T/build.log" | cut -c1-200)"; return 1; }
  M1_PROGRAM=$ROOT/target/debug/$bin
  [ -x "$M1_PROGRAM" ] || { WHY="the build left no program target/debug/$bin"; return 1; }
}

PROGRAM='print("a start inside the fence")
print("counted", len([1, 2, 3]), "inside")'
EXECUTE=$(python3 -I -c 'import json, sys; print(json.dumps({"code": sys.argv[1], "input": [], "imports": ["print", "len"], "source": "Vault", "framed": [], "language": "python"}))' "$PROGRAM")
LAST="counted 3 inside"
RUN_ID=""
# py <file> <expression of d, the answer unwrapped>: one value of an answer
py() { unwrap < "$1" | python3 -I -c 'import json, sys; d = json.load(sys.stdin); print(eval(sys.argv[1]))' "$2" 2>/dev/null; }

case_inside() {
  need_a && need_pack codemode || return 1
  grep -q "^code runner: python3 behind host.fence.linux_landlock_run" "$T/a.run.log" \
    || { WHY="the host admitted no fenced runner: $(grep -m1 '^code runner' "$T/a.run.log" || first "$T/a.run.log")"; return 1; }
  # The program comes through the door, not from a record of the Owner's hand: the Owner turns the review off for
  # his own scratch vault (setting.set, his own act), else the run waits on a reviewer and no guest starts.
  ask "setting.set of codemode.outside_code.review to false on A" "$T/review" oa call setting.set \
    '{"key":"codemode.outside_code.review","place":"Vault","value":{"Bool":false}}' || return 1
  [ "$(jget "$T/review" answer)" = done ] || { WHY="setting.set of codemode.outside_code.review did not answer done: $(first "$T/review")"; return 1; }
  ask "codemode.execute on A" "$T/exec" oa call codemode.execute --place "$PLACE" "$EXECUTE" || return 1
  local state output
  state=$(py "$T/exec" 'json.dumps(d["state"])'); output=$(py "$T/exec" 'bytes(d["output"]).decode()')
  RUN_ID=$(py "$T/exec" 'json.dumps(d["run"])')
  [ "$state" = '"Finished"' ] || { WHY="the start did not finish: state $state: $(first "$T/exec")"; return 1; }
  [ "$(printf '%s\n' "$output" | tail -1)" = "$LAST" ] || { WHY="the program's output is not its two lines: $(first "$T/exec")"; return 1; }
  echo "case 1, a start inside the fence: green (behind host.fence.linux_landlock_run; Finished, last line: $LAST)"
}

case_row() {
  ask "codemode.status on A" "$T/status" oa call codemode.status --place "$PLACE" "{\"run\":$RUN_ID}" || return 1
  local state back
  state=$(py "$T/status" 'json.dumps(d["state"])')
  [ "$state" = '"Finished"' ] || { WHY="codemode.status does not read the run Finished: $(first "$T/status")"; return 1; }
  ask "codemode.result.read on A" "$T/result" oa call codemode.result.read --place "$PLACE" "{\"run\":$RUN_ID,\"from\":0,\"len\":4096}" || return 1
  back=$(unwrap < "$T/result" | python3 -I -c 'import json, sys
d = json.load(sys.stdin)
b = next((v for v in d.values() if isinstance(v, list)), []) if isinstance(d, dict) else d
print(bytes(b).decode())' 2>/dev/null)
  [ "$(printf '%s\n' "$back" | tail -1)" = "$LAST" ] || { WHY="the run's result row read back does not hold the output: $(first "$T/result")"; return 1; }
  echo "case 2, the receipt is a row: green (codemode.status: Finished; codemode.result.read reads back: $LAST)"
}

case_no_fence() {
  stop_a; start_a --code-fence none || return 1
  grep -q "^code runner: none" "$T/a.run.log" || { WHY="the host run with --code-fence none did not say it hands no runner: $(first "$T/a.run.log")"; return 1; }
  oa call codemode.execute --place "$PLACE" "$EXECUTE" > "$T/bare" 2> "$T/bare.err" \
    && { WHY="a start with no fence admitted was not refused: $(first "$T/bare")"; return 1; }
  grep -q "gate.not_available_here" "$T/bare" "$T/bare.err" \
    || { WHY="a start with no fence admitted was not refused gate.not_available_here: $(first "$T/bare.err" "$T/bare")"; return 1; }
  echo "case 3, a start with no fence admitted: refused (gate.not_available_here; the host handed no runner)"
}

code_mode_start() {
  build || return 1
  case_inside && case_row && case_no_fence
}

if code_mode_start; then echo "code mode start: green (a start ran inside the fence with its receipt as a row; a start with no fence admitted was refused by name)"; exit 0
else echo "code mode start: red (${WHY:-no answer})"; exit 1; fi
