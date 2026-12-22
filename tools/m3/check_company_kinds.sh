#!/usr/bin/env bash
# check_company_kinds.sh: A COMPANY'S KIND OF NOTE IS ITS OWN (row company-local-note-kinds). Two companies, each a
# project started with a signed birth in the root's one world, register one name of a kind with different visibility.
# Each keeps its own defaults in its list of kinds, each list of notes has its own note, and the Owner's bounded list
# at the root has both of his notes, each read with the defaults of its own place.
#   bash tools/m3/check_company_kinds.sh
# Runs, offline, the pack's tests of it: packs/pack-notes/tests/company_kinds.rs, each case in a disposable rooted vault
# of its own on this machine, and the keys of packs/pack-notes/src/body/project_kind.rs. No unit, no door, no model, no
# key printed. Every case below must have run and passed, by its name. One line a case, then the last line:
# "company note kinds green" only on success; else "company note kinds red: <why>" on standard error.
# Exit 0 green, 1 red, 2 usage.
set -euo pipefail
umask 077

HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
ROOT=$(cd "$HERE/../.." && pwd)
[ $# -eq 0 ] || { sed -n '2,${/^#/!q;p}' "$0" >&2; exit 2; }
exec < /dev/null

export CARGO_NET_OFFLINE=true CARGO_TERM_COLOR=never
export CARGO_BUILD_JOBS="${CARGO_BUILD_JOBS:-4}"
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$ROOT/target}"
if [[ $CARGO_TARGET_DIR != /* ]]; then export CARGO_TARGET_DIR="$ROOT/$CARGO_TARGET_DIR"; fi

# The row's case first, then what else holds it up.
CASES=(
  two_companies_keep_their_own_defaults_of_one_kind_and_the_owners_bounded_list_has_both_his_notes
  a_second_company_registers_the_same_defaults_and_its_own_narrowly_granted_lead_writes_the_kind
  a_registration_at_the_root_keeps_its_key_and_stands_for_a_company_that_made_none
  the_owners_page_leaves_out_what_a_second_lead_keeps_for_himself_and_is_filled_from_older_notes
  an_archived_kind_takes_no_new_note_in_its_own_company_alone_and_comes_back_with_new_defaults
  the_owners_list_by_edit_orders_the_notes_of_both_companies_together
  body::project_kind::tests::a_home_reads_its_own_registration_whoever_else_made_one
  body::project_kind::tests::no_key_is_two_homes_and_every_key_gives_its_name_back
)

T=$(mktemp -d "${TMPDIR:-/tmp}/company-kinds.XXXXXX")
trap 'rm -rf "$T"' EXIT
red() { echo "company note kinds red: $1" >&2; exit 1; }

rc=0
( cd "$ROOT" && PATH="$HOME/.cargo/bin:$PATH" cargo test --offline --locked -p pack-notes --lib --test company_kinds --no-fail-fast ) \
  > "$T/run.log" 2>&1 || rc=$?
for case in "${CASES[@]}"; do
  if grep -qxF "test $case ... ok" "$T/run.log"; then echo "passed: $case"; else
    why=$(grep -m1 -A2 -E 'panicked at|^error' "$T/run.log" | tr '\n' ' ' | cut -c1-500 || true)
    red "$case did not pass: ${why:-it did not run (cargo test exited $rc)}"
  fi
done
[ "$rc" = 0 ] || red "cargo test exited $rc: $(grep -m1 -A2 -E 'panicked at|^error' "$T/run.log" | tr '\n' ' ' | cut -c1-500 || true)"
echo "company note kinds green"
