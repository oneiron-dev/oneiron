#!/usr/bin/env bash
# build_size.sh: megabytes of the built workspace and the peak memory of its test run.
#   tools/build_size.sh [--release]
# Builds every test of the workspace (dev profile, or release with --release), then prints: megabytes of the target folder
# (target/, or CARGO_TARGET_DIR: give it an empty folder for a number that holds no older build), megabytes of
# the test binaries, megabytes of the largest of them, and the peak resident memory in megabytes of the largest process of
# `cargo test --workspace` (GNU time). A first baseline for "megabytes installed" and "memory used", taken for nothing.
# Exit 0; 1 when the build or the tests fail.
set -u -o pipefail
cd "$(dirname "$0")/.."
profile=debug; flag=()
[ "${1:-}" = "--release" ] && { profile=release; flag=(--release); }
target=${CARGO_TARGET_DIR:-target}
cargo test --workspace "${flag[@]}" --no-run -q 2>/dev/null || exit 1
target_mb=$(du -sm "$target" | cut -f1)
bins=$(find "$target/$profile/deps" -maxdepth 1 -type f -perm -u+x ! -name '*.so' ! -name '*.d' 2>/dev/null)
bins_mb=$(du -cm $bins 2>/dev/null | tail -1 | cut -f1)
largest=$(du -m $bins 2>/dev/null | sort -n | tail -1 | tr '\t' ' ')
# The largest resident set of any one process of the test run (cargo or a test binary), read from the kernel's
# accounting of this run's children; no outside tool.
peak_kb=$(python3 -I -c '
import resource, subprocess, sys
r = subprocess.run(sys.argv[1:], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
print(resource.getrusage(resource.RUSAGE_CHILDREN).ru_maxrss)
sys.exit(r.returncode)' cargo test --workspace "${flag[@]}" -q)
rc=$?
printf 'profile\t%s\ntarget_mb\t%s\ntest_binaries_mb\t%s\nlargest_test_binary_mb\t%s\npeak_memory_mb_of_the_test_run\t%s\n' \
  "$profile" "$target_mb" "$bins_mb" "$largest" "$(( ${peak_kb:-0} / 1024 ))"
exit $rc
