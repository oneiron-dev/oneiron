#!/usr/bin/env bash
# crate_seconds.sh: the three numbers of a crate: seconds to check it after a one-line edit, seconds of its tests, lines of Rust.
#
#   tools/crate_seconds.sh <crate> [<crate> ...]     e.g.  tools/crate_seconds.sh core-store
#   tools/crate_seconds.sh --all                     every member of the workspace
#   RUNS=3 (default) check runs per crate, the median is taken; JOBS=<n> sets cargo's job count (default: cargo's own).
#
# For each crate: a private const with a new name is appended to its root file (src/lib.rs), then
#   check_s     median wall seconds of `cargo check -p <crate>` after such an edit (warm: one untimed check first)
#   workspace_s wall seconds of `cargo check --workspace` after one more such edit (what the edit makes the machine check again)
#   test_s      wall seconds of `cargo test -p <crate>` after one more such edit (build and run together)
#   rust_lines  lines of the crate's *.rs files
# The root file is put back byte for byte, with its old modification time. One row per crate is printed and written to
# target/figures/crate_seconds.tsv (the budget check reads it). Run it on the measuring machine, with nothing else building.
# Exit 0; 1 when a cargo command failed; 2 on a crate that is no member.
set -u -o pipefail
cd "$(dirname "$0")/.."
runs=${RUNS:-3}
[ -n "${JOBS:-}" ] && export CARGO_BUILD_JOBS=$JOBS
[ $# -ge 1 ] || { sed -n '2,6p' "$0"; exit 2; }
members=$(cargo metadata --format-version 1 --no-deps 2>/dev/null | python3 -I -c '
import json, os, sys
d = json.load(sys.stdin)
for p in d["packages"]:
    print(p["name"], os.path.relpath(os.path.dirname(p["manifest_path"])))') || { echo "cargo metadata failed" >&2; exit 1; }
if [ "$1" = "--all" ]; then set -- $(awk '{print $1}' <<<"$members"); fi
now() { date +%s.%N; }
secs() { awk -v a="$1" -v b="$2" 'BEGIN { printf "%.2f", b - a }'; }
mkdir -p target/figures
out=target/figures/crate_seconds.tsv
[ -s "$out" ] || printf 'crate\tcheck_s\tworkspace_s\ttest_s\trust_lines\thost\twhen\n' > "$out"
printf '%-22s %8s %12s %8s %11s\n' crate check_s workspace_s test_s rust_lines
rc=0; n=0
for crate in "$@"; do
  folder=$(awk -v c="$crate" '$1 == c {print $2}' <<<"$members")
  [ -n "$folder" ] || { echo "$crate is no member of this workspace" >&2; exit 2; }
  root=$folder/src/lib.rs
  keep=$(mktemp); cp -p "$root" "$keep"
  edit() { n=$((n + 1)); printf '\n#[allow(dead_code)]\nconst CRATE_SECONDS_EDIT_%s_%s: u32 = %s;\n' "$$" "$n" "$n" >> "$root"; }
  cargo check -q -p "$crate" 2>/dev/null || rc=1
  times=()
  for _ in $(seq "$runs"); do edit; a=$(now); cargo check -q -p "$crate" 2>/dev/null || rc=1; times+=("$(secs "$a" "$(now)")"); done
  check=$(printf '%s\n' "${times[@]}" | sort -n | sed -n "$(( (runs + 1) / 2 ))p")
  cargo check -q --workspace 2>/dev/null || rc=1
  edit; a=$(now); cargo check -q --workspace 2>/dev/null || rc=1; ws=$(secs "$a" "$(now)")
  cargo test -q -p "$crate" >/dev/null 2>&1 || rc=1
  edit; a=$(now); cargo test -q -p "$crate" >/dev/null 2>&1 || rc=1; test=$(secs "$a" "$(now)")
  cp -p "$keep" "$root"; rm -f "$keep"
  lines=$(find "$folder" -name '*.rs' -not -path '*/target/*' -print0 | xargs -0 cat | wc -l)
  printf '%-22s %8s %12s %8s %11s\n' "$crate" "$check" "$ws" "$test" "$lines"
  printf '%s\t%s\t%s\t%s\t%s\t%s\t%s\n' "$crate" "$check" "$ws" "$test" "$lines" "$(uname -n)" "$(date '+%F %T')" >> "$out"
done
exit $rc
