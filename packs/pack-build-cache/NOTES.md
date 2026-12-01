# pack-build-cache: notes (first build)

**The three numbers** (on the builders' machine, shared with up to eleven other builders; `tools/crate_seconds.sh
pack-build-cache` three times, `JOBS=4`): `cargo check -p pack-build-cache` after a one-line edit 0.56 to 1.20 s (the
brief hoped for 0.25 s; budget 10 s); `cargo test -p pack-build-cache` 3.5 to 6.1 s with the build of the test binary
(the 21 tests themselves run in 0.9 to 1.4 s); lines of Rust 1,139, of which 727 code (`src/` without `src/tests.rs`,
about a third doc comments) and 412 tests. The outside crate `sha2 = "=0.10.9"` (the old cache's) was already built in
the workspace's lock and target: its first build here cost nothing measurable.

## The gate (brief section 6), sentence by sentence
| # | Sentence | Result | Test (in `tests/build_cache/main.rs`) |
| --- | --- | --- | --- |
| 1 | store, then lookup with the same key: same paths and hashes; the receipt names the run | PASSED for paths, hashes, bytes and the run in the output; NOT PASSED for "in the receipt": BCACHE-N1 | `store_then_lookup_with_the_same_key_gives_the_same_paths_and_hashes_and_names_the_run_that_made_it` |
| 2 | one input changed: a miss; two callers one key; another tool or platform another key | PASSED | `one_input_changed_is_a_miss_two_callers_get_one_key_and_another_tool_or_platform_another_key` |
| 3 | close, reopen, tick: still hits, nothing recovered, no row of a running build | PASSED | `close_reopen_and_tick_the_result_still_hits_nothing_is_recovered_and_no_row_of_a_running_build_exists` |
| 4 | a reader who may not see one input gets no hit | NOT PASSED: waits for the pack code-history (the input is a `code.commit` row). Built: a result names its commits as sources and the lookup serves none whose commit the view does not give | none |
| 5 | erase one input: every result built from it is gone, with its bytes | NOT PASSED: waits for the pack code-history. Built: Memory's lineage from the commit (`put_table_row` with the commit as source); the erase of a result row itself is proved | `an_erase_of_a_result_reaches_its_output_bytes_its_log_and_every_row` |
| 6 | share at `vault`: no read from another vault; marked bytes served to no one | first half PASSED; second half NOT PASSED: BCACHE-N2 | `with_share_at_vault_no_read_from_another_vault_is_served` |
| 7 | unequal outputs under one key: both kept, `differs`, neither reused; a result with no named commit used only by its run tree | PASSED (both halves) | `two_results_under_one_key_whose_outputs_differ_are_both_kept_the_key_differs_and_neither_is_used_by_another_caller`, `a_result_whose_inputs_are_not_a_named_commit_is_used_only_by_the_run_tree_that_made_it` |
| 8 | no loss reached; after remove the step again makes the same result | PASSED | `every_row_is_derived_and_after_remove_running_the_step_again_makes_the_same_result` |

The four every pack owes: installed and used with no step by hand (sentence 1's test), close/reopen/tick (sentence 3's),
a second reader (`a_second_reader_who_must_not_see_does_not_see`), an erase with the body switched off
(`an_erase_of_a_result_reaches_its_output_bytes_its_log_and_every_row`: the vault reopened with no body of the pack, a
call refused `gate.not_available_here`, then the Owner's erase).

Further door tests: `a_result_stored_on_one_machine_hits_on_a_second_machine_of_the_vault_with_its_bytes` (the kind
travels), `two_callers_of_one_key_with_equal_outputs_make_one_result` (the invariant of the dropped `leg.rs`, FIX 9638
and FIX 9941), `an_input_named_as_a_commit_that_is_no_commit_row_is_refused`,
`a_step_with_no_command_or_an_undeclared_output_is_refused`.

No ceiling was added on the input: every loop of the body is linear or n log n in the items of the input itself, nothing
recurses, and postcard's lengths are bounded by the frame's bytes.

## The old lines (OLD at fc850abbb26)
| Piece | Old file (lines) | New |
| --- | --- | --- |
| PORT the key | `build_cache/reapi.rs` (117) and the step's checks of `build_cache.rs` | `src/reapi.rs` (161, with the step's checks) |
| PORT compare, get and put | `build_cache.rs` (615) | `src/body.rs` (229) |
| REWRITE the declaration and the kind | `build_cache/tables.rs` (17), `command_spec.rs` (7), the wire and store forms (95) | `src/lib.rs`, `src/declaration.rs`, `src/forms.rs` (330, half of it doc comments) |
| REWRITE who shares | `build_cache/account.rs` (93) | the risky key `buildcache.share` (CHOICE[BCACHE-2]); no account in any input (BCACHE-I2) |
| DROP the reservation | `build_cache/leg.rs` (247) | nothing (CHOICE[BCACHE-3]); two callers of one key both run; unequal outputs fall under `differs` |

Rules of the old files kept, each with where: empty argv refused; declared output path checked without normalising (NUL,
backslash, `:` in the first segment, empty, `.`, `..` segments); outputs sorted, a repeated one refused; an output not
declared refused; equal outputs under a stored key answer the result that stands (first writer wins); a stored row is
served only if its own key is the key read under, its outputs are in canonical order with valid paths, and its bytes are
here; a row that fails admission is not served and never removed ("only an absent row is a miss"); a digest of another
sort is never passed off as SHA-256 (the descriptor Directory). Not carried, with the reason: a duplicate env or platform
name (the form is a map: it cannot be said); the account check (no account in the input); the artifact version
references (outputs are large bytes, staged and used by the row); `produced_at` (the row's stamp); `referenced_bytes` and
its overflow check (the Store counts large bytes); the schema byte and the MessagePack checks (the strict reader of the
stored form); the older stored form of lines 78 to 81 of `reapi.rs` (a rebuild has no older data).

## What stays after an erase, and why
The erase of a result row takes the row, its output bytes and its log (both large bytes used by it alone): proved by
`blobs_in_use` and the files of large bytes, and no stored row holds its path. A result that names a commit is also
taken by that commit's erase (Memory's lineage; proof waits for code-history). Nothing of the pack's is kept on purpose.

## Doubts for the second reader
- A result with no named commit hangs on no source: only an erase of the row itself reaches its paths and log.
- `run`, `run_tree` and `fence.proved` are the caller's words (a holder of `buildcache.store`, given by name to whoever
  may run checks and builds). They decide reuse, not who may see: BCACHE-N4.
- Equal outputs stored by a second run answer the first result: a proved fence never replaces an unproved one.
- `buildcache.share` is read by no code: with no `vault-federation` nothing crosses a vault at either value. It is
  declared because ruling (a) makes it the risky guard before outputs leave.
- `buildcache.disk.share` of the brief is not declared (BCACHE-N3).

## What is NOT done
Sentences 4 and 5 (code-history), sentence 1's receipt half (BCACHE-N1), sentence 6's second half (BCACHE-N2). A test
of two machines (G108: the pack answers `buildcache.bytes_not_here`).

## The names others lean on
`NAMES.md` in the job folder, and `src/forms.rs`: `buildcache.key`, `buildcache.lookup`, `buildcache.store`,
`buildcache.remove`, the forms `Step`, `NamedInput`, `InputValue`, `ReapiDigest`, `StoreArgs`, `StoreOutput`,
`LookupArgs`, `LookupOutput`, `ResultSeen`, `StoredOutput`, `OutputRead`, `RemoveArgs`, `RemoveOutput`, `Fence`,
`OutputFile`. Every verb reads its place from the input: call it at the repository's project. The key: `src/reapi.rs`.
