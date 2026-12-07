#!/usr/bin/env bash
# sign_slot_per_write.sh: TWO AUTHORIZED WRITES WAITING TO BE SIGNED AT ONCE ARE BOTH SIGNED (row sign-slot-per-write;
# M2-08 of the batch read of M2: the Gate kept ONE list of frames for a device to sign, and one list of what a device
# handed in, for whichever call came last, so a second call's "sign this first" replaced the first call's frame and
# the first seat's program found nothing to sign). Each call's frames and handed acts are now kept under that call's
# id alone; the readout still answers only to the proof of the key that must sign (M2-04).
#   bash tools/m2/sign_slot_per_write.sh
# The real program of this tree in a vault of its OWN, made in a temporary folder (hosts/node/tests/door: `make`,
# `run --seats`, the clients through both sides of the door), four checks in one run:
#   1. M2-08's booked check, copied unchanged but for q48 (each seat presents its own proof in the readout):
#      door::caller_key::m2_read_each_signing_prompt_while_both_seats_are_waiting, frames waiting [1, 1];
#   2. both writes wait at once, then both seats' programs run at the same moment and both calls land, each signed by
#      its own key, with nothing left waiting (door::caller_key::two_authorized_writes_waiting_to_be_signed_at_once_
#      are_both_signed);
#   3. M2-04's binding holds: each seat reads only its own request (door::caller_key::a_pending_signing_request_is_
#      read_by_the_seat_that_asked_for_it_alone);
#   4. one seat's round still signs and lands (door::caller_key::a_call_the_gate_asks_the_device_to_sign_is_signed_
#      and_told_again).
# It touches no trial vault and no vault of the lane.
# One line: "sign_slot_per_write: green (...)" or "sign_slot_per_write: red (<the first check not passed>)".
# Exit 0 green, 1 red, 2 usage.
set -uo pipefail
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
ROOT=$(cd "$HERE/../.." && pwd)
[ $# -eq 0 ] || { sed -n '2,${/^#/!q;p}' "$0"; exit 2; }
exec < /dev/null
T=$(mktemp -d /tmp/m2-sign-slot-per-write.XXXXXX)
trap 'rm -rf "$T"' EXIT
red() { echo "sign_slot_per_write: red ($1)"; exit 1; }

TESTS="door::caller_key::m2_read_each_signing_prompt_while_both_seats_are_waiting door::caller_key::two_authorized_writes_waiting_to_be_signed_at_once_are_both_signed door::caller_key::a_pending_signing_request_is_read_by_the_seat_that_asked_for_it_alone door::caller_key::a_call_the_gate_asks_the_device_to_sign_is_signed_and_told_again"
# shellcheck disable=SC2086
( cd "$ROOT" && PATH=$HOME/.cargo/bin:$PATH && cargo test -q --locked -p host-node --test host -- --exact $TESTS ) > "$T/live" 2>&1
code=$?
passed=$(grep -oE 'test result: ok\. [0-9]+ passed' "$T/live" | grep -oE '[0-9]+ passed' | head -1)
if [ $code -ne 0 ] || [ "$passed" != "4 passed" ]; then
  failed=$(grep -oE '^    door::caller_key::[a-z0-9_]+' "$T/live" | head -1 | sed 's/^ *door::caller_key:://')
  why=$(grep -m1 -E "panicked at|^error|assertion" -A2 "$T/live" | tr '\n' ' ' | cut -c1-300)
  red "${failed:+$failed: }the program in its own vault (exit $code, ${passed:-none passed}): ${why:-$(tail -n 3 "$T/live" | tr '\n' ' ' | cut -c1-300)}"
fi
echo "sign_slot_per_write: green (M2-08's booked check passes: with both seats' writes waiting, each seat's own proof read [1, 1] frames; both seats' programs then ran at once and both calls landed, each signed by its own key, nothing left waiting; M2-04's binding and the one-seat round hold)"
