#!/usr/bin/env bash
# rekey_resident.sh: RE-KEY AN ALREADY-ATTACHED RESIDENT TO ONE KEY PER HOST (row resident-rekeyed-with-a-key-per-host).
#   [M2_VAULT=<standing vault>] [M1_HOST_B=<ssh name>] bash tools/m3/rekey_resident.sh <resident>
# Host A is the machine this runs on; host B is reached by ssh (M1_HOST_B, read from the standing vault's record `made`).
# For a resident previously attached with one copied key folder shared on both A and B (lead-<resident> beside the vault),
# this single Owner command:
#   1. generates a fresh sealed key on B (`key new` on B; no private key ever leaves its host);
#   2. enrols B's new key on A (vouched by A's held key, Owner confirming if T10-held) and verifies B's new key answers done;
#   3. generates a fresh sealed key on A (`key new` on A), enrols it on A, verifies it answers done, swaps both folders into
#      place (mode 700), retires the old shared key in the vault (`people.remove_key`, confirmed refused people.key_not_bound
#      on both A and B), and deletes the old key folders so no private key exists on two hosts.
# Re-running when A and B already hold distinct working keys for the resident changes nothing (`already distinct`).
# Equivalent to `bash tools/m2/attach.sh rekey <resident>`. Checked by `tools/m3/resident_rekey_test.sh`.
# The last line is "rekey green: ..." or "rekey red: <first unexpected answer>". Exit 0, 1, 2.
# Sourced (tools/m3/resident_rekey_test.sh), it defines rekey_resident (via tools/m2/attach.sh) and does nothing else.
set -uo pipefail
M3_REKEY_HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
# shellcheck source=../m2/attach.sh
declare -F rekey_resident > /dev/null || . "$M3_REKEY_HERE/../m2/attach.sh"

[ "${BASH_SOURCE[0]}" = "$0" ] || return 0
[ $# -eq 1 ] && [ -n "$1" ] && [[ "$1" != -* ]] || { sed -n '2,${/^#/!q;p}' "$0"; exit 2; }
exec < /dev/null
m1_config
T=$(mktemp -d /tmp/m3-rekey.XXXXXX)
trap 'rm -rf "$T"' EXIT
WHY=""
if trial_vault && rekey_resident "$1" && no_key_refused a && no_key_refused b; then
  echo "rekey green: $1: person ${LEAD:0:12} on vault ${A_VAULT:0:12}: $REKEYED (distinct per-host keys on A and on B ($M1_HOST_B), both answering done at the seats' side of the door)"
  exit 0
fi
echo "rekey red: ${WHY:-no answer}"; exit 1
