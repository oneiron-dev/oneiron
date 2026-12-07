#!/usr/bin/env bash
# grant_renounce.sh: A SEAT GIVES UP ITS OWN GRANT (row grant-renounce; M2-20 of the batch read of M2: an enrolled
# member read its own live Grant and asked `grant.take_back` for it through its seat door, and was refused
# grant.missing_power: the verb asked the power over anyone's Grant before Grant's own rule, "the holder gives up its
# own", was reached). The Gate now judges the core's take-back of a Grant whose holder is the person calling, for
# itself alone, on the holder itself; every other take-back asks the power as before, and Grant's fold judges the act
# again. It runs the booked check, copied unchanged into hosts/node/tests/door/caller_key.rs, and one check beside it:
# each makes its OWN vault in a temporary folder (`make`, `run --seats`, the program as a client of both sides of the
# door) and touches no trial vault and no vault of the lane.
#   1. door::caller_key::m2_member_can_renounce_its_own_grant (the booked check): Mia, a member with her own key,
#      reads her Grant by `grant.show` and takes it back from her seat; the call succeeds;
#   2. door::caller_key::a_member_gives_up_its_own_grant_and_nobody_elses: her take-back of Jules's Grant is refused
#      grant.missing_power and his stands; her take-back of her own is done, its receipt names her, the Owner sees her
#      Grant ended and his standing, and her next read is refused.
#   bash tools/m2/grant_renounce.sh
# One line: "grant_renounce: green (...)" or "grant_renounce: red (<the first check not passed>)". Exit 0 green, 1 red,
# 2 usage.
set -uo pipefail
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
ROOT=$(cd "$HERE/../.." && pwd)
[ $# -eq 0 ] || { sed -n '2,${/^#/!q;p}' "$0"; exit 2; }
exec < /dev/null
T=$(mktemp -d /tmp/m2-grant-renounce.XXXXXX)
trap 'rm -rf "$T"' EXIT
BOOKED=door::caller_key::m2_member_can_renounce_its_own_grant
OWN=door::caller_key::a_member_gives_up_its_own_grant_and_nobody_elses
( cd "$ROOT" && PATH=$HOME/.cargo/bin:$PATH && cargo test --locked -p host-node --test host -- --exact "$BOOKED" "$OWN" ) > "$T/test.log" 2>&1
code=$?
if [ "$code" -eq 0 ] && grep -qE "^test $BOOKED \.\.\. ok$" "$T/test.log" && grep -qE "^test $OWN \.\.\. ok$" "$T/test.log"; then
  echo "grant_renounce: green (the booked check of M2-20 passed as written: a member took back its own member Grant from its seat; in its own vault her take-back of another member's Grant was refused grant.missing_power and his stood, hers was done and recorded as hers, her Grant ended and she held nothing after it)"
  exit 0
fi
why=$(grep -m1 -E "^test .* \.\.\. FAILED$|panicked at|^error(\[|:)" "$T/test.log" | cut -c1-200)
why2=$(grep -m1 -A2 "panicked at" "$T/test.log" | tail -n +2 | tr '\n' ' ' | cut -c1-300)
echo "grant_renounce: red (${why:-cargo test exited $code with no test named ok}${why2:+: $why2})"
exit 1
