#!/usr/bin/env bash
# call_told_when_path_is_down.sh: A CALL THROUGH A DOOR WHOSE PATH WENT SILENT IS TOLD SO IN SECONDS (row
# hole-call-is-told-the-path-is-down; ja-ocr's line of 9 Dec 06:48: an edit stood 144 s while the path between the trial's
# two doors was down, and the edit itself cost 0.04 s). Its OWN vault on this machine (tools/m1/lib.sh, host A alone): the
# door's socket and a second door on the same machine, the socket of its OWN relay (tools/m2/silent_relay.py) that carries
# every byte to the first, as a forward does, and can go silent while its sockets stay open. It touches no trial vault, no
# unit and no vault of the lane.
#   [M1_PROGRAM=<oneiron>] bash tools/m2/call_told_when_path_is_down.sh [--keep]
# With no M1_PROGRAM, the program of this tree is built as tools/m2/idle.sh builds it. A plan is written at A's door; then,
# through the relay's door, each call timed and its seconds printed:
#   (i)   the relay is silent BEFORE an edit: the edit returns in at most 15 s with door.path_silent "not sent", and the
#         plan reads as it was; the relay passes again and the same edit (its own call name) is applied once;
#   (ii)  the relay passes the edit in and goes silent before its reply: the edit returns in at most 15 s with
#         door.path_silent "not confirmed: read back before you send again"; read back at A's door, it did apply; the relay
#         passes again, the same edit is sent again under its name, and the plan reads with it ONCE, byte for byte;
#   (iii) the live path is left idle 30 s, and one more call through it is served;
#   (iv)  the unit file of the trial's path as tools/m2/trial.sh writes it (`path-unit`) reads ServerAliveInterval=5,
#         ServerAliveCountMax=2 and RestartSec=2.
# One line: "call_told_when_path_is_down: green (...)" or "call_told_when_path_is_down: red (<the first answer not
# expected>)"; lines "call: ..." and "passed: ..." come before it. --keep leaves the folder. Exit 0 green, 1 red, 2 usage.
set -uo pipefail
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
ROOT=$(cd "$HERE/../.." && pwd)
# shellcheck source=../m1/lib.sh
. "$ROOT/tools/m1/lib.sh"
while [ $# -gt 0 ]; do
  case "$1" in
    --keep) M1_KEEP=1; shift ;;
    *) sed -n '2,${/^#/!q;p}' "$0"; exit 2 ;;
  esac
done
exec < /dev/null
m1_config
# one machine: no second host is started or reached
M1_HOST_B=""
M1_PROGRAM=${M1_PROGRAM:-}
case "$M1_PROGRAM" in ""|/*) ;; *) M1_PROGRAM=$PWD/$M1_PROGRAM ;; esac
T=$(mktemp -d /tmp/m2-path-silent.XXXXXX)
RELAY_PID=""
trap '[ -n "$RELAY_PID" ] && kill "$RELAY_PID" 2>/dev/null; m1_cleanup' EXIT
# the bound the row sets: a call at a silent path returns in at most this many seconds
BOUND=15
M2_KIND='{"kind":"plan","name":"Plan","extraction":"allowed","level":"vault","retention":"durable","archive_after_days":null}'
TEXT0="The plan of the check's own vault: a call through a door whose path went silent is told so in seconds."
NOTE=""; SECS=""; RC=0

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
# the relay: its socket relay.door carries every byte to A's door; the word in relay.mode says what passes
relay() { printf '%s\n' "$1" > "$T/relay.mode.new" && mv "$T/relay.mode.new" "$T/relay.mode"; }
start_relay() {
  relay pass
  python3 -I "$HERE/silent_relay.py" "$T/relay.door" "$T/a.keys/door" "$T/relay.mode" > "$T/relay.log" 2>&1 & RELAY_PID=$!
  local i; for i in $(seq 1 50); do [ -S "$T/relay.door" ] && return 0; sleep 0.1; done
  WHY="the relay's socket did not come up: $(first "$T/relay.log")"; return 1
}
# via <out> <args...>: the program through the relay's door, timed: SECS its seconds, RC its exit
via() {
  local out=$1 t0 t1; shift
  t0=$(date +%s.%N)
  ( cd "$T" && ONEIRON_DOOR=$T/relay.door timeout 120 "$M1_PROGRAM" "$@" ) > "$out" 2> "$out.err"; RC=$?
  t1=$(date +%s.%N)
  SECS=$(python3 -I -c 'import sys; print(f"{float(sys.argv[2]) - float(sys.argv[1]):.2f}")' "$t0" "$t1")
}
within() { python3 -I -c 'import sys; sys.exit(0 if float(sys.argv[1]) <= float(sys.argv[2]) else 1)' "$1" "$2"; }
edit_args() { python3 -I -c 'import json, sys; print(json.dumps({"entity": sys.argv[1], "offset": int(sys.argv[2]), "remove": 0, "insert": sys.argv[3], "source": "Observed", "written_from": []}))' "$@"; }
chars() { python3 -I -c 'import sys; print(len(sys.argv[1]))' "$1"; }
# text_of <out file>: the text memory.read_document printed
text_of() { python3 -I -c '
import json, sys
d = json.load(open(sys.argv[1])); d = d.get("output", d)
t = d if isinstance(d, str) else d.get("text") if isinstance(d, dict) else None
if t is None: sys.exit(1)
sys.stdout.write(t)' "$1" 2>/dev/null; }
# reads <a|relay> <what> <expected text>: the plan reads that text, byte for byte, at A's door or through the relay
reads() {
  local where=$1 what=$2 want=$3 out=$T/read.$RANDOM got
  if [ "$where" = a ]; then oa call memory.read_document --place "$PLACE" "\"$NOTE\"" > "$out" 2> "$out.err"; RC=$?
  else via "$out" call memory.read_document --place "$PLACE" "\"$NOTE\""; fi
  [ "$RC" = 0 ] || { WHY="memory.read_document $what gave exit $RC: $(first "$out.err" "$out")"; return 1; }
  got=$(text_of "$out") || { WHY="memory.read_document $what printed no text: $(first "$out")"; return 1; }
  [ "$got" = "$want" ] || { WHY="$what the plan reads ${#got} characters, not the ${#want} expected: $(printf '%s' "$got" | tail -c 120)"; return 1; }
}
# edit <out> <call name> <offset> <insert>: memory.edit_document through the relay, under that call name, timed
edit() { via "$1" call memory.edit_document --place "$PLACE" --call "$2" "$(edit_args "$NOTE" "$3" "$4")"; }

check() {
  build || return 1
  need_a && need_pack notes || return 1
  ask "notes.kind.register of the kind plan on A" "$T/kind" oa call notes.kind.register --place "$PLACE" "$M2_KIND" || return 1
  local made; made=$(python3 -I -c 'import json, sys; print(json.dumps({"kind": "plan", "title": "The plan at a silent path", "text": sys.argv[1], "tags": [], "about": [], "overrides": {"extraction": None, "level": None, "retention": None, "archive_after_days": None}, "source": "Observed", "written_from": [], "origin": None}))' "$TEXT0")
  ask "notes.create of the plan on A" "$T/made" oa call notes.create --place "$PLACE" "$made" || return 1
  NOTE=$(unwrap < "$T/made" > "$T/made.json" && jget "$T/made.json" note) || { WHY="notes.create answered no note: $(first "$T/made")"; return 1; }
  start_relay || return 1
  reads relay "through the relay before any silence" "$TEXT0" || return 1
  passed "the plan ${NOTE:0:12} was written at A's door and reads through the relay's door ($SECS s)"

  # (i) silent before the edit
  local one=" [the first edit]" two=" [the second edit]" n1="m2-path-silent-one-$RANDOM" n2="m2-path-silent-two-$RANDOM" text1 text2
  relay silent
  edit "$T/e1" "$n1" "$(chars "$TEXT0")" "$one"
  echo "call: (i) the edit at a path silent before it: $SECS s, exit $RC: $(first "$T/e1.err" "$T/e1")"
  [ "$RC" != 0 ] && grep -q 'door.path_silent: not sent' "$T/e1.err" \
    || { WHY="(i) the edit at a path silent before it did not answer door.path_silent not sent (exit $RC, $SECS s): $(first "$T/e1.err" "$T/e1")"; return 1; }
  within "$SECS" "$BOUND" || { WHY="(i) the edit at a silent path was told not sent after $SECS s, over $BOUND s"; return 1; }
  relay pass; sleep 1; local told=$SECS
  reads a "at A's door after (i)" "$TEXT0" || return 1
  passed "(i) the edit at a path silent before it returned in $told s with door.path_silent not sent, and the plan reads as it was"
  edit "$T/e1b" "$n1" "$(chars "$TEXT0")" "$one"
  echo "call: (i) the same edit sent again at the live path: $SECS s, exit $RC"
  local again=$SECS
  [ "$RC" = 0 ] && [ "$(jget "$T/e1b" answer)" = done ] || { WHY="(i) the edit sent again at the live path did not answer done (exit $RC): $(first "$T/e1b.err" "$T/e1b")"; return 1; }
  text1="$TEXT0$one"
  reads relay "through the relay after the first edit was sent again" "$text1" || return 1
  passed "(i) sent again after the path was back, the edit applied once ($again s) and reads back exact"

  # (ii) the edit passed in, the path silent before its reply
  relay "cut-after:memory.edit_document"
  edit "$T/e2" "$n2" "$(chars "$text1")" "$two"
  echo "call: (ii) the edit whose reply the silent path held: $SECS s, exit $RC: $(first "$T/e2.err" "$T/e2")"
  [ "$(cat "$T/relay.mode")" = silent ] || { WHY="(ii) the relay never passed the edit in (its mode is $(cat "$T/relay.mode"))"; return 1; }
  [ "$RC" != 0 ] && grep -q 'door.path_silent: not confirmed: read back before you send again' "$T/e2.err" \
    || { WHY="(ii) the edit whose reply was held did not answer door.path_silent not confirmed (exit $RC, $SECS s): $(first "$T/e2.err" "$T/e2")"; return 1; }
  within "$SECS" "$BOUND" || { WHY="(ii) the edit at a path that went silent under it was told after $SECS s, over $BOUND s"; return 1; }
  text2="$text1$two"; local told=$SECS
  reads a "at A's door after (ii) (the edit had left)" "$text2" || return 1
  passed "(ii) the edit whose reply the path held returned in $told s with door.path_silent not confirmed; read back at A's door, it had applied"
  relay pass; sleep 1
  edit "$T/e2b" "$n2" "$(chars "$text1")" "$two"
  echo "call: (ii) the same edit sent again under its name at the live path: $SECS s, exit $RC"
  again=$SECS
  [ "$RC" = 0 ] || { WHY="(ii) the edit sent again under its name at the live path gave exit $RC: $(first "$T/e2b.err" "$T/e2b")"; return 1; }
  reads relay "through the relay after the second edit was sent again" "$text2" || return 1
  passed "(ii) sent again under its call name after the path was back ($again s), the edit is applied ONCE and the plan reads back exact ($(chars "$text2") characters)"

  # (iii) the live path idle 30 s, then one more call
  sleep 30
  reads relay "through the relay after 30 idle seconds" "$text2" || return 1
  echo "call: (iii) a read after 30 idle seconds at the live path: $SECS s, exit $RC"
  passed "(iii) after 30 idle seconds the live path served a read in $SECS s"

  # (iv) the trial's path unit as trial.sh writes it
  bash "$ROOT/tools/m2/trial.sh" path-unit > "$T/unit" 2> "$T/unit.err" || { WHY="trial.sh path-unit gave no unit: $(first "$T/unit.err" "$T/unit")"; return 1; }
  grep -q -- '-o ServerAliveInterval=5 ' "$T/unit" && grep -q -- '-o ServerAliveCountMax=2 ' "$T/unit" && grep -qx 'RestartSec=2' "$T/unit" \
    || { WHY="trial.sh's path unit does not read ServerAliveInterval=5, ServerAliveCountMax=2, RestartSec=2: $(grep -o 'ServerAlive[A-Za-z]*=[0-9]*\|^RestartSec=.*' "$T/unit" | tr '\n' ' ')"; return 1; }
  passed "trial.sh's path unit reads ServerAliveInterval=5, ServerAliveCountMax=2, RestartSec=2"
  WHY="$M1_ENROL"
}

WHY=""
if check; then echo "call_told_when_path_is_down: green ($WHY)"; exit 0; else echo "call_told_when_path_is_down: red (${WHY:-no answer})"; exit 1; fi
