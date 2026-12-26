#!/usr/bin/env bash
# host_tests.sh: host-home's tests in its one test program `all`, by a filter; a filter that matches no test fails.
#   tools/host_tests.sh <filter> [<more cargo test args>]
# Runs `cargo test --locked --offline -p workspace-hack -p host-home --test all -- <filter>` from the workspace root,
# the more args after the filter (--exact, --skip <name>, --test-threads=1, --nocapture). The test `x` of
# tests/<file>.rs is `<file>::x` in `all`. Cargo's output is passed on as it comes. When its summary says 0 passed and
# 0 failed, the filter matched no test: it says "no test matched <filter>" and exits 3, where cargo exits 0.
# Exit: 0 what matched ran and passed; 3 no test matched; 2 no filter; else cargo's own (101: a test or the build failed).
set -u -o pipefail
cd "$(dirname "$0")/.." || exit 2
[ $# -ge 1 ] || { sed -n '2,8p' "$0" >&2; exit 2; }
filter=$1
shift
out=$(mktemp "${TMPDIR:-/tmp}/host_tests.XXXXXX") || exit 2
trap 'rm -f -- "$out"' EXIT
cargo test --locked --offline -p workspace-hack -p host-home --test all -- "$filter" "$@" | tee "$out"
code=${PIPESTATUS[0]}
[ "$code" -eq 0 ] || exit "$code"
# Each summary: `test result: ok. 3 passed; 0 failed; 1 ignored; 0 measured; 1200 filtered out; finished in 9.01s`.
ran=$(awk '/^test result: / { for (i = 1; i < NF; i++) if ($(i + 1) ~ /^(passed|failed);$/) n += $i }
  END { print n + 0 }' "$out")
if [ "$ran" -eq 0 ]; then
  echo "no test matched $filter" >&2
  exit 3
fi
exit 0
