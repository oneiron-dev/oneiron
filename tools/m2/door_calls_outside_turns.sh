#!/usr/bin/env bash
# door_calls_outside_turns.sh: EVERY CALL THROUGH A DOOR OUTSIDE THE COMPANY'S OWN TURNS (row trial-door-calls-outside-turns;
# the Orchestrator's section of 9 Dec 10:27: other leads' runs started ja-ocr's vault server through ja-ocr's own door and key).
#   bash tools/m2/door_calls_outside_turns.sh <data folder> <door> <from> <to> <turns file> (--log <file> | --unit <name>) [--verbs <file>]
#   [M1_PROGRAM=<oneiron>] bash tools/m2/door_calls_outside_turns.sh --self-test [--keep]
# READ ONLY: it reads what the door and its unit logged, the store's journal by its frames and, when the log holds calls to
# sort, the door's own list of verbs (one read, after <to>); it performs no act, restarts nothing and prints no content of a
# row, no key and no host's name (tools/m2/door_calls_outside_turns.py says how). It prints one line a call outside every
# window of the turns file (time, act or read, the tool's name, its connection), and every connection inside a window beyond
# the turn's own (a turn has ONE server: the first tool list in the window), then the kept facts (door log, journal, the
# joint the door lacks) and a last line "outside: A acts, R reads, C connections". A door that logged nothing in the stretch
# (a host run without ONEIRON_TURN_TRACE) measured nothing: the counts are "?" and the exit is 3.
# --self-test: its OWN vault on this machine (tools/m1/lib.sh), its host run with ONEIRON_TURN_TRACE, the pack notes
# installed. Inside one window: the turn's MCP server makes two calls (its tool list and one notes_find) and a second MCP
# server makes one (its tool list, as each of the nine foreign runs did); after the window one act (notes.create) and one
# read (notes.find) by `oneiron call`. It passes when the script lists exactly those last three (the act and the read
# outside, the second server's call inside), neither call of the turn's own server, and its last line is "outside: 1 acts,
# 2 reads, 1 connections". With no M1_PROGRAM the program of this tree is built. --keep leaves the vault's folder.
# One line last: "door_calls_outside_turns: green (...)" or "... red (<what failed>)". Exit 0 green, 1 red, 2 usage.
set -uo pipefail
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
ROOT=$(cd "$HERE/../.." && pwd)
if [ "${1:-}" != "--self-test" ]; then
  [ $# -ge 7 ] || { sed -n '2,${/^#/!q;p}' "$0"; exit 2; }
  exec python3 -I "$HERE/door_calls_outside_turns.py" "$@"
fi
shift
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
M1_HOST_B=""; M1_MODEL_SERVER=""
M1_PROGRAM=${M1_PROGRAM:-}
case "$M1_PROGRAM" in ""|/*) ;; *) M1_PROGRAM=$PWD/$M1_PROGRAM ;; esac
T=$(mktemp -d /tmp/m2-door-calls.XXXXXX)
trap m1_cleanup EXIT

build() {
  [ -z "$M1_PROGRAM" ] || return 0
  ( cd "$ROOT" && PATH=$HOME/.cargo/bin:$PATH && cargo build -q -p host-home ) > "$T/build.log" 2>&1 \
    || { WHY="the program of this tree does not build: $(grep -m1 -E '^error' "$T/build.log" | cut -c1-200)"; return 1; }
  M1_PROGRAM=$ROOT/target/debug/oneiron
  [ -x "$M1_PROGRAM" ] || { WHY="the build left no program target/debug/oneiron"; return 1; }
}

records() { python3 -I -c 'import sys; sys.path.insert(0, sys.argv[1]); import door_calls_outside_turns as d; print(d.journal_records(sys.argv[2])[0])' "$HERE" "$T/a.data"; }

self_test() {
  build || return 1
  export ONEIRON_TURN_TRACE=1
  need_a && need_pack notes || return 1
  unset ONEIRON_TURN_TRACE
  local find from to
  find=$(fill "$M1_FIND" WORDS "orchard")
  from=$(date +%s.%N); sleep 1
  # the window: the turn's own server (tool list, notes_find), then a second server (its tool list) while the first runs
  python3 -I - "$HERE" "$PLACE" "$find" > "$T/w.out" 2> "$T/w.err" \
    -- env -i PATH=/usr/bin:/bin ONEIRON_DOOR="$T/a.keys/door" "$M1_PROGRAM" mcp --place "$PLACE" <<'PY'
import json, sys, time
here, place, find = sys.argv[1:4]
command = sys.argv[sys.argv.index("--") + 1:]
sys.path.insert(0, here)
import mcp_client
from mcp_client import Red, Session, opened
mcp_client.NEEDED = ["notes_find"]
try:
    start = time.time()
    time.sleep(0.5)
    own = Session(command, 120)
    opened(own, "the turn's own server")
    own.done("notes_find", json.loads(find), json.loads(place), None)
    time.sleep(0.5)
    second = Session(command, 120)
    opened(second, "a second server")
    second.close()
    own.close()
    time.sleep(0.5)
    print(json.dumps({"ok": True, "start": start, "end": time.time()}))
except Red as e:
    print(json.dumps({"ok": False, "why": str(e)}))
PY
  [ "$(jget "$T/w.out" ok)" = True ] || [ "$(jget "$T/w.out" ok)" = true ] \
    || { WHY="the window's two servers: $(jget "$T/w.out" why) $(first "$T/w.out" "$T/w.err")"; return 1; }
  printf '%s %s self-test-turn\n' "$(jget "$T/w.out" start)" "$(jget "$T/w.out" end)" > "$T/turns"
  sleep 1
  # outside the window: one act and one read
  # what the journal keeps of each: its records counted before and after (a record is sealed; its count is not)
  local n0 n1 n2
  n0=$(records)
  ask "notes.create outside the window" "$T/o.act" oa call notes.create --place "$PLACE" "$(fill "$M1_NOTE" TITLE "outside" TEXT "a note written outside the turn")" || return 1
  n1=$(records)
  ask "notes.find outside the window" "$T/o.read" oa call notes.find --place "$PLACE" "$find" || return 1
  n2=$(records)
  echo "kept: the journal grew by $((n1 - n0)) record(s) across the one act and by $((n2 - n1)) across the one read (its receipt)"
  sleep 1; to=$(date +%s.%N)
  bash "$0" "$T/a.data" "$T/a.keys/door" "$from" "$to" "$T/turns" --log "$T/a.run.log" > "$T/s.out" 2> "$T/s.err"
  local rc=$? listed
  cat "$T/s.out"
  [ "$rc" = 0 ] || { WHY="the script gave exit $rc: $(first "$T/s.err" "$T/s.out")"; return 1; }
  listed=$(grep -E '^[0-9]{4}-' "$T/s.out")
  [ "$(printf '%s\n' "$listed" | grep -c .)" = 3 ] || { WHY="it listed $(printf '%s\n' "$listed" | grep -c .) calls, not 3: $(printf '%s' "$listed" | tr '\n' ';' | cut -c1-300)"; return 1; }
  printf '%s\n' "$listed" | grep -qE ' act notes_create connection not recorded$' || { WHY="the act outside the window is not listed"; return 1; }
  printf '%s\n' "$listed" | grep -qE ' read notes_find connection not recorded$' || { WHY="the read outside the window is not listed"; return 1; }
  printf '%s\n' "$listed" | grep -qE ' read pack_list_verbs connection 1 \(its tool list: a second server inside the turn self-test-turn, ' \
    || { WHY="the second server's call inside the window is not listed as a connection beyond the turn's own"; return 1; }
  [ "$(tail -1 "$T/s.out")" = "outside: 1 acts, 2 reads, 1 connections" ] || { WHY="the last line is '$(tail -1 "$T/s.out")'"; return 1; }
  passed "listed the act and the read outside the window and the second server's call inside it, neither call of the turn's own server; $(tail -1 "$T/s.out")"
}

WHY=""
if self_test; then echo "door_calls_outside_turns: green (its own vault: the act and the read outside the window and the second server's call inside it listed, no call of the turn's own server; $(tail -1 "$T/s.out"))"; exit 0
else echo "door_calls_outside_turns: red (${WHY:-no answer})"; exit 1; fi
