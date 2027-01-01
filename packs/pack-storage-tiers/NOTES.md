# pack-storage-tiers: notes of the first build

Objective 52 (a vault of a million turns), the FIRST HALF of `a-program-names-the-tier-of-a-thing`: who names the
tier. The tier is NAMED and a stand-in mover is TOLD; nothing moves. The second half (the move: packing before the
seal, copies, the merge, the erase through pieces) stacks on this one.

## The row, sentence by sentence
| # | ROW.md says | state | test |
|---|-------------|-------|------|
| 1 | one new pack: one kind (a pin), `storage.pin.put`, `storage.pin.drop`, `storage.pins`, `storage.where` (the port's entry: since the row below, `storage.tier_for_the_core`), ONE dry verb `storage.preview`; Settings `storage.tiers`, `storage.cool_after_days` (90), `storage.smallest_bytes` (4 KiB; a pin on one thing goes below it), `storage.early_share`; no approval, no review | built, and ONE Setting more: `storage.policy` (see "Open names") | every test of `tests/who_names_the_tier.rs` |
| 2 | the policy is JavaScript kept as data, run through `codemode.view` as the board asks it; handed each thing and each place's size and fill; the shipped `by_last_use.js`; a policy that fails or never ends names nothing | built | `the_shipped_policy_names_cool_for_large_and_long_things_unused_past_cool_after_days`, `the_policy_is_handed_each_places_size_and_fill_and_runs_early_near_the_end`, `a_full_place_lets_go_of_caches_first_and_stops_before_the_word_index`, `a_policy_that_fails_or_never_ends_names_nothing_and_the_mover_is_told_nothing`, and at a home `the_shipped_policy_runs_through_code_mode_and_names_the_tier_at_a_home` |
| 3 | a pin on a thing or a category, a tier or "at least" or "never" one; it wins over the policy, the narrower over the wider; what must be quick ships as pins | built; "first keys" ships no pin (see "Open names") | `a_pin_wins_over_the_policy_and_the_narrower_pin_over_the_wider`, `with_every_shipped_pin_taken_out_no_answer_changes` |
| 4 | last use held in memory, written in batches; a pass over the whole vault, the mover and a check do not count | built in the core (`core_gate::tier_of::LastUse`); fed since the row below | `last_use_is_written_in_batches_and_a_walk_does_not_count` |
| 5 | the core offers `store.tier_of` from its Store notion and asks it; told a list of pairs a thing; knows no pack and no tier; nobody answers: nothing moves | built (`core/core-pack-api/src/tier_of.rs`, `core/core-gate/src/tier_of.rs`, the Store's part in `tables.rs`) | every test through `Vault::ask_tier_of` and the stand-in mover `proofs_host::tier_of::Recorder` |
| 6 | the port's entry (`storage.tier_for_the_core`) asks no second copy of a file whose header says "made from rows" | built (`Tiers::pairs`, and the core tells no memory-alone pair of any other thing) | `where_asks_no_second_copy_of_a_file_made_from_rows` |

## Piece A2: a long text moves, and the word index is made again
Row `a-long-text-leaves-its-page-and-the-word-index-is-made-again`. The pack changed in ONE line (`naming.rs`, `small`):
the body of a row is small AT `storage.smallest_bytes` too, a file below them, because the row says a body ABOVE them
leaves its page. The rest is the core's: the Store keeps a body that left in a file of bodies (`core-store`,
`pages::PART_BODY`, `WriteHandle::move_texts`, format 10), the Gate's mover walks every row and asks this pack's entry
(`core-gate/src/tick/tiers/texts.rs`), and a question's hits are asked for ahead, eight pieces together
(`View::ahead`). The core tells the port a body in its page as kept at ONE pair, zstd 3 in pieces of 64 KiB in the
folder (the shipped warm), so `Tiers::at` reads it as warm and a body told warm or hot lies in its page. An Owner's
`storage.tiers` whose warm is another folder pair moves every body above the smallest bytes out of its page into a file
packed so. The word index is asked as one thing of kind `memory.index.words.posting`, made from rows, kept at
memory PLAIN while it is here and at the pairs last told while it is let go; `by_last_use.js` never names it and the
shipped pin holds it hot. `storage.where` stays undeclared (row B). PACK.md is as it was: its bytes are part of
the declaration, pinned under 0.3.0, and this piece changes no word of the declaration; what it would say of a body
AT the smallest bytes, of a long text and of the word index is said here until the pack's next version. The bodies
the walk is told to move wait until the round's last page (or 8 MiB, or 4096 of them) and move together, so one
file of bodies holds those of one packing; files of bodies are not merged with each other. See
`cooled_text_uses_less_disk_and_preserves_hits_and_scores` and
`text_packing_and_small_body_threshold_survive_reopen` in `tests/a_program_names_the_tier.rs`.

Its fix-hold (row `a-long-text-leaves-its-page-fix-hold`), the pack unchanged. (1) An ask that needs the word index
while it is away, over more documents than an ask reads one by one, ends `store.word_index_being_made`: the mover's
limit is 65,536 documents and a test's vault holds some three hundred, so a test lets the index go with a limit of its
own (`Vault::let_go_of_word_index`, through `Host::let_go_of_word_index` and `Gate::let_go_of_word_index` to the
Store's `WriteHandle::let_go_of_word_index`; no Setting, no feature). (2) Every row a question reads whole is read by
ONE function, `core_memory::read::read_back`: in turns of the items still expected, at most 64, the rows of each turn
asked for ahead together, so the hits past the first 64 are opened eight pieces an ask too; a turn holds fewer than
eight only where fewer are expected or left, and a reader that reads on past what it expected (one it hands its hits
to passed some over) reads the rest eight at a time. A question reads a row whole where it reads a hit back, and where
it judges an entry by the row it is of (`core_memory::is_held` reads that row to learn its kind). The readers: the
walk over the counts (`index::impact`: the documents of facets counted one by one, the postings counted one by one,
and each hit before it is handed); the scans judged by a scope value (`index::words`, the word documents and the
postings; `index::vector`, the exact path); `read::narrow_hits` (the core's search); `narrowed::plain_search` and
`narrowed::search_each` (a pack's search through the index rows its view gives); `ActMemory::find_each` (a pack's
search by words over its act's own view, whole or hit by hit); and the Gate's view itself (`NarrowedView::given`),
which judges each index row it gives a pack's body by the row it is of, in a scan, an index read or a range. One
judgement is not asked ahead: the beam over the graph of vectors (`index::vector::score_by_graph`) judges each node as
it reaches it, and whether it judges the next depends on what it judged before. See `word_search_without_an_index_respects_the_scan_bound`,
`search_batches_bodies_eight_at_a_time_across_the_sixty_four_hit_boundary` and
`core_and_pack_readers_prefetch_the_same_eighty_hits`.

Its second fix (row `a-turn-of-hits-is-read-while-the-act-has-time`), the pack unchanged. Each caller of `read_back` says
which of two it is (`core_memory::read::HowFar`). The five that hand on hits (the walk's own giving, `narrow_hits`,
`plain_search`, `search_each`, `find_each`) read while the act has time: the turn reader looks at the time before each
hit, and once it is over reads and hands on none past the first 20, and the receipt says `partial`. The four that judge
entries say whole, as they did (the count of the corpus keeps a look of its own). See
`a_deadline_on_the_last_hit_leaves_the_result_whole` for the cutoff before, at and after the last hit.

## Piece A3: copies and the cold unit of a moved thing

Row `copies-and-the-cold-unit-of-a-moved-thing`. The pack itself is as it was (no line of `src/` changed, PACK.md and
the pin as `rebuild` has them): a tier was a list of pairs already and cold said one unit already. What was built lies
in the Store (`core/core-store`), the Gate's mover (`core/core-gate/src/tick/tiers.rs`, `tiers/texts.rs`), the
laboratory (`proofs/proofs-host/src/copies.rs`) and the Store's pilot; this pack holds the proofs
in `tests/a_program_names_the_tier.rs`. The table lists each case.

| What the row asks | Where it holds | Test |
| --- | --- | --- |
| a tier of TWO pairs, both on this disk, light and heavy, keeps two good copies | a large file had one file of pieces for each pair already (A1); a file of bodies now has one file for each pair too, the one entry of the list naming every copy (`Listed::of_copies`, format 11) | `a_tier_of_two_pairs_keeps_two_good_copies_of_each_thing` (each copy alone answers when the other is set aside) |
| a move into two copies, stopped at any step | `move_large` as it was; `WriteHandle::move_texts_to`: every copy written and read back before the one switch | `a_move_into_two_copies_stopped_at_any_step_still_has_all_it_had_before_the_switch` |
| one byte changed in the first copy | `read_large`, `Stand::body`, `Open::of_copies`: the copy counts as missing, the next good one answers | `one_byte_changed_in_the_first_copy_opens_the_thing_from_the_second` |
| a copy that does not open is missing, the mover writes it again, nothing is removed | the port is told the pairs the list names, and the mover writes a thing that lacks a copy (one missing, one good to write it from) again by the one way to move, at the pairs it is told or, told no others, at those the list names (the fix-hold below); the old files go only after the switch | `a_copy_that_does_not_open_counts_as_missing_and_the_mover_writes_it_again_and_removes_nothing` |
| FOR EACH COPY when it was last read good, in batches with the marks of last use; a check is no use | the Gate tells the Store the moment of each act and tick (`Store::reads_at`); a read that hashed a copy marks it in memory; the marks ride with every head the Store writes and are written with the batch of last uses (`WriteHandle::keep_good_reads`, from `tier_of::write_due` and `write_waiting`) | `each_copy_keeps_when_it_was_last_read_good_and_a_check_of_a_copy_is_no_use` |
| an erase takes every copy | `write_bodies_without` writes every copy of a file of bodies again; the large file's entry goes with all its copies (A1) | `an_erase_takes_every_copy` |
| an Owner's change of a tier is carried out in the background | the Setting moves nothing; the mover's rounds do | `an_owners_change_of_a_tier_is_carried_out_in_the_background_and_no_answer_changes_meanwhile` |
| taking out every shipped pin changes no answer | no code reads a shipped pin but as a pin | `taking_out_every_shipped_pin_changes_no_answer` |
| a project pinned cold becomes one unit, hardest packed | the mover gathers the bodies told a packing of one unit by project (the World where the place names none) and gives the Store the whole unit; one file of bodies holds it | `a_project_pinned_cold_becomes_one_unit_hardest_packed_and_search_finds_its_things_as_before` |
| the first thing opened comes at once, the whole unit wakes | the first read opens one piece; `Store::wake_units`, called by the tick's step of the tiers, reads the rest | `the_first_thing_opened_of_a_cold_unit_comes_at_once_and_the_whole_unit_wakes` |
| a thing erased while cool or cold is in no file; a sleeping unit's erase reaches it | the erase writes the unit's file again without the body, read through whatever copy opens | `a_thing_erased_while_cool_or_cold_is_in_no_file_of_the_folder_and_a_sleeping_units_erase_reaches_it` |

Choices of this piece, each said once:
- THE UNIT OF A LARGE FILE IS THE FILE. A large file told a pair of one unit is kept as an entry of its own, packed as
  the pair says (zstd 19): its pieces are its own already, and gathering the files of a project into one file of
  pieces would make an erase of one of them write all of them again. The row leaves this open; said at hand-in.
- THE UNIT OF A BODY IS THE PROJECT of its row's place, and the World where the place names no project. A unit moves
  when a round's last page is asked and a body of it is not kept as told, or its bodies lie in more than one file:
  then ALL of them are written into one new file (a unit is read into memory to be written: its size is a project's
  texts). The pack tells the core only a thing that is to be kept otherwise (`naming::moves`), so a body the port
  leaves where it is, kept packed as one unit, is a body of its unit still: a text that comes to a project later
  takes the whole unit into one file with it. A unit that lies in one file as told is not opened, and a round in
  which the port refused a page moves no unit.
- A WAKE IS INTO MEMORY: the unit's pieces are read into the Store's pages, under the one number of memory
  (`store.memory_bytes`). Nothing is written, the unit stays cold on the disk, and a number too small for a piece
  leaves it asleep (every thing still opens, each with its one piece). A unit wakes when a READER opens a thing of
  it from the disk (a read of a row, the bodies of a question's hits); a pass over the whole vault and the mover
  open bodies and wake nothing. A pass over every row (`Snapshot::raw_rows`) opens every body, and after an open of
  the vault with memory free the pieces of a unit were found at hand: that is the open as it landed, not changed
  here, and the proof of the wake empties memory after its open as A2's proofs do.
- A COPY COUNTS AS MISSING IN MEMORY, from the read that found it so until it is read good or written again; an open
  finds it again at the first read. No row and no head says "missing": the list names the copy as before.
- WHEN A COPY WAS LAST READ GOOD is the moment of the act or tick that read it, kept in the list's head beside the
  copy. A stop without a close loses the marks since the last head, never a copy.
- NOBODY GOES LOOKING for a bad copy: there is no walk that reads every copy to check it. The reads that hash a copy
  are an act's opening, the mover's read back and the Store's merge and erase; `storage.where` (row B) is not
  declared.
- FORMAT 11 of the Store's folder: a build of before this piece (format 10) refuses a folder this build opened
  (`store.format_mismatch`), because it would remove a second copy of a file of bodies as a file no head names.

Fix-hold `copies-and-the-cold-unit-fix-hold` (the hand check held A3 at d131fc93b7), the pack unchanged: A MISSING COPY
IS A REASON TO MOVE A THING, whichever of a row's files it is in and however the thing came to its tier. A3 told the
port only the good pairs, and one list for a row: that of its last file. So a copy missing in an earlier file was never
seen (the last file's pairs were the tier's, and `naming::moves` answers only for a thing to be kept otherwise), and a
thing the policy had cooled stood at no tier on its one good pair and went back to warm, because the act that found
the copy missing is itself a use. Now, in `core_gate::tick::tiers` and `tiers::texts`:
- THE PORT IS TOLD THE PAIRS THE LIST NAMES, of a large file and of a body, whether a copy counts as missing or not: a
  thing stands at its tier by its list (`Tiers::at` as it was), under a pin and under the policy alike.
- THE MOVER WRITES A THING THAT LACKS A COPY AGAIN (a copy missing and a good one to write it from): every file of a
  row's that does, and every body; at the pairs the thing is told where the port told it others, and else at the pairs
  the list names. A body of a unit that lacks a copy takes its whole unit into one new file. A page the port refused
  moves nothing, as before, and with no good copy nothing is written from.
- A row's file that lacks a copy is taken as its least moved before the last (a file as it was staged still first).
Tests: `a_missing_copy_of_the_first_of_two_files_of_a_row_is_written_again`,
`a_thing_the_policy_cooled_with_no_pin_gets_its_missing_copy_back`,
`a_missing_body_copy_is_written_again_as_a_large_files_is`. The helper `things` of A3's tests pins every thing cool, so
`a_copy_that_does_not_open_counts_as_missing_and_the_mover_writes_it_again_and_removes_nothing` runs the pinned case
only; the policy's case is the second and third of these.

The word index is made again when an ask needs it (row `the-word-index-is-made-again-when-an-ask-needs-it`), the pack
unchanged. `store.word_index_being_made` is a promise, and the ask that is told it makes the making due: with the word
it leaves the mark "needed" (`TextWalk::needed` in `core_gate::tick::tiers::texts`, memory of the open Gate as the
index let go is, set where a read that could not be given becomes the asker's refusal, `commit::nothing_unread`; a
read writes nothing to the store). The mover's next step with budget makes the index again by the landed
`make_word_index_again` before anything else it does (`texts::make_by_need`): no round is waited for, the port is not
asked, and it holds when no pack fills the port. The port is asked at the round's end as before, of an index that is
here, and may let it go again; only that answer lets it go, so a round sees at most one letting go and one making by
need (`Gate::word_index_moves` counts both). At or below the bound nothing changes: no mark, no making. A mark lost
with the Gate's memory leaves the next open to make the index, as before. Nothing is written and no format changes:
an older program opens the folder as before. See
`a_refused_query_rebuilds_in_memory_on_the_next_tick_even_without_the_filler` and
`a_policy_that_drops_the_word_index_rebuilds_at_most_once_per_round`.

## Choices, each said once
- CHOICE[STORAGE-1] `storage.early_share` defaults to 80 (percent): a place is near its end once its fill reaches
  four fifths of its size; the policy then lets go until the fill is under the share again.
- The tiers are one Setting, a list readiest first of `{"name", "pairs"}`; a pair is
  `{"codec": "none"|"zstd", "level", "piece_bytes", "one_unit", "place": "memory"|"folder"}`. A value that does not
  read leaves the shipped tiers in force. The core is told pairs only: a thing's tier is the readiest whose pairs are
  the ones it is kept at (`Tiers::at`); a thing at none (a name taken out, a list changed) is at no tier and goes back
  to warm. A tier with no copy in the folder is kept over warm's copy there (`hot`): nothing is in memory alone. A
  thing made from rows is kept at its tier's first pair alone, and may be in memory alone.
- A pin: one a subject (`PinOn`: a thing, a project, a World, a kind and the kinds under its name); narrowest first
  a thing, a project, a World, a kind (the longer name the narrower). "At least" a tier: the readier of it and the
  policy's; "never" a tier: the one beside it, readier where there is one. A pin naming a tier the Setting no longer
  holds stands for warm; "never" such a tier says nothing. `storage.pin.put` refuses a tier the Setting does not
  hold (`storage.no_such_tier`). Below `storage.smallest_bytes` neither the policy nor a pin on a category reaches
  a thing; a pin on that one thing does.
- A shipped pin is a pin as any other: `storage.pins` shows it, `storage.pin.drop` takes it out (a row with no rule
  on its subject), `storage.pin.put` on its subject replaces it. A pin row stands at the call's place; the core's ask
  (the pack's own act) reads every row, a person's read and a dry run those of the call's place.
- The policy is handed JSON (`policy::Input`) and answers `[[n, tier], ...]` by `finish`. The pack calls
  `codemode.view` with `CoreCalls::call_verb`, the forms spelled as the board spells them
  (`packs/pack-context-board/src/body/view/sources.rs`, `program`): `read_as_viewer`, the board's door (`sources.rs:46`),
  runs only in an act that runs a caller's program (`core/core-gate/src/call/nested/view_read.rs:68`, `program_caller`;
  `core/core-gate/src/call/nested.rs:365`), and the core's ask is the pack's own act with nobody on its way (see
  "Open names"). The pack's Grant asks for `codemode.view`. A policy that is refused, fails,
  is stopped by its fuel, never calls `finish` or answers what does not read names nothing: the port's entry is
  refused `storage.policy_failed` (the core tells its mover nothing) and `storage.preview` says `failed`.
- The bytes a move frees at a place are the thing's bytes not packed, for each place a copy leaves; a copy packed
  again where it stands frees what only its packing will tell (the second half), and is not counted.
- The shipped policy counts what it lets go of at its bytes not packed, in memory and in the folder alike, and does
  not count what its first rule sends cool. The word index is `memory.index.words.*` and `memory.index.row`.
- The core's ask is a new origin, `Origin::Asked { pack, line }` (`core/core-gate-read/src/types.rs`, the lead's file
  by its header; rows have added origins there before): the pack's own act under its own Grant, admitted only at the
  entry that fills the line (`call.rs`, `callers_admit_at`), never held (a read), proved as the pack
  (`judge.rs`, `prove_actor`). `core_gate::tier_of::ask` finds the one entry in force that fills
  `store.tier_of store.tier_of.page`; none or two: nobody is asked, nothing moves.

## Open names (the row leaves them open; asked of the lead, and the row is paused on them)
- PAUSE[codemode-view], ROW.md's own pause case: ROW.md:17 has the policy run through `codemode.view` as the board
  asks it, `asked(call, &CODEMODE_VIEW, ...)`, which is `read_as_viewer`
  (`packs/pack-context-board/src/body/view/sources.rs:46`). `core/core-gate/src/call/nested/view_read.rs:68` refuses
  that read (`gate.not_caller_program_verb`, from `program_caller`) in an act that runs no caller's program
  (`core/core-gate/src/call/nested.rs:365`), and the core's ask of its port's entry is one. Built with `call_verb` on
  the same verb and the same forms until the lead says which.
- NAMES[storage-policy]: where the Owner's own policy is kept. ROW.md gives four Settings and one kind, and says the
  Owner's own policy "may go further" and that a policy that fails or never ends moves nothing (the test
  `a_policy_that_fails_or_never_ends_names_nothing_and_the_mover_is_told_nothing` asks it at the core). Built as a
  fifth Setting, `storage.policy` (text; empty: the shipped program), until the lead names it.
- NAMES[first-keys]: ROW.md's shipped pins name "first keys"; no kind of the tree is one. People's first key is a row
  of `people.key_enrolled` (`core/core-people/src/acts.rs:31`), under the shipped pin on `people` already; the Store's
  first keys of its chunks (`core/core-store/src/shared.rs:269`) are no row. No pin ships for it until it is named.

## The second row (S): the rename, the feeder, the policy proof
Row `the-last-use-of-a-thing-is-fed-by-the-acts-that-open-it` (Design's cut of 24 Dec 22:38, (S)).

| # | ROW.md says | state | test |
|---|-------------|-------|------|
| 1 | the entry that fills `store.tier_of` is `storage.tier_for_the_core`, with the core's two forms; never callable by name (`callers_admit_at` as it was); `storage.where` is NOT declared: a verb that cannot answer yet is not offered (it becomes the people's report in a later row) | built | `the_port_is_filled_by_storage_tier_for_the_core_and_storage_where_is_not_offered` |
| 2 | a use: an act is handed a thing's content (a row's body, a file's bytes) or writes it; held in memory, written in batches, read back at open | built in the core (below) | `an_acts_read_is_kept_as_last_use_through_a_close_and_an_open` |
| 3 | no use: a thing a search weighed and did not return; the walk, the mover, a check; the Store's own reads (an open, a compaction) | built | `the_stores_own_reads_and_a_search_that_did_not_return_it_leave_last_use_as_it_was`; where the row is read and not returned, `a_row_a_search_read_and_did_not_return_is_no_use` (the fix-hold below) |
| 4 | the last use of an erased thing goes with it | built | `an_erased_thing_has_no_last_use` |
| 5 | a policy that calls a verb that writes (`storage.pin.put`) names nothing, and no row is written | holds: the block is handed no imports, so its call is refused, never run, neither as an act nor as a read: the runner stops the program at the call (`gate.runner_import_not_named`) | `a_policy_that_calls_a_verb_that_writes_names_nothing_and_no_row_is_written` (in `tests/who_names_the_tier.rs`, beside the policy's other proofs; no landed test held it) |

How the core feeds it (`core/core-gate/src/tier_of.rs`):
- The rows the act's narrowed view gave its body are its reads (a file's bytes are given through its row:
  `read_blob` reads the row through the act's view first, `call.rs`, `gives`). Each act that ran its body feeds its own, a call inside another act too;
  `Gate::last_use` holds them, the last of each thing. A write needs no feeding: the row it writes keeps the act's
  moment in its stamp, and the last use of a thing is the later of that stamp and its last read.
- A search or a walk of the graph weighs: a row its view gives while it weighs (`View::weighs`) is no use unless it
  returns the row whole (`View::returns`); a row read for a sum is weighed too. The index's own rows
  (`memory.index.*`) are never a thing of their own. The core's ask of its port (`Origin::Asked`) and every act inside
  it are the walk's (`Use::Walk`): reading the pins and the policy warms nothing.
- One step feeds (`call.rs`, `feed_and_write`): at the end of an act on its own, and of each read the recall door
  answers (`call/recall.rs`: `memory.read_document_at` and the reads their packs mark to run beside others).
- A read a shallow machine forwards runs at its peer. The peer's answer says of each row it served whether its body was
  handed it whole (`host/peer_fetch.rs`, `ServedWire::handed`, the last bytes of `PeerReadResponse`), and the asking
  machine feeds those rows alone. A peer from before these marks cannot say: its answer feeds nothing.
- A batch (`tier_of::BATCH`, 256 things) is written, once full, in a commit of the core's own with its receipt
  (GA-1), after the act whose use filled it; what waits is written as the host closes the vault (`Host::close`,
  `Host::close_durably`); a host that stops without a close loses only what waited. A thing no longer kept is not
  written, nor is a use less than a day after the one kept (as a Grant's last use, `call.rs`, `last_uses`):
  `Gate::last_use_of` answers by the same rule, so the answer is the same before a close and after the next open.
- The rows are `store.last_use`, one per thing, keyed by a fingerprint of the thing's table and key, holding a
  moment: a key and a time, no content, no file form. They stay on this machine (each machine tiers its own copies) and the live rows
  stand over an image.
- An erase or a delete of a thing, made here or arriving, takes its row in the same commit (`commit.rs`, beside the
  other rows that go with an erased row), and its use that waits once the commit lands.
- NAMES[store-last-use]: the table and kind `store.last_use`, after the Grant's `grant.last_use`; ROW.md names
  neither. The batch's size and the day are the core's constants, no Setting.

Fix-hold `the-last-use-of-a-thing-is-fed-by-the-acts-that-open-it-fix-hold`: the recall door fed nothing, a forwarded
search fed all its peer had read, and no test read a row it did not return. The first two are held at the core
(`core/core-gate-tests/tests/the_last_use_of_what_a_read_was_handed.rs`), the third beside (S)'s own tests.

## Not done (the second half)
- Built since, by pieces A1 to A3: the move, packing, copies, large files in pieces, the erase through pieces, a
  sleeping unit.
- The walk that opens the seal of every page, and the page the Store builds (it reads `Gate::last_use_of` for each
  thing's `unused_ms`); a tier on another disk or on the home machine.
- `storage.where`, the people's report (row `storage-where-tells-the-tiers-places-and-copies-of-a-thing`).

## Five-Loss Guard List (break-to-prove)

- **sole-copy data lost**: Irreplaceable data keeps a folder copy even when warm names memory alone. Guard: `tiers::tests::memory_only_warm_still_backs_irreplaceable_things_with_a_folder_copy`. Break: in `src/tiers.rs`, `pairs`, `if !pairs.iter().any(|pair| pair.spot == Spot::Folder) {` becomes `if false && !pairs.iter().any(|pair| pair.spot == Spot::Folder) {`.
- **read/write beyond grant**: A pin in one world never moves a thing in a different world or at vault scope. Guard: `tests/who_names_the_tier.rs::a_pin_put_at_one_world_never_moves_a_thing_of_another_world_or_of_the_vault`. Break: in `src/pins.rs`, `covers`, `within(&thing.place, &placed.place) && subject_covers(&placed.pin.on, thing)` becomes `subject_covers(&placed.pin.on, thing)`.
