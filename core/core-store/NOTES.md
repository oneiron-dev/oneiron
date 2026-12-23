# core-store: notes of the builder (notion 5, Store)

## Compression before the seal (row `store-compresses-before-it-seals`, Tue 22 Dec 2026), in the fixed form

compress-form | CHOICE | heavy | What the file key seals for a record or an image is its stored form, or, where that is smaller, the byte 0xff and one zstd frame of it. The first byte under the seal says which (a stored form begins with its version, 1), so each record and image says it for itself: one journal holds both, a store from before opens as it stands, and `ENGINE_FORMAT` stays `core-store journal 6`. The head of a journal is never compressed; large bytes (`blobs/`) are as they were. Bytes that the key opens and that do not decompress to the length their frame names refuse the open with `store.damaged` and are never cut away as a torn tail: no crash writes them. Tests: `tests/store_compression.rs`, `journal/compression_tests.rs`.
compress-stream | CHOICE | medium | The image written beside the writer is compressed twice, once to count and once to write: the seal authenticates the number of its parts, so it needs the length before the first byte, and a compressed image held whole would cost the memory that streaming saves. The same bytes compress to the same bytes; were the second length ever another, the seal refuses it and the image fails like any failed write, with the old image and its log in place.
compress-setting | CHOICE | heavy | `store.compression` is a normal Setting of the machine, on by default, declared and read by the Gate, which hands it in with `WriteHandle::keep_compressed` before the first record of an open and after every change of a Setting. A handle that nobody told writes the stored form: with raw stores compressing by themselves, two tests from before fail, `journal/stream_tests.rs` (the image's sealed length) and `memory_19_..._the_journal_holds_the_erased_bytes_in_no_file` (it looks for plain bytes under the seal). The engine in memory and LMDB keep no compressed form.
compress-size | CHOICE | medium | `Compacted::image_bytes` and `WriteHandle::image_bytes` are the image AS KEPT. The tick compacts once the log is larger than the image, and the log is counted as kept: measured against the plain image, a compressed log would grow to several times the image before a compaction. Uncompressed, both are what they were.
compress-older-build | CONTRACT-GAP | medium | A build from before compression opens the folder (the stamp is the same) and refuses the first compressed image or record with `store.damaged`, not `store.format_mismatch`; it changes no file. The way back is to switch the Setting off and let one compaction write the whole state again: that folder the older build opens. Run both ways against the build of the parent commit.
compress-lengths | CONTRACT-GAP | light | The length of a sealed piece now tells how well its content compresses, not only how long it is. Whoever watches the folder without the key, and can also get text of his own written into the vault, could learn from the lengths whether that text repeats what is compressed with it. Off, the lengths say what they said before.
compress-measured | CHOICE | medium | Real vaults of 400 notes made through the Gate, one act each. With the notes of `tools/m3/act_is_small.sh` (20 words): the journal 24.5 to 7.4 KB a note, the image 15.2 to 2.9 MB (5.2 times). With prose of 25 to 144 words: 40.0 to 8.7 KB a note, 25.5 to 3.5 MB (7.2 times). What stays is each act's signature, 5,020 random bytes. The 25.5 MB image by level: 1, 6.47 times in 30 ms; 3, 7.20 in 55; 5, 7.43 in 142; 9, 7.79 in 234; 19, 8.44 in 16,787. Hence level 3.

check_s: 0.48 | test_s: 10.18 | (tools/crate_seconds.sh, RUNS=1, JOBS=5, on the builders' host beside other builds, not the measuring machine) | rust_lines: 8,979 (the core wave of 4 Dec, builder c-folder-4: need G38, the materialized folder, in a new shape; 9,406 before it. The lines of the three passes before it that no longer hold are gone from this file)

cut-tests-only | ORDER | heavy | Row `cut-core-items-only-tests-call`, 23 Dec 2026: no product code called these, only tests, so they are gone with what only they used. (1) The doors that lay, save, serve and end a materialized folder (need G38): `materialize_folder`, `collect_folder`, `suspend_folder`, `resume_folder`, `revoke_folder`, `finish_owed_folders`, `unread_folder_stopped`, `folder_leases`, `folder_place` and `apply_erase`, with ten of the twelve folder words, `FOLDER_FILE_MOST` and three calls of `StoreFiles` (`read_beneath`, `size`, `walk_beneath`). The proof of an erase, `folder_copies_of`, is on the row's list of kept items: it stays with all it reads (the lines `c-folder-*` below). The Gate's half (join J5) was never built, so no store ever held a `folders/`. The need stands; its whole design and code stand in the history at 461504815 (`folder.rs`, and this file's lines `c-folder-*`). (2) The off-record overlay (`overlay.rs`, the word `store.not_in_overlay`); `OVERLAY_LIFE` and ST-6 stay as the design's table. (3) The other items: `scrub_removes_it`, `apply_judged_proved`, `commit_step_name`, `compaction_step_name`, `image_of_state`, `open_in_memory_on`, `unknown_rows`. A line below that names one of all these tells how it was.
c-folder-4-erase | CHOICE | heavy | An erase of a row REVOKES every lease that names it (laid from it, or its own row), whole; no file is picked out of a tree, and the Store ends none by itself: the holder of a live folder may run, so nothing walks, reads or changes it. The proof `folder_copies_of(row)` names the LEASES still on disk that hold the row's bytes, read from the manifests alone (a holder gets bytes only by a lay), and every lease live at the erase; empty and Ok is "done on this machine". Test: `tests_folder::g38_after_an_erase_no_byte_of_the_erased_row_stays_in_any_folder`.
c-folder-4-debt | FAULT | heavy | The debt of an erase is on disk BEFORE the delete lands (`folders/erase-debt`: each deleted row with the bytes it used and the bytes any folder was laid with from it); a commit whose debt cannot be made durable does not land. No commit binds the debt's bytes without an act's own staging. A row's part goes once no folder on disk names the row, no folder is unnamed, and no file of its bytes stays that neither a row uses nor an act holds. Tests: the one above, `tests_folder::g38_an_erase_never_takes_back_an_acts_hold`.
c-folder-4-end | FAULT | heavy | A lease is live (`folders/<id>.lease`) or owed (`folders/<id>.owed`, the same manifest) by ONE rename; no second mark file. An open and every erase remove the tree of an owed one, then its manifest; until then it is a carrier in the proof.
c-folder-4-open | CONTRACT-GAP | medium | Nothing ends a live lease, and nothing says that the holder of a tree with an unread manifest is stopped: such a folder stays on the disk, and in the proof, until those doors are built again. Test: `tests_folder::g38_a_tree_whose_live_manifest_cannot_be_read_stays_and_refuses_every_proof`. The Gate's side (join J5: stop the holder, save, bind, end, and wait for `folder_copies_of` to be empty before it reports an erase done) is core-gate's.
c-folder-3-modes | FAULT | heavy | Every file the store writes is created 0600 and every folder 0700 from the first mkdir (unix): they are the owner's alone. Test: `tests_files_boundary::the_stores_folders_and_files_are_the_owners_alone`.
c-folder-1-holder | FAULT | heavy | Found in the run's own second reading: a holder that took the write right off a folder inside its own made the cleanup fail, and a failed cleanup refused the whole store's open. The tree's removal gives the rights back once; an open and a commit never fail the store on a folder's cleanup: what is left stays listed by `folder_copies_of`. Test: `tests_folder::g38_after_an_erase_no_byte_of_the_erased_row_stays_in_any_folder` (its folder `shut`).

check_s: 0.39 | test_s: 11.66 | (tools/crate_seconds.sh, RUNS=1, JOBS=5, on the builders' host beside other builds and two runs of the store pilot, not the measuring machine) | rust_lines: 6,896 (the fan-out, builder fo-c-store-1: one test, no code)

fo-c-store-1-staged-hold | CONTRACT-GAP | light | A staging holds a file past the commit that drops its last use (need G3: `stage_blob` since the Store's commit of Thu 3 Dec 2026 13:59 JST, `stage_blob_until_taken_back` since 14:17): the bytes of a row deleted or erased stay on disk while an open act holds a staging of the same bytes, until that act binds them (they are then its own row's), gives its hold back (`unstage_blob` removes the file when no row uses it), the next open (the sweep) or a scrub, whichever comes first. The bytes are the ones the holder staged itself. The Gate gives each hold back at its act's end; a direct caller of `stage_blob` that neither binds nor unstages keeps the file until the next open or scrub. Test: `tests_fourth_pass::a_part_staged_again_while_in_use_keeps_its_file_until_bound_and_the_scrub_takes_it` (three engines); the store pilot's model holds it since its finding PF-3.

check_s: 0.41 | test_s: 2.70 | (tools/crate_seconds.sh, RUNS=1, JOBS=5, on the builders' host beside other builds, not the measuring machine) | rust_lines: 6,791 (the second core wave, builder g8-joins-4: two readers of large bytes, `blob_len` and `blob_range`, 15 lines)

cw2-g8-store-1 | CONTRACT-GAP | medium | `blob_len` and `blob_range` each read and open the whole sealed file: large bytes are sealed as one piece and the state keeps no length (`TRIAL[cw2-g8-one-sealed-piece]`, `door.rs`). The Gate asks a length once per use of every row unit it sends and once per ask. A length kept in the state beside the count of uses (a new version of the image form), or large bytes sealed in pieces, ends it.

check_s: 0.33 | test_s: 4.20 | (tools/crate_seconds.sh, RUNS=1, JOBS=4, on a shared build host while the pilot ran, not the booked machine) | rust_lines: 6,726 (code 3,669, tests 3,057); before this run 6,707 (code 3,668, tests 3,039)

## Core wave, run 5 (b06-store-5, Tue 1 Dec 2026): what changed, in the fixed form

b06-5-stopped-kinds | FAULT | medium | `set_kinds` with the table the store holds skips the check that the store writes ONLY for a reader beside the writer. Any other store checks first, so a store stopped after a write that did not finish refuses with `store.stopped` whatever the table (run 4 had answered it as done). Test: `tests_reader_open::st2_a_stopped_store_refuses_set_kinds_of_the_table_it_holds` (both engines; fails without the mend).
b06-5-reader-read | FAULT | light | The reader's read beside the writer and the writer's read take the image the head names through one helper (`journal::image_named`); the reader's loop no longer writes that read out again.
b06-5-reader-test | FAULT | light | The reader test asserts that the same-table `set_kinds` answers the exact commit the store holds and makes no write by itself, and its files count making the store's own folder as a write unless the folder is already there (a reader writes nothing, the folder included).

## Core wave, run 4 (b06-store-4, Tue 1 Dec 2026): what changed, in the fixed form

b06-4-lock-mode | FAULT | heavy | The lock and the mode of the open come back as ONE value from one call: `StoreFiles::lock_writer_beside_another` gives `LockTaken::Writer` or `LockTaken::ReaderBesideTheWriter`, and the journal engine takes the mode from it alone. `StoreFiles::holds_the_writer_lock` is gone (run 3 added it; no other crate named it): its default answered "writer" for files that took no lock. The default of the call beside another is the strict `lock_writer`, so only a strict acquisition is ever a writer. Test: `tests_reader_open::st1_files_that_take_no_lock_open_a_reader_that_never_writes`.
b06-4-reader-start | FAULT | heavy | A read-only way to start: `Store::open_on_as` gives `OpenedAs::Writer(store, handle)` or `OpenedAs::Reader(store)`, the reader with no write handle, so its opener runs no `set_kinds`, no upkeep and no first commit on it. A reader's open writes nothing: no cut of a torn tail (it stops there: the writer's append under way), no first head written again (a journal whose first head is not whole holds no record for it), no removal of leftovers, no folder of large bytes made, no sweep; a folder whose journal the writer has not made yet refuses it with `store.writer_locked`. `set_kinds` with the table the store holds answers before the check that the store writes: no write, also for a reader.
b06-4-reader-compaction | FAULT | medium | A reader beside a live writer reads the journal and then the image it names; a compaction in between removes that image. The reader finds the journal's generation changed and reads both again (up to three reads) instead of calling a sound store damaged. Test: `tests_reader_open::st1_a_reader_reads_again_when_the_writer_compacted_between_its_reads_of_journal_and_image`.
b06-4-reader-boundary | CHOICE | medium | Not built: a committed boundary from the writer for the reader. A reader replays every whole frame of the journal, so it may show a commit whose flush is still under way or failed. The writer's own next open replays the same whole frame, so the reader shows no record that the store does not hold at its next open; a boundary would cost a second durable write per commit.
b06-4-pilot-script | FAULT | light | `proofs/store-pilot/runs/core_wave_run_3.sh` keeps cargo's status through its filter, makes its output folder before either run opens a log there, waits for each engine's run and fails when either failed. `runs/mend_removed_checks.sh` runs each case in a disposable copy of the committed tree, stops on a replacement that matches no text, and drops the case whose code is gone (rule-b-off).

## Core wave, run 3 (b06-store-3, Tue 1 Dec 2026): what changed, in the fixed form

b06-3-reader | FAULT | heavy | A second WRITER on one data folder is refused whatever a Setting says (the second reader's HIGH on `files.rs`: two writers loaded from one journal number their next record alike, both report a commit, and replay then refuses the store). The Setting relaxes only what the code can keep: with `store.refuse_a_second_open_while_a_writer_holds_the_folder` false, the journal engine opens the second store as a READER of the moment on disk: its files refuse every write, it removes no leftover and sweeps no blob, and its handle refuses every write with `store.writer_locked` before a file is touched. The key, its constant (`KEY_REFUSE_A_SECOND_OPEN`) and the field (`Relaxed::second_reader`) are renamed to say so; nothing outside this crate named them.
b06-3-relax | FAULT | medium | `WriteHandle::relax` keeps the policy of the open: the second open is decided at open, and `relaxed()` reports what the store was really opened under. The LMDB engine has no relaxed open (its map is sound only under its own lock), and its refusal names no Setting.
b06-3-one-guard | FAULT | medium | One guard per public call: `apply`, `apply_proved`, `apply_judged` and `apply_judged_proved` each hold one, and the shared path under them holds none, so the store's files hear of a call's end once (before, a judged call ended twice).
b06-3-blob-retry | FAULT | medium | `stage_blob` checks that the store still serves before it answers "kept" for bytes whose file is there: after a failed flush of the folder of large bytes, a retry of the same bytes is refused with `store.stopped`.
b06-3-folder | FAULT | medium | `FolderFiles::make_folder` makes the store's own folder before the lock and a folder inside it only while its store holds the lock; a value kept after its store closed makes none.
b06-3-copy-folder | FAULT | medium | LMDB's folder of a copy is cleared with only "not there" ignored, at open and before each copy: a copy is never written into a folder that still holds an old copy's keys.
b06-3-old-fix | DOCS-DIFFER | light | Each test that holds an old-fix property of brief 06 names its id in its doc comment (22 ids over 36 tests, and ST15's new test); the table below adds this run's tests.
b06-3-pilot | ORDER | medium | Gate G1: the pilot ran again on both engines on this run's Store; the counts are in `proofs/store-pilot/PILOT.md`, "Core wave, third run of brief 06". The run scripts under `proofs/store-pilot/runs/` take the workspace from their own place and parse again.

## Core wave, run 2 (b06-store-2, Tue 1 Dec 2026): what changed, in the fixed form

b06-2-one-open | FAULT | heavy | A files value serves ONE open (the second reader's HIGH on `files.rs`): `FolderFiles` writes only between the take of the writer lock and its drop; the append handles close before the OS lock goes; a value kept after its store closed refuses every write and every second open (`store.writer_locked`). Before, an append through a kept value could land in a journal that a later open had replaced, and report a commit that was lost.
b06-2-lmdb-lock | FAULT | heavy | The LMDB engine takes and holds its own OS lock on the LMDB folder (`oneiron.lmdb/oneiron.writer.lock`) before it maps or replaces the file, beside the lock of the store's files: a files value whose lock excludes nobody cannot open a second map (the second reader's HIGH on `lmdb.rs`).
b06-2-fail-stop | FAULT | medium | The fail-stop of the files boundary now holds for every write: a failed removal of the old image or flush after a compaction, and a failed write of large bytes (both engines), stop the store until it is opened again.
b06-2-judged | FAULT | medium | The judged door (`apply_judged`, `apply_judged_proved`) is one call: liveness is checked before the judgement, and a judgement that refuses ends the call for the store's files, so a step armed for it cuts no later call.
b06-2-meta-pages | FAULT | medium | LMDB's two meta pages are subtracted once, in the engine's facts, with the engine's own page size; the list of carriers and the scrub decide on the same number, so a file with no free page is not copied again.
b06-2-copy | ORDER | medium | The copy of LMDB's file without free pages (card T11, store-23) no longer uses LMDB's copy with compaction, which starts a writer thread of its own: the trees are written once into a new environment in `oneiron.lmdb/copy/`, on the caller's thread, and its file takes the place of the old one. Nothing below the host starts a thread.
b06-2-constraints | CONTRACT-GAP | heavy | The constraints of the store are risky Settings (design, chapter 2, "The constraints of the store"; the owner's ruling of 1 Dec 2026). `setting_keys()` declares three keys with `KeyDecl::risky()`, on by default: `store.refuse_a_second_writer_on_one_data_folder`, `store.refuse_a_change_whose_expectations_no_longer_hold`, `store.refuse_a_marker_cleared_with_a_token_used_before`. Each refusal (`store.writer_locked`, `store.stale`, `store.marker_not_yours`) names its key. The Store reads no Setting: the Gate hands a `Relaxed` in at `Store::open_on_relaxed` and at `WriteHandle::relax`; `Relaxed::keys()` is what its taint line shows. A commit applied with the token constraint relaxed says so in its record (`any_token`, a defaulted field), so it applies again at replay.
b06-2-constraints-lmdb | TYPE-GAP | medium | A relaxed second writer is built for the journal engine only. The LMDB engine has no relaxed open: its own lock is the condition of the `unsafe` map, and heed gives one environment per path in a process.
b06-2-constraints-open | ORDER | medium | The Setting of the one writer lives in the vault, and the vault is read only once its store is open: who knows at `open` that this constraint is relaxed (the host's start option, or a first open that reads it) is the Gate's to decide. The Store takes the value.
b06-2-pass | DOCS-DIFFER | light | "A one-time pass used twice" is read here as the marker's token, the Store's own one-time pass. A Grant's pass spent twice reaches the Store as an expectation that no longer holds, under the key of the stale change.
b06-2-step-files | ORDER | light | One step adapter for proofs, `StepFiles` with `StopAfter`, in `step_files.rs`: this crate's tests and the pilot (`proofs/store-pilot`) use the same one; the pilot's copy is gone (the second reader's LOW). It is a public item of the Store that only wraps `FolderFiles`.
b06-2-constructors | TYPE-GAP | medium | Seam, prepared for the sweep: `Row::new`, `Draft::new` and `Draft::stamped` in `core-rows` (no byte moves). This crate and the pilot make every row and draft through them.
b06-2-meter | ORDER | light | Meter places added this run: `FolderFiles::serve` (the wait for the writer lock at open), `LmdbEngine::copy_compact` (seconds and bytes of the copy without free pages). The others are as in run 1.
b06-2-pilot | ORDER | medium | Gate G1: the pilot (`proofs/store-pilot`) ran whole on both engines on this run's Store, 36,000 cases per engine, and found no difference from its model; the numbers per engine and per step are in its `PILOT.md`, "Core wave, second run of brief 06".
b06-2-st16 | CONTRACT-GAP | medium | Old-fix property ST16 is held in part: a use pins a blob's bytes in its commit and the file goes with the last use, but a snapshot still held does not keep the file (`Store::blob_at` answers `None` once the last use is dropped).
b06-2-budget | CONTRACT-GAP | medium | Old-fix properties ST12 and ST13 (the room's byte budget) are not built: the overlay counts no bytes. ST20's read of a part of a blob is not built either (a blob is read whole).

### The old-fix properties of brief 06, each by the test that holds it

Test names are of `core-store` unless a crate is named; "pilot" is `proofs/store-pilot`, `tests::the_store_holds_what_the_reference_model_says`.

| id | held by (test), or why it fell away |
|---|---|
| ST1 | `tests_constraints::a_second_open_beside_the_writer_reads_and_every_write_through_it_is_refused`; `tests_sixth_pass::a_files_value_makes_a_folder_inside_the_store_only_while_its_store_is_open`; `tests::st_1_one_writer_per_vault_on_one_machine`; `tests_files_boundary::st_1_a_files_value_serves_one_open_and_writes_nothing_after_its_store_closed`; `tests_files_boundary::st_1_lmdb_s_map_is_under_the_store_s_own_lock_whatever_lock_the_files_hand_in` |
| ST2 | `tests::st_2_a_change_lands_whole_or_not_at_all_at_every_crash_point`; `tests_fourth_pass::st_2_a_commit_and_a_compaction_stopped_at_any_write_of_the_boundary_land_whole_or_not_at_all`; `tests_fourth_pass::st_2_a_commit_with_uses_by_row_cut_at_any_step_lands_whole_or_not_at_all`; the pilot |
| ST3 | Fell away: a change has no optional part. A body answers one batch, applied whole or not at all; an optional step is a commit of its own. |
| ST4 | `tests::a_marker_is_cleared_only_by_the_one_who_took_it`; `tests::st_3_work_owed_survives_a_restart_and_is_cleared_only_by_its_taker`; `tests_second_pass::st_3_a_marker_keeps_its_token_across_a_compaction_and_a_reopen` |
| ST5 | `tests_fourth_pass::blob_uses_by_row_are_the_same_after_a_reopen_and_after_a_compaction` (the counts of uses); the pilot compares every count with its model after every call. The Store keeps no index of rows: an index is work owed by a marker. |
| ST6 | `tests::st_4_a_build_opens_only_a_store_with_exactly_its_own_stamp`; `tests_second_pass::st_4_the_engine_is_part_of_the_stamp_so_a_store_opens_only_with_its_own_engine` |
| ST7 | `tests::st_5_a_snapshot_is_one_moment`; `tests::a_reader_keeps_one_moment`; `tests_fourth_pass::the_held_writer_judges_at_the_newest_moment_and_a_refusal_writes_nothing`. The half on a caller's own transaction fell away: a body never writes, so no read sees staged writes. |
| ST8 | `tests::a_reader_keeps_one_moment`; `tests::st_1_one_writer_per_vault_on_one_machine` (a read under way keeps its moment while the writer lock is free again) |
| ST9 | No code: the overlay had no caller and is cut (note cut-tests-only). |
| ST10 | No code: as ST9. |
| ST11 | `tests::the_four_lives_have_no_faults_and_name_every_invariant` (the overlay's close, as the table has it; the rest as ST9) |
| ST12 | Not built: the overlay counts no bytes (note b06-2-budget). |
| ST13 | Not built: the overlay reserves and charges no memory (note b06-2-budget). |
| ST14 | `tests_sixth_pass::a_retry_of_the_same_large_bytes_after_a_failed_flush_of_their_folder_is_refused`; `tests_second_pass::st_2_a_compaction_cut_at_any_step_opens_to_exactly_the_state_before_or_after_it`; `tests_fourth_pass::st_2_a_commit_and_a_compaction_stopped_at_any_write_of_the_boundary_land_whole_or_not_at_all`; `tests_fifth_pass::st_2_a_write_of_large_bytes_that_fails_stops_the_store` |
| ST15 | `tests_sixth_pass::st15_bytes_sealed_under_a_blob_s_own_number_that_are_not_its_bytes_read_as_damaged`; `tests_fifth_pass::a_blob_changed_on_the_disk_reads_as_damaged_and_gives_no_bytes`. One pass over the whole file: a blob is not streamed. |
| ST16 | In part: `tests::large_bytes_stay_while_a_row_uses_them_and_go_with_the_last`; `tests_fourth_pass::a_use_by_row_goes_with_the_row_s_delete_and_its_file_goes_with_the_last_use`. A held snapshot does not keep the file (note b06-2-st16). |
| ST17 | `tests_sixth_pass::a_temporary_file_of_large_bytes_left_by_a_refused_rename_is_gone_after_the_next_open`; `tests::large_bytes_stay_while_a_row_uses_them_and_go_with_the_last` (bytes staged for a commit that never landed are gone at the next open); `tests_fourth_pass::scrub_removes_blob_files_no_use_holds` |
| ST18 | `tests_fourth_pass::blob_uses_by_row_are_the_same_after_a_reopen_and_after_a_compaction`. One sealed file per hash of the plain bytes; the half on inline and file placement fell away: a blob is never inline, a row's body always is. |
| ST19 | Fell away: a row's body is in the row on every engine, so no reader can be handed a descriptor or a resident copy. `tests::st_7_a_row_of_an_unknown_kind_is_kept_untouched_and_shown_to_nobody` holds the bytes exact. |
| ST20 | In part: `tests_fourth_pass::a_blob_s_bytes_are_read_from_a_raw_snapshot_only` (a row carries the hash; the bytes are read only when asked). A read of a part of a blob is not built. |
| ST21 | `tests_second_pass::a_bounded_scan_reads_from_a_start_key_to_an_end_key_in_key_order_up_to_a_limit`; `tests::st_8_a_page_ends_on_a_commit_and_carries_what_the_gate_narrows_by`; the pilot's bounded scans |
| ST22 | `core-rows`, the tests of `form` (the stored form); here `tests_fourth_pass::a_kind_declaration_in_the_journal_reads_back_after_the_declaration_gains_a_field`. The half on a streamed encoding fell away: nothing is encoded in a stream. |
| ST23 | `tests::the_feed_is_in_commit_order`; `tests_second_pass::st_8_a_cursor_never_moves_back_and_the_feed_keeps_its_order_and_its_gaps_across_a_compaction_and_a_reopen` (LMDB's record keys are big-endian numbers, and an open refuses a record out of place) |
| ST24 | `tests_third_pass::a_table_that_changes_no_kind_known_takes_no_commit_and_moves_no_reader`; `tests_second_pass::a_compacted_journal_follows_the_image_it_names_and_no_other`; the pilot (commit numbers only go up, across a table of kinds that goes and comes back) |
| ST25 | `tests_third_pass::st_8_pf_1_form_1_a_put_under_another_kind_tells_a_reader_of_the_old_kind_that_the_row_left`; `tests_third_pass::st_8_pf_1_form_2_a_change_of_the_kinds_known_puts_every_reader_in_a_gap`; `tests::st_8_a_reader_past_the_kept_feed_is_told_of_the_gap_and_resyncs_without_a_hole`; the pilot's reader copies |
| ST26 | Fell away: there is no queue of writes. The one handle is held under `&mut`; grouping the commits of waiting acts (card T20) is not built. |
| ST27 | `tests::st_2_a_damaged_record_before_the_last_refuses_the_open`; `tests::st_2_a_record_moved_to_another_place_does_not_open` (`store.damaged` names the record's number, never its bytes); a missing row is `None` from `View::get` |
| ST28 | Fell away from the Store: it has no clock. A stamp's time and a cursor's time are handed in by the Gate. |
| ST29 | No test: no meter is built in this wave. The place is named: `WriteHandle::apply_judged`, from the read of the newest moment to the publication. |
| ST30 | By type: `Op::UseBlob` and `Op::UseBlobFor` carry a hash, never bytes; `tests_fourth_pass::a_use_by_row_goes_with_the_row_s_delete_and_its_file_goes_with_the_last_use` |

## Core wave, run 1 (b06-store-1, Tue 1 Dec 2026): what changed, in the fixed form

b06-T8 | CONTRACT-GAP | heavy | Card T8 built: the feed tells every change of every key, whatever its kind; `read_feed` passes over nothing; a put that changes a row's kind or place is a removal under the old and a put under the new, in one commit; `set_kinds` moves no reader, takes no commit number and keeps the feed. `FeedMove::ChangeWhatIsShown` is gone; store-20 is resolved.
b06-T8-class | TYPE-GAP | heavy | The read class of a row is not in `Row` (a row's level is in the body of the notion that owns it), so the feed carries kind and place, not the read class. `Row` and `Draft` have 122 and 59 struct literals in the workspace: a field there is a sweep of constructors first. The journal now reads a `Row` that gains a defaulted field (stored form), so the field can land with no format change.
b06-T8-shown | DOCS-DIFFER | medium | T8 changes ST-7 to "shown, marked unknown, to callers who may see their place"; `Store::shown()` still hides unknown kinds (the feed does not). Which one a body gets is the Gate's choice; unchanged here.
b06-written-at | CONTRACT-GAP | medium | Seam `WholeView::written_at(&RowKey) -> Option<u64>`: the commit that last put a row, kept in the moment, the replay and the image. Only `WholeView` has it; the Gate's narrowed view is a `View` and has no such method (NI-12). `View::seq` still gives the Store's commit number on every view: the Gate's narrowed view must answer its own number there.
b06-T20 | CONTRACT-GAP | heavy | `WriteHandle::apply_judged(judge)`: the held writer. The judgement reads the newest moment and its change lands with no write in between (the handle is the one writer, held under `&mut`). Grouping the commits of waiting acts into one transaction is not built: it needs `Engine::append` of several records with one flush.
b06-T27 | CROSS-NOTION | medium | The door's part of T27 was there: `apply_proved` gives a `ProofOfCommit` with the witness once the Gate handed in the key; nothing runs inside the commit. What is left is Secret's (`open` takes the witness key; `retire_after_commit` refuses a proof with no witness).
b06-T11 | CONTRACT-GAP | heavy | store-23 built: `scrub` copies LMDB's environment with compaction, flushes it and opens it in place of the old file; no free page is left (`Scrubbed::free_pages_copied_away`). store-24 stays: the blocks of removed files, the page cache and swap end only by a new file key, named the Owner's move on `Removal::RetireTheFileKey`.
b06-files | CONTRACT-GAP | heavy | `StoreFiles` (wave 0's b24-1): one boundary for the Store's files, handed in at `Store::open_on`; `Store::open` uses `FolderFiles`. Every byte of the journal engine, the format stamp, the writer lock and the large bytes go through it, one call per durable step; an error from a call that writes stops the store (a failed compaction too, which went on before).
b06-files-lmdb | TYPE-GAP | medium | LMDB's data file is written by LMDB, not through `StoreFiles`: its bytes cannot be refused or torn by the boundary. Its named steps are told to the boundary like the journal's (`step_done`), so a stop after "part written" (the put inside an open transaction) and after "written, not committed" is reachable as a step, not as a refused write; gate G1 records those two as covered by step only. Its lock, stamp and large bytes go through the files value.
b06-crash-points | FAULT | heavy | The feature `crash-points` is gone. Every engine tells the files handed in at open after each named step of a commit or a compaction (`StoreFiles::step_done`) and when a writing call ends (`call_ended`); a refusal stops the store after that step. The crate's tests (`tests::StepFiles`) and the pilot (`proofs/store-pilot/src/step_files.rs`) arm one step and tear the write of "part written". New doors: `Store::open_in_memory_on`, `Store::open_lmdb_on`, `WriteHandle::files`; `CommitStep`, `CompactionStep`, `StoreStep` are public.
b06-form | TYPE-GAP | medium | Journal records and the compaction image are written in the stored form (`core_rows::form`, version 1), so `KindDecl` and `Row` can gain a defaulted field; store-14 is resolved. The engine lines of the stamp are now `core-store journal 5` and `core-store lmdb 4`. The log head (`LogHead`) and the feed's own values stay postcard.
b06-ruling | SILENT | medium | The owner's ruling (a constraint of the store is a risky Setting; a refusal names the Setting that lets it through) is not built: the brief names no Setting for a stale batch or a pass used twice, and never two writers on one folder. One line for the lead. (Built in run 2: b06-2-constraints.)
b06-meter | ORDER | light | The meter places of this crate: `WriteHandle::apply_judged` (the time the writer is held, from the read of the newest moment to the publication, ST29), `WriteHandle::apply_proved` and `apply` (seconds and bytes per commit), `WriteHandle::compact` and `scrub` (seconds, bytes before and after, the copy of LMDB's file), `Store::open_on` (seconds by log length), `FolderFiles::flush` (the fsync).

## Built

The fixed surface is unchanged in name, signature and behaviour; the four tests it came with pass as written. The insides
are split into modules: `door` (Store, WriteHandle, Snapshot), `state` (one moment and how a change is applied to it, the
same code live and at replay), `engine` (a private trait `Engine`, the engine in memory, the crash seam), `journal` (the
engine on disk), `overlay`, `life`.

- **The engine on disk behind the same door.** `Store::open(folder, key, format_stamp) -> Result<(Store, WriteHandle), Refusal>`.
  An append-only journal `oneiron.journal`: a header (piece 0, proves the key), then one frame per record: length (u32 LE)
  with a 4-byte check of its own, the BLAKE3 hash of the sealed bytes, and the record sealed with `FileKey::seal(record number, ..)`.
  A record is the `Change` as applied (its ops, without the expectations), or the table of kinds, or a prune of the feed.
  `sync_data` on every commit before the new moment is published. Replay at open applies every record with the same code as
  a live commit. A torn or damaged LAST record is dropped and the file cut back; a damaged record with records after it, or a
  record moved to another place, refuses the open with `store.damaged` and cuts nothing. A wrong key gives `store.key_mismatch`.
  After any failed write the engine stops (`store.stopped`) until the store is opened again, so nothing is appended after a
  partial frame. The in-memory engine is the second implementation of the trait; `open_in_memory` is the same door over it.
- **ST-1.** `oneiron.writer.lock`, an OS lock (`std::fs::File::try_lock`, flock on Linux) held for the life of the open store
  (shared by `Store` clones and the `WriteHandle`); a second open, from another process or the same one, gives
  `store.writer_locked`. The process number in the file is for a person only. A snapshot outlives the close.
- **ST-4.** `oneiron.format` holds the engine's line (`core-store journal 1`) and the build's line (`build <stamp>`). Strict
  equality in both directions; a journal without a stamp is refused, never stamped anew; `store.format_mismatch`.
- **ST-2 with crash points.** Seven steps of a commit (a private enum): checked, sealed, part written (a torn write), written,
  synced, published, blobs freed. Under `#[cfg(any(test, feature = "crash-points"))]`: `WriteHandle::COMMIT_STEPS`,
  `commit_step_name(n)`, `stop_after_step(n)`. The test cuts a commit with rows, a delete, a marker, feed entries and a blob's
  last use at every step, opens again, and finds it whole (steps 4 to 7) or not at all (steps 1 to 3), and the journal goes on.
- **ST-3.** Markers as before, durable; tokens are the same formula; a clear with an old token is refused after a restart too.
- **ST-5.** A `Snapshot` is one moment of rows, markers and the table of kinds (shared maps; the writer copies a map only when
  a step changes it, and holds no lock while it writes the disk).
- **ST-8.** A cursor per reader, kept by the Store (`Store::cursor`), moved only inside a commit by `Op::Acknowledge` (forward
  only, never past the last commit: `store.cursor_back`, `store.cursor_ahead`) or `Op::Resync` (a reader in a gap, or a new
  reader, puts its cursor at the `seq` of the fresh snapshot it took; a state older than the kept feed is refused, so no change
  falls between). `WriteHandle::prune_feed(now, retention)`: a cursor moved within `retention` (the Setting `feeds.retention`, in
  ms) holds the feed at its place; an idle one does not. The prune floor is kept on disk. `Store::read_feed(reader, limit)`
  answers `store.feed_gap` when the feed no longer keeps what follows the cursor, else a `FeedPage` of whole commits: each
  `FeedItem` holds the `FeedEntry` (key, kind, deleted) plus the place and the written moment of the row (for a delete, of the
  row that went). The Gate narrows each item with the reader's `ScopeValue` as it hands it over.
- **ST-7.** `WriteHandle::set_kinds(&Register<KindDecl>)`. The table is kept in the journal. `Snapshot` has a mode:
  `Store::snapshot()` stays `Raw` (every row); `Store::shown()` / `Snapshot::shown()` show only rows of known kinds through
  `View`; `raw_rows`, `unknown_rows` give Replica and export the untouched bytes. `read_feed` passes over entries of unknown
  kinds; when a table makes a kind known, its rows are told to the feed in one commit (replaced in the third pass by a gap
  for every reader, store-20). `Store::kind(name)` gives a kind's
  declaration, its travel class included, as data.
- **ST-6.** `Overlay`: `go_off_the_record(snapshot)`, `write`, a `View` over its snapshot, `rebase`, `save_stretch(keys)` gives a
  `SavedStretch` whose `batch` goes through the Gate, `confirm_saved(saved, view_after)` drops a turn only when the view after
  the commit holds it as saved and it was not written again, `close`. It has no path to the engine; its drop clears it.
- **Large bytes.** `WriteHandle::stage_blob(bytes)` writes `blobs/<hex of file_hash>`, sealed under a number derived from the
  hash; `Op::UseBlob` / `Op::DropBlob` change the count of rows that use it inside the commit; the file goes after the commit
  that drops the last use; files no row uses are swept at open. `Store::blob`, `Store::blob_uses`.
- **Step 3's table 1.3** as `STORE_LIFE`, `CHANGE_LIFE`, `FEED_PLACE_LIFE`, `OVERLAY_LIFE`, `INVARIANTS` ST-1 to ST-8; every change
  of state calls `go`. `kinds()` (the storage id, stays on one machine), `storage_id_draft`, `read_storage_id` for the first
  commit (step 2, 4.5). `words()` lists all 15 words.

**What a real engine must add.** Compaction: the journal only grows, and a store opened again replays every record from the
first; a real engine writes a checkpoint of the moment and drops the records before it. A size bound: the trial keeps the
whole vault in RAM (the door's moment) and copies a changed map on each commit; a real engine reads pages from disk, so the
trait must then cover reads too (today it covers durability and blobs only). Also: a bound on a record's size (u32 length),
a bound on the feed kept when no reader prunes, and directory identity checks of the folder as today's lease has them.

## Not built as designed

- **store-1** `Store::open` takes the key as `impl Into<Arc<FileKey>>`, not `&FileKey` (the brief). The Store seals every commit
  long after `open`, `FileKey` is not `Clone`, and a borrow would put a lifetime on `Store` and `WriteHandle` (fixed surface).
- **store-2** The cursor is "a row of a table that stays on this machine" (`store.feed_cursor`), kept in the journal beside the
  vault's rows, not a `Row` in a `View`: as a row it would need a place and a stamp, and each acknowledge would write a feed
  entry of its own. Replica cannot carry it, because it is not among the rows.
- **store-3** What the feed must hold for the Gate to narrow it: the fixed `FeedEntry` has key and kind only. A delete cannot be
  narrowed afterwards, because the row is gone, so `FeedItem` adds the row's place and written moment. Still missing: a row's
  sensitivity level is Memory's (in the body), so for a delete the Gate has no level; it must either be kept in the feed (the
  Store would then read a body) or a delete is shown only where the place is shown at the lowest floor.
- **store-4** "Handed the table of kinds" and "kept untouched" fit one view type with a mode, but not one default. The fixed
  `snapshot()` must stay raw (other crates use it, and Replica and export need the bytes), so ST-7's "shown to nobody" holds
  only if the Gate hands every body and reader `shown()`. A `&dyn View` cannot tell which mode it has.
- **store-5** Step 3: "a reader's place, not acknowledged for longer than the feed is kept, read: gap". Built: retention is how
  long an idle cursor holds the feed back; the read answers gap once the feed was pruned past the cursor. A lapsed reader
  whose entries are still there reads them. The rule reads no clock at read time (`feed_since` has no moment).
- **store-6** One row of the table ("open, apply a change, committed or nothing") spans two lives (the store stays open; the
  change becomes committed) and has two ends, one of which is no state. Built as `STORE_LIFE` open to open plus three rows of
  `CHANGE_LIFE`. "Committed, work owed, drain" is per marker, not per change: the change's state is stored nowhere, so
  `CHANGE_LIFE` is checked per step and cannot see when all of a change's markers are drained.
- **store-7** The table has no ordinary read of the feed (a place stays a place) and no first place of a new reader. Both are
  added as rows. A reader at a place may not resync (no such row); a reader that lost its own data has no way to start over.
- **store-8** Gap cannot be a stored state: "not acknowledged for longer than the feed is kept" and "a later place" are
  conditions on values (age, prune floor, forward only), which a `Life` row cannot hold. `FeedPlace` is derived each time.
- **store-9** Writing a turn into a live overlay is not a row of the table; added as live to live.
- **store-10** A body's `Batch` cannot say that a row uses large bytes (`Want` is fixed), so the Gate (or Memory's helper)
  must add `Op::UseBlob` / `Op::DropBlob` to the `Change`.
- **store-11** `Op` gained four variants (`Acknowledge`, `Resync`, `UseBlob`, `DropBlob`), as the brief asked. A `match` on `Op`
  in another crate needs them or a `_` arm. No crate in this copy matches on `Op`.
- **store-12** "Close, stop or crash" (overlay) and "close" (store) are not moves anyone calls: they happen in `Drop` or at the
  end of the process, where no refusal can be returned. `go` is called there and its answer ignored.
- **store-13** (withdrawn in the third pass: the pilot's PF-1 showed it does not keep ST-8; see store-20.) The design hands the table of kinds in at open. To show a row whose kind arrives later and still keep ST-8, the
  Store keeps the last table in its journal and writes a commit with a feed entry per row of a kind that became known.
  The design is silent on what a reader that passed a hidden entry hears; this is the builder's answer.
- **store-14** The body of a `Change` is readable at replay without knowing any kind: a row's body is opaque bytes and a kind
  is a `Name`. But postcard is not self-describing: the journal's format is the serde layout of `Op`, `Row`, `Place`, `Stamp`,
  `Id`, `Name` and `KindDecl`. `kinds.rs` allows adding a field to `KindDecl` with a default; that would make old journals
  unreadable. Any such change must change `ENGINE_FORMAT` (ST-4 then refuses the old store).
- **Left out:** an entity's text document with stamped edits (DESIGN.md 3.12). Nothing in this copy needs it yet.

## Open questions and choices marked

`OPEN[A2-04]` (the overlay is memory only), `CHOICE[C60]` (at least once or a gap; old changes expire by one Setting),
`CHOICE[C74]` (undeclared kinds hidden). Sequential checking of `Op::Clear` inside one change is the builder's (see the lead's list).

## Invariants not tested here

All eight have a test named after them, except: ST-1 between two processes (tested between two opens in one process, which
the OS lock treats the same way); ST-2 against a real power loss (the crash points cut the process, not the disk cache:
step 4 = written but not synced counts as landed); ST-6's "no index, no other machine, no export" rests on the Gate never
writing overlay entries, which only the Gate's tests can show.

## Lifted

No code was copied. Rules taken from the engine clone (the old repository):
the lock file name, the OS lock as authority with the process number as diagnostics, unlocking before close
(`crates/oneiron-store/src/writer_lease.rs`); strict equality of the stamp, no stamping of an existing store
(`crates/oneiron/src/store/open_gates/manifest_storage_gates.rs`, per the lift map); gap on a cursor idle past retention, the kept
pruned-past mark, resync before the snapshot (`crates/oneiron/src/feeds/mod.rs:25-30, 589, 686`); the token compare of a
marker (`crates/oneiron/src/store/pending_embedding.rs:147`, already in the first form).

## For the lead

- The Gate must hand bodies and readers `store.shown()` (or `snapshot().shown()`), and only Replica and export `snapshot()`.
- The Gate must call `set_kinds` at `open` (and after an install), `prune_feed(now, feeds.retention)` at `tick`, and give each
  reader its `Op::Resync` before its first `read_feed`.
- `Store::open` takes `Arc<FileKey>` (store-1); Secret's `FileKey` would need `Clone`, or the brief's `&FileKey` a lifetime.
- `Op` has four more variants (store-11); `FeedEntry` cannot carry the place (store-3): `read_feed` gives `FeedItem` instead.
- One behaviour of `apply` changed in an edge case: the steps of a change are checked in order against the moment being built,
  so a `Clear` after an `Owe` of the same marker in one change is refused (the first form checked clears against the moment
  before the change). Nothing in this copy does that.
- No outside crate added (the lock is `std`, the checksum is `core_fingerprint::file_hash`). New feature: `crash-points`.

## Size

Code 2,085 lines (`src/*.rs` without `tests.rs`, `kinds.rs` included), tests 696 lines (23 tests). Last `cargo check -p
core-store` 0.5 s and `cargo test -p core-store` 1.0 s after a touch of `lib.rs` (the first check with dependencies: 8.5 s).

# Second pass (wave w2, store-followups, Sun 29 Nov 2026)

Every public name, signature and behaviour of the first pass stays. Added only: `WriteHandle::apply_proved`,
`ProofOfCommit`, `View::scan_range` (a provided method), `WriteHandle::compact`, `compact_when_larger`, `log_bytes`,
`Compacted`, `Store::open_lmdb` (feature `lmdb`), and under `crash-points` `COMPACTION_STEPS`, `compaction_step_name`,
`stop_after_compaction_step`; one variant `StoreMove::Compact` with its row. One behaviour on disk changed on purpose: the
journal's format line is now `core-store journal 2` (the head names an image), so a folder written by the first pass is refused
with `store.format_mismatch` (ST-4; nothing outside tests has such a folder).

## Added

1. **The proof of a commit (Secret's SE-7, secret-5).** `WriteHandle::apply_proved(change) -> Result<ProofOfCommit, Refusal>`
   applies exactly as `apply` and gives a `ProofOfCommit`: private fields, no constructor, no `Default`, `Clone` or serde (a
   `compile_fail` doc test shows a forged one does not build). It lists `core_secret::committed_body_digest` of every body the
   change put that the moment after it holds (a put overwritten in the same change, a delete or a marker is not listed), and
   implements `core_secret::CommitProof`. It is given only after the record is durable, published and the blobs are freed; at a
   crash point there is no proof. Tests: the bytes of a real lend (`core_secret::custody::lend` / `hand_over`) come out only
   against the proof of the commit that put the lend row; a commit of the custody record alone is refused `secret.not_committed`;
   a stale change gives no proof; at every commit step, on each engine, a stop gives no proof.
2. **A bounded range read (schedule-8).** `View::scan_range(table, from, to: Option<&[u8]>, limit)`: from `from` (kept) up to
   `to` (left out; `None` to the end of the table), at most `limit` rows, in key order. The provided body scans the prefix the
   two ends share and cuts in memory, so the Vault's own `Overlay<'_>` and every other `View` have it unchanged; `Snapshot`
   overrides it with a real `BTreeMap::range` that stops at the end key or the limit (a hidden row of an unknown kind is not
   counted); the Store's `Overlay` merges its own range with the base's. Tested against each other on 9 x 10 x 5 ranges.
   Schedule asked for `scan_from(table, start, limit)`: that is `scan_range(table, start, None, limit)`.
3. **Compaction.** `compact()` writes the whole moment (rows, markers with their tokens, the kept feed, cursors, prune floor,
   table of kinds, blob counts) as one sealed image and starts a fresh log after it; the moment readers see does not change.
   Journal: `oneiron.image.<g>` (one frame sealed under the generation's own piece number) is written under `.tmp`, flushed,
   renamed; then a fresh journal whose sealed head names the generation, the image's BLAKE3 hash and the first record number is
   written under `oneiron.journal.tmp`, flushed, opened for appending and renamed over the journal (the one switching step);
   then the old image goes. Open reads the image the head names (refused `store.damaged` when it is missing or is another),
   replays the journal after it, and removes leftovers (temporary files, images no head names). Record numbers go on across
   images, so a record can never be moved from an old journal into a new one. Seven crash points of a compaction (image sealed,
   image part written, image written, image in place, fresh log written, fresh log in place, old image removed). The test cuts a
   filled store at each step on each engine, opens it, and finds exactly the moment before (= after), the old log whole before
   step 6 and the new one from step 6, no leftover file, and a store that commits and compacts again. `compact_when_larger(limit)`
   compacts only when `log_bytes()` (the records after the last image) exceeds the caller's number; `None` otherwise.
4. **ST-8 and ST-3 across a compaction and a reopen.** Tests: a cursor keeps its place and its moment, the kept feed is the same
   and in commit order, a reader in a gap is still in it (the prune floor is in the image) and resyncs with nothing falling
   between, an acknowledge back is refused; a marker keeps its token, a rewrite after the image gets a new token (commit numbers
   go on), the old token is refused, the new one clears.
5. **LMDB behind the same private trait** (`src/lmdb.rs`, feature `lmdb`, off by default; heed 0.20.5 built offline from the
   cache in about 6 s). `Store::open_lmdb(folder, key, format_stamp)`: the same writer lock, format stamp (engine line
   `core-store lmdb 1`), file key, blobs folder and door. One environment `oneiron.lmdb/` with `records` (number, big-endian, to
   the record sealed under its number) and `meta` (`head` sealed as piece 0, `image` sealed under its generation). A commit is one
   write transaction; a compaction is one write transaction (image, head, and the removal of every record). The shared tests take
   an open function (`tests::Disk`, `disks()`): ST-1, ST-2 at every commit step, ST-3, ST-4, sealing and the key, ST-5, ST-6,
   ST-7, ST-8, blobs, compaction at every step, ST-3/ST-8 across compaction, SE-7 at every step, all run against both engines; a
   journal folder opened as LMDB and the other way round is refused `store.format_mismatch`. The torn, damaged and moved record
   tests stay journal only (LMDB has no frames to tear).
6. Code shared by the two engines on disk moved from `journal.rs` to `files.rs` (writer lock, format stamp, whole-file write,
   blobs); `#![deny(unsafe_code)]` for the crate, with one `#[allow]` at heed's open.

## What the two engines differ in, that a caller could notice

- **Crash points.** In the journal, a commit cut after "written" (whole frame, no fsync) is there at the next open of the same
  machine; in LMDB it is there only once its transaction committed ("synced"). "Part written" leaves half a frame in the journal
  (cut away at open) and nothing in LMDB. The tests carry this as `lands_from_commit_step` (4 or 5). The 7 compaction steps
  are real files in the journal; in LMDB steps 2 to 5 are inside one uncommitted transaction, so only "committed or not" exists.
- **Sealing at rest.** The same: every record and the image are sealed with the file key in both, and no row text is in any file
  (tested). LMDB's own pages hold the plain record numbers and the names `records`, `meta`, `head`, `image`; and LMDB keeps freed
  pages (old sealed records) in its file until they are reused.
- **Size.** LMDB has a fixed map (1 GiB here); a commit past it is refused `store.io` and the store goes on (the journal grows
  until the disk is full, and a failed write stops it). LMDB's file does not shrink after a compaction (2.6 MB before, 5.0 MB
  after in the measurement below, the freed pages kept for reuse); the journal's folder does (2.57 MB to 2.39 MB). A failed put
  in LMDB leaves nothing to cut; a failed commit (flush) stops the engine like the journal.
- **Where it may live.** LMDB must not be on a network file system (its own rule); the journal only needs fsync and rename.
  One machine of the fleet serves NFS: a vault folder on NFS works with the journal, not with LMDB.
- Not noticeable: words, refusals, the feed, markers, overlay, kinds and blobs behave the same; the door is the same code.

## Measured (release build, `/tmp` on tmpfs, a build machine, `--ignored measure`)

A store of 10,000 small commits (one row each, a 5-byte body; no reader, so the whole feed is kept), opened three times each:

| Engine | open before compaction (best of 3) | compaction | open after | log before | image |
|---|---|---|---|---|---|
| journal | 50.2 ms | 9.7 ms | 15.6 ms | 2,569,873 bytes | 2,389,884 bytes |
| LMDB | 46.4 ms | 8.8 ms | 14.9 ms | 2,169,873 bytes | 2,389,884 bytes |

Writing the 10,000 commits took 14.8 s (journal) and 13.3 s (LMDB): about 1.4 ms a commit on tmpfs, nearly all of it the door,
not the engine. Each commit copies every map it changes (rows and the feed, O(rows) each time), because the moment readers hold
shares those maps. The image is nearly as large as the log because every row carries its stamp (four ids) and the feed is kept
whole when no reader prunes it.

## Not built as designed (second pass)

- **store-15** (the proof of a commit, the way round). Secret, below the Store, defines `CommitProof`; the Store, above it,
  implements it for `ProofOfCommit`. That is the only shape the order of the crates allows (a lower crate cannot name a higher
  one's type), and the knowledge sits where it should: only the Store knows what committed. But Secret's `hand_over` takes any
  `&dyn CommitProof`, so the unforgeable type does not make the check unforgeable: any crate can `impl CommitProof for` a type of
  its own that says yes (`trial_store_15_hand_over_believes_any_type_that_implements_commit_proof` shows the bytes leaving with no
  commit; Secret's own tests do the same with `TestCommit`). The proof also does not say which store committed: a scratch
  `open_in_memory` store would give one. The type system forces the order against a Gate that forgets, not against code that
  cheats. A MAC under the file key does not mend it (the Gate holds that key). Mends that would: a workspace check (as
  `tools/check_notion_order.py`) that `impl CommitProof` appears only in core-store and in Secret's tests; or the hand-over moved
  into the Store (`WriteHandle` calls `core_secret::custody::hand_over` itself after its commit), with `hand_over` made callable
  only through a capability Secret gives the Store at open.
- **store-16** Step 3's table 1.3 has no compaction. Built as the added row "open, compact, open" (keeps ST-2, ST-3, ST-8).
- **store-17** heed 0.20 opens an environment only inside `unsafe` (`EnvOpenOptions::open`: a memory map whose file another
  writer could change). The builders' rule is "no unsafe". Built: one `unsafe` block at the open, `#[allow(unsafe_code)]` on that
  one function, the crate under `#![deny(unsafe_code)]`, its condition held by the writer lock (the environment is dropped
  before the lock). heed also keeps a process-wide table of open environments: global state inside a dependency below the Gate.
- **store-18** (where the door does not hide the engine). The private trait fits LMDB without change only because it asks so
  little: make a record durable, keep one image, keep blobs. The door keeps the whole moment in RAM and applies every change
  itself; reads never reach the engine. So LMDB is used as a sealed log: its B-tree, its read transactions (which would give
  ST-5 natively) and its page reads go unused, and an open still replays the log into RAM. To use LMDB as the store of rows the
  trait would need reads (`get`, a range), the ops of a change instead of opaque record bytes, and a `Snapshot` over an engine
  read transaction (LMDB's are tied to a thread and borrow the environment, which a `Snapshot` that outlives the store, as ST-1's
  test has, cannot be). That is a change of the door, not of the trait.
- **store-19** (sealing and an engine that owns its pages). Sealing every commit fits LMDB only as sealed values under plain
  record numbers. With rows as LMDB keys, the keys (table and row key) would either be plain on disk or sealed and out of order
  (no range read, no prefix scan); every read would open a seal (a copy, never LMDB's read in place); and `FileKey::seal` binds
  a `u64` piece number, so a row-keyed value would need a binding to its key that the fixed `FileKey` does not take.
- Not mended, still open from the first pass: the feed kept when no reader prunes is in every image whole; an image is one frame
  (u32 length, so under 4 GiB) built whole in RAM; the RAM moment copies a changed map on each commit (measured above).

## Open questions and choices marked (second pass)

None new. The first pass's `OPEN[A2-04]`, `CHOICE[C60]`, `CHOICE[C74]` stand; compaction keeps all three (an overlay is never
in an image; the kept feed and the prune floor are; unknown kinds stay hidden and untouched in the image).

## Invariants not tested here (second pass)

- ST-2 against a real power loss for compaction: the crash points cut the process, not the disk cache. The journal flushes the
  image, the fresh journal and the folder before and after the switching rename; LMDB flushes on commit.
- SE-7 against code that implements `CommitProof` itself (store-15): only a check across the workspace can show it.

## For the lead (second pass)

- Secret: SE-7 now has its proof (`apply_proved`). Decide store-15: a workspace check of `impl CommitProof`, or the hand-over
  inside the Store. Secret's NOTES "For the lead, core-store" is done.
- Schedule: `scan_range(table, start, None, limit)` is the `scan_from` schedule-8 asked for.
- Gate: at `tick`, call `compact_when_larger(<a Setting, in bytes>)`; compaction is cheap (under 10 ms for 10,000 rows) but holds
  the write handle while it runs. Hand bodies `shown()` as before; `scan_range` respects the mode.
- Outside crates: `heed` 0.20.5 (with `default-features = false`), optional, only with the feature `lmdb`; it brings
  `lmdb-master-sys` (the LMDB C library, built with `cc`). `Cargo.lock` gained its tree (url and icu crates appear only for
  Windows targets). Nothing is built without the feature.
- If the lead wants the door to use LMDB as LMDB (store-18), that is the Store's next rebuild, not a change of other crates:
  the public surface can stay.

## Lifted (second pass)

None. The compaction's rule (temporary file, flush, rename, flush the folder; the head names what it follows) is the same
whole-file rule the first pass took for the format stamp.

## Size (second pass)

Code 2,979 lines (`src/*.rs` without the two test files; `lmdb.rs` 245, `files.rs` 193), tests 1,341 lines (`tests.rs` 782,
`tests_second_pass.rs` 559): 34 tests, 35 with `lmdb`, one measurement test under `--ignored`, one `compile_fail` doc test.
Last `nice -n 10 cargo check -p core-store` 0.5 s and `cargo test -p core-store` 1.3 s after a touch of `lib.rs` (1.4 s with
`--features lmdb,crash-points`; the first build of heed and LMDB about 6 s; the release build for the measurement 25 s).

# Third pass (wave w3, store-3, Sun 29 Nov 2026)

Every public name and signature of the first two passes stays. Added: one variant `FeedMove::ChangeWhatIsShown` with two rows
of `FEED_PLACE_LIFE`. Behaviour changed on purpose in four places, all listed under "What changed for a caller". Step 4's pilot
(`proofs/store-pilot/`, report in `proofs/store-pilot/PILOT.md`) now runs against this Store with the second pass's moves.

## Built

1. **The mend of the pilot's finding PF-1, by the lead's ruling (TRIAL[store-20]).** PF-1 (ST-8 with ST-7): a reader was never
   told that a row it held had left its sight. Form 1: a second put of the same key under a kind this machine does not know wrote
   its feed entry under the new kind, which `read_feed` passes over. Form 2: a row's kind made unknown, the row deleted, the kind
   made known again: the reveal of store-13 told only rows still there, and the reader kept the deleted row for ever.
   - Rule (a), in `State::steps` (the same code live and at replay): a put that changes the kind of the row at a key writes two
     feed entries in the same commit, a delete under the old kind (with the old row's place and written moment), then the put
     under the new kind. "The row at the key" is the row the change's earlier steps left, so a change that puts kind A, then B,
     then A again tells each change of kind. A put under the same kind is one entry, as before.
   - Rule (b), in `State::with_kinds`: a table of kinds that makes any kind known or unknown is a commit of its own (the answer of
     `set_kinds` has `seq` one more), after which every reader's place is a gap. Built in the form store-8 asks for, a condition on
     values: the feed is cut through that commit (`pruned_through` = its number), so every cursor, which is at most the commit
     before, is older than the kept feed. Its next `read_feed` and `Acknowledge` answer `store.feed_gap`; a `Resync` must name a
     state taken after the change (`through` at least that commit), so a state shown by the old table cannot be used, also not by a
     new reader. The rows are `a place, change what is shown, gap` (ST-7, ST-8) and `gap, change what is shown, gap` (ST-8); the
     move is checked for every cursor. Rule (a) moves no reader, so it has no row of its own; the row `a place, read, a place` now
     names ST-7 beside ST-8. The reveal of store-13 is gone (withdrawn): the fresh state shows rows that came into sight.
   - Two cases take no commit and move no reader: a table that changes only the declarations of kinds already known (a travel
     class), and any table handed in before the first commit (commit 0). At commit 0 there is no row, no cursor and no feed, and
     every state ever taken is the empty one, so no reader can hold anything the change hides or lack anything it shows. This keeps
     "a new store waits for its first commit at 0" whatever order the Gate's `open` uses (the builder's choice, inside the ruling:
     with no reader, "every reader is in a gap" holds already).
   - Tests (`tests_third_pass.rs`, on each engine on disk): `st_8_pf_1_form_1_...` (the two entries, the reader's copy against the
     shown view, three changes of kind in one change, a kind made known again, the same feed after replay and from an image),
     `st_8_pf_1_form_2_...` (both readers in a gap, the one at the last commit too; a state from before refused; the delete while
     unknown leaves the reader holding nothing; a new reader placed only after the change; the gap kept across an open and a
     compaction; a prune never lowers it), `a_table_that_changes_no_kind_known_...`. `st_7_...` of the first pass is rewritten
     for the gap; `the_four_lives_...` now requires every invariant, ST-7 too, to be kept by some row.
2. **The trap of the crash-point seam (found by the pilot's builder in the second wave).** `stop_after_step` and
   `stop_after_compaction_step` stayed armed when the call refused or had nothing to write, and then cut the NEXT commit. Mended:
   every call that commits or compacts (`apply`, `apply_proved`, `set_kinds`, `prune_feed`, `compact`, `compact_when_larger`)
   holds a `WritingCall` whose drop disarms the seam, so an arming lasts for exactly one such call. `stage_blob` is not such a call
   (it reaches no step). Test: `a_crash_point_armed_for_a_call_that_ends_without_reaching_it_cuts_no_later_call` (memory and each
   disk engine: a refused change, a refused proved change, the same table of kinds, a prune with nothing to prune, a compaction not
   needed, a table of kinds armed at step 7 it does not have, a compaction step armed before a commit; and a call that does reach
   its step still stops). Not a design point, so no TRIAL mark.
3. **Format lines.** The same records now replay to another feed and other commit numbers, so ST-4 asks for new lines: `core-store
   journal 3`, `core-store lmdb 2`. A folder of the second pass is refused with `store.format_mismatch` (nothing outside tests has
   one).
4. **PF-2, a fault of the Store's code in the LMDB engine, found by this pass's LMDB run of the pilot.** The run of 2,000 cases
   stopped after 1,023: a NEW store did not open, `store.io`, "could not open the LMDB environment: operation would block". Cause:
   heed 0.20 keeps a clone of every environment it opened in a table of the process (`OPENED_ENV`) and closes one only after
   `Env::prepare_for_closing`, which `LmdbEngine` never called. So every LMDB store a process opened stayed open for the life of
   the process after its store was dropped: its files open and mapped (1 GiB of address each), its pages held on tmpfs after its
   folder was removed, and one thread key each; LMDB's open calls `pthread_key_create`, and glibc has 1,024 keys a process, so the
   1,024th store failed (EAGAIN). Worse for a caller: a folder erased and made again in the same process was opened to heed's
   cached environment of the deleted files, so the erased rows came back (an erased store opened at commit 1 with its row). And
   the safety comment of the one `unsafe` block (store-17: "the engine drops the environment before the lock") was untrue: the
   environment outlived the writer lock. Mended: the engine holds its environment in `OwnedEnv`, whose drop calls
   `prepare_for_closing`, so the environment closes with the store, before the writer lock goes, and on every refusal inside
   `open` too. Tests (feature `lmdb`): `lmdb_a_store_folder_erased_and_made_again_opens_empty` and
   `lmdb_a_process_opens_more_than_1024_stores_one_after_another`; with the close taken out, both fail as the run did (commit 1
   instead of 0; store 1,022 refused with EAGAIN). The second pass's tests could not see it: each opens a few stores, and a
   reopen of the same folder in one process is served by the cached environment.

## What changed for a caller

- The feed: a put that changes a row's kind is two `FeedEntry`s of one commit (delete under the old kind, then the put). A reader
  of the old kind is told the delete; a reader that knows neither kind is told nothing. `feed_since` gives both.
- `set_kinds`: a table that makes a kind known or unknown takes a commit number and cuts the feed through it; EVERY reader must
  then take a fresh state (`Store::shown()` after the call) and `Op::Resync` to its `seq`. For an index or a hook that is a rebuild
  from the state, after every pack install or removal that adds or drops a kind. Rows of a kind that becomes known are no longer
  told to the feed (the fresh state has them).
- Crash points (tests and the pilot only): an arming lasts for one call.
- LMDB (feature `lmdb`): a store's environment is closed when the store and its handle are dropped (before: never, in that
  process). A folder erased and made again opens as a new store.
- `FeedMove` has a fourth variant; a `match` on it outside this crate needs it. No crate in this copy matches on it.

## Not built as designed (third pass)

- **store-20** (PF-1, a fault of a rule; the lead's ruling). Step 3, 1.3: ST-7 "shown to nobody until the kind's declaration
  arrives" and ST-8 "a reader gets the committed changes it may see ... each at least once; or it is told there is a gap". The two
  together are silent on a row that LEAVES a reader's sight: by a put under another kind, or by a table that makes its kind
  unknown. The first pass's answer (store-13) covered only rows that come INTO sight. Built: the lead's two rules above. What it
  costs: the feed before a change of the kinds known is dropped, and every reader starts again from a state (step 3's own move
  for a gap); the Gate should hand in one table per install, not one per kind. The ruling goes to the owner as a trial point.
- Not built, for the lead (found by reading, not by a run): the same shape stands one level up, in the Gate's narrowing of the
  feed. A put that moves a row to a place a reader may not see (the item carries the new place only), a put that raises a row's
  level above a reader's floor (store-3: the level is in the body), and a change of a reader's own sight (a grant taken back) each
  leave the reader holding a row it is no longer told about. The two rules carry over: an item narrowed out of a reader's sight
  where the reader may hold the key is told as a delete of it (the Store can write a delete before a put that changes the place,
  as it does for the kind, if the lead wants it in the Store); a change of a reader's sight puts that reader in a gap.

## Open questions and choices marked (third pass)

None new. `TRIAL[store-20]` four times (rule (a) in `state.rs`, rule (b) in `state.rs`, the move and its row in `life.rs`).

## Invariants not tested here (third pass)

- ST-8 through the Gate's narrowing (the shape above): only the Gate's tests can show it.

## For the lead (third pass)

- Gate (`open`, `tick`, pack install): after any `set_kinds` whose answer's `seq` moved, every reader (each index, each hook) takes
  `store.shown()` and resyncs to it; check `seq() == 0` for "a new store" before or after `set_kinds`, both work.
- Decide the Gate's part of PF-1's shape (place, level, a reader's sight), above.
- heed: any other use of heed in the core must call `prepare_for_closing` (PF-2); heed's table of the process is global state
  below the Gate (store-17), and here it was a fault, not only a note.
- `cargo update` was not run; one crate came from the network for `--features lmdb` (`siphasher` 1.0.4, already in the lock).

## Lifted (third pass)

None.

## Size (third pass)

Code 3,080 lines (`src/*.rs` without the three test files), tests 1,646 lines (`tests.rs` 784, `tests_second_pass.rs` 559,
`tests_third_pass.rs` 303): 38 tests, 41 with `lmdb`, one measurement under `--ignored`, one `compile_fail` doc test. Last
`nice -n 10 cargo check -p core-store` 0.3 s and `cargo test -p core-store` 0.9 s after a touch of `lib.rs` (1.6 s with
`--features lmdb`; its two PF-2 tests open 1,101 stores in 0.5 s). The pilot: 2,008 lines, 8 tests, 1.3 s at 16 cases.

# Fourth pass (wave w8, store-4, Sun 29 to Mon 30 Nov 2026)

Every public name, signature and behaviour of the first three passes stays, with one narrowing (`DropBlob`, below). Added
only. The engine lines move to `core-store journal 4` and `core-store lmdb 3` (ST-4: the image now holds the uses by row, so
a folder of the third pass is refused `store.format_mismatch`; nothing outside tests has one).

## Added, and for whom

1. **The witness of a commit (Secret's second pass, item 2; store-15).** `WriteHandle::take_witness_key(CommitWitnessKey)`
   (Secret's three lines, as its notes wrote them) and `WriteHandle::witnessed_store()`. `apply_proved` builds
   `key.witness(seq, &bodies)` once the change is durable and published, and `ProofOfCommit` implements
   `CommitProof::witness`. The existing opens are unchanged; a handle without a key gives proofs without a witness, as before.
   Tests (`tests_fourth_pass.rs`, memory and each disk engine), with Secret's real functions: a lend's bytes (`hand_over`) and
   a two-phase erase's `finish_erase` go through on the witnessed proof; a proof of ANOTHER store with the same rows is
   `secret.witness_invalid` (another keystore under the same store name), a store with no key `secret.witness_missing`; a type
   outside the Store is `secret.witness_missing`, and one carrying a cloned real witness of another commit `secret.not_committed`.
2. **Blobs in use, by row (Replica's replica-28, store-10).** No other crate matches on `Op` without a `_` arm (checked with rg
   across `crates/`: replica `copies/pending.rs`, gate `receive.rs`, `receive/pending.rs`, `commit/hook.rs`, `commit/receipt.rs`
   all have one), so two variants were added: `Op::UseBlobFor { key, hash }` (the row must stand at that step,
   `store.blob_row_missing`; a row uses a blob once, a second use changes nothing) and `Op::DropBlobFor { key, hash }`. A delete
   of the row drops its uses; the file goes after the commit that drops the last use, as before. Read: `Snapshot::blobs_in_use()`
   and `Store::blobs_in_use()` (hash and count, in hash order), `blobs_of_row(key)` (empty for a row a shown snapshot hides),
   and `Store::blob_at(&snapshot, &hash)`, the bytes for an archive of that snapshot's moment, raw snapshots only
   (`store.raw_view_only`). Tests: the uses go with the delete and the file with the last use; replay and image give the same
   moment; ST-2 at every commit step on each engine for a change with a delete that drops a use and a new use by row (whole or
   absent, and the open's sweep leaves exactly the files in use).
3. **The old carriers and the scrub (Memory's memory-19).** `Store::old_carriers() -> Result<Vec<Carrier>, Refusal>`, as data:
   `Log { bytes }` (records after the last image), `Image { generation }` (while records follow it), `FreePages { bytes }`
   (LMDB: file length less the pages its trees use), `UnusedBlobFiles { hashes }`, `FreedFileBlocks`; each with
   `removed_by()` (`Compaction`, `RemoveUnusedBlobFiles`, `CopyCompaction`, `RetireTheFileKey`) and `scrub_removes_it()`.
   `WriteHandle::scrub() -> Result<Scrubbed, Refusal>` compacts when the log is not empty, removes every blob file no use holds,
   and returns what it did and `left`, the carriers it cannot remove. Tests: on the journal, an erased row that was in an image
   and in the log, with its blob: before the scrub every sealed piece of the folder opened with the file key shows the marker in
   some piece; after it, no piece holds it, every piece opened, and no raw file holds it. On LMDB: the live values (`records`,
   `meta`) opened with the key hold no marker after the scrub, and the exact sealed value that held it before (the old image)
   IS still in `data.mdb` (1 of 1 in the run), in free pages, which `left` reports. A scrub of unused staged files on each engine.
4. **The pilot** (`proofs/store-pilot/PILOT.md`, "Fourth pass"): the three moves; 2,000 cases on the journal and the short runs
   pass; it found nothing.

## The exact calls to switch to

- Secret's owner: nothing to change; `take_witness_key` is the line its notes named. Its "SE-7 with the real Store" is now tested here.
- The Gate's `open` (after `file_key_for_folder`): `handle.take_witness_key(keystore.commit_witness_key(name.id())?);` (in memory: any fresh id).
- The Gate's commit of a row with large bytes: `Op::UseBlobFor { key: <the row's key>, hash }` in place of `Op::UseBlob { hash }`; when the body drops the file, `Op::DropBlobFor { key, hash }`; a delete needs nothing more.
- Replica's archive: `snapshot.blobs_in_use()` for the files and their counts, `store.blob_at(&snapshot, &hash)` for each file's bytes, `snapshot.blobs_of_row(&key)` to name a row's files.
- Memory's erase (the Gate's sweep step): `handle.scrub()` after the purge's commit; record `scrubbed.left` as what this machine could not remove; `store.old_carriers()` to report before.

## Not built as designed (fourth pass)

- **store-21** The Store cannot check that a witness key's store is itself: the name is Secret's (the file key's name, outside
  the sealed files) and the Gate pairs the key with the handle. A Gate that hands store A's key to store B's handle makes B's
  proofs pass for A. `take_witness_key` returns nothing, as Secret's notes asked, so a second key replaces the first.
- **store-22** The use that names its row is an op the Gate writes, beside `UseBlob`: a body's `Batch` still cannot say that a
  row uses a blob (`Want` is fixed, store-10). Narrowed: `DropBlob` no longer takes away a use written with a row's key
  (`store.blob_not_in_use`); with no such use it behaves as before. A row's put that changes its body keeps its uses until
  `DropBlobFor`: the Store does not read bodies, so it cannot know the body no longer names the file.
- **store-23** LMDB's free pages keep old sealed records and images after a compaction (the test finds the old image's exact
  sealed bytes in `data.mdb` after the scrub). A copy with compaction (heed's `Env::copy_to_file(.., CompactionOption::Enabled)`)
  to a new file, the environment closed and opened on it, would remove them; not built: it needs the environment and its two
  databases behind a lock to be swapped while the store is open. The scrub reports `FreePages` as left.
- **store-24** What no Store call removes: blocks of files it removed or replaced (old journals, images, blob files), the page
  cache, swap, snapshots of the file system and backups of the folder. All sealed under the same file key, so readable while
  it lives; only a copy of the store under a new file key with the old one retired (Secret and the Gate) ends them.
- **store-25** The test of item 3 has no store without sealing to grep (no such mode exists), and a grep of sealed files
  shows nothing on its own. It opens every sealed piece of the journal's files with the file key (frames parsed, piece numbers
  tried), and for LMDB, whose file the test cannot parse, it searches for the exact sealed values that held the marker. It
  cannot show the file system's freed blocks or the page cache (store-24), nor LMDB pages freed before the values were captured.
- Not listed as a carrier: the feed and the image keep the KEYS of deleted rows (`FeedItem`: key, kind, place, moment) until
  the feed is pruned; a key is not a body, but a key made of a name would carry it. Memory's erase should not put erased text in
  a key.

## Invariants not tested here (fourth pass)

- SE-7 across a restart: the witness key is per process; a proof is spent in the process that committed (Secret's design).
- That the erased bytes are gone from the disk's freed blocks (store-24): no test in a process can show it.

## For the lead (fourth pass)

- A workspace check that `impl CommitProof` appears only in core-store and in tests is no longer needed for SE-7 once the Gate
  hands in the key: a keystore that gave its key refuses every proof without a witness.
- Decide store-23 (build LMDB's copy-compaction, or keep LMDB off any vault that erases) and store-24 (re-keying a store).
- No outside crate added. Test-only: `files::blob_piece`, `lmdb::open_env` and `lmdb::OwnedEnv` are `pub(crate)`.

## Size (fourth pass)

Code 3,426 lines (`src/*.rs` without the four test files; `carriers.rs` 77), tests 2,087 lines (`tests_fourth_pass.rs` 441):
47 tests, 51 with `lmdb`, one measurement under `--ignored`, one `compile_fail` doc test. `nice -n 10 cargo test -p core-store
--features lmdb,crash-points` 1.4 s after a build. The pilot: 2,196 lines, 8 tests; 2,000 cases in 48 s on tmpfs.

# The words of a row said once, and an open that streams (row a-vault-of-10000-long-turns-fits-512-mib, 23 Dec 2026)

At 10,000 long turns the word index was nine tenths of what an open store held: a row a word a turn, and beside each a feed
line, a commit number and an entry in the sums. An open then decoded the image whole and wrote it again to compare: nine
times its plain size for a moment.

- **`rows.rs`, `word_rows.rs`**: Memory writes one row for the words of a row, its list. The store keeps it packed (a term is a
  number of one dictionary, a frequency four bytes) and MAKES the postings and the word document when a view reads them, byte
  for byte as they were stored before. No reader can tell. A posting written as a row of its own is taken in the same way.
- **One posting or one word document written or deleted by itself** takes the list apart: the list is kept without the words, and
  the rows beside it say them from then on, live, after a replay and from an image. Memory writes none. A write to one of the
  three word tables marks all three as changed (`State::mark_changed`), so a sum a reader keeps of what follows from a list
  ends with that list.
- **The inverted index** is segments that never change over stretches of documents; the newest 256 documents are read one by
  one. It is made at open in milliseconds and is in no image.
- **`state/image/read.rs`** reads the v1 image from a stream, a value at a time, with the strictness of the canonical reader
  (`reference.rs` holds the two to one judgement on every changed byte). `FileKey::open_stream` opens a sealed piece part by
  part. The image's hash is known at its last byte: an image that is not the one named gives no store.
- **Format `core-store journal 7`.** A folder of version 6 opens and is stamped 7; the tick after it writes a new image. A
  build of version 6 refuses the folder from then on: copy the folder first where a way back is wanted. That image is due
  whatever the log holds, an empty one too. Until it is written each open reads the old image, the old records and this build's
  own after them, and makes the same vault of them.
- **What an old image held and is let go**: the feed lines of postings and word documents. Their kinds stay on one machine, so
  no peer is told of them; the list's own line stands.
- **Accepted**: `raw_rows` makes every posting, so an export of every row still costs what it did; a reader that needs none asks
  `rows_kept`. The dictionary only grows while a store is open. Where the postings of one row came apart into several documents
  and the first is withheld from a reader, a search may name that row twice; no store Memory wrote has one. In a folder of
  version 6 that waits for its image, a list taken apart whose rows are again what Memory wrote is packed again by the next
  open: the same rows and counts, but the list says the words.

## Five-Loss Guard List (break-to-prove)

One line per guarantee: the loss it stands against (strictly one of five: secret leaves, read/write beyond grant, cash leaves, sole-copy data lost, owner locked out), the guarantee, its guard test, and the smallest break of the product that undoes it (white space folded). To prove a guard, make its break, run its test (in this crate, or in the crate the line names), see it red, undo the break, see it green. Each break below was made on 2026-12-23 in the test build and turned its guard red; without it the guard was green.

- **secret leaves**: A blob whose existence cannot be stat'ed is taken as still on disk, so its erase debt stays owed. Guard: `tests_folder::an_erase_debt_stays_while_a_stat_of_its_bytes_fails`. Break: in `src/files.rs`, `may_be_on_disk`, `files.exists(&Self::name(hash)).unwrap_or(true)` becomes `files.exists(&Self::name(hash)).unwrap_or(false)`.
- **secret leaves**: Bytes an unpaid erase debt names bind to a row only under an act's own staging. Guard: `tests_folder::bytes_owed_by_an_erase_bind_only_under_an_acts_staging`. Break: in `src/folder.rs`, `owes`, `self.rows.values().any(|owed| owed.contains(hash))` becomes `let _ = hash; false`.
- **read/write beyond grant**: A put that changes a row's kind or place is told to feed readers as a removal under the old kind or place first. Guard: `tests_third_pass::a_put_that_changes_kind_or_place_tells_readers_of_the_old_kind_or_place_the_row_left`. Break: in `src/state.rs`, `steps`, `.filter(|old| old.kind != row.kind || old.place != row.place)` becomes `.filter(|old| false && (old.kind != row.kind || old.place != row.place))`.
- **sole-copy data lost**: A stored row never changes meaning under an unchanged format stamp, and a build opens only a store with exactly its own stamp. Guard: `tests::st_4_a_build_opens_only_a_store_with_exactly_its_own_stamp`. Break: in `src/files.rs`, `check_format_stamp`, `if found != expected.as_bytes() {` becomes `if found.split(|b| *b == b'\n').nth(1) != Some(format!("build {format_stamp}").as_bytes()) {`.
- **sole-copy data lost**: Large bytes read from disk are given only when their hash is the blob's hash. Guard: `tests_sixth_pass::bytes_sealed_under_a_blob_s_own_number_that_are_not_its_bytes_read_as_damaged`. Break: in `src/files.rs`, `read`, `Some(plain) if BlobHash::of(&plain) == *hash => Ok(Some(plain)),` becomes `Some(plain) if true => Ok(Some(plain)),`.
- **sole-copy data lost**: One files value serves one open only: after its store closes it writes nothing more. Guard: `tests_files_boundary::after_its_store_closed_a_files_value_writes_nothing_more`. Break: in `src/files.rs`, `writing`, `Served::Closed => Err(io::Error::other("the store of these files is closed; a files value serves one open")),` becomes `Served::Closed => Ok(held),`.
- **sole-copy data lost**: A damaged journal head with records following it refuses the open; only a head that never landed whole is written again. Guard: `tests/zero_filled_header_recovery.rs::a_damaged_journal_head_with_records_after_it_refuses_the_open`. Break: in `src/journal.rs`, `journal`, `Frame::Damaged { .. } => return Err(damaged("the head of the journal is damaged and records follow it")),` becomes `Frame::Damaged { .. } => return self.first_head(),`.
- **sole-copy data lost**: A change lands only if every Version expectation still matches the row at this moment (ST-2: built on a moment another commit has passed is refused as stale). Guard: `tests/opening_checkin_moves.rs::opening_checkin_moves` (in `core-gate-tests`). Break: in `src/state.rs`, `expects_hold`, `(Expected::Version(v), Some(r)) => &r.version() == v,` becomes `(Expected::Version(v), Some(r)) => { let _ = v; let _ = r; true },`.
