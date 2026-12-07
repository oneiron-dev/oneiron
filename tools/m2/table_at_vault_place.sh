#!/usr/bin/env bash
# table_at_vault_place.sh: THE TABLE'S MIGRATION PUTS THE SHARED TABLE AT THE VAULT'S PLACE, NEVER AT A BUILDER'S OWN PLACE
# (row t01-table-at-vault-place; the batch read of the TEAM, finding TEAM-01).
#   [M1_PROGRAM=<oneiron>] [M1_HOST_B=<ssh name>] bash tools/m2/table_at_vault_place.sh
# First the finding's booked check, as written: tools/review/test_team_table_read.py
# Table.test_legacy_builder_still_has_a_place_of_its_own (table_place of tools/m2/lane.sh over a record of a builder
# attached before the record `table`). Then its OWN vault on A and on B (tools/m1/lib.sh, the seats' side of each door:
# tools/m2/seat.sh; with no M1_PROGRAM the program of this tree is built), left as a vault of before the switch: builder-1
# attached with a place of its own and no table (attach.sh's attach, no M2_ALSO_AT), and a table of three rows (r01
# landed, r02 open, r03 waiting on r02) imported at builder-1's place, with no record `table`. Then the lane's own acts:
# lane_builder of builder-1 and of builder-2, and the import again (the verb import: table_place, lane_import). Green when:
# the table's place is recorded and is the place of no builder; builder-1 keeps its own place and its record names the
# table's apart from it; the three rows stand at the table's place, one a row, r01 Done; each builder reads them there
# with its own key, and builder-2 reads no task at builder-1's place; the rows at builder-1's place stand as they were; the
# builders attached again and the import again change nothing.
# One line: "table_at_vault_place: green (...)" or "table_at_vault_place: red: <the first answer not expected>".
# Its hosts are stopped. Exit 0 green, 1 red, 2 usage.
set -uo pipefail
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
ROOT=$(cd "$HERE/../.." && pwd)
[ $# -eq 0 ] || { sed -n '2,${/^#/!q;p}' "$0"; exit 2; }
# shellcheck source=attach.sh
. "$HERE/attach.sh"
# shellcheck source=seat.sh
. "$HERE/seat.sh"
# shellcheck source=lane.sh
. "$HERE/lane.sh"
exec < /dev/null
m1_config
M1_PROGRAM=${M1_PROGRAM:-}
case "$M1_PROGRAM" in ""|/*) ;; *) M1_PROGRAM=$PWD/$M1_PROGRAM ;; esac
T=$(mktemp -d /tmp/m2-table-at-vault-place.XXXXXX)
trap m1_cleanup EXIT
WHY=""; SAID=""
LIST_ALL='{"asked":null,"origin":null,"role":null,"live_only":false,"count":0,"after":null,"ready_only":false}'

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

booked() {
  ( cd "$ROOT" && python3 -IB tools/review/test_team_table_read.py Table.test_legacy_builder_still_has_a_place_of_its_own ) > "$T/booked" 2>&1 \
    || { WHY="the booked check of TEAM-01 failed: $(grep -m1 -E 'Error|FAIL' "$T/booked" | cut -c1-300)"; return 1; }
}

# the table of three rows in the lane's sqlite form
make_table() {
  python3 -I - "$T/table.sqlite" <<'PY'
import sqlite3, sys
c = sqlite3.connect(sys.argv[1])
c.execute("create table rows (id text primary key, kind text, position real, steps text, piece text, done_cmd text, done_expect text, "
          "take_first text, depends_on text, state text, claimed_by text, landed_commit text, question text, about text, "
          "default_meanwhile text, answer text)")
for n, (state, deps) in enumerate((("landed", ""), ("open", ""), ("open", "r02")), 1):
    c.execute("insert into rows values (?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)",
              ("r%02d" % n, "build", n, "7", "the piece of r%02d" % n, "true", "", "", deps, state, "", "%040x" % n if state == "landed" else "", "", "", "", ""))
c.commit()
PY
}

# lines_at <out> <reader> <place>: the lines of every task at the place as the reader reads them (one page: the table is small)
lines_at() {
  local out=$1 who=$2 place=$3
  "$who" call tasks.list --place "$place" "$LIST_ALL" > "$out" 2> "$out.err" || return 1
  python3 -I -c 'import json, sys; d = json.load(open(sys.argv[1])); d = d.get("output", d); print(" ".join(sorted(t["line"] for (_, t) in d["tasks"])))' "$out"
}
# the records beside the vault that a second round must leave as they were
held_now() { ( cd "$FA" && cat table places rooms imported lead-*.made 2>/dev/null ) | sha256sum | cut -c1-16; }

check() {
  booked || return 1
  build && need_a && need_b || return 1
  PA=$M1_PROGRAM; DOOR_A=$T/a.keys/door; PB=$TB/o; DOOR_B=$TB/b.keys/door; FA=$T; SEAT_A=$T/a.seat; SEAT_B=$TB/b.seat
  # BEFORE THE SWITCH: builder-1 with a place of its own and no table, its rows imported at its place, no record `table`
  { pack_in tasks && pack_in program && attach builder-1; } 2> "$T/attach.0.err" || { WHY="builder-1 attached as before the switch: $WHY"; return 1; }
  local own1=$COMPANY
  make_table && bash "$HERE/lane.sh" rows "$T/table.sqlite" > "$T/rows.json" 2> "$T/rows.err" \
    || { WHY="lane.sh rows did not read the table: $(first "$T/rows.err")"; return 1; }
  TABLE=$own1; lane_import builder-1 "$T/rows.json" || { WHY="the import at builder-1's place, as before the switch: $WHY"; return 1; }
  [ ! -e "$FA/table" ] && ! grep -q '^table=' "$FA/lead-builder-1.made" || { WHY="the vault before the switch has a table record already"; return 1; }
  local before1; before1=$(lines_at "$T/before1" oa "$own1") || { WHY="tasks.list at builder-1's place on A: $(first "$T/before1.err" "$T/before1")"; return 1; }
  [ "$before1" = "r01 r02 r03" ] || { WHY="before the switch, builder-1's place holds '$before1', not the three rows"; return 1; }
  # THE LANE'S ACTS: builder-1 attached again, builder-2 attached, the rows imported (table_place, lane_import)
  TABLE=""
  lane_builder builder-1 2> "$T/attach.1.err" || { WHY="lane_builder builder-1 (the migration): $WHY"; return 1; }
  lane_builder builder-2 2> "$T/attach.2.err" || { WHY="lane_builder builder-2: $WHY"; return 1; }
  local own2=$COMPANY
  TABLE=""; table_place && lane_import builder-1 "$T/rows.json" || { WHY="the import after the switch: $WHY"; return 1; }
  # the table's place: recorded, the place of no builder
  [ -n "$TABLE" ] && [ "$(head -1 "$FA/table")" = "$TABLE" ] || { WHY="the record table does not name the table's place '$TABLE'"; return 1; }
  if builders_place "$TABLE" || [ "$TABLE" = "$own1" ] || [ "$TABLE" = "$own2" ]; then
    WHY="the shared table is a builder's own place: $TABLE"; return 1
  fi
  grep -qxF "place=$own1" "$FA/lead-builder-1.made" && grep -qxF "table=$TABLE" "$FA/lead-builder-1.made" \
    || { WHY="builder-1's record does not keep its own place and name the table's apart from it: $(tr '\n' ' ' < "$FA/lead-builder-1.made")"; return 1; }
  grep -qxF "table=$TABLE" "$FA/lead-builder-2.made" && ! grep -qxF "place=$TABLE" "$FA/lead-builder-2.made" \
    || { WHY="builder-2's record does not name the table's place apart from its own: $(tr '\n' ' ' < "$FA/lead-builder-2.made")"; return 1; }
  # the rows at the table's place, one a row, r01 Done
  local at; at=$(lines_at "$T/at" oa "$TABLE") || { WHY="tasks.list at the table's place on A: $(first "$T/at.err" "$T/at")"; return 1; }
  [ "$at" = "r01 r02 r03" ] || { WHY="the table's place holds '$at', not the three rows one a row"; return 1; }
  local r01; r01=$(sed -n 's/^row r01 \([^ ]*\) .*/\1/p' "$FA/imported" | tail -1)
  ask "tasks.get of r01 at the table's place on A" "$T/get.r01" oa call tasks.get --place "$TABLE" "{\"task\":\"$r01\"}" || return 1
  [ "$(jget "$T/get.r01" state)" = Done ] || { WHY="the landed row r01 reads $(jget "$T/get.r01" state) at the table's place, not Done"; return 1; }
  # each builder reads them with its own key; builder-2 is no member at builder-1's place
  local n got
  for n in 1 2; do
    attached "builder-$n" || return 1
    got=$(lines_at "$T/read.$n" lead_a "$TABLE") || { WHY="builder-$n's tasks.list at the table's place on A was refused: $(first "$T/read.$n.err" "$T/read.$n")"; return 1; }
    [ "$got" = "r01 r02 r03" ] || { WHY="builder-$n reads '$got' at the table's place"; return 1; }
  done
  if got=$(lines_at "$T/cross" lead_a "$own1") && [ -n "$got" ]; then
    WHY="builder-2 reads the tasks '$got' at builder-1's own place"; return 1
  fi
  # nothing deleted at builder-1's place
  local after1; after1=$(lines_at "$T/after1" oa "$own1") || { WHY="tasks.list at builder-1's place on A after the switch: $(first "$T/after1.err" "$T/after1")"; return 1; }
  [ "$after1" = "$before1" ] || { WHY="builder-1's place held '$before1' and holds '$after1' after the switch"; return 1; }
  # again: nothing changes
  local held; held=$(held_now)
  TABLE=""; lane_builder builder-1 2>> "$T/attach.1.err" && lane_builder builder-2 2>> "$T/attach.2.err" || { WHY="attaching again: $WHY"; return 1; }
  TABLE=""; table_place && lane_import builder-1 "$T/rows.json" || { WHY="the import again: $WHY"; return 1; }
  [[ "$WHY" == *": 0 row(s) opened now, 0 found standing by their row id, 3 opened before, 0 done or taken now, 0 ordered or wired now, 0 reported blocked again now;"* ]] \
    || { WHY="the import again did something: $WHY"; return 1; }
  [ "$(held_now)" = "$held" ] || { WHY="attaching and importing again changed the records beside the vault"; return 1; }
  SAID="the booked check of TEAM-01 passes; a vault of before the switch (builder-1's rows at its own place, no record table) gets the table at the vault's place (world $(jget <(echo "$TABLE") world | cut -c1-12)), the place of no builder; builder-1 keeps its own place (world $(jget <(echo "$own1") world | cut -c1-12)) and is a member at the table's; the three rows stand there one a row, r01 Done, read by both builders with their own keys; builder-2 reads no task at builder-1's place ($(first "$T/cross.err" "$T/cross" | cut -c1-80)); builder-1's place keeps its rows; again, nothing changes; B ${M1_HOST_B:-on this machine}"
}

if check; then echo "table_at_vault_place: green ($SAID)"; exit 0; fi
echo "table_at_vault_place: red: ${WHY:-no answer}"; exit 1
