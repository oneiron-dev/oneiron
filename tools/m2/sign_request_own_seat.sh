#!/usr/bin/env bash
# sign_request_own_seat.sh: A PENDING SIGNING REQUEST IS READ ONLY BY THE SEAT THAT ASKED FOR IT (row sign-request-own-seat;
# M2-04 of the batch read of M2: the door's readout `acts_to_sign` took a call's name alone, on either side of the door,
# and gave the act's payload to whoever named the call). The readout now takes the seat's proof (`as`, a key's signature
# over the challenge of that call, as `call` takes it) and gives only the frames that key must sign; with no proof, or
# another key's, it gives the empty answer any other call gives.
#   bash tools/m2/sign_request_own_seat.sh
# Two checks, in this order:
#   1. M2-04's booked check, copied unchanged: tools/review/test_m2_boundary_wiring.py
#      Boundary.test_pending_signatures_use_the_seat_identity_for_readout (read-only, the tree's source);
#   2. the real program of this tree in a vault of its OWN, made in a temporary folder (hosts/node/tests/door: `make`,
#      `run --seats`, the clients through both sides of the door): two seats with their own keys may each set a Setting
#      their key must sign; Mia's call is answered gate.sign_this_first; no proof (either side), Jules's proof for her
#      call and her own proof over another call's challenge read nothing; her proof reads her one frame; her program
#      reads, signs and lands the same call (door::caller_key::a_pending_signing_request_is_read_by_the_seat_that_asked_
#      for_it_alone), and the program's own round still signs and lands (door::caller_key::a_call_the_gate_asks_the_
#      device_to_sign_is_signed_and_told_again). It touches no trial vault and no vault of the lane.
# One line: "sign_request_own_seat: green (...)" or "sign_request_own_seat: red (<the first check not passed>)".
# Exit 0 green, 1 red, 2 usage.
set -uo pipefail
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
ROOT=$(cd "$HERE/../.." && pwd)
[ $# -eq 0 ] || { sed -n '2,${/^#/!q;p}' "$0"; exit 2; }
exec < /dev/null
T=$(mktemp -d /tmp/m2-sign-request-own-seat.XXXXXX)
trap 'rm -rf "$T"' EXIT
red() { echo "sign_request_own_seat: red ($1)"; exit 1; }

python3 -I "$ROOT/tools/review/test_m2_boundary_wiring.py" Boundary.test_pending_signatures_use_the_seat_identity_for_readout > "$T/booked" 2>&1 \
  || red "M2-04's booked check: $(grep -m1 -E '^AssertionError|Error' "$T/booked" | cut -c1-200)"

TESTS="door::caller_key::a_pending_signing_request_is_read_by_the_seat_that_asked_for_it_alone door::caller_key::a_call_the_gate_asks_the_device_to_sign_is_signed_and_told_again"
# shellcheck disable=SC2086
( cd "$ROOT" && PATH=$HOME/.cargo/bin:$PATH && cargo test -q --locked -p host-node --test host -- --exact $TESTS ) > "$T/live" 2>&1
code=$?
passed=$(grep -oE 'test result: ok\. [0-9]+ passed' "$T/live" | grep -oE '[0-9]+ passed' | head -1)
if [ $code -ne 0 ] || [ "$passed" != "2 passed" ]; then
  why=$(grep -m1 -E "panicked at|^error|assertion" -A2 "$T/live" | tr '\n' ' ' | cut -c1-300)
  red "the program in its own vault (exit $code, ${passed:-none passed}): ${why:-$(tail -n 3 "$T/live" | tr '\n' ' ' | cut -c1-300)}"
fi
echo "sign_request_own_seat: green (M2-04's booked check passes; in its own vault the readout of Mia's pending frame gave nothing with no proof on either side, with Jules's proof or with her proof over another call, gave her one frame with her proof, and her program signed and landed the call)"
