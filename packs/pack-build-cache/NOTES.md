# pack-build-cache: notes (third run: the mends of the second reading)

**The three numbers** (on the builders' machine, shared with other builders; `tools/crate_seconds.sh pack-build-cache`
three times, `JOBS=4`): `cargo check -p pack-build-cache` after a one-line edit 0.23 to 0.63 s (budget 10 s);
`cargo test -p pack-build-cache` 1.9 to 3.4 s with the build of the test binary (the 28 tests themselves run in 1 to
3.5 s); lines of Rust 1,620, of which 907 code (`src/` without `src/tests.rs`, about a third doc comments) and 713 tests.
The outside crate `sha2 = "=0.10.9"` (the old cache's) was already in the workspace's lock: no first build to measure.

## The shape (changed in this run)
A result is a **record of Memory's** (`buildcache.result`, `Shape::Record`, as the brief's section 2 names it), written
with Memory's move from the commits that name its inputs. Its text is its output paths; its fields are the step's key
as text and the result in the stored form by name; its large bytes (the outputs, the log) are bound to the record. The
view narrows it as every record (place, level, the readers of its sources). An erase of one of its commits or of the
record itself takes it with its lineage and its large bytes, with no body of this pack present. The pack keeps no
table of its own.
- **A result with no commit input names no source.** No row of the vault holds its inputs: they are bytes named by a
  digest. It is ground truth handed in by the storer, a record like any other. WHAT ERASES IT: the erase of its own
  record, by its id, with the core's `memory.erase` (the Owner's; the id is what a store and a lookup answer). That
  erase takes the record, its output bytes and its log with no body of this pack present: proved by
  `an_erase_of_a_result_reaches_its_output_bytes_its_log_and_every_row`. No erase of an input reaches such a result,
  because no row is its input; `buildcache.remove` deletes it. Under the default it is served only to the one whose
  act stored it.
- **`buildcache.remove` is a delete of the core's, and is declared as one** (changed in this run): class
  `checkin.class.delete_items`, `Undo::OneWay`. It declares no loss: a result is derived, and running the step again
  makes the same one (sentence 8). It takes the caller's own result (the record's stamp) by `memory.delete_own`, an
  act inside the caller's, and another's result by `memory.delete`. The pack asks for itself `memory.delete_own`
  alone (the brief said "none"; one line for the lead): a caller removes another's result only where the Owner gave
  `memory.delete` to the caller and to the pack, and the Owner can always delete or erase the record by its id with
  the core's own verb. `buildcache.store` stays reversible work undone by `buildcache.remove`, as the core's put of a
  record is undone by `memory.delete_own`. Not proved through the door: the remove of another caller's result (no
  second person can store without a Grant given by hand).
- **A result is found by its key** (changed in this run): beside each record the pack keeps ONE small row of ids
  (kind `buildcache.result_ids`, a plain table). The row's key is a stored id made from the place and the step's key,
  then `/` and the record's id; its body is empty: no path, no hash of an output, no byte. A lookup is ONE read (the
  rows whose key begins with the place and the key: a miss ends there) and then one read of each record listed; a
  store reads the same, to find the caller's own repeat. No other result of the place is read. A lookup therefore
  finds what was stored AT its own place, not in a place inside it: every verb is called at the repository's
  project. Need BCACHE-N6 (a read of a kind's records by a field's value) ends the rows.
- **Why one row for a result and not one row of ids for a key** (one line for the lead). One row for a key was built
  first and measured: after the Owner's erase of that row every later store of the key at the place was refused for
  good (`memory.not_shown`: Memory keeps an erased key out), and two machines storing one key apart would each
  rewrite the row and one id would be lost. A row whose key is its own record's has neither fault: a store adds its
  row and rewrites none.
- **The limit of the rows of ids, said plainly.** A row of ids is NOT erased with its record: a pack's row can name a
  record as its source only when the act's view already shows the record, and the row is written in the act that
  makes the record; and a row that hangs on a record by its key cannot be found by the step's key. `buildcache.remove`
  deletes the row with its record. After the core's own erase or delete of a record, its row of ids stays (an id, no
  content) and reads as no result: proved in the erase test (a miss, and a store lands). After an erase of a row of
  ids alone its record is no longer found (a miss: the step runs again; the record stays until it is erased by its
  id). On a vault with two machines a row of ids that a remove deleted comes back from the other machine at the next
  exchange (the rules page's limit of a plain delete) and reads as no result.
- **Only the record under the key asked is admitted and checked** (the old `build_cache.rs` lines 335 to 337 and 407
  to 412, carried exactly in this run). A record listed under the key that does not read, names no key or another
  key, or holds outputs out of order is answered `buildcache.result_corrupt` and cleared by `buildcache.remove`. A
  record of the kind elsewhere in the place fails no lookup and no store: proved with a stray record written past
  the pack by the core's own `memory.put_record`.
- **A record's origin is the key and the act that stores it** (changed in this run). Memory keeps the id of a deleted
  record out for good, so an origin made of the run and the outputs could never be stored again after a remove (the
  store answered `written: true` and nothing stood). Now every store that writes is a record of its own: the same run
  and a new run both store again after a remove, and the same act run again meets its own record.

## Who is served (changed in this run)
What a caller says is not proof. The run tree a lookup names and the storer's word that its fence was proved open
nothing (need BCACHE-N4). A result is served to the one whose act stored it: the stamp the Gate wrote on the record.
With `buildcache.reuse` at `any` it is served to every reader who is shown it. Results under one key whose outputs
differ are `differs` for everyone but a storer whose own results agree. Every run keeps a record of its own: a store
is never answered another run's result, so its undo never removes one; the same run handing in the same outputs again
writes nothing and says so (`StoreOutput::written`); that repeat is the caller's own record by its stamp, and the
storing act is part of a record's origin, so two callers who name one run do not meet in one record. The old "equal
content is one version" became "equal outputs of two runs are two records over the same large bytes, and do not
differ". A record's writer is the act's proved writer with its true class where the core answers one.

## The gate (brief section 6), sentence by sentence
| # | Sentence | Result | Test (in `tests/build_cache/main.rs`) |
| --- | --- | --- | --- |
| 1 | store, then lookup with the same key: same paths and hashes; the receipt names the run | PASSED for paths, hashes, bytes, the run in the output, and the receipts' words `buildcache.stored` and `buildcache.hit`; NOT PASSED for the run's id in the receipt: BCACHE-N1 | `store_then_lookup_with_the_same_key_gives_the_same_paths_and_hashes_and_names_the_run_that_made_it` |
| 2 | one input changed: a miss; two callers one key; another tool or platform another key | PASSED | `one_input_changed_is_a_miss_two_callers_get_one_key_and_another_tool_or_platform_another_key` |
| 3 | close, reopen, tick: still hits, nothing recovered, no row of a running build | PASSED (the tick's report: its own receipt alone, no refusal, nothing drained) | `close_reopen_and_tick_the_result_still_hits_nothing_is_recovered_and_no_row_of_a_running_build_exists` |
| 4 | a reader who may not see one input gets no hit | NOT PASSED: waits for the pack code-history (a `code.commit` row to name, and its read verb). Built: the record is written from its commits, so the view withholds it | none |
| 5 | erase one input: every result built from it is gone, with its bytes | NOT PASSED: waits for the pack code-history. Built: Memory's lineage from the commit; the erase of a record itself is proved | `an_erase_of_a_result_reaches_its_output_bytes_its_log_and_every_row` |
| 6 | share at `vault`: no read from another vault; marked bytes served to no one | first half NOT PASSED: waits for the pack vault-federation (nothing shares wider than one vault, and no key promises it); second half NOT PASSED: BCACHE-N2 | none (`the_declaration_is_stable_and_declares_no_key_that_no_code_reads` holds the key out) |
| 7 | unequal outputs under one key: both kept, `differs`, neither reused; a result with no named commit used only by its run tree | first half PASSED (another person is answered `differs` under the default and with `buildcache.reuse` at `any`, and is served again once one of the two is removed); second half NOT PASSED: BCACHE-N4. Proved today: it is used only by the one whose act stored it, and a run tree named by another caller opens nothing | `two_results_under_one_key_whose_outputs_differ_are_both_kept_the_key_differs_and_neither_is_used_by_another_caller`, `a_result_is_served_to_the_one_whose_act_stored_it_and_a_run_tree_named_by_another_caller_opens_nothing` |
| 8 | no loss reached; after remove the step again makes the same result | PASSED (stored again by the SAME run and by a NEW run: the same paths and hashes, a hit each time) | `every_row_is_derived_and_after_remove_running_the_step_again_makes_the_same_result` |

The four every pack owes: installed and used with no step by hand (sentence 1's test), close/reopen/tick (sentence 3's),
a second reader (`a_second_reader_who_must_not_see_does_not_see`: with `buildcache.reuse` at `any` a member at the
project is served, a member of another place misses there and is refused at the project), an erase with the body switched off
(`an_erase_of_a_result_reaches_its_output_bytes_its_log_and_every_row`).

Further door tests: `a_result_is_found_through_the_rows_of_ids_under_its_key_which_hold_no_content`;
`a_record_of_the_kind_that_stands_under_no_key_asked_fails_no_lookup_and_no_store`;
`with_reuse_at_any_another_caller_gets_a_hit_and_under_the_default_a_miss` (the one Setting the
body reads, by a second person); `a_lookup_gives_no_bytes_it_was_not_asked_for_and_a_stretch_of_the_log_when_asked`
(also: the lookup's earlier form is still read, a refusal of the core keeps its own word);
`two_runs_of_one_key_with_equal_outputs_do_not_differ_and_a_repeat_of_one_run_writes_nothing` (the invariant of the
dropped `leg.rs`, FIX 9638 and FIX 9941); `a_result_stored_on_one_machine_hits_on_a_second_machine_of_the_vault_with_its_bytes`;
`an_input_named_as_a_commit_that_is_no_commit_row_is_refused`; `a_step_with_no_command_or_an_undeclared_output_is_refused`.
The five receipt words are each asserted on a receipt the Gate wrote: `stored`, `hit`, `missed`, `differs`, `removed`.
The corrupt record under the key asked is proved on the pure check (`src/tests.rs`): no verb lists a corrupt record
under a key through the door. The declaration of `buildcache.remove` and the one power the pack asks are pinned by
`remove_is_declared_as_the_cores_delete_makes_it_and_the_pack_asks_only_the_delete_of_ones_own`.

No ceiling was added on the input: every loop of the body is linear or n log n in the items of the input itself, nothing
recurses, and postcard's lengths are bounded by the frame's bytes. A lookup and a store read the records under their
own key only (the rows of ids; BCACHE-N6 ends them).

## The old lines (OLD at fc850abbb26)
| Piece | Old file (lines) | New |
| --- | --- | --- |
| PORT the key | `build_cache/reapi.rs` (117) and the step's checks of `build_cache.rs` | `src/reapi.rs` (181, with the step's checks) |
| PORT compare, get and put | `build_cache.rs` (615) | `src/body.rs` (353) |
| REWRITE the declaration and the kinds | `build_cache/tables.rs` (17), `command_spec.rs` (7), the wire and store forms (95) | `src/lib.rs`, `src/declaration.rs`, `src/forms.rs` (373, half of it doc comments) |
| REWRITE who shares | `build_cache/account.rs` (93) | nothing yet: one vault, no key (CHOICE[BCACHE-2]); no account in any input (BCACHE-I2) |
| DROP the reservation | `build_cache/leg.rs` (247) | nothing (CHOICE[BCACHE-3]); two callers of one key both run; unequal outputs fall under `differs` |

Rules of the old files kept, each with where: empty argv refused; a real REAPI Directory's digest IS the Action's input
root (`InputValue::Root`, alone among the inputs), else the descriptor Directory, so a digest of another sort is never
passed off as SHA-256; an environment variable or a platform property named twice refused (the two lists are a map on
the wire); declared output path checked without normalising (NUL, backslash, `:` in the first segment, empty, `.`,
`..` segments); outputs sorted, a repeated one refused; an output not declared refused; "only an absent row is a
miss", and only the row under the key asked is read: a record listed under the key that does not read, is not of
that key (`verify_action_key`) or holds outputs out of order is answered `buildcache.result_corrupt` and never
removed by a read. Not carried, with the reason: the account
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
No content. The erase of a result's record takes the record, its lineage, its output bytes and its log: proved by
`blobs_in_use`, the files of large bytes and a scan of every stored row for the output's bytes, the log and the
path. What stays is the erased record's row of ids: its id and nothing else (the limit above; the test asserts
exactly that row, with an empty body). A result written from a commit is also taken by that commit's erase (proof waits for code-history). A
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
- A row of ids erased with its record: the limit above (BCACHE-N6).
- The remove of another caller's result through the door, and the storer's own hit on a second machine under the
  default: not proved (no second storer and no second machine's person without a Grant given by hand).

## The names others lean on
`NAMES.md` in the job folder, and `src/forms.rs`: `buildcache.key`, `buildcache.lookup`, `buildcache.store`,
`buildcache.remove`, the forms `Step`, `NamedInput`, `InputValue`, `ReapiDigest`, `StoreArgs`, `StoreOutput`,
`LookupArgs`, `LookupOutput`, `ResultSeen`, `StoredOutput`, `OutputRead`, `Stretch`, `RemoveArgs`, `RemoveOutput`,
`Fence`, `OutputFile`. Every verb reads its place from the input: call it at the repository's project. The key:
`src/reapi.rs`. Changed in this run, each at the end of its form: `InputValue::Root`, `StoreOutput::written`,
`LookupArgs::log` (the earlier form is still read), `ResultSeen::log_bytes`, `LookupOutput::Differs { results }`;
`Step::env` and `Step::platform` are lists of pairs (the same bytes on the wire as the maps they were).
Changed in the third run, no form: `buildcache.remove` is of the class `checkin.class.delete_items` and one-way (it
was declared reversible work); a remove of one's own result needs `memory.delete_own`, of another's `memory.delete`;
a result that was removed is stored again under a NEW id; a lookup finds what was stored at its own place.
