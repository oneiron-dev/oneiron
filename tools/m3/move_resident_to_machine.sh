#!/usr/bin/env bash
# move_resident_to_machine.sh: A RESIDENT MOVES TO A FRESH MACHINE BY ONE COMMAND (row m3-lost-machine-recovered-by-commands;
# the owner's line 4: a resident outlives the loss of a machine, tools/m3/resident_lost_machine.sh).
#   [M2_VAULT=<standing vault>] [M1_HOST_B=<ssh name>] bash tools/m3/move_resident_to_machine.sh <resident> <lost machine>
# Host A is the machine it runs on, a fresh machine of the vault that joined from host B; the resident was attached by
# tools/m2/attach.sh (its record lead-<resident>.made beside the vault) and its key folder stands on B. With the Owner's key
# on B (the folder ann beside the vault there, else B's door) it names the resident for A by the move act
# (machine.name_agent with moved_from the lost machine: GR-8, an agent's Grant counts on a machine by its naming, and the
# naming on the lost machine ends) and brings the resident's key folder lead-<resident> back from B to the same place
# beside the vault on A, as attach copies it to B (mode 700; never printed). Then the resident's key speaks at the seats'
# side of A's door as the resident. Run again it changes nothing: a key folder on A that is B's and a key that speaks there
# as the resident are left as they are. No key in a log, the hand-in or the tree; tools/m2/attach.sh is unchanged.
# The last line is "resident machine move green: <resident>: person <p> on machine <m>, moved from <lost>|already there"
# or "resident machine move red: <the first answer not expected>". Exit 0, 1, 2.
# Sourced (tools/m3/resident_lost_machine.sh), it defines move_resident_to_machine and does nothing else.
set -uo pipefail
M3_MOVE_HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
# shellcheck source=../m2/attach.sh
declare -F attach > /dev/null || . "$M3_MOVE_HERE/../m2/attach.sh"

M3_NAME_MOVE='{"agent":"@PERSON@","machine":"@MACHINE@","moved_from":"@FROM@"}'
# owner_b <args...>: the Owner at B: his key folder ann beside the vault on B when there is one, else B's door
owner_b() { if on_b "test -d $TB/ann"; then ob --as "$TB/ann" "$@"; else ob "$@"; fi; }
# key_sum <a|b> <folder>: one hash of the folder's files and their bytes (no byte of a key printed)
key_sum() {
  local c="cd $2 2> /dev/null && find . -type f | LC_ALL=C sort | xargs -r sha256sum | sha256sum | cut -c1-64"
  if [ "$1" = a ]; then bash -c "$c"; else on_b "$c"; fi
}

# move_resident_to_machine <resident> <machine> <lost machine>: MOVED is "moved" or "already there"
MOVED=""
move_resident_to_machine() {
  local name=$1 machine=$2 from=$3 out=$T/move.$1 sa sb
  MOVED=""
  attached "$name" || return 1
  [[ "$machine" =~ ^[0-9a-f]{16,}$ ]] && [[ "$from" =~ ^[0-9a-f]{16,}$ ]] || { WHY="the machine ($machine) and the lost machine ($from) are not machine ids"; return 1; }
  [ "$machine" != "$from" ] || { WHY="the machine moved to is the lost machine"; return 1; }
  sb=$(key_sum b "$KB"); [ -n "$sb" ] && on_b "test -d $KB" || { WHY="the resident's key folder is not on B ($KB)"; return 1; }
  sa=$(key_sum a "$KA")
  if [ -d "$KA" ] && [ "$sa" = "$sb" ] && M1_CALL_SECS=20 speaks a 20 2> /dev/null; then MOVED="already there"; return 0; fi
  ask "machine.name_agent of $name for the machine ${machine:0:12}, moved from ${from:0:12}, by the Owner on B" "$out.named" \
    owner_b call machine.name_agent "$(fill "$M3_NAME_MOVE" PERSON "$LEAD" MACHINE "$machine" FROM "$from")" || return 1
  [ "$(jget "$out.named" answer)" = done ] || { WHY="machine.name_agent of $name for the machine ${machine:0:12} did not answer done: $(first "$out.named")"; return 1; }
  if [ ! -d "$KA" ] || [ "$sa" != "$sb" ]; then
    [ ! -e "$KA" ] || { WHY="a key folder $KA stands on A and is not the one on B: move it away, then run this again"; return 1; }
    if [ -n "$M1_HOST_B" ]; then
      scp -q -r -p -o BatchMode=yes "$M1_HOST_B:$KB" "$KA" 2> "$out.scp" || { WHY="the resident's key folder does not copy back from B: $(first "$out.scp")"; return 1; }
    else cp -a "$KB" "$KA"; fi
    chmod 700 "$KA"
    [ "$(key_sum a "$KA")" = "$sb" ] || { WHY="the resident's key folder on A is not the one on B after the copy"; return 1; }
  fi
  speaks a 90 || return 1
  MOVED="moved"
}

[ "${BASH_SOURCE[0]}" = "$0" ] || return 0
[ $# = 2 ] || { sed -n '2,${/^#/!q;p}' "$0"; exit 2; }
exec < /dev/null
m1_config
T=$(mktemp -d /tmp/m3-move-machine.XXXXXX)
trap 'rm -rf "$T"' EXIT
WHY=""
if trial_vault && move_resident_to_machine "$1" "$A_MACHINE" "$2"; then
  echo "resident machine move green: $1: person $LEAD on machine ${A_MACHINE:0:12}, $([ "$MOVED" = moved ] && echo "moved from ${2:0:12}" || echo "already there")"
  exit 0
fi
echo "resident machine move red: ${WHY:-no answer}"; exit 1
