#!/usr/bin/env bash
# steps_read_true.sh: STEPS 6 AND 7 OF M2 READ WHAT THE AGENT SAID AND THE VAULT THEY MADE (row m2-steps-read-true; findings
# M2-34, M2-35 and M2-36 of the batch read of M2).
#   [M1_PROGRAM=<oneiron>] [M1_HOST_B=<ssh name>] bash tools/m2/steps_read_true.sh
# With no M1_PROGRAM, the program of this tree is built as tools/m2/rehearsals_true.sh builds it. It checks, in order:
# 1. the three findings' booked checks, copied unchanged into tools/review/test_m2_kit_evidence.py, pass as written:
#    Kit.test_step7_distinguishes_changed_turn_content_between_machines (M2-34: step 7's same turn on B is the same words
#    of what the lead said, not only its id and the notes it names), Kit.test_step7_uses_the_company_trial_not_an_inherited_lane_vault
#    (M2-35: an M2_VAULT of the caller's does not name step 7's vault) and
#    Kit.test_step6_requires_agent_message_not_just_its_id_and_envelope (M2-36: step 6 counts a message BY the agent that
#    says done, not the agent's id and the word anywhere in the read);
# 2. M2's step 6 (tools/m2/step6.sh, its own vault on A and on B, the model of our own) and step 7 (tools/m2/step7.sh, the
#    trial vault of ja-ocr that stands, read through the company's keyed door) each print their green line, with the
#    assertions this row added. They run only while this check holds the model's lock (flock -n on
#    ${M1_MODEL_LOCK:-/tmp/oneiron-m1-model.lock}, the lane's direction line 2): it never waits for it; held by another, the
#    two steps are not measured and the line is red and says so.
# One line: "steps_read_true: green (...)" or "steps_read_true: red (<the first answer not expected>)"; each step's lines
# are kept in a folder named in the line. Exit 0 green, 1 red, 2 usage.
set -uo pipefail
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
ROOT=$(cd "$HERE/../.." && pwd)
# shellcheck source=../m1/lib.sh
. "$ROOT/tools/m1/lib.sh"
[ $# -eq 0 ] || { sed -n '2,${/^#/!q;p}' "$0"; exit 2; }
exec < /dev/null
m1_config
M1_PROGRAM=${M1_PROGRAM:-}; M1_NODE=${M1_NODE:-}
case "$M1_PROGRAM" in ""|/*) ;; *) M1_PROGRAM=$PWD/$M1_PROGRAM ;; esac
case "$M1_NODE" in ""|/*) ;; *) M1_NODE=$PWD/$M1_NODE ;; esac
LOCK=${M1_MODEL_LOCK:-/tmp/oneiron-m1-model.lock}
T=$(mktemp -d /tmp/m2-steps-read-true.XXXXXX)
WHY=""

# booked: the findings' three checks, as booked
booked() {
  local t
  for t in Kit.test_step7_distinguishes_changed_turn_content_between_machines Kit.test_step7_uses_the_company_trial_not_an_inherited_lane_vault Kit.test_step6_requires_agent_message_not_just_its_id_and_envelope; do
    ( cd "$ROOT" && timeout 120 python3 -IB tools/review/test_m2_kit_evidence.py "$t" ) > "$T/$t.log" 2>&1 \
      || { WHY="the booked check $t is red: $(grep -m1 -E 'Error|assert|FAIL' "$T/$t.log" | cut -c1-250)"; return 1; }
  done
}

build() {
  [ -z "$M1_PROGRAM" ] || return 0
  local pkg="" bin=""
  read -r pkg bin < <(python3 -I -c 'import sys, tomllib; t = tomllib.load(open(sys.argv[1], "rb")); p = t["package"]["name"]; b = [x.get("name", p) for x in t.get("bin", [])]; print(p, b[0] if b else p)' "$ROOT/hosts/home/Cargo.toml" 2>/dev/null)
  [ -n "$pkg" ] || { WHY="no M1_PROGRAM, and this tree has no program of hosts/home to build"; return 1; }
  ( cd "$ROOT" && PATH=$HOME/.cargo/bin:$PATH && cargo build -q -p host-node && cargo build -q -p "$pkg" ) > "$T/build.log" 2>&1 \
    || { WHY="the program of this tree does not build: $(grep -m1 -E '^error' "$T/build.log" | cut -c1-200)"; return 1; }
  M1_PROGRAM=$ROOT/target/debug/$bin; M1_NODE=${M1_NODE:-$ROOT/target/debug/host-node}
  [ -x "$M1_PROGRAM" ] || { WHY="the build left no program target/debug/$bin"; return 1; }
}

# step <n>: tools/m2/step<n>.sh as tools/m2/move_in.sh runs it, to its one green line (the lock's descriptor not handed on)
GREENS=""
step() {
  local n=$1 out=$T/step$1.out line secs t0=$SECONDS
  ( cd "$ROOT" && M1_PROGRAM=$M1_PROGRAM M1_NODE=$M1_NODE M1_HOST_B=$M1_HOST_B M1_CONFIG=$M1_CONF_FILE \
      M1_MODEL_SERVER=$M1_MODEL_SERVER M1_MODEL_ID=$M1_MODEL_ID timeout -k 30 "${M2_STEP_SECS:-3600}" bash "$HERE/step$n.sh" 9>&- ) > "$out" 2> "$out.err"
  line=$(grep -m1 -E "^step $n (green|red)" "$out")
  secs=$((SECONDS - t0))
  [[ "$line" == "step $n green:"* ]] || { WHY="tools/m2/step$n.sh: ${line:-no step line ($(tail -c 250 "$out.err" "$out" | tr '\n' ' '))}"; WHY=${WHY:0:900}; return 1; }
  GREENS="${GREENS:+$GREENS; }$(cut -c1-700 <<< "$line") (${secs} s)"
}

check() {
  booked || return 1
  build || return 1
  exec 9>> "$LOCK" || { WHY="the model's lock $LOCK does not open"; return 1; }
  flock -n 9 || { WHY="steps 6 and 7 not measured: the model's lock $LOCK is held by another run (flock -n), and this check does not wait for it"; return 1; }
  step 6 && step 7; local rc=$?
  flock -u 9; exec 9>&-
  [ "$rc" = 0 ] || return 1
  WHY="the booked checks of M2-34, M2-35 and M2-36 pass as written; under the model's lock: $GREENS"
}

if check; then echo "steps_read_true: green ($WHY; the lines in $T)"; exit 0; else echo "steps_read_true: red ($WHY; the lines in $T)"; exit 1; fi
