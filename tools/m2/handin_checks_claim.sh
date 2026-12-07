#!/usr/bin/env bash
# handin_checks_claim.sh: THE SHARED TABLE CHECKS THE TASK'S CLAIM BEFORE IT ACCEPTS A HAND-IN (row t21-handin-checks-claim;
# the batch read of the TEAM, finding TEAM-21: program.hand_in recorded who handed in and compared that with nobody).
#   [M1_PROGRAM=<oneiron>] bash tools/m2/handin_checks_claim.sh [--keep]
# Two checks, in this order:
#   1. TEAM-21's booked check, copied unchanged: python3 -IB tools/review/test_team_handoff_scope.py (the tree's source);
#   2. the real program of this tree (with no M1_PROGRAM it is built) in a vault of its OWN on this machine
#      (tools/m1/lib.sh, the seats' side of the door, tools/m2/seat.sh; no trial vault, no vault of the lane, no ssh, no
#      unit): the packs tasks and program; the Owner makes two seats with keys of their own (each an agent, the role
#      member, its machine named, its key enrolled) and opens two tasks. Seat one takes the first (tasks.take). Seat two
#      hands it in under the task's id: refused program.not_the_holder, and nothing is kept under it; seat one, the
#      claimer, hands it in: handed-in, by seat one. Seat two hands in the second task, which nobody holds: refused; and
#      plain work, a work id that names no task: handed-in, by seat two.
# One line: "handin_checks_claim: green (...)" or "handin_checks_claim: red (<the first answer not expected>)"; lines
# "passed: ..." come before it. Its host is stopped; --keep leaves its folder. Exit 0 green, 1 red, 2 usage.
set -uo pipefail
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
ROOT=$(cd "$HERE/../.." && pwd)
# shellcheck source=../m1/lib.sh
. "$ROOT/tools/m1/lib.sh"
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
M1_HOST_B=""
M1_PROGRAM=${M1_PROGRAM:-}
case "$M1_PROGRAM" in ""|/*) ;; *) M1_PROGRAM=$PWD/$M1_PROGRAM ;; esac
T=$(mktemp -d /tmp/m2-handin-checks-claim.XXXXXX)
trap m1_cleanup EXIT
WHY=""
red() { echo "handin_checks_claim: red ($1)"; exit 1; }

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

# ---- a seat, made by the Owner as tools/m2/turn_sessions.sh makes its person (no room)
M2_INVITE='{"kind":"Agent","label":"@LABEL@","lasts":86400000,"by_link":false,"asks_account":false}'
M2_ACCEPT='{"invitation":"@INVITATION@"}'
M2_ROLE='{"holder":{"kind":"Person","id":"@PERSON@"},"role":"member","reach":"Vault"}'
M2_NAME_AGENT='{"agent":"@PERSON@","machine":"@MACHINE@","moved_from":null}'
# make_seat <name>: the person in $T/<name>.person, its own key folder $T/key-<name>
make_seat() {
  local name=$1 inv person enrol call
  ask "people.invite of $name" "$T/$name.inv" oa call people.invite "$(fill "$M2_INVITE" LABEL "$name")" || return 1
  inv=$(jget "$T/$name.inv" invitation) && person=$(jget "$T/$name.inv" person) || { WHY="people.invite of $name answered no invitation and person: $(first "$T/$name.inv")"; return 1; }
  ask "people.accept of $name's invitation" "$T/$name.acc" oa call people.accept "$(fill "$M2_ACCEPT" INVITATION "$inv")" || return 1
  ask "grant.give_role of member to $name" "$T/$name.role" oa call grant.give_role "$(fill "$M2_ROLE" PERSON "$person")" || return 1
  [ "$(jget "$T/$name.role" answer)" = done ] || { WHY="grant.give_role of member to $name did not answer done: $(first "$T/$name.role")"; return 1; }
  ask "machine.name_agent of $name for this machine" "$T/$name.named" oa call machine.name_agent "$(fill "$M2_NAME_AGENT" PERSON "$person" MACHINE "$A_MACHINE")" || return 1
  [ "$(jget "$T/$name.named" answer)" = done ] || { WHY="machine.name_agent of $name did not answer done: $(first "$T/$name.named")"; return 1; }
  ask "\`key new\` of $name" "$T/$name.key" oa key new "$T/key-$name" --person "$person" || return 1
  enrol=$(jget "$T/$name.key" args_raw) || { WHY="\`key new --person\` of $name printed no args_raw: $(first "$T/$name.key")"; return 1; }
  call="m2-handin-checks-claim-enrol-$name-$(basename "$T")"
  oa call people.enrol_key --call "$call" --args-raw "$enrol" > "$T/a.enrol" 2> "$T/a.enrol.err" \
    || { WHY="people.enrol_key of $name's key was refused: $(first "$T/a.enrol.err" "$T/a.enrol")"; return 1; }
  case "$(jget "$T/a.enrol" answer)" in
    done) ;;
    held) owners_confirm "$call" "$enrol" || return 1 ;;
    *) WHY="people.enrol_key of $name's key answered neither done nor held: $(first "$T/a.enrol")"; return 1 ;;
  esac
  printf '%s' "$person" > "$T/$name.person"
}
# as_seat <name> <args...>: the program in a session that holds only the seat's key folder and the seats' side of A's door
as_seat() { local name=$1; shift; ( cd "$T" && env -i PATH=/usr/bin:/bin ONEIRON_DOOR="$T/a.seat" timeout "${M1_CALL_SECS:-60}" "$M1_PROGRAM" --as "$T/key-$name" "$@" ); }
# open_task <line>: tasks.create by the Owner at the vault's place, open to take; TASK is its id
open_task() {
  ask "tasks.create of $1" "$T/$1.task" oa call tasks.create --place "$PLACE" "$(python3 -I -c '
import json, sys
print(json.dumps({"line": sys.argv[1], "role": "Task",
  "brief": {"objective": "a hand-in is accepted from the claimer alone", "intent": "", "limits": [], "read_first": [], "done_means": ["true", ""], "ask_when": []},
  "parent": None, "waits_on": [], "due": None, "type_ref": None, "assignee": None, "open_to_take": True,
  "watch": False, "origin": None, "written_from": []}))' "$1")" || return 1
  TASK=$(jget "$T/$1.task" task) || { WHY="tasks.create of $1 answered no task: $(first "$T/$1.task")"; return 1; }
}
# hand_in <seat> <work> <out>: program.hand_in by the seat at the vault's place
hand_in() {
  as_seat "$1" call program.hand_in --place "$PLACE" "{\"work\":\"$2\",\"repo\":\"$T/repo\",\"branch\":\"row/t21\",\"head\":\"0123456789abcdef0123456789abcdef01234567\"}" > "$3" 2> "$3.err"
}
# refused <seat> <work> <what>: the seat's hand-in is refused by program.not_the_holder, and nothing is kept under the work id
refused() {
  local out=$T/hand.$1.$3
  if hand_in "$1" "$2" "$out" && [ "$(jget "$out" reads)" = handed-in ]; then WHY="$1's hand-in of $3 was accepted: $(first "$out")"; return 1; fi
  grep -q 'program.not_the_holder' "$out" "$out.err" || { WHY="$1's hand-in of $3 was not refused by program.not_the_holder: $(first "$out.err" "$out")"; return 1; }
  oa call program.landing --place "$PLACE" "\"$2\"" > "$T/landing.$3" 2> "$T/landing.$3.err"
  [ -z "$(jget "$T/landing.$3" reads)" ] || { WHY="after the refused hand-in of $3 a landing is kept under it: $(first "$T/landing.$3")"; return 1; }
  passed "$1's hand-in of $3 was refused: $(grep -ho 'program.not_the_holder.*' "$out.err" "$out" | head -1 | cut -c1-160)"
}
# accepted <seat> <work> <what>: the seat's hand-in reads handed-in, by that seat
accepted() {
  local out=$T/hand.$1.$3
  hand_in "$1" "$2" "$out" && [ "$(jget "$out" reads)" = handed-in ] || { WHY="$1's hand-in of $3 did not read handed-in: $(first "$out.err" "$out")"; return 1; }
  [ "$(jget "$out" handed_in_by)" = "$(cat "$T/$1.person")" ] || { WHY="$1's hand-in of $3 was kept as handed in by $(jget "$out" handed_in_by), not by $1: $(first "$out")"; return 1; }
  passed "$1's hand-in of $3 reads handed-in, by $1"
}

live() {
  build && need_a && need_pack tasks && need_pack program && make_seat one && make_seat two || return 1
  passed "two seats with keys of their own: one $(cut -c1-12 < "$T/one.person"), two $(cut -c1-12 < "$T/two.person")"
  open_task claimed || return 1; local claimed=$TASK
  open_task unclaimed || return 1; local unclaimed=$TASK
  ask "tasks.take of the task by seat one" "$T/take" as_seat one call tasks.take --place "$PLACE" "{\"task\":\"$claimed\"}" || return 1
  ask "tasks.get of the task" "$T/get" oa call tasks.get --place "$PLACE" "{\"task\":\"$claimed\"}" || return 1
  [ "$(jget "$T/get" state)" = Taken ] && [ "$(jget "$T/get" holder)" = "$(cat "$T/one.person")" ] \
    || { WHY="the task does not read Taken with seat one as its holder after its take: $(first "$T/get")"; return 1; }
  passed "seat one took the task ${claimed:0:12}"
  refused two "$claimed" "the task seat one holds" || return 1
  accepted one "$claimed" "the task it holds" || return 1
  refused two "$unclaimed" "a task nobody holds" || return 1
  accepted two "plain-work-t21-$(basename "$T")" "plain work (no task)" || return 1
}

python3 -IB "$ROOT/tools/review/test_team_handoff_scope.py" > "$T/booked" 2>&1 \
  || red "TEAM-21's booked check: $(grep -m1 -E '^AssertionError|Error' "$T/booked" | cut -c1-200)"
passed "TEAM-21's booked check (tools/review/test_team_handoff_scope.py) passes"
live || red "in its own vault: ${WHY:-no answer}"
echo "handin_checks_claim: green (TEAM-21's booked check passes; in its own vault seat two's hand-in of the task seat one took was refused program.not_the_holder and kept nothing, seat one's reads handed-in by seat one, a task nobody holds is refused, plain work is handed in)"
