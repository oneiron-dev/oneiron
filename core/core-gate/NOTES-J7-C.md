# J7-C: the first pack usable in a real vault (the last join, part C)

Builder: Claude Opus 5.5, wave 7, Sun 29 Nov 2026. Copy: `build/w7/j7-c/core`. Changed only `crates/gate/src/view.rs`,
`crates/gate/src/commit/check.rs` and `packs/notes/` (its real-vault test and its notes). Read: `packs/notes/NOTES.md` ("In a
real vault"), `crates/memory/NOTES.md` (third pass, item 6; memory-21), `crates/memory/src/narrowed.rs`, `index/mod.rs`,
`index/upkeep.rs`, `index/words.rs`, `keys.rs`, `moves.rs` (`put_record`, `archive`), `crates/checkin/NOTES.md` (second pass, item 1).

## The cause of notes-21, as found

The lead's reading holds, checked in the code:
- The pack's body puts a note with `core_memory::put_record` over the Gate's `NarrowedView`.
- Its index upkeep (`index/upkeep.rs`, `Upkeep::count`) reads the partition's shared count `memory.index.words.count` through
  that view, and `Upkeep::read` pins every row it reads as an expectation: `Expected::Absent` when the view gives nothing.
- `view.rs` `memory_admits` gave a pack's body no index row (its last `false`, TRIAL[gate-g3-27]).
- So the body always read the count as absent and expected it absent. After the first note of a (table, place, level) the count
  is there, and every later put there is refused `gate.stale` at the commit, for any words and on every retry.
- It is the same fault as notes-19 (find found nothing): one missing arm in the view.

## Each mend, in one line

1. `view.rs`: an index row is given to a pack's body where every reader passes `core_memory::index::entry_admitted` (Memory's
   own rule: an entry where the reader may see its row, a count only where the reader sees its whole partition); for an Owner the
   value is made over the entry's worlds, as for a content row (gate-g3-1). This mends notes-19 and notes-21.
2. `view.rs`: the side-row and document-edit keys are read back with Memory's `keys::row_of_side_key` and
   `keys::entity_of_document_key`; the copied layouts of gate-g3-2 are gone.
3. `commit/check.rs`: a pack's batch may hold Memory's archive mark, and the index upkeep of Memory's `archive`, for a row in a
   content table that holds one of the pack's kinds; lineage only of a row of the pack's own kind put in the same batch; an index
   entry only where its body names a row the batch hangs from; an index delete only where its key ends with such a row's stored
   key; a count only for a table of such a row; the vector work only of such a row. This mends notes-17.
4. `commit/check.rs`: `check_side_rows_over(view, ..)`, the same checks and the kind of every archived row read from the store.
   Nothing calls it outside its tests yet (see "What remains").
5. `packs/notes/tests/real_vault.rs`: the erase test walks the true path (held; the Owner confirms by hand through
   `checkin.answer`; a tick resumes it), through one helper used by both erase tests; three tests lost their `#[ignore]`; the
   Setting test lost its three-facet work-around and the unused `facet` helper went.

## Tests added

- `view.rs` (5): a pack's body finds its row by words through the view; a second and a third note at one place and level land
  (the Owner and a person); two callers who see different places each land two notes; a row the caller may not see (another
  world, a level above her floor) adds nothing to a hit, a count or a score, bit for bit against two vaults written alike without
  it, every index row she is given equal, and the hidden counts read as absent; a body cannot read an index row (a posting, a
  list) of a place it may not see.
- `commit/check.rs` (3): a pack's archive through Memory's move passes both checks and lands; a forged side row is refused (an
  archive of another pack's row, read from the store; an archive by a pack with no kind in that table; a delete mark; a lineage
  row alone; another row's postings deleted beside the archive; a posting of another row put beside it; a count of a table the
  batch names no row of); another pack's kind and a Grant row stay refused.

## What the check in `commit/check.rs` can and cannot tell

It is handed the batch, the verb and the tables, and no view (`call.rs` `write` calls it so).

It can tell, from the batch alone:
- which row of Memory's content each side row names, by Memory's own keys (`row_of_archive_key`, `row_of_lineage_key`) and, for
  an index entry, by the `IndexedRow` its body carries;
- that a row the batch puts is of a kind the pack declared, of Memory's shape, in that kind's table;
- that a lineage row hangs from such a row in the same batch;
- that an index delete names (by its key's end) and an index put names (by its body) a row the batch hangs from;
- that a count counts a table of such a row;
- that no delete or erase mark, edge, document edit or row of another notion is written (as before: gate-g5-12).

It cannot tell:
- **the kind of a row already there** (an archive's row): the batch does not hold it. TRIAL[gate-j7c-2]: it passes when its table
  holds one of the pack's kinds. A pack with a record kind can, through Memory's `archive` over its view, archive another pack's
  record that the caller may see. `check_side_rows_over` reads the kind from the store and refuses it (tested).
- **that an index entry is the one Memory's upkeep would make** (gate-g5-5, kept): the terms, the length, a count's numbers. A
  body could write a count of its own partition with numbers of its own choosing. Telling that would mean running Memory's upkeep
  again over the whole store for the batch's rows. Memory gives the move (`index_arrived_many`), but only over rows that are
  stored, not over a batch before it lands.
- **a lineage row of a row already there**: Memory's `seal` writes one. It is refused for a pack, as before.

## What remains, and whose it is

- **call.rs `write` (G6-call's owner) and `commit.rs` (G5's):** call `check_side_rows_over(&read.snapshot, ..)` in place of
  `check_batch`, and add `pub(crate) use check::check_side_rows_over;` beside `check_batch`'s line. This closes gate-j7c-2.
- **TRIAL[gate-j7c-1], a point of the design (the lead's and Memory's):** a count is given only to a reader who sees its whole
  partition. A writer who sees it only through a window (a `Sight` whose window is not `ALWAYS`) is not given it. Memory's upkeep
  then expects it absent, so his every later put in that partition is refused `gate.stale`, which also tells him that a hidden
  count exists. In the view a hidden count cannot be told from an absent one (tested); at the commit it can. Who keeps a shared
  count for such a writer is not said. Two ways: the Gate makes the index upkeep of a pack's batch again over the whole store at
  the commit (it needs a Memory move over a batch not yet stored), or Memory keeps no shared count a writer must read.
- **Gate tests that fail in this copy, none because of this change** (each was run against the lead's own `view.rs` and
  `check.rs` too, or fails on the held erase):
  - Five fail because an Owner's erase is now held for his own confirm (Check-in's second pass, item 1):
    `call::tests_joins::the_keystore_verbs_put_rotate_and_erase_run_with_the_gates_keystore` and
    `an_erase_whose_commit_is_refused_leaves_the_value_usable_and_one_that_lands_retires_its_keys`;
    `tick::joined::an_erase_asked_through_memory_erase_is_complete_in_the_vault_after_the_ticks_and_a_search_finds_nothing`;
    `walk::item_05_memory::item_5_an_erase_is_taken_at_once` and
    `item_5_an_erase_is_reported_complete_when_every_machine_that_held_the_bytes_confirmed`.
    Each owner's change: answer the held erase as the real-vault test now does: `checkin.open_asks`, then `checkin.answer` with
    `ConfirmByHand`, then a `tick`.
  - Two fail with the lead's own two files as well: `receive::tests::rp_6_b_is_sent_only_what_its_grant_admits` (receive's) and
    `tick::joined::a_crash_after_the_claim_of_a_rungs_wait_loses_the_wait_when_the_job_is_not_taken_again` (tick's).
- **The real-vault rows still ignored** are not this module's: row 3 (gate-j2-12, `core_body/pack.rs`), row 9 (gate-g6-7, the
  fixed `Receipt`), row 13 (notes-22, Run x tick; gate-j2-13; gate-j2-14), row 17 (notes-23, `call.rs` `keep_answer`).
- **TRIAL[gate-g3-29]** stays: Memory's moves over the view cannot see the erase mark of a row the caller may not see.

## Marks

`TRIAL[gate-j7c-1]` (`view.rs`), `TRIAL[gate-j7c-2]` (`commit/check.rs`). `TRIAL[gate-g3-27]` is mended and its mark is gone.
`TRIAL[gate-g3-2]` is mended for the view's side rows (its mark is gone). `TRIAL[gate-g5-5]` and `TRIAL[gate-g5-12]` are kept with
their present meaning.

## Runs and size

- `cargo test -p core-gate`, three times: 322 passed, 7 failed (the seven above, the same each time), 17 ignored; no warning from
  `view.rs` or `commit/check.rs` (the crate's 3 + 1 warnings are the deprecated `core_replica::erase_progress` in `tick/`).
- `cargo test -p pack-notes`, three times: 17 passed (the pack's own check); real vault 14 passed, 4 ignored; no warning.
- `view.rs` 570 lines (about 255 of them tests), `commit/check.rs` 501 (about 180 tests), `tests/real_vault.rs` 785.
- The three timings of the pack are in `packs/notes/NOTES.md`, part "In a real vault", step 4 (c).
