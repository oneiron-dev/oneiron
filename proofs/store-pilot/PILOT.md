# Step 4's pilot on the Store: call-sequence fuzzing against a reference model

Job core-trial-build. Built in wave w2 (against the first-wave Store), extended and run again in wave w3 (store-3)
against the third-pass Store. Step 3, part 1.19, the row "pilot, first in time": the Store, ST-1 to ST-3 and ST-8.

- Where: `proofs/store-pilot/` in the trial core.
- Tool: `proptest` 1.12.0 and `proptest-state-machine` 0.9.0, from the installed sources in
  the tools' folder for proptest. One model, one system under test, no other tool.
- Run: `nice -n 10 cargo test -p proof-store-pilot -- --nocapture the_store_holds`. A real disk:
  `STORE_PILOT_TMPDIR=<folder>`. The LMDB engine: `--features lmdb` and `STORE_PILOT_ENGINE=lmdb`. The main run
  is `CASES_BEFORE_MERGE` cases (16, a constant in `src/tests.rs`), so the tests a change runs stay quick; a longer
  run is a change of that line (the runs under `runs/` set the count with `PROPTEST_CASES`, which the source no
  longer reads). The logs: `runs/`.

## What is checked

**The system under test** is the real Store on disk in a fresh temporary folder per case: `Store::open` (the journal), or
`Store::open_lmdb`, opened on the pilot's own files value (`src/step_files.rs`, the Store's boundary `StoreFiles`), which
stops a commit or a compaction after any named step; the Store has no build flag for it. Nothing else is mocked; the
pilot calls only the public door.

**The model** (`src/model.rs`, 369 lines) is what the door must answer and hold, written from the Store's contract (its doc
comments and `NOTES.md`) and step 3, part 1.3, never from the Store's code: plain maps of rows and markers, a counter for
marker tokens, the feed as a list, the prune floor, the cursors, the set of kinds known, the uses of each blob, the files
beside the rows and the blobs staged and not bound since (need G3, PF-3 below). Each step of a change is applied in order and sees the steps before it; any refusal refuses the whole change.
Where several rules refuse one call the contract does not say which word wins, so the model gives the set of words it allows.
Since the third pass the model holds the lead's two rules of PF-1's mend (below). Two parts of the model are its own reading of
a contract sentence: the bodies a proof of commit lists ("at each key, the last put of the change, unless a delete of that key
comes after it") and the bounded scan (a filter of the model's rows).

**The calls** (`src/calls.rs`) draw from small spaces so that they collide: 4 keys in 2 tables, 3 kinds (the third declared only
when a table names it), 2 kinds of work with 3 keys, 2 readers, 2 blobs, 2 places, and for a move 3 shapes of pairs (one copy
in the folder, two, a copy in memory with one in the folder) of 2 packings (whole, zstd in pieces). A case is 1 to 60 calls,
weighted (out of 152):

| Weight | Call | What it does |
|---|---|---|
| 30 | `Apply` | a change of 1 to 4 steps (put, delete, owe, clear, use and drop a blob, acknowledge), with 0 to 2 expectations (absent, present, the current version, an old or a made-up one) |
| 6 | `ApplyProved` (w3) | the same through `apply_proved`; the proof must list exactly the bodies the commit put |
| 10 | `CrashApply` | a change with the engine stopped after step 1 to 7 of its commit, then an open; 30 % through `apply_proved` (w3), which must give no proof |
| 2 | `CrashSetKinds` | a table of kinds with a stop after step 1 to 7 (step 7 since w3: a step the call has not) |
| 2 | `CrashPrune` | a prune with a stop after step 1 to 7 (likewise) |
| 3 | `Compact` (w3) | a clean compaction |
| 4 | `CrashCompact` (w3) | a compaction stopped after step 1 to 7 of it, then an open |
| 3 | `CompactWhenLarger` (w3) | `compact_when_larger` with a limit of 0, 512, 4,096, 32,768 or no limit; 40 % with a compaction step armed |
| 5 | `ScanRange` (w3) | `scan_range` over 8 x 9 ends and limits 0 to 4, on the raw view, the shown view or a held snapshot |
| 5 | `Reopen` | a clean close and open, half of them first with another build's stamp |
| 2 | `SecondOpen` | two more opens of the open folder |
| 6, 6 | `TakeMarker`, `ClearTaken` | a worker takes a marker and later clears it (10 % with a made-up token) |
| 8, 8 | `Acknowledge`, `ReadFeed` | a cursor moved back, to the same place, forward, to the last commit or past it; a page of 1 to 3 items, 70 % then acknowledged |
| 5, 5 | `Prune`, `Resync` | a prune with retention 0, 2, 6, 20 or unbounded; a resync from a fresh state, a held one or a commit not yet made |
| 4 | `SetKinds` | a table of kinds from the 8 subsets of the 3 kinds |
| 4, 2 | `TakeSnapshot`, `DropSnapshot` | up to 4 snapshots held, raw or shown |
| 3 | `StageBlob` | large bytes kept before a commit uses them |
| 2 | `Scrub` (fourth pass) | `scrub`: a compaction when the log is not empty, and every blob file no use holds removed |
| 4 | `MoveLarge` (objective 52) | `move_large`: blob 0 or 1 kept from here on as one copy, two, or memory with the folder (10 lists of pairs) |
| 3 | `CrashMoveLarge` (objective 52) | `move_large` with the engine stopped after step 1 to 7 of it, then an open |
| 3 | `Erase` (objective 52, row 2) | delete a row then `compact_erasing(0)`; once done, `unpack` finds no erased blob bytes and no unlisted page file |
| 3 | `CrashErase` (objective 52, row 2) | an erase stopped after step 1 to 7 of its delete commit or of `compact_erasing(0)`, then an open |
| 3 | `MoveText` (objective 52, piece A2) | `move_texts`: the body of one of the four rows kept from here on in a file of bodies, whole and not packed or zstd at level 3 in pieces of 1 KiB, or in the page of its row again |
| 3 | `CrashMoveText` (objective 52, piece A2) | `move_texts` with the engine stopped after step 1 to 7 of it, then an open |
| 2 | `MoveTextTwo` (objective 52, piece A3) | `move_texts_to`: the body of one of the four rows kept from here on in two copies, each a file of bodies of its own, each whole or zstd at level 3; whole, or (4 in 10) stopped after step 1 to 7, then an open |
| 2 | `ReadDamagedCopy` (objective 52, piece A3) | where a body has two copies: the store closed, one byte of the first copy's file changed, the store opened and every row read (the second copy answers, nothing is removed); then the copy written again by `move_texts_to`, whole or stopped after step 1 to 7 and done after the open |
| 2 | `PackUnit` (objective 52, piece A3) | `move_texts_to` of all four rows with a packing of one unit (zstd at level 19): one file holds every body; whole, or stopped after step 1 to 7, then an open |
| 2 | `WakeUnit` (objective 52, piece A3) | one row opened, then `wake_units` (after it no thing of the row's unit asks the disk for a piece) and `keep_good_reads`; or under an armed stop, which no step of a wake reaches, then an open |

**The comparison after every call** (`Pilot::check`): the commit number; every row raw, and every row of the shown view through
`get` and `scan` of both tables; the rows of unknown kinds; which kinds are known (store and snapshot); every marker with its
token, bound to the model's token the first time it is seen and required to be a token never given before (ST-3); the feed
kept, entry by entry; the prune floor; each reader's cursor and everything it may read next; each blob's uses, its bytes,
whether its file as staged is beside the rows, and on the journal the pairs it is kept at (`large_kept`, objective 52); every
held snapshot still shows its moment, rows, kinds and markers (ST-5); no cursor ever
moves back, across crashes, compactions and opens (ST-8); and each reader that resynced from a state and applied every page it
acknowledged, plus what it may still read, holds exactly the rows the shown view holds, on every key (ST-8 end to end). After
every open and every scrub, every piece of the folder is opened with the store's key (`core_store::unpack`): every piece opens,
no file holds the bytes of a blob no row uses, and no temporary file is left (objective 52). The
calls with an outcome are compared too: every refusal's word against the model's set, every page of the feed (whole commits,
every entry of a known kind and nothing else, ends at a commit's end when full), every prune's floor, the commit number of
every table of kinds, every proof's list of bodies (SE-7), every bounded scan against the model and against the provided body
of `View::scan_range` (schedule-8), every compaction's numbers, and the log's size across a clean open.

**Crashes: before or after, whole.** A crash point is armed for one call; the call must answer `store.stopped` and so must the
next change (the dead engine takes nothing); then the store is opened again and must hold exactly the model before the call or
the model after it, whole; the model then follows what the Store kept. For a commit the run also checks from which step the
change is there (journal: from step 4, "written"; LMDB: from step 5, "synced"), and that a proved change cut at any step, step 7
included, gave no proof. For a compaction it checks that the moment is the same before and after the open, that the store
follows the old log whole before step 6 and the new image from step 6 ("the fresh log in place"), and that no temporary file and
at most one image are left. A crash point armed for a call that refuses or has nothing to write must go with that call: since the
third pass the run goes on after such a call without opening again, so a point left armed would cut the next commit and the run
would fail there.

## Runs

| Pass | Store | Engine, disk | Cases | Calls | Crash points armed | Time | Faults |
|---|---|---|---|---|---|---|---|
| w2 | first wave | journal, tmpfs | 2,000 | 61,062 | 8,175 | 48.5 s | none beside PF-1 (its keys left out) |
| w2 | first wave | journal, ext4 | 2,000 | 61,644 | 8,606 | 306 s | none beside PF-1 |
| w2 | first wave | journal, tmpfs | 20,000 | 607,383 | 82,773 | 473 s | none beside PF-1 |
| w3 | third pass | journal, tmpfs (short) | 200 | 6,067 | 919 | 4.3 s | none |
| w3 | third pass | journal, tmpfs | 2,000 | 60,586 | 9,463 | 42.6 s | none |
| w3 | third pass | journal, ext4 | 2,000 | 59,610 | 9,164 | 375.4 s | none |
| w3 | third pass | journal, tmpfs | 20,000 | 615,047 | 96,196 | 436.7 s | none |
| w3 | third pass | LMDB, tmpfs (short) | 200 | 6,127 | 964 | 4.4 s | none |
| w3 | third pass | LMDB, tmpfs | 2,000 (stopped at 1,024) | 32,082 | 5,040 | 22.7 s | **PF-2** (the 1,024th new store did not open) |
| w3 | third pass | LMDB, ext4 | 200 | 5,932 | 933 | 33.7 s | none |
| w3 | third pass, PF-2 mended | LMDB, tmpfs | 2,000 | 61,660 | 9,705 | 44.0 s | none |
| w3 | third pass, PF-2 mended | LMDB, ext4 | 2,000 | 62,018 | 9,640 | 338.7 s | none |
| fan-out | PF-3 mended (model) | journal, btrfs | 2,000 | 59,587 | 9,088 | 577.2 s | none |
| fan-out | PF-3 mended (model) | LMDB, tmpfs | 2,000 | 61,676 | 9,441 | 7.8 s | none |
| fan-out | PF-3 mended (model) | journal, tmpfs | 20,000 | 606,914 | 92,982 | 63.8 s | none |
| fan-out | PF-3 mended (model) | LMDB, tmpfs | 20,000 | 608,853 | 93,711 | 90.7 s | none |
| obj. 52 P1 | 8f43f7f8a091, before the mend of finding 1 | journal, ext4 | 160,000 (32 seeds x 5,000) | 4,881,833 | 823,213 | 2 x 16 at once, 867.4 s and 856.0 s | none: finding 1 not reached |
| obj. 52 P2 | e1487c1a33e0, with the fix-hold | journal, ext4 | 160,000 (32 seeds x 5,000) | 4,872,237 | 819,841 | 32 at once, 1,270.5 s | none |
| obj. 52 P2 | d5837af235de, the head that lands | journal, btrfs | 160,000 (32 seeds x 5,000) | 4,880,540 | 820,548 | 32 at once, 863.8 s | none |

The w2 runs left out the keys a reader passed unseen (PF-1), so that the run could look on for other faults. The w3 runs compare
every key, and have the second wave's moves (proofs, compactions and their crashes, the bounded scan). "Crash points armed"
counts every armed call: in the w2 run of 2,000 cases on tmpfs, 2,990 of its 8,175 had nothing to write (and the pilot then
opened the store again to get round the seam's trap); in w3 the column splits as in the log: cut a commit, cut a compaction,
went with a call that did not reach them.

The w3 run of 20,000 cases on the journal, in full (`runs/third_pass_runs.log` has every run): 615,047 calls, 155,681
commits, 147,234 refusals; 96,196 crash points armed: 40,462 cut a commit (landed/all by step 1:0/6152 2:0/6162 3:0/6140
4:5924/5924 5:6010/6010 6:6048/6048 7:4026/4026), 21,779 cut a compaction (new image/all by step 1:0/2858 2:0/2749 3:0/2860
4:0/2762 5:0/2845 6:2818/2818 7:2843/2843; 2,044 with an empty log, alike), 33,955 went with a call that did not reach them;
87,128 opens again, 10,083 second opens, 13,508 gaps told, 33,939 resyncs, 16,552 proofs checked, 8,339 cut changes that gave
no proof, 17,720 compactions, 10,335 compactions not needed, 25,207 bounded scans, 55,072 puts that changed a kind (rule (a)),
22,556 tables of kinds that changed what is shown (rule (b)). Refusals by word: `store.marker_not_yours` 37,083, `store.stale`
32,371, `store.no_cursor` 19,450, `store.feed_gap` 19,139, `store.blob_not_in_use` 13,209, `store.blob_missing` 12,263,
`register.no_such_move` 7,383, `store.cursor_ahead` 4,385, `store.cursor_back` 1,951.

All w3 runs together: 29,624 cases started, 909,129 calls (journal 741,310 in 24,200 cases; LMDB 167,819 in 5,424 cases),
no difference from the model in any of them; one fault of the Store's code (PF-2), in the LMDB engine.

## What it found

**PF-1, a fault of a rule (ST-8 with ST-7), found by the w2 run.** A reader (an index, a hook) is never told that a row it holds
has left its sight.
- Form 1: a row is put under a known kind and told to a reader; a second put of the same key under a kind this machine does
  not know writes a feed entry under the NEW kind, which `read_feed` passes over (ST-7: shown to nobody). The reader keeps a row
  that no longer exists in its sight. Shrunk to three calls: a table of kinds, a put under a known kind, a put of the same key
  under the unknown one.
- Form 2: a row's kind is made unknown, the row is deleted (an entry of an unknown kind, passed over), the kind is made known
  again; the Store's reveal (store-13) tells only rows that are still there. The reader keeps the deleted row for ever.
- For an index or a hook this is the shape the plan fears most: bytes that come back after an erase.
- Whose fault: the contract's, not the code's. The per-call comparison with the model passed: the Store did what its notes
  said. ST-7 ("shown to nobody until the declaration arrives") and ST-8 ("each change it may see at least once, or a gap") are
  silent on a row that LEAVES a reader's sight; only the end-to-end comparison of a reader's copy shows the hole.
- The mend and the ruling. The lead ruled (a choice with no cash on the home fleet; it goes to the owner as a trial point) to mend
  it by two rules in the Store, built in the third pass and marked `TRIAL[store-20]`:
  (a) a put that changes the kind of the row at a key writes two feed entries in the same commit, a delete under the old kind,
  then the put under the new kind; (b) a table of kinds that makes any kind known or unknown puts every reader's place in a gap:
  its next read answers `store.feed_gap`, and it takes a fresh state taken after the change ("a gap, never a skip", carried to a
  change of what is shown). Both forms are now tests that pass, in the pilot (`pf_1_*`, no longer ignored) and in the Store
  (`st_8_pf_1_form_1_*`, `st_8_pf_1_form_2_*`); the strict comparison is on in every run.
- A third shape the same rule (b) closes, kept as a test (`pf_1_a_state_older_than_a_change_of_the_kinds_gives_no_place`): a
  new reader that takes its first place from a state held from before a change of the kinds (shown by the old table). The
  Store now refuses that resync with `store.feed_gap`, as the model says.

**The trap of the crash-point seam, a fault of the test seam, found by the w2 pilot's builder.** `stop_after_step` stayed armed
when the call refused or had nothing to write, and then cut the NEXT commit. Mended in the third pass (an arming goes with the
one call that commits or compacts); the pilot now depends on the mend, and it arms step 7 for a table of kinds and a prune,
which have no step 7.

**Third pass:** the journal runs (24,200 cases, 741,310 calls) found no difference from the model. The LMDB run found one
new fault, **PF-2, a fault of the Store's code** (`crates/store/src/lmdb.rs`), and the runs after its mend found none.
- What the run showed: after 1,023 cases (one new store each) the next new store did not open: `store.io`, "could not open the
  LMDB environment: operation would block". It does not shrink to a short sequence, because it depends on every store the
  process opened before; the cut-down form is a Store test that opens 1,100 stores one after another in one process.
- The cause: heed 0.20 keeps a clone of every environment it opened in a table of the process and closes one only after
  `Env::prepare_for_closing`, which the Store's LMDB engine never called. Every LMDB store a process opened stayed open for the
  life of the process after its store was dropped (open files, a 1 GiB map, its pages on tmpfs after its folder was removed,
  one thread key). LMDB's open takes a thread key (`pthread_key_create`); glibc has 1,024 a process; hence EAGAIN at the 1,024th.
- What it meant for a caller, beyond the leak: a store folder erased and made again in the same process opened to heed's cached
  environment of the deleted files, and the erased rows came back (a test now shows the store at commit 1 with its row, before
  the mend). And the writer lock went before the environment was closed, against the safety condition of the engine's one
  `unsafe` block (store-17).
- Whose fault: the Store's code. Mended: the engine holds its environment in `OwnedEnv`, whose drop calls
  `prepare_for_closing`, so it closes with the store, before the writer lock, and on every refusal inside `open`. Kept as two
  Store tests (feature `lmdb`): `lmdb_a_store_folder_erased_and_made_again_opens_empty`,
  `lmdb_a_process_opens_more_than_1024_stores_one_after_another`; both fail with the close taken out.
- Why the second wave's tests could not see it: they open a few stores each, and a reopen of one folder in one process is served
  by the cached environment, so every reopen "worked".

**PF-3, a fault of the model, found by the landing run of the fan-out (Thu 3 Dec 2026).** One random case of 16 failed:
a blob staged, bound by a commit, staged again while that use stood, then its last use dropped by a commit that binds nothing.
The Store kept the file; the model said it was gone. Shrunk to those four calls.
- Whose fault: the model's. Since need G3 (the second reading S71 of the Gate, Store commits of Thu 3 Dec) the Store's
  `stage_blob` says "until a commit binds them or `unstage_blob` takes them back, no commit removes their file", and holds bytes
  a row already uses ("an inner act may drop that row before the holder binds them"). The model had no staging.
- The mend, in the model: it keeps the blobs staged and not bound since; a committed change that binds one (`UseBlob`,
  `UseBlobFor`) gives it back; the file of a dropped last use stays while it is held. The scrub removes the file and leaves the
  staging, as the Store's does ("stage them again after a scrub"); an open forgets every staging.
- Kept as tests: `a_blob_staged_again_while_in_use_keeps_its_file_after_its_last_use_is_dropped` (the four calls; it failed
  with the words of the landing run before the mend) and `the_scrub_and_an_open_remove_a_staged_file_whose_last_use_was_dropped`;
  in the Store, `a_part_staged_again_while_in_use_keeps_its_file_until_bound_and_the_scrub_takes_it` (three engines).

**What differed between the two engines** (step 4 of the brief), on the same calls: (1) a commit cut after step 4 ("written")
is there after the open on the journal and absent on LMDB (by step 4: journal 5,924/5,924 landed, LMDB 0/573), as the Store's
notes say; (2) a compaction switches at step 6 on both (on LMDB steps 2 to 5 are inside one uncommitted transaction); (3) the
leak above, LMDB only; (4) time: alike on tmpfs (2,000 cases 44.0 s against 42.6 s), LMDB a little faster on ext4 (338.7 s
against 375.4 s). Every other comparison with the model was the same.

**By reading, not by a run (for the lead).** PF-1's shape stands one level up, in the Gate's narrowing of the feed, which the
pilot cannot reach: a put that moves a row to a place a reader may not see (the feed item carries only the new place), a put that
raises a row's level above a reader's floor, and a change of a reader's own sight each leave a reader holding a row it is no
longer told about. The same two rules carry over (an item narrowed out of sight is told as a delete; a change of a reader's
sight is a gap for that reader). See the Store's `NOTES.md`, third pass.

## That the run can fail

Three tests break the model on purpose and require the run to fail within 1,024 cases with the right reason; they pass
(that is, the run fails each time): a model that clears a marker with any token (caught by `store.marker_not_yours`), one that
lets a cursor move back (`store.cursor_back`), and one whose delete tells the feed nothing (a difference of the feed). PF-1
itself is the fourth: the run found a fault nobody had put there.

For this pass's rules the run was also pointed at a Store with one mend taken out at a time (`runs/mend_removed_checks.sh`, log beside it; the file put back and compared byte for byte after each): without rule (a) it
failed in the 5th case, shrunk to one call (a change that puts a key under kind 0 then kind 1, cut at step 4: the feed lacks
the delete); without rule (b) in the 2nd case, shrunk to one call (a table of kinds cut at step 4: the commit number differs);
without the disarm of the seam in the 3rd case, shrunk to two calls (an armed call that wrote nothing, then a change refused
`store.stopped`). And PF-2's two Store tests fail with the LMDB close taken out.

## What it cannot show

- Two live processes: ST-1 is shown by opens in one process (the OS lock treats them the same), not by two processes racing.
- A real power cut against fsync: a crash point stops the process, not the disk cache. The journal's step 4 ("written, not
  flushed") counts as landed because the same machine's page cache still has it.
- Reads racing a write: the pilot is one thread. ST-5 is shown by snapshots held across later calls, not by a reader thread
  during a commit.
- The off-record overlay (ST-6): not among the calls; the Store's own tests cover it.
- The Gate's narrowing of the feed (by place, level and a reader's sight): the pilot reads the feed as the Store gives it.
- Also outside it: a full disk, a damaged file (the Store's own tests tear and flip records), stores larger than a few rows,
  LMDB's map running full, a vault folder on NFS.

## How long one run takes

On a build machine (16 threads, the run on one, `nice -n 10`, load 5 to 8 from other builders), debug build: 2,000 cases of up to 60
calls take 43 to 44 s on tmpfs (about 0.7 ms a call, every call followed by the whole comparison) and 339 to 375 s on the ext4
disk (about 6 ms a call: an fsync on every commit and on every step of a compaction); 20,000 cases take 437 s on tmpfs (the time
grows with the number of calls). A build of the pilot after a change of the Store takes 1 to 6 s, the first build with its
dependencies 18 s. The main run at its default of 16 cases, as part of the workspace's tests, takes 0.3 s.

## Advice for the plan's question Q3

Keep call-sequence fuzzing against a reference model for every notion that keeps state on one machine (on the Store it
found a hole in the rules, PF-1, and an engine that never closed, PF-2, each in the first run that could reach it, faults
that the unit tests written from the same notes passed), keep a TLA+ model only for the rules between machines, where two processes' interleavings
are the point and one process cannot run them, and leave the model checker on the Rust code out of the Store, whose door is one
writer behind one lock with no interleaving to search.

# Fourth pass (wave w8, store-4, Sun 29 to Mon 30 Nov 2026)

Copy `build/w8/store-4/core`. Three new moves against the Store's fourth pass; every check of the third pass stays.

- **A witnessed proof.** At every open (the first and each one after a close or a crash) the pilot takes a new `Keystore` and
  hands its witness key to the write handle (`WriteHandle::take_witness_key`). Each `ApplyProved` then checks with
  `Keystore::verify_commit`: every body the model says was put verifies, naming this store and the commit's number; a body
  never put is `secret.not_committed`; a type outside the Store that says yes is `secret.witness_missing`; and a second store in
  memory, witnessed by another keystore under the SAME store name, commits the same puts, and its proof is `secret.witness_invalid`.
- **A use of a blob by row.** Two new steps of a change, `Op::UseBlobFor { key, hash }` and `Op::DropBlobFor`, over the four
  keys and two blobs. The model keeps the blobs each row uses; a delete drops them; `DropBlob` cannot take a row's use. After
  every call: `blobs_in_use()` and `blobs_of_row(k)` for each key against the model, and the unused blob files that
  `old_carriers()` names against the model's files with no use.
- **Scrub.** `WriteHandle::scrub()`: it compacts exactly when the log is not empty, its image holds the model's last commit, it
  removes exactly the blob files the model has with no use, and nothing it leaves is a carrier it says it removes.

Runs (`runs/fourth_pass_runs.sh`, log `runs/fourth_pass_runs.log`), `nice -n 10`, stores on tmpfs, debug build:

| Run | Cases | Calls | Commits | Refusals | Witnessed proofs | Foreign refused | Commits with a use by row | Scrubs (files removed) | Wall |
|---|---|---|---|---|---|---|---|---|---|
| journal, short | 16 | 539 | 134 | 133 | 17 | 10 | 4 | 6 (1) | 0.9 s |
| journal | 2,000 | 61,363 | 13,075 | 16,664 | 1,253 | 956 | 52 | 948 (94) | 48.1 s |
| LMDB, short | 16 | 475 | 118 | 128 | 8 | 6 | 1 | 9 (0) | 9.5 s (with the build) |

The 2,000-case run: 3,342 commits cut at a crash point (landed by step: 0/510, 0/509, 0/528, 467/467, 564/564, 477/477,
287/287), 2,079 compactions cut (new image only from step 6), 7,943 opens again, 1,311 gaps told; refusals by word include
`store.blob_row_missing` 1,125 and `store.blob_not_in_use` 2,084.

**It found nothing.** Every run passed: no difference between the Store and the model after any call. What that is worth:
the uses by row are thin (52 commits of 13,075 in the long run), because a use needs its row standing and its blob staged in
the same few calls; most such steps are refused (`store.blob_row_missing`). A crash point cut inside a commit with a use by row
is reached only by chance here; the Store's own `st_2_a_commit_with_uses_by_row_cut_at_any_step_lands_whole_or_not_at_all`
cuts one at every step on each engine. The witness is checked on every proof, but in one process; a proof that outlives a
restart is not among the calls (Secret's notes: none should). Scrub is checked against the model's blob files and the moment;
whether the erased bytes are gone from the files is the Store's own test (`memory_19_...`), not the pilot's (the model has no
bytes of files).

# Core wave, second run of brief 06 (Tue 1 Dec 2026): gate G1, both engines

The pilot ran whole on each engine against the Store of the core wave's second run: a files value that serves one open, the
LMDB engine's own lock on its folder, the fail-stop of every write of the boundary, the copy of LMDB's file on the caller's
thread, and the three constraints of the store as risky Settings (none relaxed in the pilot). It cuts through the Store's own
step adapter (`core_store::StepFiles`; the pilot's copy of it is gone). Debug build, stores on tmpfs
(`STORE_PILOT_TMPDIR`), each run on one thread, two runs per engine (`PROPTEST_CASES=8000` and `28000`), 8 of 8 tests passed
in each run. The record: `runs/core_wave_run_2.log`.

| Engine | Runs (cases) | Cases | Calls | Commits | Stops inside a commit, cut and opened again | Stops inside a compaction, cut and opened again | Faults |
|---|---|---:|---:|---:|---:|---:|---|
| journal | 2 (28,000, 8,000) | 36,000 | 1,099,080 | 244,866 | 61,382 | 38,789 | 0 |
| LMDB | 2 (28,000, 8,000) | 36,000 | 1,098,978 | 244,469 | 61,401 | 38,495 | 0 |

- **journal**, by step. A commit (landed/all): 1:0/9,535 2:0/9,255 3:0/9,252 4:9,372/9,372 5:9,122/9,122 6:9,345/9,345 7:5,501/5,501. A compaction (new image/all): 1:0/4,746 2:0/4,913 3:0/4,802 4:0/4,824 5:0/4,655 6:4,754/4,754 7:4,711/4,711. Opens again: 144,073; second opens, each refused twice while the store was open: 17,520; scrubs: 17,503; 728 s.
- **LMDB**, by step. A commit (landed/all): 1:0/9,329 2:0/9,165 3:0/9,258 4:0/9,284 5:9,511/9,511 6:9,347/9,347 7:5,507/5,507. A compaction (new image/all): 1:0/4,769 2:0/4,661 3:0/4,728 4:0/4,775 5:0/4,767 6:4,688/4,688 7:4,675/4,675. Opens again: 143,620; second opens, each refused twice while the store was open: 17,577; scrubs: 17,590; 778 s.
- **LMDB's two stops inside one write** are reachable as steps only: "part written" (step 3: 9,258 stops) and "written, not committed" (step 4: 9,284 stops). LMDB writes its own file, so the boundary can neither tear nor refuse that write; the step is told to the store's files, the transaction is dropped, and after the open the change is absent (0 and 0 landed). On the journal the same two steps are a torn append and a whole append not flushed: step 3 never lands, step 4 lands (9,372 of 9,372).

- A first pair of runs (10,000 cases per engine) wrote its stores to a real disk, with a flush on every commit, and was cut by
  its own time limit after 25 minutes before it could print a result: it says nothing either way, and it is not counted.
- The pilot's test binary was built two small commits of the Store before the run's last one (a refusal's text for LMDB; the
  folder's files holding their guard through a write); the pilot's eight tests at their default size pass on the last commit.

# Core wave, third run of brief 06 (Tue 1 Dec 2026): gate G1, both engines, at the final Store

The run of gate G1 after the third run's changes to the Store (a relaxed second open is a reader that
writes nothing; one guard per public call; no retry of large bytes from a stopped store; no folder
after close; LMDB's copy folder). It ran at commit 51187ff, the last commit that changes the Store's
code: every later commit of the run changes tests, notes or run scripts only. Script:
`runs/core_wave_run_3.sh 16000 <a folder on tmpfs>`: the whole pilot (all 8 tests) once per engine,
the two side by side, each on one thread, a debug build, `PROPTEST_CASES=16000`. Record:
`runs/core_wave_run_3.log`. 8 of 8 tests passed on each engine. Clean on both: 0 faults.

| Engine | Cases | Calls | Commits | Refusals | Stops inside a commit | Stops inside a compaction | Opens again | Second opens | Faults | Seconds |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---|---:|
| journal | 16,000 | 488,735 | 108,707 | 131,555 | 27,178 | 17,269 | 63,904 | 7,822 | 0 | 380 |
| LMDB | 16,000 | 486,269 | 108,613 | 130,580 | 26,936 | 17,229 | 63,493 | 7,858 | 0 | 409 |

- **journal**, by step. A commit (landed/all): 1:0/4,202 2:0/4,166 3:0/3,992 4:4,218/4,218 5:4,155/4,155
  6:4,027/4,027 7:2,418/2,418. A compaction (new image/all): 1:0/2,092 2:0/2,108 3:0/2,161 4:0/2,174
  5:0/2,066 6:2,107/2,107 7:2,129/2,129. Scrubs: 7,781; proofs checked: 9,930.
- **LMDB**, by step. A commit (landed/all): 1:0/4,041 2:0/4,095 3:0/4,147 4:0/4,029 5:4,141/4,141
  6:4,057/4,057 7:2,426/2,426. A compaction (new image/all): 1:0/2,085 2:0/2,084 3:0/2,085 4:0/2,117
  5:0/2,086 6:2,143/2,143 7:2,153/2,153. Scrubs: 7,980; proofs checked: 10,275.
- With the second run's 36,000 cases per engine (on the Store before these changes), the pilot has now
  run 52,000 cases per engine without a fault.

# Core wave, fourth run of brief 06 (Tue 1 Dec 2026): gate G1, both engines, at the final Store

The run of gate G1 after the fourth run's changes to the Store (the lock and the mode of the open as
one value; a reader's open writes nothing and reads again after a compaction; `set_kinds` of the same
table is no write). It ran at commit 728116e, whose Store code is the final Store of the run: every
later commit changes tests, notes or run scripts only. Script: `runs/core_wave_run_3.sh 16000 <a
folder on tmpfs>`, now with each engine's cargo status kept (both 0): the whole pilot (all 8 tests)
once per engine, the two side by side, each on one thread, a debug build, `PROPTEST_CASES=16000`.
Record: `runs/core_wave_run_4.log`. 8 of 8 tests passed on each engine. Clean on both: 0 faults.

| Engine | Cases | Calls | Commits | Refusals | Stops inside a commit | Stops inside a compaction | Opens again | Second opens | Faults | Seconds |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---|---:|
| journal | 16,000 | 488,743 | 109,050 | 131,417 | 27,298 | 17,206 | 63,900 | 7,837 | 0 | 395 |
| LMDB | 16,000 | 488,574 | 109,067 | 132,034 | 27,205 | 17,062 | 63,823 | 7,844 | 0 | 440 |

- **journal**, by step. A commit (landed/all): 1:0/4,209 2:0/4,084 3:0/4,142 4:4,105/4,105 5:4,157/4,157
  6:4,198/4,198 7:2,403/2,403. A compaction (new image/all): 1:0/2,046 2:0/2,151 3:0/2,155 4:0/2,093
  5:0/2,140 6:2,107/2,107 7:2,145/2,145. Scrubs: 7,719; proofs checked: 10,198.
- **LMDB**, by step. A commit (landed/all): 1:0/4,099 2:0/4,186 3:0/4,122 4:0/4,140 5:4,129/4,129
  6:4,051/4,051 7:2,478/2,478. A compaction (new image/all): 1:0/1,993 2:0/2,060 3:0/2,099 4:0/2,168
  5:0/2,048 6:2,141/2,141 7:2,189/2,189. Scrubs: 7,754; proofs checked: 10,227.
- The pilot opens every store strictly (one writer); the reader beside a writer is proved by the
  Store's own tests (`tests_constraints`, `tests_reader_open`), not by this run.

# Core wave, fifth run of brief 06 (Tue 1 Dec 2026): gate G1, both engines, at the final Store

The run of gate G1 after the fifth run's changes to the Store (a stopped store refuses `set_kinds`
of the table it holds, only a reader beside the writer skips that check; the reader's read of the
named image through one helper). It ran at commit b91aa59, whose Store code is the final Store of
the run: the later commits change notes and this record only. Script: `runs/core_wave_run_3.sh 16000 <a folder on
tmpfs>`: the whole pilot (all 8 tests) once per engine, the two side by side, each on one thread, a
debug build, `PROPTEST_CASES=16000`. Record: `runs/core_wave_run_5.log`. 8 of 8 tests passed on each
engine, cargo status 0 on each. Clean on both: 0 faults.

| Engine | Cases | Calls | Commits | Refusals | Stops inside a commit | Stops inside a compaction | Opens again | Second opens | Faults | Seconds |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---|---:|
| journal | 16,000 | 485,222 | 108,136 | 130,400 | 26,937 | 17,150 | 63,790 | 7,841 | 0 | 410 |
| LMDB | 16,000 | 490,136 | 109,553 | 132,042 | 27,162 | 17,217 | 63,861 | 7,675 | 0 | 445 |

- **journal**, by step. A commit (landed/all): 1:0/4,147 2:0/4,168 3:0/4,012 4:4,157/4,157 5:4,149/4,149
  6:3,954/3,954 7:2,350/2,350. A compaction (new image/all): 1:0/2,153 2:0/2,180 3:0/2,112 4:0/2,108
  5:0/2,001 6:2,081/2,081 7:2,140/2,140. Scrubs: 7,704; proofs checked: 10,218.
- **LMDB**, by step. A commit (landed/all): 1:0/4,170 2:0/4,078 3:0/4,123 4:0/4,007 5:4,249/4,249
  6:4,158/4,158 7:2,377/2,377. A compaction (new image/all): 1:0/2,092 2:0/2,166 3:0/2,068 4:0/2,146
  5:0/2,062 6:2,102/2,102 7:2,136/2,136. Scrubs: 7,824; proofs checked: 10,228.
- The three checks that the run can fail caught their planted model faults on both engines (in 1 or
  2 calls each). The pilot opens every store strictly (one writer); the reader beside a writer and
  the refusal of a stopped store's `set_kinds` are proved by the Store's own tests
  (`tests_constraints`, `tests_reader_open`), not by this run.

# Objective 52, row 1 (Fri 25 Dec 2026): a large file's move is a call of the pilot

Row `a-large-files-move-is-a-call-of-the-stores-pilot` (Design's sheet of 25 Dec 03:57, ROW 1). The pilot was never given
the act of piece A1, `WriteHandle::move_large`; its finding 1 of the hold on 8f43f7f8a0 (an open removes the only copy of a
large file deleted and filed again before a new head) lies in the alphabet the pilot had, with a move among it. Test code
only: no file of the Store changed.

**A long text's move** (row `a-long-text-leaves-its-page-and-the-word-index-is-made-again`, piece A2). Two calls more,
`MoveText { key, packing }` (3) and `CrashMoveText { key, packing, step }` (3), of `WriteHandle::move_texts` on one of the
four rows: its body kept from here on in a file of bodies, whole and not packed or zstd at level 3 in pieces of 1 KiB, or
(`None`) in the page of its row again. The weights of the calls before are as they were (total 144). The model
(`Model::move_text`, `Model::texts`) is written from the doc comment of `WriteHandle::move_texts`, not from the code: the
bodies of the rows named are kept as the packing says from here on; a key with no row, with an empty body, or kept so
already is passed over; no record is written and no commit number moves; a row written again lies whole in its page;
refused `store.stopped` where the engine keeps no files of pages. After every call the pilot compares, for each key of its
key space, `Store::text_kept` with the model (in its page, or the packing of the file of bodies it lies in), beside the
rows themselves, which every reader must see as before. The checks "one list" and "a copy the head names is never
removed" hold for the files of bodies too (`Store::text_list_in_memory`, `Store::text_list_on_disk`): after every call,
stop and open. A move stopped after a step, then an open, holds the model before the move or after it (`settle_text_move`),
and nothing it wrote is left (`what_the_cut_move_wrote_is_gone`). Where the journal holds a record when a move begins, the
newest changes become a file first, a compaction with the same seven steps: a stop then cuts that compaction and the
body lies where it lay. Named cases: `a_long_texts_move_is_a_call_of_the_pilot`,
`a_text_move_stopped_after_each_of_its_steps_then_an_open_holds_the_model`.

**Copies and the cold unit** (row `copies-and-the-cold-unit-of-a-moved-thing`, piece A3). Four calls more, each whole or
(`step`) with a stop after one of the seven steps and then an open: `MoveTextTwo { key, first, second, step }` (2),
`ReadDamagedCopy { key, step }` (2), `PackUnit { step }` (2), `WakeUnit { key, step }` (2). The weights of the calls before
are as they were (total 152). An erase through a sleeping unit is the `Erase` and the `CrashErase` the pilot had, on a row
whose body lies in a unit after an open. The model (`Model::move_texts_to`; `Model::texts` holds the packings of every copy
of a body from here on) is written from the doc comments of `WriteHandle::move_texts_to`, `CopyKept::missing`,
`Store::wake_units` and `WriteHandle::keep_good_reads`, not from the code:
- "the bodies are from here on kept as `packings` say, ONE COPY FOR EACH, in the order a read takes them, each copy a
  file of bodies of its own"; "A body kept so already, every copy good, is passed over". After every call the pilot
  compares, for each key, the packings of every copy `Store::text_kept` tells with the model's.
- "Where the first packing says ONE UNIT, the bodies at `keys` are one unit: they are passed over only when one file
  holds them all, packed as told; else all of them move into one file": a packing of the unit moves every body or none,
  and after it the pilot asks that one file holds every body of the unit (`the_unit_is_one_file`).
- "The next good copy answers and the mover writes this one again; nothing is removed for it": after one byte of the first
  copy's file is changed and the store opened, every row reads as the model has it, `text_kept` names the files it named,
  each lies in the folder, and the first copy alone counts as missing. Then `move_texts_to` with the same packings moves
  the body ("a body one of whose copies counts as missing moves like any other"); every copy is good again and every piece
  of the folder opens (`unpack`, `unopened == 0`). Stopped at a step and opened, the rows read the same and the call after
  it writes the copy.
- `Store::wake_units`: "the next thing opened of that unit asks the disk for nothing" and "Nothing is written and no answer
  changes": after the first row of a unit was opened and the unit woke, every row of its file is read and the count of
  pieces asked of the disk (`Store::pages_held`) stands still. The pilot's store holds no page (its one number of memory
  is under any page), and of that the same contract says "under a number too small for a piece the unit stays asleep
  and every thing of it is still opened, each with its own piece", which every other call reads by: for the one call
  `WakeUnit` every page read stays (`hold_pages_under(None)`), and the number is the tiny one again when it ends.
  `keep_good_reads`: "one switch of the journal's head [...] with every record carried as it is": the checks after the
  call hold as after any other.
- A move of a text writes files of rows again and "the files they were written from go": a snapshot of an EARLIER open
  may end `store.moment_gone` after it, as after any compaction and any move of a large file (a snapshot of the open
  the move runs in keeps its moment). The pilot let such snapshots go after a compaction and a move of a large file
  and not after `MoveText` (piece A2); this row's calls, drawn in the main run, showed it, and all the ways to move a
  text let them go now. Named case:
  `a_snapshot_of_an_earlier_open_holds_or_ends_moment_gone_after_a_move_of_texts`.
  A snapshot of the current open can keep a replaced file on disk until the last such snapshot is dropped or
  evicted. The pilot checks again then: only snapshots of earlier opens may end `store.moment_gone`.
The checks "one list" and "a copy the head names is never removed" run after each of these calls, stops and opens as after
every other: the lists they compare name every copy of every file of bodies. Named cases:
`two_copies_and_a_cold_unit_are_calls_of_the_pilot`,
`a_copy_move_and_a_units_wake_stopped_after_each_step_then_an_open_hold_the_model`. What the pilot does not hold of this
piece: when a copy was last read good is compared between memory and the disk's head (one list) but not with a model of
its own; the Gate's choice of a unit's rows (the project) is no call of the Store; and the pilot's bodies are four bytes,
so its unit is one piece and its wake reads nothing more (the wake of a unit of many pieces is the pack's proof,
`the_first_thing_opened_of_a_cold_unit_comes_at_once_and_the_whole_unit_wakes`).

**The calls.** `MoveLarge { blob, pairs }` (4) and `CrashMoveLarge { blob, pairs, step }` (3, a stop after step 1 to 7 of the
move, then an open). The pairs come from a small space (`PairsPlan`): one copy in the folder, two copies in the folder, or a
copy in memory (read first) with one in the folder; each copy whole and not packed (the packing of the bytes as staged) or
zstd at level 3 in pieces of 1 KiB. Every list holds a copy in the folder, so the refusal of a file kept in memory alone (a
word the contract does not name) is not among the calls. The weights of the calls before are as they were.

**The model** (`Model::move_large`, `Model::moved`), from the doc comments, not from the code:
- `WriteHandle::move_large`: "the bytes of `hash`, which a row uses, are from here on kept as `pairs`, one copy each, in the
  order a read takes them"; "then the old bytes are removed"; "No record is written and no commit number moves: readers
  and answers stay as they are". Refused with nothing changed when no row uses the bytes (`store.blob_not_in_use`), and on
  an engine that keeps no files of pages (`store.stopped`: LMDB).
- "Stopped at any step before the switch the store has all it had, and the next open removes what was written; stopped
  after it the next open removes the old bytes": after a stop and an open the Store holds the model before the move or
  after it, whole (the run counts which by step), and no file of pages is left that the journal's head does not name.
- `WriteHandle::stage_blob`: "Bytes already kept are not written again": staging moved bytes writes no file as staged.
- `CopyPair::AS_STAGED` and `Store::large_kept`: bytes a row uses are kept as staged before their first move, then at the
  pairs of the last move; `None` when no row uses them, and on LMDB.
- The rest stands as it was: the file of a last use dropped goes after the commit unless a staging holds it (need G3, PF-3);
  an open sweeps what no row uses and forgets every staging; a scrub removes every file no use holds.

**What is checked** beyond the comparison before: after every call each blob a row uses reads whole (`Store::blob`), its file
as staged is there exactly while it was not moved since, and on the journal `large_kept` names the model's pairs; after
every open and every scrub no file of the folder holds the bytes of a blob no row uses: every piece of the folder is opened
with the store's key (`core_store::unpack`) and looked through for the blob's plain bytes (in a copy packed or not), every
piece must open, and no temporary file may be left. Of the sheet's losses this stands against S1 (no bytes of a blob that
a row uses or an act holds staged are lost, at any stop) and S3 (a read of a blob a row uses answers its bytes or a
refusal, never "none"; the pilot asks for the bytes whole).

**Tests** (`src/tests.rs`): `the_store_holds` (the main run, before named `the_store_holds_what_the_reference_model_says`,
`CASES_BEFORE_MERGE` cases as before, now with the move among its calls); `a_move_of_a_large_file_is_a_call_of_the_pilot`
(a run of as many cases from the fixed seed 52 calls `move_large`); `a_move_stopped_after_each_of_its_steps_then_an_open_holds_the_model`
(after one compaction makes the list of the journal's head, each of two blobs is moved with a stop after each of the seven
steps, then an open: old pairs before step 6, the switch, new pairs from it); `the_five_steps_of_finding_one_hold_as_a_named_case`
(stage, use, move, drop, stage, use, open).

**The runs** (`runs/the_move_runs.sh`, every line in `runs/the_move_runs.log`): this pilot against the Store of a commit, built
once, one process per seed side by side, the stores on the build host's disk (P1 and the first P2: ext4, 32 threads, load
37 to 151; the second P2: btrfs, 16 threads, load 2 to 31).
- The named case against the Store of 8f43f7f8a091 fails as finding 1 says: "after call 7 (Reopen { wrong_stamp_first:
  false }): blob 0 cannot be read: refused (store.damaged): the file of pages ea746739 is no longer in the store's folder".
- P1, against the Store of 8f43f7f8a091: 160,000 cases from the seeds 52001 to 52032 (5,000 each; and 200 from seed 52000
  to time it), 4,881,833 calls, 259,345 calls of `move_large`, 1,764 moves whole, 1,338 cut at a stop: no difference. The
  generator did NOT reach finding 1 in 160,200 cases, so C is not known. Why: a move needs bytes a row uses, which few
  cases have (`StageBlob` is 3 of 132, a use 3 of the 27 of a change's steps): about one move whole in 90 cases.
  Finding 1 then needs, in the same case and with no head written between (no compaction, scrub or other move), the last
  use dropped, the same bytes staged and used again, and an open. The five steps stand as the named case.
- P2, against the Store of the head e1487c1a33e0 (`rebuild` at 10e9e39ea, which holds the fix-hold 6162a90a1): 160,000
  cases from the seeds 53001 to 53032, 4,872,237 calls, 258,043 calls of `move_large`, 1,892 moves whole, 1,357 cut at a
  stop (new pairs/all by step 1:0/183 2:0/187 3:0/205 4:0/167 5:0/190 6:173/211 7:148/184; 30 alike), 680,610 folders
  looked through after an open or a scrub, 1,270.5 s: no difference. `rebuild` then took 481a69c55 (a table's whole
  count and digest), which changes the Store's files of pages; at the head merged with it, d5837af235de: 160,000 cases
  from the seeds 54001 to 54032, 4,880,540 calls, 259,726 calls of `move_large`, 1,812 moves whole, 1,351 cut at a stop
  (1:0/185 2:0/175 3:0/203 4:0/194 5:0/199 6:144/192 7:134/171; 32 alike), 679,393 folders looked through, 863.8 s: no
  difference. With C not known, 10 x C cannot be counted; P2 ran 320,000 cases, twice P1.
- A cut at step 6 or 7 that kept the old pairs is a move in a store whose journal's head named no list yet: the door then
  compacts first ("its first compaction makes the list"), and the stop cut that compaction.

**What it cannot show.** S2 (an erase that says done left no copy): no erase is among the pilot's calls. A place other
than memory and the folder: the Store has no other today (row 2 of the sheet comes before one). Whether
the list in memory equals the list of the head on the disk between calls (row 2's "one list"): the pilot sees the door,
and a head on the disk only through what an open makes of it. Large bytes are a few dozen bytes: one piece each.


# Objective 52, row 2 (Fri 25 Dec 2026): a large file's copies go only after the head that drops them

Row `a-large-files-copies-go-only-after-the-head-that-drops-them` (Design's sheet of 25 Dec 03:57, ROW 2). The Store's
journal engine now keeps a single list of large files (in `head` alone, no separate `large` copy in memory): every removal
(ordinary delete, open's sweep, erase, scrub, unstage) switches the journal head durably on disk FIRST and removes the
dropped copies ONLY AFTER; an open's sweep never drops a listed entry that a row uses when its copy is missing or damaged;
and filing bytes again over a listed entry with no copy in the folder stages them via a stat (no read).

**New calls and the second mix** (`src/calls.rs`):
- `Erase { key }` (3) and `CrashErase { key, in_compaction, step }` (3, stopping after step 1..=7 of the delete commit or of
  `compact_erasing(0)`, then reopening) are added to the landed mix (all earlier weights unchanged, total 138).
- A second mix, heavy in large files (`StoreCallsLargeFiles` / `large_file_call`, weight 105: `StageBlob` 18, `Apply` 36
  with single-op use/drop/delete and put+use_blob_for, `CrashApply` 5, `MoveLarge` 18, `CrashMoveLarge` 5, `Reopen` 14,
  `Erase` 2, `CrashErase` 2, `Compact` 1, `CrashCompact` 2, `Scrub` 1, `TakeSnapshot` 1), sits beside the landed mix so the
  generator itself reaches the class finding 1 belongs to.

**Checks added** (`src/pilot.rs`):
- **(a) ONE LIST and (b) no copy named by the disk head missing**: after every call, every stop (before reopen), and every
  open on the journal engine, `Store::large_list_in_memory()` must equal `Store::large_list_on_disk()` (read directly from
  `oneiron.journal` frame 0), and every copy file named by the disk head must exist in the folder.
- **S2 (erase)**: after `Erase { key }` finishes, `core_store::unpack` opens every piece in the folder and checks that
  `unopened == 0`, `unlisted` is empty, no leftover temporary files exist, and no piece holds the bytes of any blob neither
  used by a live row nor held by an active staging.

**Finding of row 2's pilot, mended here**: adding `Erase` to the pilot caught a pre-existing bug in `core-store`
(`journal/paged.rs` `erase_pages` and `switch_files`): when `compact_erasing` dropped the older page file so only one file
remained in `rows`, `head.superseded` stayed `true` (violating `ListHead::superseded`: "false for a list of one file each"),
causing a subsequent `scrub` to leave `Carrier::Pages { files: 1 }`. Shrunk to 6 calls:
`[StageBlob(1), Apply([UseBlob(1)]), Erase(0), Apply([UseBlob(1)]), Erase(0), Scrub]`. Mended in `journal/paged.rs` and
pinned by `an_erase_that_reduces_the_list_to_one_file_clears_superseded`.

**The runs** (`runs/the_large_copies_runs.sh`, full output in `runs/the_large_copies_runs.log`, stores on NVMe btrfs `/tmp`):
- **P1 (large-file mix against `8f43f7f8a091`, `--no-default-features`)**: seed `52001`, **failed at case C = 104** in 3.0 s
  (shrunk to 6 calls: `[StageBlob { blob: 0 }, Apply([UseBlob { blob: 0 }]), MoveLarge { blob: 0, pairs: One(Whole) },
  Apply([DropBlob { blob: 0 }]), StageBlob { blob: 0 }, CrashApply { change: [UseBlob { blob: 0 }], step: 4, proved: false }]`,
  failing with `blob 0 cannot be read: refused (store.damaged): the file of pages 57b4e172 is no longer in the store's folder`
  — Finding 1 reached by the generator itself).
- **P2 (large-file mix at HEAD `afe2492c2514`, default features with `one-list` on)**: **16,000 cases** (153.8 x C; 8 shards
  x 2,000, seeds 53001..53008), 487,509 calls, 102,597 commits, 98,171 opens again, 107,036 `move_large` calls (15,769 whole,
  4,300 cut at a stop), 9,334 erases (4,624 commit stops, 4,620 compaction stops), 655,304 one-list + copy-presence checks,
  112,025 folders unpacked, 78.3 s: **0 failures**.
- **P2 (landed mix `the_store_holds` at HEAD `afe2492c2514`, default features)**: **8,000 cases** (8 shards x 1,000, seeds
  54001..54008), 244,103 calls, 57,565 commits, 34,114 opens again, 12,457 `move_large` calls (67 whole, 36 cut), 5,395 erases
  (2,614 commit stops, 2,589 compaction stops), 321,981 one-list + copy-presence checks, 43,101 folders unpacked, 40.6 s:
  **0 failures**.
