#!/usr/bin/env bash
# replica_owes_left_out.sh: WHAT A CHANGES-ONLY HAND-OVER LEFT OUT IS OWED TO THE OTHER MACHINE AND GOES AGAIN WITH NO
# RESTART (row m3-replica-owes-what-a-hand-over-left-out; q82 (1) to (3), left by m3-replica-sends-only-what-changed).
# A commit hands the other machine only what changed since the commit it applied (tools/m3/replica_sends_changes.sh);
# three cases left it behind until the next open of a host. The mend: the host's loop keeps what each machine is owed
# beyond the changes (a hand-over that left rows out, a word of the other machine that it refused units of one) and
# passes over the whole vault at the following commits until a hand-over is applied that owes nothing; the mark of a
# machine's wants carries the kinds that stay on this machine, so a kind that starts to travel is one whole pass.
# Each case on its OWN throwaway vault of two replicas on two temporary folders of this machine (the test
# hosts/node/tests/carriage/owes_left_out.rs, two hosts joined by the path in memory and moved by their own loops): no
# unit, no lane or trial folder, no key printed; no host is closed until its case is over, then only to read both Stores.
#   left out  a row whose large bytes cannot be read on host A at its commit is left out; the bytes come back, and the
#             following commits hand it again;
#   travels   a kind that stayed on host A starts to travel (the Owner's accepted upgrade of its pack): its old rows go;
#   refused   units host B refuses beside units it takes (spoiled on the way): B's word names them, A hands them again;
#   steady    after each case a commit passes over only the rows it changed, as before it.
#   bash tools/m3/replica_owes_left_out.sh
# One line a case, then the last line: "replica_owes_left_out: green: both replicas hold the same rows after each of the
# three cases with no restart, and a steady commit passes over only what it changed (...)" or
# "replica_owes_left_out: red: <why>". Builds with this tree's cargo.
# M3 piece: 5
# Exit 0 green, 1 red, 2 usage.
set -uo pipefail
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
ROOT=$(cd "$HERE/../.." && pwd)
[ $# -eq 0 ] || { sed -n '2,${/^#/!q;p}' "$0"; exit 2; }
exec < /dev/null
T=$(mktemp -d /tmp/replica-owes-left-out.XXXXXX)
trap 'rm -rf "$T"' EXIT
export CARGO_BUILD_JOBS=${CARGO_BUILD_JOBS:-4}
[ -z "${M1_HOST_B:-}" ] || echo "two machines: both replicas run on this machine (the check's path is the one in memory)"
( cd "$ROOT" && PATH=$HOME/.cargo/bin:$PATH cargo test -q -p host-node --test host carriage::owes_left_out -- --nocapture --test-threads 1 ) > "$T/run.log" 2>&1
rc=$?
grep -E '^(left out|travels|refused|steady):' "$T/run.log"
if [ "$rc" != 0 ] || ! grep -q '^steady: ' "$T/run.log"; then
  why=$(grep -m1 -A1 -E 'panicked|^error' "$T/run.log" | tr '\n' ' ' | cut -c1-400)
  echo "replica_owes_left_out: red: ${why:-the test exited $rc}"
  exit 1
fi
per=$(sed -n 's/^steady: rows passed over by a steady commit, before and after each case: \(.*\)$/\1/p' "$T/run.log")
echo "replica_owes_left_out: green: both replicas hold the same rows after each of the three cases with no restart, and a steady commit passes over only what it changed (rows passed over before and after each case: $per)"
