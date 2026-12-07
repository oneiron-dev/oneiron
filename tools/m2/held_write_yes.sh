#!/usr/bin/env bash
# held_write_yes.sh: A HELD WRITE THAT THE OWNER APPROVED LANDS WHEN ITS SEAT TELLS IT AGAIN (row held-write-yes-lands,
# q58: an agent seat's setting.set held for the Owner's yes AND signed by the seat's own key was, after his ApproveOnce,
# refused checkin.ask_exists when the seat told the same call again, so it never landed).
#   bash tools/m2/held_write_yes.sh
# The real program of this tree in a vault of its OWN, made in a temporary folder (hosts/node/tests/door: `make`,
# `run --seats`, the clients through both sides of the door), scripted seats, no model call:
#   1. door::caller_key::a_held_write_the_owner_approved_lands_once_when_its_seat_tells_it_again: two agent seats with
#      NO never-ask mode row each tell a held setting.set; the Owner answers ApproveOnce to the first and no to the
#      second; the first seat's program tells the same call again, signs with its own key, lands once as that seat and
#      the value reads back (the same call once more gives its first answer); told a third time it is a new ask and the
#      value stands as it landed; the second stays refused (checkin.ask_exists) and its program lands nothing; the
#      first's act told by the second seat gets an ask of its own;
#   2. what stands beside it: one seat's signing round (a_call_the_gate_asks_the_device_to_sign_is_signed_and_told_
#      again), two writes waiting to be signed at once (two_authorized_writes_waiting_to_be_signed_at_once_are_both_
#      signed), an agent's held write that needs no signature of its device runs on the Owner's yes by the host's loop
#      (an_ask_is_kept_from_a_second_person_by_the_gates_judgement_not_by_a_secret_identifier).
# It touches no trial vault and no vault of the lane.
# One line: "held_write_yes: green (...)" or "held_write_yes: red (<the first check not passed>)". Exit 0 green, 1 red,
# 2 usage.
set -uo pipefail
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
ROOT=$(cd "$HERE/../.." && pwd)
[ $# -eq 0 ] || { sed -n '2,${/^#/!q;p}' "$0"; exit 2; }
exec < /dev/null
T=$(mktemp -d /tmp/m2-held-write-yes.XXXXXX)
trap 'rm -rf "$T"' EXIT
red() { echo "held_write_yes: red ($1)"; exit 1; }

TESTS="door::caller_key::a_held_write_the_owner_approved_lands_once_when_its_seat_tells_it_again door::caller_key::a_call_the_gate_asks_the_device_to_sign_is_signed_and_told_again door::caller_key::two_authorized_writes_waiting_to_be_signed_at_once_are_both_signed door::caller_key::an_ask_is_kept_from_a_second_person_by_the_gates_judgement_not_by_a_secret_identifier"
# shellcheck disable=SC2086
( cd "$ROOT" && PATH=$HOME/.cargo/bin:$PATH && cargo test -q --locked -p host-node --test host -- --exact $TESTS ) > "$T/live" 2>&1
code=$?
passed=$(grep -oE 'test result: ok\. [0-9]+ passed' "$T/live" | grep -oE '[0-9]+ passed' | head -1)
if [ $code -ne 0 ] || [ "$passed" != "4 passed" ]; then
  failed=$(grep -oE '^    door::caller_key::[a-z0-9_]+' "$T/live" | head -1 | sed 's/^ *door::caller_key:://')
  why=$(grep -m1 -E "panicked at|^error|assertion" -A2 "$T/live" | tr '\n' ' ' | cut -c1-300)
  red "${failed:+$failed: }the program in its own vault (exit $code, ${passed:-none passed}): ${why:-$(tail -n 3 "$T/live" | tr '\n' ' ' | cut -c1-300)}"
fi
echo "held_write_yes: green (two agent seats with no never-ask row each told a held setting.set; after the Owner's ApproveOnce the first seat told the same call again, signed it with its own key and it landed once as that seat, its value read back; told a third time it was a new ask and the value stood; the second stayed refused after his no; the first's act told by the second seat got an ask of its own; one seat's signing round, two writes signed at once and a held write the host's loop runs on a yes hold)"
