#!/usr/bin/env bash
# plan_pin_base.sh: A PLAN EDIT COMPUTED FROM A STALE READING NEVER CHANGES THE WRONG TEXT (row hole-plan-pin-base; M2-13
# of the batch read of M2: the plan pin was a read handle, not an edit base, so a replacement computed from an older
# text deleted what was written after the reading). It runs the booked check, copied unchanged into
# tests/m2_batch_pins.rs of the crate host-home, with the two pin checks beside it: each makes its OWN vault in a folder of its own,
# starts its own host on it (`oneiron make`, `oneiron run`) and calls it at the public command line. The booked one
# reads the plan, puts "P: " in front of it by another call, then sends the splice computed on the first reading; the
# head must still start with "P: " (a splice with no pin is made on the text its caller last read, and carried to the
# head by its characters).
#   bash tools/m2/plan_pin_base.sh
# One line: "plan_pin_base: green (...)" or "plan_pin_base: red (<the first test not passed>)". Exit 0 green, 1 red,
# 2 usage.
set -uo pipefail
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
ROOT=$(cd "$HERE/../.." && pwd)
[ $# -eq 0 ] || { sed -n '2,${/^#/!q;p}' "$0"; exit 2; }
exec < /dev/null
T=$(mktemp -d /tmp/m2-plan-pin-base.XXXXXX)
trap 'rm -rf "$T"' EXIT
BOOKED=a_revision_computed_on_an_older_pin_does_not_delete_the_text_written_after_it
( cd "$ROOT" && PATH=$HOME/.cargo/bin:$PATH && cargo test --locked -p host-home --test m2_batch_pins ) > "$T/test.log" 2>&1
code=$?
passed=$(grep -cE '^test .* \.\.\. ok$' "$T/test.log")
if [ "$code" -eq 0 ] && grep -qE "^test $BOOKED \.\.\. ok$" "$T/test.log" && [ "$passed" -ge 3 ]; then
  echo "plan_pin_base: green (the booked check of M2-13 passed as written: a revision computed on an older pin kept the text written after it; $passed of $passed pin checks of m2_batch_pins passed, each in its own vault)"
  exit 0
fi
why=$(grep -m1 -E "^test .* \.\.\. FAILED$|panicked at|^error(\[|:)" "$T/test.log" | cut -c1-200)
why2=$(grep -m1 -A2 "panicked at" "$T/test.log" | tail -n +2 | tr '\n' ' ' | cut -c1-300)
echo "plan_pin_base: red (${why:-cargo test exited $code with no failed test named}${why2:+: $why2})"
exit 1
