#!/usr/bin/env bash
# move_company_in.sh: A COMPANY MOVES INTO A STANDING VAULT BY ONE COMMAND (row m3-company-moves-in-by-one-command).
#   [M2_VAULT=<standing vault>] [M1_HOST_B=<ssh name>] bash tools/m3/move_company_in.sh [--harness <kind>] <company> <folder>
# The vault is the standing vault named by M2_VAULT (tools/m2/attach.sh trial_vault; ja-ocr-trial when unset). With the
# Owner's key at A's door it does what tools/m2/attach.sh does for a company, in one go: the company's own place, its ONE
# room there, the lead's person (an agent, a member at that place and no further) with its key folder lead-<company>
# beside the vault on A and on B; then it writes the lead's kit, as tools/m2/attach.sh prints it for the harness (<kind>:
# claude-code, antigravity, codex or grok; claude-code when none is named), into <folder>/.oneiron/kit.txt (mode 600; the
# keys' paths, never a key) and prints the lead's start line: the hooks' variables and hook line 1. It starts no lead.
# Run again it makes nothing: the same person, place and room, and the same kit. The last line is "company move-in green:
# <company>: place <p>, room <r>, lead <l>" or "company move-in red: <the first answer not expected>". Exit 0, 1, 2.
# Sourced (tools/m3/company_moves_in.sh), it defines move_company_in and does nothing else.
set -uo pipefail
M3_MOVE_HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
# shellcheck source=../m2/attach.sh
. "$M3_MOVE_HERE/../m2/attach.sh"

# move_company_in <company> <folder>: attach (made once; a second run reads the record), the kit into the folder, and
# START: the lead's start line, printed
START=""
move_company_in() {
  local name=$1 folder=$2
  attach "$name" && attached "$name" || return 1
  mkdir -p "$folder/.oneiron" && chmod 700 "$folder/.oneiron" || { WHY="the folder $folder/.oneiron could not be made"; return 1; }
  ( umask 077; kit "$name" > "$folder/.oneiron/kit.txt.new" && mv "$folder/.oneiron/kit.txt.new" "$folder/.oneiron/kit.txt" ) \
    || { WHY="the kit of $name was not written into $folder/.oneiron/kit.txt"; return 1; }
  START="cd $(printf %q "$folder") && export ONEIRON_DOOR=$(printf %q "$SEAT_A") ONEIRON_AS=$(printf %q "$KA") ONEIRON_PLACE=$(printf %q "$COMPANY") ONEIRON_ROOM=$ROOM && $(printf %q "$PA") hook start --query \"\$TASK\""
  echo "the lead's start line (its kit: $folder/.oneiron/kit.txt):"
  echo "$START"
}

[ "${BASH_SOURCE[0]}" = "$0" ] || return 0
NAME=""; FOLDER=""; HARNESS=claude-code
usage() { sed -n '2,${/^#/!q;p}' "$0"; exit 2; }
while [ $# -gt 0 ]; do
  case "$1" in
    --harness) [ $# -ge 2 ] || usage; HARNESS=$2; shift 2 ;;
    -*) usage ;;
    *) if [ -z "$NAME" ]; then NAME=$1; elif [ -z "$FOLDER" ]; then FOLDER=$1; else usage; fi; shift ;;
  esac
done
case "$HARNESS" in claude-code|antigravity|codex|grok) ;; *) usage ;; esac
[ -n "$NAME" ] && [ -n "$FOLDER" ] || usage
exec < /dev/null
m1_config
T=$(mktemp -d /tmp/m3-move-in.XXXXXX)
trap 'rm -rf "$T"' EXIT
WHY=""
if trial_vault && move_company_in "$NAME" "$FOLDER"; then
  echo "company move-in green: $NAME: place $COMPANY, room $ROOM, lead $LEAD"
  exit 0
fi
echo "company move-in red: ${WHY:-no answer}"; exit 1
