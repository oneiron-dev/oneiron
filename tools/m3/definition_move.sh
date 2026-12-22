#!/usr/bin/env bash
# definition_move.sh: WHAT BOTH MOVE COMMANDS DO ALIKE WHEN A SAVED DEFINITION PICKS THE SEAT (row
# moves-use-the-definition-kit). tools/m3/move_resident_in.sh and tools/m3/move_company_in.sh source it and call it only
# for a move given a REF; by itself it is neither a check nor a command (bash tools/m3/definition_move.sh <REF> does
# nothing).
# REF is one JSON argument, {"place":PLACE,"definition":ID,"version":N}: the place object of the saved version, the
# definition's whole id at the door and the saved version's number (not a pack's stamp). The moves read nothing in it:
# attach NAME REF alone reads, admits or refuses it, and returns the seat's HARNESS and the exported ONEIRON_MODEL beside
# LEAD, COMPANY, ROOM, KA and KB. Those two are that one move's: each move command makes them local to itself before it
# calls definition_attach, so that a shell that sourced it has its own two back as they stood (the value, set or unset,
# exported or not), whether the move went on or was refused.

# definition_attach <name> <REF>: attach by the definition, REF handed on as it came, then the record read as for any
# move. The caller's HARNESS and ONEIRON_MODEL (a --harness, the command's default, the model a seat's own kit exported)
# are put away first, so that what stands there after is attach's answer and no one else's: an attach that returned no
# harness took no definition, and the move stops there, nothing carried in and no kit guessed. The model is held to the
# kit's own rule (tools/m2/attach.sh, kit: a blank or unprintable one is unknown), so kit and start line name the same.
definition_attach() {
  HARNESS="" ONEIRON_MODEL=""
  attach "$1" "$2" && attached "$1" || return 1
  [ -n "${HARNESS:-}" ] || { WHY="attach returned no harness for the definition given for $1, so it took none: nothing was carried in and no kit was written"; return 1; }
  ONEIRON_MODEL=$(python3 -I -c 'import sys; m = sys.argv[1]; print(m if m.strip() and m.isprintable() else "unknown")' "${ONEIRON_MODEL:-}") \
    || { WHY="the model attach returned for the definition given for $1 could not be read"; return 1; }
  export ONEIRON_MODEL
}

# definition_pair: the harness and the model attach returned, as the start line exports them beside the room's credentials
definition_pair() { printf 'ONEIRON_HARNESS=%q ONEIRON_MODEL=%q' "$HARNESS" "$ONEIRON_MODEL"; }

# definition_handoff <whose> <folder>: START for a seat of the vault's own loop (the seat `loop`, agentdef.default_seat). A
# host runs such a seat itself, with no harness and no kit, and opens its turns (hosts/node/src/clock/native.rs), so there
# is no harness to start and no hook line to run by hand, here or through ssh: START hands over the seat's folder, its
# room credentials and the pair, and runs nothing
definition_handoff() {
  START="cd $(printf %q "$2") && export ONEIRON_DOOR=$(printf %q "$SEAT_A") ONEIRON_AS=$(printf %q "$KA") ONEIRON_PLACE=$(printf %q "$COMPANY") ONEIRON_ROOM=$ROOM $(definition_pair)"
  echo "$1 native handoff (its seat is the vault's own loop, which a host runs itself with these values: no harness to start and no hook to run by hand; nothing is started here; its kit: $2/.oneiron/kit.txt):"
  echo "$START"
}
