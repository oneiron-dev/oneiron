#!/usr/bin/env bash
# pass_deadline.sh: A PASS TOLD WITH A DEADLINE IS NOT GIVEN UP BY THE GATE'S SHORTER WAIT (row gate-wait-deadline; q31
# and q32: a Dreamer pass told with a deadline of 900 s was given up at 600 s by gate.awaited_send_wait_ms at its default).
#   [M1_PROGRAM=<oneiron>] [M2_DEADLINE_HOLD_SECS=630] bash tools/m2/pass_deadline.sh [--keep]
# With no M1_PROGRAM, the program of this tree is built as M1's grader builds it (host-node, then the program of
# hosts/home). It runs alone on this machine and touches no trial vault and no model server of ours: the model server
# is the check's own (tools/m2/held_model.py on the loopback, no model: it holds its one fixed sentence 630 s).
# Two passes, each in a vault of its own (tools/m1/lib.sh) with its own held server, at the same time, and
# gate.awaited_send_wait_ms left at its default in both (read back: 600000):
#   stated  the Owner states the Dreamer's deadline as 900 s (setting.set of dreamer.wake.wrap_after_ms, as M1's
#           step 5 states it) and tells one pass: it must end done after the held answer, past 600 s, with its
#           dreamer.note read back and the server asked once.
#   none    no deadline is stated (the vault's own values) and one pass is told: the Setting rules as before, the pass
#           is given up (refused with the model call's word) about 600 s after it was told, before the server answers.
# One line: "pass deadline: green (...)" or "pass deadline: red (<the first answer not expected>)". --keep leaves the
# vaults' folders. Exit 0 green, 1 red, 2 usage. It takes about eleven minutes.
set -uo pipefail
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
ROOT=$(cd "$HERE/../.." && pwd)
# shellcheck source=../m1/lib.sh
. "$ROOT/tools/m1/lib.sh"
CASE=""
while [ $# -gt 0 ]; do
  case "$1" in
    --keep) M1_KEEP=1; shift ;;
    --case) CASE=${2:-}; shift 2 ;;
    *) sed -n '2,${/^#/!q;p}' "$0"; exit 2 ;;
  esac
done
exec < /dev/null
m1_config
# the check is this machine's alone: no second host, and the model server is its own
M1_HOST_B=""; M1_MODEL_SERVER=""; M1_MODEL_ID=""
M1_PROGRAM=${M1_PROGRAM:-}
case "$M1_PROGRAM" in ""|/*) ;; *) M1_PROGRAM=$PWD/$M1_PROGRAM ;; esac
HOLD=${M2_DEADLINE_HOLD_SECS:-630}
[[ "$HOLD" =~ ^[0-9]+$ ]] || { echo "pass deadline: red (M2_DEADLINE_HOLD_SECS is not a whole number of seconds: '$HOLD')"; exit 1; }
WRAP_KEY=dreamer.wake.wrap_after_ms
WRAP_SET='{"key":"dreamer.wake.wrap_after_ms","place":"Vault","value":{"Int":@MS@}}'
WAIT_KEY=gate.awaited_send_wait_ms
STATED_MS=900000

# build: M1_PROGRAM, the program of this tree (as tools/m2/idle.sh builds it), when none is named
build() {
  [ -z "$M1_PROGRAM" ] || return 0
  local pkg="" bin=""
  read -r pkg bin < <(python3 -I -c 'import sys, tomllib; t = tomllib.load(open(sys.argv[1], "rb")); p = t["package"]["name"]; b = [x.get("name", p) for x in t.get("bin", [])]; print(p, b[0] if b else p)' "$ROOT/hosts/home/Cargo.toml" 2>/dev/null)
  [ -n "$pkg" ] || { WHY="no M1_PROGRAM, and this tree has no program of hosts/home to build"; return 1; }
  ( cd "$ROOT" && PATH=$HOME/.cargo/bin:$PATH && cargo build -q -p host-node && cargo build -q -p "$pkg" ) > "$T/build.log" 2>&1 \
    || { WHY="the program of this tree does not build: $(grep -m1 -E '^error' "$T/build.log" | cut -c1-200)"; return 1; }
  M1_PROGRAM=$ROOT/target/debug/$bin
  [ -x "$M1_PROGRAM" ] || { WHY="the build left no program target/debug/$bin"; return 1; }
}

# ---- one pass in its own vault (--case stated | none): prints "ok <what happened>" or "red <why>"
MODEL_PID=""
start_held_model() {
  python3 -I "$HERE/held_model.py" "$T/model.record" "$HOLD" > "$T/model.log" 2>&1 & MODEL_PID=$!
  local i port=""
  for i in $(seq 1 40); do
    port=$(awk '$1 == "port" { print $2; exit }' "$T/model.record" 2>/dev/null)
    [ -n "$port" ] && break
    kill -0 "$MODEL_PID" 2>/dev/null || break; sleep 0.5
  done
  [ -n "$port" ] || { WHY="the check's own held model server (tools/m2/held_model.py) did not start and name its port in 20 s: $(first "$T/model.log")"; return 1; }
  M1_MODEL_SERVER=127.0.0.1:$port; M1_MODEL_ID=Qwen4-35B-A3B
}
answered() { grep -q '^answer ' "$T/model.record" 2>/dev/null; }
one_pass() {
  start_held_model || return 1
  local p; need_a || return 1; for p in notes model wire_chat dreamer; do need_pack "$p" || return 1; done
  if [ "$CASE" = stated ]; then
    ask "setting.set of $WRAP_KEY to $STATED_MS" "$T/mw" oa call setting.set "$(fill "$WRAP_SET" MS "$STATED_MS")" || return 1
    [ "$(jget "$T/mw" answer)" = done ] || { WHY="setting.set of $WRAP_KEY to $STATED_MS, the Owner's own act, did not answer done: $(first "$T/mw")"; return 1; }
  fi
  ask "setting.read of $WRAP_KEY" "$T/mwr" oa call setting.read "\"$WRAP_KEY\"" || return 1
  local wrap_ms; wrap_ms=$(deadline_ms "$T/mwr") || { WHY="setting.read of $WRAP_KEY gave no whole number: $(first "$T/mwr")"; return 1; }
  ask "setting.read of $WAIT_KEY" "$T/mgr" oa call setting.read "\"$WAIT_KEY\"" || return 1
  local wait_ms; wait_ms=$(jget "$T/mgr" value | tr -dc '0-9')
  [ "$wait_ms" = 600000 ] || { WHY="$WAIT_KEY, which this check never sets, does not read 600000 in the vault of its own: $(first "$T/mgr")"; return 1; }
  if [ "$CASE" = stated ]; then
    [ "$wrap_ms" = "$STATED_MS" ] || { WHY="$WRAP_KEY reads '$wrap_ms' after setting.set of $STATED_MS: $(first "$T/mwr")"; return 1; }
  else
    [ -z "$wrap_ms" ] || [ "$wrap_ms" -le "$wait_ms" ] || { WHY="with no deadline stated, $WRAP_KEY reads '$wrap_ms', which is not at or under $WAIT_KEY $wait_ms: $(first "$T/mwr")"; return 1; }
  fi
  ask "setting.set of wire_chat.own_server" "$T/m0" oa call setting.set "$(fill "$M1_OWN_SERVER_SET" SERVER "$M1_MODEL_SERVER")" || return 1
  ask "model.provider.put" "$T/m1" oa call model.provider.put --place "$PLACE" "$(fill "$M1_PROVIDER" SERVER "$M1_MODEL_SERVER")" || return 1
  ask "model.model.put" "$T/m2" oa call model.model.put --place "$PLACE" "$(fill "$M1_MODEL_ROW" MODEL "$M1_MODEL_ID")" || return 1
  ask "model.offer.put" "$T/m3" oa call model.offer.put --place "$PLACE" "$(fill "$M1_OFFER" MODEL "$M1_MODEL_ID")" || return 1
  ask "setting.set of model.roles" "$T/m4" oa call setting.set "$M1_ROLES_SET" || return 1
  ask "model.here.report" "$T/m5" oa call model.here.report --place "$PLACE" 'null' || return 1
  a_note "Orchard" "the pear tree was pruned in february and set fruit in may" || return 1
  # as M1's step 5: the call is answered held, its request leaves at the host's next turn, and the end of the held
  # call is read by telling the SAME call again
  local pass; pass=$(fill "$M1_PASS" ROW "$(entity_key "$NOTE")")
  local name; name="m2-pass-deadline-$(basename "$T")"
  local t0 ends rc=0; t0=$(date +%s); ends=$(( t0 + HOLD + 150 ))
  ask "dreamer.pass" "$T/dp" oa call dreamer.pass --place "$PLACE" --call "$name" "$pass" || return 1
  grep -q '"answer":"held"' "$T/dp" || { WHY="dreamer.pass was not answered held while its model call went out: $(first "$T/dp")"; return 1; }
  while [ "$rc" = 0 ] && grep -q '"answer":"held"' "$T/dp"; do
    if [ "$(date +%s)" -ge "$ends" ]; then
      WHY="dreamer.pass is still held $(( HOLD + 150 )) s after it was told (the same call told again answers held)"; return 1
    fi
    sleep 2
    oa call dreamer.pass --place "$PLACE" --call "$name" "$pass" > "$T/dp" 2> "$T/dp.err"; rc=$?
  done
  local took=$(( $(date +%s) - t0 ))
  local posts; posts=$(grep -c '^request ' "$T/model.record"); posts=${posts:-0}
  [ "$posts" = 1 ] || { WHY="the held model server saw $posts requests for one pass, not one"; return 1; }
  if [ "$CASE" = stated ]; then
    [ "$rc" = 0 ] && [ "$(jget "$T/dp" answer)" = done ] \
      || { WHY="the pass told with a deadline of $(( STATED_MS / 1000 )) s did not end done: $took s after it was told, with $WAIT_KEY at $wait_ms, the same call told again gave exit $rc: $(first "$T/dp.err" "$T/dp")"; return 1; }
    answered || { WHY="the pass told with a deadline ended done $took s after it was told, before the held model server had written its answer"; return 1; }
    [ "$took" -ge "$HOLD" ] || { WHY="the pass told with a deadline ended done after $took s, under the $HOLD s the model server holds its answer"; return 1; }
    local dn; dn=$(unwrap < "$T/dp" > "$T/dp.json" && jget "$T/dp.json" note) || { WHY="dreamer.pass answered no note: $(first "$T/dp")"; return 1; }
    ask "memory.read_row of the Dreamer's note" "$T/dr" oa call memory.read_row --place "$PLACE" "$(entity_key "$dn")" || return 1
    grep -q 'dreamer.note' "$T/dr" || { WHY="the Dreamer's row is no dreamer.note: $(first "$T/dr")"; return 1; }
    WHY="the first pass, told with a deadline of $(( wrap_ms / 1000 )) s, ended done after $took s with its dreamer.note read back"
  else
    local word; word=$(grep -ho 'model\.[a-z_]*' "$T/dp.err" "$T/dp" 2>/dev/null | head -1)
    [ "$rc" != 0 ] && grep -q 'refused' "$T/dp.err" "$T/dp" && [ -n "$word" ] \
      || { WHY="the pass told with no deadline was not given up with a refusal of the model call: $took s after it was told the same call told again gave exit $rc: $(first "$T/dp.err" "$T/dp")"; return 1; }
    # A refusal read at or after the Setting's wait is the Setting's: a Gate that had waited on would have had the
    # server's answer at $HOLD s and the pass would have ended done. The seconds are this check's own, read by telling
    # the call again, so they run some seconds behind the vault's clock on a loaded machine.
    [ "$took" -ge $(( wait_ms / 1000 - 5 )) ] && [ "$took" -le $(( HOLD + 60 )) ] \
      || { WHY="the pass told with no deadline was given up ($word) $took s after it was told, not at the Setting's $(( wait_ms / 1000 )) s"; return 1; }
    WHY="the second, told with none ($WRAP_KEY at the vault's own: ${wrap_ms:-not set}), was given up ($word) at the Setting's $(( wait_ms / 1000 )) s: its refusal was read $took s after it was told"
  fi
}
if [ -n "$CASE" ]; then
  T=$(mktemp -d "/tmp/m2-pass-deadline-$CASE.XXXXXX")
  trap 'if [ -n "$MODEL_PID" ]; then kill "$MODEL_PID" 2>/dev/null; wait "$MODEL_PID" 2>/dev/null; fi; m1_cleanup' EXIT
  WHY=""
  if one_pass; then echo "ok $WHY"; exit 0; else echo "red ${WHY:-no answer}"; exit 1; fi
fi

# ---- both passes at the same time, each a run of this file with --case
T=$(mktemp -d /tmp/m2-pass-deadline.XXXXXX)
trap 'rm -rf "$T"' EXIT
WHY=""
build || { echo "pass deadline: red ($WHY)"; exit 1; }
export M1_PROGRAM
keep=(); [ "${M1_KEEP:-0}" = 1 ] && keep=(--keep)
bash "$0" --case stated "${keep[@]}" > "$T/stated" 2> "$T/stated.err" & P1=$!
bash "$0" --case none "${keep[@]}" > "$T/none" 2> "$T/none.err" & P2=$!
wait "$P1"; R1=$?; wait "$P2"; R2=$?
[ "${M1_KEEP:-0}" = 1 ] && cat "$T/stated.err" "$T/none.err" >&2
L1=$(grep -E '^(ok|red) ' "$T/stated" | tail -1); L2=$(grep -E '^(ok|red) ' "$T/none" | tail -1)
if [ "$R1" = 0 ] && [ "$R2" = 0 ]; then
  echo "pass deadline: green (${L1#ok }; ${L2#ok }; $WAIT_KEY was left at its default in both vaults, and each model server, the check's own, held its answer $HOLD s)"; exit 0
fi
[ -n "$L1" ] || L1="red the pass told with a deadline printed no line: $(first "$T/stated.err")"
[ -n "$L2" ] || L2="red the pass told with none printed no line: $(first "$T/none.err")"
if [ "$R1" != 0 ]; then echo "pass deadline: red (${L1#red })"; else echo "pass deadline: red (${L2#red })"; fi
exit 1
