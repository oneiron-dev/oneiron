#!/usr/bin/env bash
# first_attach_one_table.sh: TWO FIRST ATTACHMENTS MADE AT ONCE RETURN ONE AND THE SAME TABLE (row t02-first-attach-one-table;
# TEAM-02 of the batch read of the team: table_place of tools/m2/lane.sh read the record `table`, drew a place when it was
# absent and overwrote the record, so two attachments that drew at once each went on with their own draw while the record
# named only the second).
#   [M1_PROGRAM=<oneiron>] [M1_HOST_B=<ssh name>] bash tools/m2/first_attach_one_table.sh [--keep]
# With no M1_PROGRAM, the program of this tree is built as tools/m2/lane_attach.sh builds it. Its OWN vault on A and on B
# (tools/m1/lib.sh, the seats' side of the door on each, tools/m2/seat.sh); not the lane's vault, no trial vault. The
# packs notes, talk, tasks and program are put in force first; then, with no record `table` beside the vault, two builders
# are attached AT ONCE by the lane's own attach (lane_builder of tools/m2/lane.sh), each in a process and a folder of its
# own, and a process that draws the table's place waits there, at most 5 s, for the other to draw too (so that, were the
# two attachments not taken one at a time, both would draw before either records). Then: both attachments end green; the
# record `table` names one place, both builders' records and the last line
# of both kits name that same place, apart from each builder's own place, and `places` lists it once; the Owner opens a
# row there and each builder, as itself at the seats' side on A and on B, lists that row at the table's place (its member
# Grant is at the one table). Then the booked check of the batch read, as written:
# tools/review/test_team_table_read.py Table.test_concurrent_first_attachments_receive_one_table.
# One line: "first_attach_one_table: green (...)" or "first_attach_one_table: red: <the first answer not expected>"; lines
# "passed: ..." come before it. Its hosts are stopped; --keep leaves the folders. Exit 0 green, 1 red, 2 usage.
set -uo pipefail
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
ROOT=$(cd "$HERE/../.." && pwd)
# shellcheck source=../m1/lib.sh
. "$ROOT/tools/m1/lib.sh"
# shellcheck source=seat.sh
. "$HERE/seat.sh"
# shellcheck source=lane.sh
. "$HERE/lane.sh"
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
T=$(mktemp -d /tmp/m2-first-attach.XXXXXX)
trap m1_cleanup EXIT
M2_TASKS='{"asked":null,"origin":null,"role":null,"live_only":true,"count":0,"after":null,"ready_only":false}'
WHY=""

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

# the vault: A made and B joined, as tools/m2/lane_attach.sh does; the names attach.sh speaks with point at it; the packs
# the attach puts in force are in force before the two attachments, so that they race for the table alone
vault() {
  build && need_a && need_b || return 1
  PA=$M1_PROGRAM; DOOR_A=$T/a.keys/door; PB=$TB/o; DOOR_B=$TB/b.keys/door; FA=$T; SEAT_A=$T/a.seat; SEAT_B=$TB/b.seat
  pack_in notes && pack_in talk && pack_in tasks && pack_in program || return 1
  [ ! -e "$FA/table" ] || { WHY="a record \`table\` stands beside the check's new vault before any attachment"; return 1; }
}

# race <n> <other>: builder-<n> attached by lane_builder, in this process's own folder race<n>; its first `id`, when it
# draws the table's place (no record stands), waits at most 5 s for the other process to draw its own
race() {
  local n=$1 other=$2 V=$T
  T=$V/race$n; mkdir -p "$T"
  oa() {
    if [ "$1" = id ] && [ ! -e "$FA/table" ] && [ ! -e "$T/drew" ]; then
      touch "$T/drew" "$V/drew.$n"
      local j; for ((j = 0; j < 100; j++)); do [ -e "$V/drew.$other" ] && break; sleep 0.05; done
    fi
    ( cd "$T" && ONEIRON_DOOR=$DOOR_A timeout "${M1_CALL_SECS:-60}" "$PA" "$@" )
  }
  lane_builder "builder-$n" > "$T/attach.out" 2>&1 && return 0
  printf '%s\n' "$WHY" > "$T/why"; return 1
}

at_once() {
  local p1 p2 r1 r2 n
  ( race 1 2 ) & p1=$!
  ( race 2 1 ) & p2=$!
  wait "$p1"; r1=$?; wait "$p2"; r2=$?
  DREW=$(ls "$T"/drew.* 2>/dev/null | wc -l)
  [ "$r1" = 0 ] || { WHY="attaching builder-1 at once with builder-2: $(first "$T/race1/why")"; return 1; }
  [ "$r2" = 0 ] || { WHY="attaching builder-2 at once with builder-1: $(first "$T/race2/why")"; return 1; }
  echo "passed: two builders attached at once by the lane's attach (as first attachments: no record \`table\` stood); both ended green; $DREW of the two drew a place for the table"
}

one_table() {
  local n own kit_table
  TABLE=$(head -1 "$FA/table" 2>/dev/null)
  [ -n "$TABLE" ] && [ "$(wc -l < "$FA/table")" = 1 ] || { WHY="the record \`table\` beside the vault does not name one place: $(first "$FA/table")"; return 1; }
  for n in 1 2; do
    grep -qxF "table=$TABLE" "$FA/lead-builder-$n.made" \
      || { WHY="builder-$n's record names the table $(sed -n 's/^table=//p' "$FA/lead-builder-$n.made" | cut -c1-16), and the record \`table\` names ${TABLE:0:16}"; return 1; }
    own=$(sed -n 's/^place=//p' "$FA/lead-builder-$n.made")
    [ -n "$own" ] && [ "$own" != "$TABLE" ] || { WHY="builder-$n's own place is not apart from the table's: $(tr '\n' ' ' < "$FA/lead-builder-$n.made")"; return 1; }
    kit_table=$(tail -1 "$FA/attach-builder-$n.txt")
    [ "$kit_table" = "the table's place (the lane's rows: tasks.* and program.* are called at it): $TABLE" ] \
      || { WHY="builder-$n's kit's last line is not the table's place the record \`table\` names ($TABLE): $kit_table"; return 1; }
  done
  [ "$(grep -cxF -- "$TABLE" "$FA/places")" = 1 ] || { WHY="\`places\` beside the vault lists the table's place $(grep -cxF -- "$TABLE" "$FA/places") times, not once"; return 1; }
  echo "passed: the record \`table\`, both builders' records and both kits name one and the same place (${TABLE:0:12}), apart from each builder's own; \`places\` lists it once"
}

rows_read() {
  local n s out
  out=$T/open
  oa call tasks.create --place "$TABLE" "$(python3 -I -c '
import json
print(json.dumps({"line": "lane-row-at-once", "role": "Task", "brief": {"objective": "a row of the lane", "intent": "two builders attached at once", "limits": [], "read_first": [], "done_means": ["true", ""], "ask_when": []},
  "parent": None, "waits_on": [], "due": None, "type_ref": None, "assignee": None, "open_to_take": True, "watch": False, "origin": None, "written_from": []}))')" > "$out" 2> "$out.err" \
    || { WHY="tasks.create of a row at the table's place was refused to the Owner: $(first "$out.err" "$out")"; return 1; }
  for n in 1 2; do
    attached "builder-$n" || return 1
    for s in a b; do
      out=$T/$s.tasks.$n
      "lead_$s" call tasks.list --place "$TABLE" "$M2_TASKS" > "$out" 2> "$out.err" \
        || { WHY="tasks.list at the table's place on ${s^^} as builder-$n was refused: $(first "$out.err" "$out")"; return 1; }
      [ "$(actor "$out")" = "$LEAD" ] && [ "$(unwrap < "$out" | python3 -I -c 'import json, sys; print(len(json.load(sys.stdin)["tasks"]))')" = 1 ] \
        || { WHY="tasks.list at the table's place on ${s^^} as builder-$n does not give the table's one row as builder-$n: $(first "$out")"; return 1; }
    done
  done
  echo "passed: the Owner opened a row at the table's place; each builder, as itself at the seats' side on A and on B, lists it there"
}

booked() {
  ( cd "$ROOT" && timeout 120 python3 -IB tools/review/test_team_table_read.py Table.test_concurrent_first_attachments_receive_one_table ) > "$T/booked.log" 2>&1 \
    || { WHY="the booked check tools/review/test_team_table_read.py Table.test_concurrent_first_attachments_receive_one_table failed: $(grep -m1 -E 'Error|FAIL' "$T/booked.log" | cut -c1-200)"; return 1; }
  echo "passed: the booked check tools/review/test_team_table_read.py Table.test_concurrent_first_attachments_receive_one_table, as written"
}

check() {
  vault && at_once && one_table && rows_read && booked || return 1
  [ -n "$M1_HOST_B" ] || { WHY="all of it held on two hosts ON THIS MACHINE; no second machine: M1_HOST_B is not set (nor in $M1_CONF_FILE)"; return 1; }
  WHY="two first attachments made at once ($DREW of them drew a place) return one and the same table (${TABLE:0:12}): the record, both builders' records and kits name it, each builder lists the Owner's row there as itself on A and on B ($M1_HOST_B); the booked check passes as written"
}

if check; then echo "first_attach_one_table: green ($WHY)"; exit 0; else echo "first_attach_one_table: red: ${WHY:-no answer}"; exit 1; fi
