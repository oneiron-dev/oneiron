#!/usr/bin/env bash
# seat_note_own_session_copies.sh: PART 2 ALONE of tools/m2/seat_note_own_session_mcp_copies.sh - two ordinary copies of
# one key folder, two sessions at one place (batch read of the team, second read; CONT-03). Part 1 (MCP) is red first in
# the full script, so this is the independent invocation the parent asked for after that red.
#   [M1_PROGRAM=<oneiron>] bash tools/m2/seat_note_own_session_copies.sh [--keep]
# Expected: "seat_note_own_session_mcp_copies: red (one root: ... two copies gave alpha2 '<N_A2> <N_B2>' beta2
# '<N_A2> <N_B2>')"; each end should name its own note alone. Scratch vault only; no MCP, no model, no B.
set -uo pipefail
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
export M2_NOTES_PART=copies
exec bash "$HERE/seat_note_own_session_mcp_copies.sh" "$@"
