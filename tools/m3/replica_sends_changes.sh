#!/usr/bin/env bash
# replica_sends_changes.sh: A COMMIT SENDS THE OTHER MACHINE ONLY THE ROWS IT CHANGED, NOT THE WHOLE VAULT (row
# m3-replica-sends-only-what-changed; q78, found by m3-ten-companies-one-vault: after every commit the host's loop passed
# over every row of the vault for each machine it hands units to, so every call cost O(vault)). The mend: a hand-over is
# only the rows the Store's feed names since the commit the other machine applied (Gate::units_since, Replica's
# units_for_rows); the whole vault is passed over only for a machine new to this open, when its wants changed, or when
# the feed no longer keeps what follows that commit, and the host's loop says which.
# Its OWN throwaway vault of two replicas on two temporary folders of this machine (the test
# hosts/node/tests/carriage/sends_changes.rs, two hosts joined by the path in memory and moved by their own loops): no
# unit, no lane or trial folder, no key printed. With M1_HOST_B set it still runs both replicas here, and says so.
#   stages   filled with records in stages (M3_STAGES, default 0,200,2000): at each, three commits, each with the rows
#            the hand-over after it passed over and the time of the call and of the turn that hands it over, beside the
#            whole vault's pass (kept callable) for the same machine; the rows a commit passes over must not grow;
#   equal    after commits with B away and back, two commits close together, a change of B's wants (shallow, then a
#            full copy again) and a restart of each side, B holds every unit the full pass sends it, each as sent, and
#            every record of A;
#   pruned   a feed pruned past the commit B applied (B away longer than the feed is kept) falls back to the whole
#            vault and says so.
#   [M3_STAGES=0,200,2000] bash tools/m3/replica_sends_changes.sh
# One line a case, then the last line: "replica_sends_changes: green: a commit sends the other machine only what changed
# ... and B equals the full pass" or "replica_sends_changes: red: <why>". Builds with this tree's cargo.
# M3 piece: 5
# Exit 0 green, 1 red, 2 usage.
set -uo pipefail
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
ROOT=$(cd "$HERE/../.." && pwd)
[ $# -eq 0 ] || { sed -n '2,${/^#/!q;p}' "$0"; exit 2; }
exec < /dev/null
T=$(mktemp -d /tmp/replica-sends-changes.XXXXXX)
trap 'rm -rf "$T"' EXIT
export CARGO_BUILD_JOBS=${CARGO_BUILD_JOBS:-4} M3_STAGES=${M3_STAGES:-0,200,2000}
[ -z "${M1_HOST_B:-}" ] || echo "two machines: both replicas run on this machine (the check's path is the one in memory)"
( cd "$ROOT" && PATH=$HOME/.cargo/bin:$PATH cargo test -q -p host-node --test host carriage::sends_changes -- --nocapture --test-threads 1 ) > "$T/run.log" 2>&1
rc=$?
grep -E '^(full copy|stage|stages|away|two commits|wants|a restart|pruned|equal)' "$T/run.log"
if [ "$rc" != 0 ] || ! grep -q '^equal: ' "$T/run.log"; then
  why=$(grep -m1 -A1 -E 'panicked|^error' "$T/run.log" | tr '\n' ' ' | cut -c1-400)
  echo "replica_sends_changes: red: ${why:-the test exited $rc}"
  exit 1
fi
per=$(sed -n 's/^stages: rows passed over per commit (most of three) \(.*\) against the vault.s rows \(.*\)$/\1 rows a commit against \2 rows in the vault/p' "$T/run.log")
echo "replica_sends_changes: green: a commit sends the other machine only what changed ($per) and B equals the full pass"
