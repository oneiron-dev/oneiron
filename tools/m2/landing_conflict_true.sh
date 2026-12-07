#!/usr/bin/env bash
# landing_conflict_true.sh: A LANDING'S CONFLICT REPORT KEEPS A FILE NAME WITH A SPACE WHOLE AND CALLS NO CLEAN MERGE A
# CONFLICT (row t25-26-landing-conflict-true; the batch read of the TEAM, findings TEAM-25 and TEAM-26).
#   [M1_PROGRAM=<oneiron>] bash tools/m2/landing_conflict_true.sh
# The findings' booked checks, as written, in tools/review/test_team_landing.py (class Landing: the real program in a
# scratch vault of each test's own, a real repository, a git shim that refuses every push; nothing leaves the machine):
#   TEAM-25  test_a_conflict_file_name_with_a_space_is_kept_whole
#   TEAM-26  test_a_nonconflicting_diverged_target_is_not_a_false_conflict_without_a_repo_identity
#            test_a_nonconflicting_diverged_target_is_decided_by_the_push_not_a_conflict (its control)
# and, as controls of the ordinary conflict, test_a_passed_run_is_bound_to_the_handed_in_head_through_a_conflict_and_no_push
# and test_a_conflict_hand_back_can_be_mended_and_handed_in_again. With no M1_PROGRAM the program of this tree is built.
# One line: "landing_conflict_true: green (...)" or "landing_conflict_true: red: <the first test not passed>".
# Exit 0 green, 1 red, 2 usage.
set -uo pipefail
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
ROOT=$(cd "$HERE/../.." && pwd)
[ $# -eq 0 ] || { sed -n '2,${/^#/!q;p}' "$0"; exit 2; }
exec < /dev/null
T=$(mktemp -d /tmp/m2-land-conflict.XXXXXX)
trap 'rm -rf "$T"' EXIT
red() { echo "landing_conflict_true: red: $*"; exit 1; }
M1_PROGRAM=${M1_PROGRAM:-}
case "$M1_PROGRAM" in ""|/*) ;; *) M1_PROGRAM=$PWD/$M1_PROGRAM ;; esac
if [ -z "$M1_PROGRAM" ]; then
  read -r pkg bin < <(python3 -I -c 'import sys, tomllib; t = tomllib.load(open(sys.argv[1], "rb")); p = t["package"]["name"]; b = [x.get("name", p) for x in t.get("bin", [])]; print(p, b[0] if b else p)' "$ROOT/hosts/home/Cargo.toml" 2>/dev/null)
  [ -n "${pkg:-}" ] || red "no M1_PROGRAM, and this tree has no program of hosts/home to build"
  ( cd "$ROOT" && PATH=$HOME/.cargo/bin:$PATH && cargo build -q -p host-node && cargo build -q -p "$pkg" ) > "$T/build.log" 2>&1 \
    || red "the program of this tree does not build: $(grep -m1 -E '^error' "$T/build.log" | cut -c1-200)"
  M1_PROGRAM=${CARGO_TARGET_DIR:-$ROOT/target}/debug/$bin
fi
[ -x "$M1_PROGRAM" ] || red "no program at $M1_PROGRAM"
# the booked file runs CARGO_TARGET_DIR/debug/oneiron: a folder of the check's own holds that name for the program
mkdir -p "$T/target/debug" && ln -sf "$M1_PROGRAM" "$T/target/debug/oneiron"
n=0
for t in Landing.test_a_conflict_file_name_with_a_space_is_kept_whole \
         Landing.test_a_nonconflicting_diverged_target_is_not_a_false_conflict_without_a_repo_identity \
         Landing.test_a_nonconflicting_diverged_target_is_decided_by_the_push_not_a_conflict \
         Landing.test_a_passed_run_is_bound_to_the_handed_in_head_through_a_conflict_and_no_push \
         Landing.test_a_conflict_hand_back_can_be_mended_and_handed_in_again; do
  ( cd "$ROOT" && CARGO_TARGET_DIR=$T/target timeout 300 python3 -IB tools/review/test_team_landing.py "$t" ) > "$T/test.log" 2>&1 \
    || red "$t: $(grep -m1 -E '^(AssertionError|[A-Za-z]*Error)' "$T/test.log" | cut -c1-300)"
  echo "passed: $t"; n=$((n + 1))
done
echo "landing_conflict_true: green ($n booked tests of tools/review/test_team_landing.py as written: a conflict in 'the plan.md' is handed back naming that one file; a clean diverged merge with no repository identity is no conflict and goes on to the push, as with one; the ordinary conflict and its mend hold)"
