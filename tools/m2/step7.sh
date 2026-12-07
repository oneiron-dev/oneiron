#!/usr/bin/env bash
# step7.sh: M2 STEP 7, "one real turn of the company ja-ocr is done with the vault as its memory" (row m2-company-turn), on
# two of our machines. Unlike steps 1 to 6 it makes no vault and stops nothing: it READS the trial vault of ja-ocr that
# stands (tools/m2/trial.sh; A is the machine it runs on, B the second machine in the vault's record) and counts only what
# the company's lead did there. No stand-in is counted and no other vault can be named.
#   [M1_HOST_B=<ssh name>] bash tools/m2/step7.sh
# It reads through the company's own keyed door alone (the seats' side of A's door and of B's, tools/m2/attach.sh): both
# answer for the vault and carry no call without a key, ja-ocr is attached and its lead's own key speaks at both. Then
# it looks in the company's room for a real turn of the lead, as tools/m2/attach.sh states it (WHAT STEP 7 COUNTS):
# opened by `hook start` with the lead's key (the recall), completed by `hook end` with the same key, naming at least one
# plan, decision or result the lead's key wrote in between; and reads on B, with the lead's key, the same turn: the same
# words in each of its messages and the same title and text version of each note it names (M2-34). One line: "step 7
# green: ..." once such a turn is kept and read on B; until then "step 7 red: ... no turn of the lead is kept yet"; any
# other red is the first answer that was not the expected one.
# Exit 0 green, 1 red, 2 usage.
set -uo pipefail
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
[ $# -eq 0 ] || { sed -n '2,${/^#/!q;p}' "$0"; exit 2; }
# shellcheck source=attach.sh
. "$HERE/attach.sh"
# THE VAULT IS ja-ocr's TRIAL VAULT and no other: an M2_VAULT inherited from the caller's environment (another standing vault,
# tools/m2/lane.sh) does not name the vault, the machine B or the evidence this step reads (finding M2-35)
M2_VAULT=ja-ocr-trial
exec < /dev/null
m1_config
T=$(mktemp -d /tmp/m2-step7.XXXXXX)
trap 'rm -rf "$T"' EXIT
WHY=""
if ! { trial_vault && attached ja-ocr && turn_kept; }; then echo "step 7 red: ${WHY:-no answer}"; exit 1; fi
if [ -z "$TURN" ]; then
  echo "step 7 red: the trial vault of ja-ocr answers on A and on B and the lead of ja-ocr is attached with its own key; no turn of the lead is kept yet"; exit 1
fi
echo "step 7 green: a turn of the lead of ja-ocr was recalled for at its start, wrote to the vault through MCP and was kept at its end by the lead's own key, and is read on B (vault ${A_VAULT:0:12}, lead ${LEAD:0:12}, room ${ROOM:0:12}, turn ${TURN:0:12}, opened by hook start and completed by hook end; it names $WROTE; what the lead said in it and the notes it names read the same on A and on B, hashing to ${HOLDS:0:16}; B is $M1_HOST_B)"
