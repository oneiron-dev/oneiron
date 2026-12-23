#!/usr/bin/env bash
# seat_kits.sh: A CODEX SESSION AND A GROK SESSION ATTACH AS SEATS, EACH WITH ITS OWN KIT (row seat-kit-codex-and-grok).
# Its OWN scratch vault on A (this machine) and B (a second host on this machine; no ssh) and a scratch home, no unit, no
# lane or trial folder, no key printed, no model call and no network. Two seats are attached as the lane attaches a
# builder (tools/m2/lane.sh: a place of its own and its room there, a member at the table's place): codex1 and grok1. A
# table of two open rows is imported; the Owner gives s-codex to codex1 and s-grok to grok1 by name (tasks.assign). For
# each kind, its seat's kit (tools/m2/attach.sh kit with HARNESS=codex or grok, the lines the lane's attach prints):
#   kit       is written: the MCP entry's TOML line and the wrapper script are found in it, and it names no Owner's door
#             and no key folder, person, place or room of the other seat;
#   parse     the entry, written to <workspace>/.<kind>/config.toml, parses as TOML with [mcp_servers.oneiron] (command,
#             args, env), and the wrapper, written to <workspace>/.<kind>/oneiron-seat, parses as Python;
#   mcp       the entry's command, started with its env and PATH alone, answers initialize and tools/list, and
#             people_read at the seat's place is answered as that seat's person (tools/m3/seat_kits_client.py);
#   start     the wrapper around a stand-in harness command (no model: it prints what it was handed) hands it the recall
#             of hook start, which shows the row given to the seat by name and not the other seat's;
#   end       the wrapper's hook end keeps the turn: the seat reads it Complete in its own room, by its person, with what
#             the stand-in said;
#   listing   with the harness's binary on this machine, its own listing (`codex mcp list`, `grok mcp list`, a scratch
#             home holding the entry) names the server oneiron; without it the line says UNRUN.
# With no M1_PROGRAM it builds this tree's program first (cargo).
#   [M1_PROGRAM=<oneiron>] bash tools/m3/seat_kits.sh [--keep]
# One line a case, then the last line: "seat kits: green: codex (...) and grok (...)" or "seat kits: red, <first
# unexpected answer>"; exit 0, 1, 2 (an argument other than --keep: this usage).
set -uo pipefail
here=$(cd "$(dirname "$0")" && pwd); m2=$(cd "$here/../m2" && pwd)
eval "$(sed -e '/^team_claim_dep() {/,$d' -e "s|^HERE=.*|HERE=$m2|" "$m2/team_claim_dep.sh")"
red() { echo "seat kits: red, $1"; exit 1; }
build || red "$WHY"
need_a && need_pack tasks && need_pack program && need_pack notes && need_pack talk && need_b || red "$WHY"
PA=$M1_PROGRAM; DOOR_A=$T/a.keys/door; PB=$TB/o; DOOR_B=$TB/b.keys/door; FA=$T; SEAT_A=$T/a.seat; SEAT_B=$TB/b.seat
rec() { sed -n "s/^$2=//p" "$FA/lead-$1.made" | head -1; }
declare -A NAME=([codex]=codex1 [grok]=grok1) OTHER=([codex]=grok [grok]=codex) TASK=() SAID=()
for k in codex grok; do lane_builder "${NAME[$k]}" || red "the seat ${NAME[$k]} was not attached: $WHY"; done
for k in codex grok; do
  n=${NAME[$k]}; o=${NAME[${OTHER[$k]}]}
  [ -n "$(person_of "$n")" ] && [ "$(person_of "$n")" != "$(person_of "$o")" ] && [ "$(rec "$n" place)" != "$(rec "$o" place)" ] \
    && [ "$(rec "$n" room)" != "$(rec "$o" room)" ] || red "the seats $n and $o have no person, place and room of their own"
done
echo "seated: codex1 $(person_of codex1 | cut -c1-12) and grok1 $(person_of grok1 | cut -c1-12), each at a place of its own with its room; the table at ${TABLE:0:12}"

# the table: two open rows, each given to one seat by name
python3 -I - "$T/table.sqlite" <<'PY' || red "the two-row table was not made"
import sqlite3, sys
c = sqlite3.connect(sys.argv[1])
c.execute("create table rows (id text primary key, kind text, position real, steps text, piece text, done_cmd text, done_expect text, "
          "take_first text, depends_on text, state text, claimed_by text, landed_commit text, question text, about text, "
          "default_meanwhile text, answer text)")
for rid, pos, piece in (("s-codex", 1, "the row given to the codex seat"), ("s-grok", 2, "the row given to the grok seat")):
    c.execute("insert into rows values (?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)", (rid, "build", float(pos), "7", piece, "true", "", "", "", "open", "", "", "", "", "", ""))
c.commit()
PY
bash "$m2/lane.sh" rows "$T/table.sqlite" > "$T/rows.json" 2> "$T/rows.err" || red "lane.sh rows did not read the table: $(first "$T/rows.err")"
lane_import codex1 "$T/rows.json" || red "the import: $WHY"
for k in codex grok; do
  TASK[$k]=$(task_of "s-$k"); [ -n "${TASK[$k]}" ] || red "the import recorded no task for s-$k: $(first "$FA/imported")"
  oa call tasks.assign --place "$TABLE" "{\"task\":\"${TASK[$k]}\",\"to\":\"$(person_of "${NAME[$k]}")\"}" > "$T/assign.$k" 2> "$T/assign.$k.err" \
    && [ "$(jget "$T/assign.$k" answer)" = done ] || red "the Owner's tasks.assign of s-$k to ${NAME[$k]}: $(first "$T/assign.$k.err" "$T/assign.$k")"
done
echo "given: s-codex ${TASK[codex]:0:12} to codex1 and s-grok ${TASK[grok]:0:12} to grok1, by name"

# the harness's own listing of the entry, or UNRUN
listing() {
  local k=$1 home=$T/home-$1
  command -v "$k" > /dev/null || { echo "UNRUN (no $k on this machine)"; return 0; }
  mkdir -p "$home/.$k" && cp "$T/ws-$k/.$k/config.toml" "$home/.$k/config.toml"
  ( cd "$T/ws-$k" && env -i PATH=/usr/bin:/bin:$(dirname "$(command -v "$k")") HOME="$home" CODEX_HOME="$home/.codex" timeout 30 "$k" mcp list ) > "$T/list.$k" 2>&1
  grep -qw oneiron "$T/list.$k" || { WHY="\`$k mcp list\` with the kit's entry in a scratch home does not name the server oneiron: $(first "$T/list.$k")"; return 1; }
  echo "\`$k mcp list\` names oneiron"
}

LINE=""
for k in codex grok; do
  n=${NAME[$k]}; o=${NAME[${OTHER[$k]}]}; P=$(person_of "$n"); place=$(rec "$n" place); room=$(rec "$n" room); ws=$T/ws-$k
  # kit: the lines the lane's attach prints for this harness
  KA=$FA/lead-$n; KB=$TB/lead-$n; COMPANY=$place; ROOM=$room; LEAD=$P; OWNER=owner
  A_VAULT=scratch; M1_HOST_B=""
  HARNESS=$k kit "$n" > "$T/kit.$k" 2> "$T/kit.$k.err" || red "$k: the kit did not print: $(first "$T/kit.$k.err")"
  entry=$(awk 'f{print;exit} /^[A-Z][a-z]*: two files in the seat.s workspace/{f=1}' "$T/kit.$k")
  mkdir -p "$ws/.$k"
  sed -n '/^#!\/usr\/bin\/env python3$/,/^# end of oneiron-seat$/p' "$T/kit.$k" > "$ws/.$k/oneiron-seat"; chmod 700 "$ws/.$k/oneiron-seat"
  [ -n "$entry" ] && [ -s "$ws/.$k/oneiron-seat" ] || red "$k: the kit prints no MCP entry line or no wrapper: $(first "$T/kit.$k")"
  printf '%s\n' "$entry" > "$ws/.$k/config.toml"
  for x in "a.keys" "lead-$o" "$(person_of "$o")" "$(rec "$o" place)" "$(rec "$o" room)"; do
    grep -qF -- "$x" "$T/kit.$k" && red "$k: the kit of $n names $x (the Owner's door, or a key folder, person, place or room of $o)"
  done
  grep -qF -- "$KA" "$T/kit.$k" || red "$k: the kit of $n does not name its own key folder"
  echo "kit ($k): green (the MCP entry line and the wrapper $(wc -l < "$ws/.$k/oneiron-seat") lines; no Owner's door, nothing of $o)"
  # parse: in the harness's own format
  python3 -I -c '
import ast, sys, tomllib
e = tomllib.load(open(sys.argv[1], "rb"))["mcp_servers"]["oneiron"]
assert isinstance(e["command"], str) and isinstance(e["args"], list) and isinstance(e["env"], dict), "command, args or env missing"
ast.parse(open(sys.argv[2]).read())' "$ws/.$k/config.toml" "$ws/.$k/oneiron-seat" > "$T/parse.$k" 2>&1 \
    || red "$k: the kit's files do not parse (TOML [mcp_servers.oneiron], Python wrapper): $(tail -1 "$T/parse.$k")"
  echo "parse ($k): green (.$k/config.toml is TOML with [mcp_servers.oneiron]: command, args, env; .$k/oneiron-seat is Python)"
  # mcp: the entry's command answers as this seat
  python3 -I "$here/seat_kits_client.py" --toml "$ws/.$k/config.toml" --person "$P" --place "$place" > "$T/mcp.$k" 2> "$T/mcp.$k.err" \
    || red "$k: the MCP entry's command: $(jget "$T/mcp.$k" why 2>/dev/null || first "$T/mcp.$k" "$T/mcp.$k.err")"
  [ "$(jget "$T/mcp.$k" actor)" != "$(person_of "$o")" ] || red "$k: the MCP entry of $n opened the door as $o"
  echo "mcp ($k): green (initialize and tools/list, $(jget "$T/mcp.$k" tools) tools; people_read answered as $n ${P:0:12}, not $o)"
  # start and end: the wrapper around a stand-in harness that prints what it is handed
  ask="the $k seat builds its row $RANDOM"
  ( cd "$ws" && printf '%s' "$ask" | env -i PATH=/usr/bin:/bin ONEIRON_REPLY_VIEW=whole HOME="$T/home-$k" "$ws/.$k/oneiron-seat" \
      python3 -I -c 'import sys; d = sys.stdin.read(); sys.stdout.write("stand-in " + sys.argv[1] + " was handed:\n" + d + "\n")' "$k" ) \
    > "$T/run.$k" 2> "$T/run.$k.err" || red "$k: the wrapper around the stand-in exited non-zero: $(first "$T/run.$k.err" "$T/run.$k")"
  grep -qF -- "- task ${TASK[$k]} given to you by name at the table, assigned: s-$k" "$T/run.$k" \
    || red "$k: the start path did not hand the harness the row given to $n by name: $(first "$T/run.$k" "$T/run.$k.err")"
  grep -qF -- "${TASK[${OTHER[$k]}]}" "$T/run.$k" && red "$k: the start path of $n shows the row given to $o"
  grep -qF -- "$ask" "$T/run.$k" || red "$k: the harness was not handed the task: $(first "$T/run.$k")"
  echo "start ($k): green (the harness was handed the recall: $(grep -F -- "- task ${TASK[$k]}" "$T/run.$k" | cut -c1-110); not the row of $o)"
  room_of a "$T/room.$k" || red "$k: $WHY"
  turn=$(python3 -I -c '
import json, sys
for t in reversed(json.load(open(sys.argv[1]))):
    text = "\n".join(m.get("text") or "" for m in t["messages"])
    if t["row"]["author"] == sys.argv[2] and t["end"] == "Complete" and sys.argv[3] in text and ("stand-in " + sys.argv[4] + " was handed") in text:
        print(t["turn"]); break' "$T/room.$k" "$P" "$ask" "$k")
  [ -n "$turn" ] || red "$k: the end path kept no Complete turn of $n with what the stand-in said in its room: $(first "$T/run.$k.err") $(head -c 300 "$T/room.$k")"
  echo "end ($k): green (the turn ${turn:0:12} read Complete in $n's room ${room:0:12}, by ${P:0:12}, with what the stand-in said)"
  lst=$(listing "$k") || red "$k: $WHY"
  echo "listing ($k): $lst"
  SAID[$k]="$k (MCP entry answered: initialize, tools/list, people_read as its seat; start path: its row given by name; end path: turn ${turn:0:12} read in its room; listing: ${lst%% (*})"
done
echo "seat kits: green: ${SAID[codex]} and ${SAID[grok]}; neither kit opens the door as the other seat"
