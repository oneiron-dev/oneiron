# pack-build-cache: notes (second run: the mends of a second reading)

**The three numbers** (on the builders' machine, shared with other builders; `tools/crate_seconds.sh pack-build-cache`
three times, `JOBS=4`): `cargo check -p pack-build-cache` after a one-line edit 0.23 to 0.63 s (budget 10 s);
`cargo test -p pack-build-cache` 1.9 to 3.4 s with the build of the test binary (the 25 tests themselves run in about
1 s); lines of Rust 1,456, of which 864 code (`src/` without `src/tests.rs`, about a third doc comments) and 592 tests.
The outside crate `sha2 = "=0.10.9"` (the old cache's) was already in the workspace's lock: no first build to measure.

## The shape (changed in this run)
A result is a **record of Memory's** (`buildcache.result`, `Shape::Record`, as the brief's section 2 names it), written
with Memory's move from the commits that name its inputs. Its text is its output paths; its fields are the step's key
as text and the result in the stored form by name; its large bytes (the outputs, the log) are bound to the record. The
view narrows it as every record (place, level, the readers of its sources). An erase of one of its commits or of the
record itself takes it with its lineage and its large bytes, with no body of this pack present. The pack keeps no
table of its own.
- **A result with no commit input names no source.** No row of the vault holds its inputs: they are bytes named by a
  digest. It is ground truth handed in by the storer, a record like any other: the Owner's erase of the record takes
  it with its bytes (proved with the body switched off), and `buildcache.remove` deletes it. Under the default it is
  served only to the one whose act stored it.
- `buildcache.remove` takes a record out by the core's `memory.delete`, an act inside the caller's: the lineage row
  goes with the record. The pack therefore asks for `memory.delete` with the install (the brief said "the Grant it
  asks for itself: none"), and a caller of `buildcache.remove` needs `memory.delete` at the place as well.
- A lookup reads the kind's records at the place and keeps those whose key field is the key asked: every result at
  the place is read once for each lookup (need BCACHE-N6). A record of the kind that does not read or names no key is
  answered `buildcache.result_corrupt` at every lookup at its place until it is removed by its id.

## Who is served (changed in this run)
What a caller says is not proof. The run tree a lookup names and the storer's word that its fence was proved open
nothing (need BCACHE-N4). A result is served to the one whose act stored it: the stamp the Gate wrote on the record.
With `buildcache.reuse` at `any` it is served to every reader who is shown it. Results under one key whose outputs
differ are `differs` for everyone but a storer whose own results agree. Every run keeps a record of its own: a store
is never answered another run's result, so its undo never removes one; the same run handing in the same outputs again
writes nothing and says so (`StoreOutput::written`); that repeat is the caller's own record by its stamp, and the
proved actor is part of a record's origin, so two callers who name one run do not meet in one record. The old "equal content is one version" became "equal outputs of
two runs are two records over the same large bytes, and do not differ".

## The gate (brief section 6), sentence by sentence
| # | Sentence | Result | Test (in `tests/build_cache/main.rs`) |
| --- | --- | --- | --- |
| 1 | store, then lookup with the same key: same paths and hashes; the receipt names the run | PASSED for paths, hashes, bytes, the run in the output, and the receipts' words `buildcache.stored` and `buildcache.hit`; NOT PASSED for the run's id in the receipt: BCACHE-N1 | `store_then_lookup_with_the_same_key_gives_the_same_paths_and_hashes_and_names_the_run_that_made_it` |
| 2 | one input changed: a miss; two callers one key; another tool or platform another key | PASSED | `one_input_changed_is_a_miss_two_callers_get_one_key_and_another_tool_or_platform_another_key` |
| 3 | close, reopen, tick: still hits, nothing recovered, no row of a running build | PASSED (the tick's report: its own receipt alone, no refusal, nothing drained) | `close_reopen_and_tick_the_result_still_hits_nothing_is_recovered_and_no_row_of_a_running_build_exists` |
| 4 | a reader who may not see one input gets no hit | NOT PASSED: waits for the pack code-history (a `code.commit` row to name, and its read verb). Built: the record is written from its commits, so the view withholds it | none |
| 5 | erase one input: every result built from it is gone, with its bytes | NOT PASSED: waits for the pack code-history. Built: Memory's lineage from the commit; the erase of a record itself is proved | `an_erase_of_a_result_reaches_its_output_bytes_its_log_and_every_row` |
| 6 | share at `vault`: no read from another vault; marked bytes served to no one | first half NOT PASSED: waits for the pack vault-federation (nothing shares wider than one vault, and no key promises it); second half NOT PASSED: BCACHE-N2 | none (`the_declaration_is_stable_and_declares_no_key_that_no_code_reads` holds the key out) |
| 7 | unequal outputs under one key: both kept, `differs`, neither reused; a result with no named commit used only by its run tree | first half PASSED (another person is answered `differs`); second half NOT PASSED: BCACHE-N4. Proved today: it is used only by the one whose act stored it, and a run tree named by another caller opens nothing | `two_results_under_one_key_whose_outputs_differ_are_both_kept_the_key_differs_and_neither_is_used_by_another_caller`, `a_result_is_served_to_the_one_whose_act_stored_it_and_a_run_tree_named_by_another_caller_opens_nothing` |
| 8 | no loss reached; after remove the step again makes the same result | PASSED (stored again as a new run: the same paths and hashes) | `every_row_is_derived_and_after_remove_running_the_step_again_makes_the_same_result` |

The four every pack owes: installed and used with no step by hand (sentence 1's test), close/reopen/tick (sentence 3's),
a second reader (`a_second_reader_who_must_not_see_does_not_see`), an erase with the body switched off
(`an_erase_of_a_result_reaches_its_output_bytes_its_log_and_every_row`).

Further door tests: `with_reuse_at_any_another_caller_gets_a_hit_and_under_the_default_a_miss` (the one Setting the
body reads, by a second person); `a_lookup_gives_no_bytes_it_was_not_asked_for_and_a_stretch_of_the_log_when_asked`
(also: the lookup's earlier form is still read, a refusal of the core keeps its own word);
`two_runs_of_one_key_with_equal_outputs_do_not_differ_and_a_repeat_of_one_run_writes_nothing` (the invariant of the
dropped `leg.rs`, FIX 9638 and FIX 9941); `a_result_stored_on_one_machine_hits_on_a_second_machine_of_the_vault_with_its_bytes`;
`an_input_named_as_a_commit_that_is_no_commit_row_is_refused`; `a_step_with_no_command_or_an_undeclared_output_is_refused`.
The five receipt words are each asserted on a receipt the Gate wrote: `stored`, `hit`, `missed`, `differs`, `removed`.
The corrupt record is proved on the pure check (`src/tests.rs`): no verb writes a corrupt record through the door.

No ceiling was added on the input: every loop of the body is linear or n log n in the items of the input itself, nothing
recurses, and postcard's lengths are bounded by the frame's bytes. The read of every result at a place is BCACHE-N6.

## The old lines (OLD at fc850abbb26)
| Piece | Old file (lines) | New |
| --- | --- | --- |
| PORT the key | `build_cache/reapi.rs` (117) and the step's checks of `build_cache.rs` | `src/reapi.rs` (181, with the step's checks) |
| PORT compare, get and put | `build_cache.rs` (615) | `src/body.rs` (319) |
| REWRITE the declaration and the kind | `build_cache/tables.rs` (17), `command_spec.rs` (7), the wire and store forms (95) | `src/lib.rs`, `src/declaration.rs`, `src/forms.rs` (362, half of it doc comments) |
| REWRITE who shares | `build_cache/account.rs` (93) | nothing yet: one vault, no key (CHOICE[BCACHE-2]); no account in any input (BCACHE-I2) |
| DROP the reservation | `build_cache/leg.rs` (247) | nothing (CHOICE[BCACHE-3]); two callers of one key both run; unequal outputs fall under `differs` |

Rules of the old files kept, each with where: empty argv refused; a real REAPI Directory's digest IS the Action's input
root (`InputValue::Root`, alone among the inputs), else the descriptor Directory, so a digest of another sort is never
passed off as SHA-256; an environment variable or a platform property named twice refused (the two lists are a map on
the wire); declared output path checked without normalising (NUL, backslash, `:` in the first segment, empty, `.`,
`..` segments); outputs sorted, a repeated one refused; an output not declared refused; "only an absent row is a
miss": a record that does not read, is not of the key it stands under (`verify_action_key`) or holds outputs out of
order is answered `buildcache.result_corrupt` and never removed by a read. Not carried, with the reason: the account
check (no account in the input); the artifact version references (outputs are large bytes bound to the record);
`produced_at` (the row's stamp); `referenced_bytes` and its overflow check (the Store counts large bytes); the schema
byte and the MessagePack checks (the strict reader of the stored form); the older stored form of lines 78 to 81 of
`reapi.rs` (a rebuild has no older data). Carried in part: "a result whose bytes are not all here is not served": a
lookup opens only the stretch asked for and answers `buildcache.bytes_not_here` for that one; the outputs not asked
for are not checked (need BCACHE-N7: a question that opens nothing).

The workspace names no protobuf encoder (the root manifest has none), so the old hand-written `field` and `varint` of
`build_cache/reapi.rs` are ported; the field numbers of Action, Command, Digest, Directory and FileNode are REAPI's.
Hex is the base's (`core_pack_api::base::hex`).

## What stays after an erase, and why
Nothing of the pack's. The erase of a result's record takes the record, its lineage, its output bytes and its log:
proved by `blobs_in_use`, the files of large bytes and a scan of every stored row for the output's bytes, the log and
the path. A result written from a commit is also taken by that commit's erase (proof waits for code-history). A
write's answer holds ids and counts only; a refusal names a record's id, never a path.

## What is NOT done, each with its reason
- Sentences 4 and 5: the pack code-history is not built (no `code.commit` row, no names file, no read verb). A store
  that names a commit is refused today (`buildcache.step_invalid`).
- Sentence 6, first half: sharing wider than one vault comes with the pack vault-federation. `buildcache.share` is NOT
  declared while no code reads it; it comes back, RISKY, with the code that shares. Second half: BCACHE-N2.
- Sentence 7, second half, and reuse under the default by another caller: BCACHE-N4 (the run tree and the fence's
  proof are a caller's words today).
- Sentence 1, the run's id in the receipt: BCACHE-N1.
- `buildcache.disk.share` of the brief: not declared (BCACHE-N3).
- A test of a second machine that holds the record and not yet its bytes (G108).
- The lineage row beside a removed result: follows from the shape (the core's delete takes it); no test removes a
  result written from a commit until code-history is there.

## The names others lean on
`NAMES.md` in the job folder, and `src/forms.rs`: `buildcache.key`, `buildcache.lookup`, `buildcache.store`,
`buildcache.remove`, the forms `Step`, `NamedInput`, `InputValue`, `ReapiDigest`, `StoreArgs`, `StoreOutput`,
`LookupArgs`, `LookupOutput`, `ResultSeen`, `StoredOutput`, `OutputRead`, `Stretch`, `RemoveArgs`, `RemoveOutput`,
`Fence`, `OutputFile`. Every verb reads its place from the input: call it at the repository's project. The key:
`src/reapi.rs`. Changed in this run, each at the end of its form: `InputValue::Root`, `StoreOutput::written`,
`LookupArgs::log` (the earlier form is still read), `ResultSeen::log_bytes`, `LookupOutput::Differs { results }`;
`Step::env` and `Step::platform` are lists of pairs (the same bytes on the wire as the maps they were).
