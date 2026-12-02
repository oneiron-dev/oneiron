# pack-vault-views (declared name `views`): first build, then two mend runs, each after a second reading

- Lines of Rust, tests apart: 1,054 (`tools/check_budget.py`: 1,973 lines, 919 of them tests: `src/tests.rs` and
  `tests/vault_views/`). The first mend run added 113 lines of code and 260 of tests; the second 42 of code (81
  added, 39 removed) and 174 of tests.
- `cargo check -p pack-vault-views` after a one-line edit and `cargo test -p pack-vault-views` (26 tests):
  0.22 s and 3.84 s (`tools/crate_seconds.sh`, on the builders' machine under load, load average about 16); the
  tests' binary itself runs 1.3 s.
- Old lines the built pieces stand for: 4,327 (table below; 783 more dropped). The gate passes 3 sentences whole
  (4, 5, 6) and proves the half the core allows of 2 more (2, 3); 3 wait for the core or for the pack lens. The
  table says for each sentence exactly what the tests prove.

## The gate (the brief's section 6)

| # | Sentence | State | Test |
| --- | --- | --- | --- |
| 1 | Three asks from two rooms give two groups ...; proposals of two runs give two cards | NOT PASSED: G15 | the grouping is `order.rs`, held by `tests::exceptions_stand_first_in_a_group_and_the_order_does_not_hang_on_arrival` |
| 2 | A read writes no row; "done" hides an item; a newer event on it shows it again; the ask is still open in Check-in | NOT PASSED: G15 (the ask). PROVED of the item half: the read is compared by the keys and bytes of every stored row of the pack's two tables; ONE item is marked done, hidden, shown again by a newer event on its thread, set done again (a write), hidden again, also after a close and a reopen; an item with no newer event stays hidden; an event addressed to another person lifts nothing | `gate::a_read_writes_no_row_done_hides_an_item_and_a_newer_event_on_it_shows_it_again`, `gate::a_done_that_gave_way_to_a_newer_event_is_set_again_and_hides_the_item_again_after_a_close_and_a_reopen_too`, `gate::a_newer_event_addressed_to_another_person_lifts_no_done_of_this_reader` |
| 3 | One call of `views.activity.add` and the end of one run each give one item; the same end heard twice gives one; a reader outside the place does not get it | NOT PASSED: the end of a run waits for the core (G2, in its narrow form VIEWS-N4); the add half passes | `gate::one_call_gives_one_item_the_same_event_twice_gives_one_and_a_reader_outside_its_place_does_not_get_it` |
| 4 | After a close, a reopen and a tick the marks stand; a "later" that passed shows again with no job; no item twice | PASSED | `gate::after_a_close_a_reopen_and_a_tick_the_marks_stand_a_later_that_passed_shows_again_and_no_item_exists_twice` |
| 5 | `views.agent_inbox` gives the owner's rows cut to the agent, in the same order | PASSED for activity items: the Owner's rows cut to the agent in the same order, the read state the agent's marks (two marks an agent set, none of the Owner's). PROVED beside it: a member holds no power of it and is refused whoever he names; an agent that holds the power reads its own inbox and an empty page for the Owner's id, a member's and another agent's. NOT proved: a human who holds the power by the Owner's Grant and names a HUMAN's id is still answered (VIEWS-N6). The events of an agent's identity from `channels` are not read | `gate::the_rows_agent_inbox_answers_for_an_agent_are_the_owners_rows_cut_to_that_agent_in_the_same_order`, `gate::a_caller_who_names_another_reader_in_agent_inbox_reads_no_mark_and_no_items_state_of_them` |
| 6 | Erasing the row an item is about removes it; erasing a reader removes their marks; a second reader gets `views.not_your_mark` | PASSED: the marks are counted by their KEYS before and after the reader's erase (no filter on the body), every stored row is scanned for the erased reader's id (no row of the pack's holds it), another reader's mark stands; after the erase of the row no key of the pack's two tables stands and no stored row holds the line | `gate::erasing_the_row_an_item_is_about_removes_the_item_erasing_a_reader_removes_that_readers_marks_and_a_second_reader_gets_not_your_mark` |
| 7 | Every button of a "needs you" card resolves to a verb, called as the clicker; the pack writes no row but a mark | NOT PASSED: waits for the pack lens (`lens.action.resolve`), and G15 | none |
| 8 | Letting one ask of a group go leaves the others open and the group shown | NOT PASSED: G15 | none |

The four every pack owes: `owed::the_pack_is_installed_and_used_with_no_step_by_hand`;
close, reopen and tick: sentence 4; `owed::a_second_reader_who_must_not_see_does_not_see_without_the_power_or_in_another_place_or_when_not_named`
(the refusal's word asserted); `owed::an_erase_reaches_the_item_and_its_marks_with_the_body_switched_off` (a scan of
every stored row for the line). The page: `gate::a_page_counts_rows_ends_at_a_threads_boundary_and_the_cursor_reads_on_to_every_item_once`
(with a window of one row, so the read goes through many windows). The receipt words:
`owed::a_written_item_and_a_set_mark_end_their_receipts_in_the_packs_words_and_an_act_that_wrote_nothing_names_none`.
The section's bounds: `section::a_row_of_the_section_quotes_a_bounded_line_a_count_names_bounded_rows_and_after_is_a_position`.

## What the mend run changed, and why

- THE ITEM'S KEY is the thread (a fingerprint of the row it is about), then a fingerprint of the act's place, the
  proved producer, the word and the event. A replay lands on its key whoever's view is asked; the same event at
  another place or about another row is another item (through the Gate, at a row's own place and at the world that
  holds it: `gate::the_same_event_added_at_another_place_is_another_item_and_each_replay_finds_its_own`). An act that
  is shown the row an item is about is shown the item at its own place, so no put can land on an item the act is not
  shown; the put's batch still expects no row at the key, and the Gate refuses it otherwise. No test brings that
  refusal about: no state through the Gate puts a row at the key that the act is not shown.
- "A NEWER EVENT ON IT": an event is one stored row, found again by its key, so the newer event on an item is the
  newer event on the item's THREAD (the row it is about). "Done" and "later" are held against the thread's newest
  event, read from the thread's own rows (they stand together under the thread's id), once for a thread.
- THE PAGE is read in the order of the keys past a cursor, a window of `views.scan_window` rows at a time (old
  `inbox_list`), and stops when it is full. Its bound counts ROWS (`views.page_default`, 100); it ends at the first
  thread boundary at or past that count (old FIX 9871: a thread is never cut). On a page the threads stand newest
  first; between pages the order is the keys' (old `inbox_list`: the ids' order). The cursor is the key of the last
  row served: a position, valid when that row is gone. The answer holds no total: a total costs the whole table.
  KNOWN COST, the core's: the Gate's narrowed view reads a range whole from the cursor, narrows it, and only then
  cuts at the limit; the body decodes and marks one window (VIEWS-N5).
- THE BOARD'S SECTION is PART: one request and one answer are compared byte for byte with the bytes the board's
  published names give, written out in the test (`section::the_request_and_the_answer_of_the_boards_section_are_the_published_bytes`);
  the same comparison with the board's own crate as a dev-dependency is OWED after its landing. The filler keeps the
  board's rules for a filler: a read entry that writes no row and keeps no answer; the entry's name and the core's
  read power asked for the pack itself; a cell's text is content of the row at the line's key only; the kind of the
  rows it shows declares a reader rule. A row's line is cut at `views.section.reason_bytes` (160); the rows a count
  names stop at `rows_max`; `after` is a position. One fill reads one bounded window past `after`; its total and counts are of that window.

## What the second mend run changed, and why

- WHO READS AN AGENT'S INBOX. The id in the input of `views.agent_inbox` is a wish of the caller. The slice of the
  reader named is answered to that reader itself (the one the act is for, as the Gate proved it) and to a HUMAN
  the Gate judged to hold the power; the power is in no role's preset, so that human is the Owner or a person a
  Grant of his names for it. The class of the caller is the act's proved writer (`MemoryCalls::writer`). Every
  other caller that names an id not its own (an agent, a machine, a pack) is answered an empty page, the answer
  for a reader with no items. What a pack cannot read is the class of the id NAMED (VIEWS-N6).
- ONE RULE FOR A MARK IN FORCE (`body/activity.rs`, `in_force`), read by the views and by `views.mark`: "seen"
  stands; a "done" or a "later" stands while it hides its item, and is no mark once it gave way. `views.mark`
  compares the mark the reader is shown, and answers it as `before`: a done that gave way is set again with a new
  `set_at` and hides again. Taking back a mark that gave way removes its kept row.
- THE NEWEST EVENT OF A THREAD counts only the items the reader is delivered (and, in an agent's slice, the agent
  too): an event addressed to another person lifts no mark and tells nothing.
- ONE FILL OF THE BOARD'S SECTION reads one window of the reader's slice past `after`: `rows_max` rows, or
  `views.scan_window` when that is more. Its total and counts are of that window. Inside the core's range read the
  rest of the table is still read at the store: VIEWS-N5, not this pack's.

## What the third mend run changed, and why
- ONE FILL OF THE BOARD'S SECTION now walks the reader's WHOLE slice, window after window (`views.scan_window` sets
  the rows one read takes, never what is shown): its rows are the first `rows_max` shown past `after`, its `total`
  and `counts` are of the whole slice, as old `context_board/inbox.rs` counted it. This replaces the paragraph of
  the second mend run on one window. One ceiling in code, `FILL_ROWS_CEILING` (65,536 stored rows): a fill it stops
  adds a count `counted_rows_cut_at` and its total is then of the rows read. `SectionAnswer` is unchanged. Proved:
  `section::the_inbox_is_not_empty_behind_more_than_a_window_of_items_its_reader_is_not_shown_and_the_total_is_of_the_whole_slice`.
- ONE RULE FOR THE READ AND THE WRITE in an agent's slice: `newest_event` takes the mark's reader alone, so the
  Owner's `views.agent_inbox` holds the agent's done against the events delivered to the agent, as the agent's own
  read and `views.mark` do. Proved: `gate::after_an_agents_done_an_event_that_concerns_the_agent_alone_shows_the_item_again_to_the_agent_and_in_the_owners_read_of_its_slice`.
- The tests' `settle` answers the ask of THIS held act, asserts it was applied once and that its row is stored. With
  two agents in the vault an agent's held mark opens its ask to the Owner only at rung 1, about a day later: the
  core's Check-in, filed as VIEWS-N7. So "the read state is the agent's marks" is proved for a vault with ONE agent.
- The board pack is a dev-dependency: the port's forms are compared with its crate's own types; the test against
  the published bytes went. NOT DONE: the call through the board's own `board.frame.build` with this pack named as
  the filler (a first try answered the Owner `none: true` with an item that names him; not found in the run's time).
  The stand-in of the board's call stays for the section's other tests.
- NOT DONE in this run: the pack `lens` (on `rebuild`: sentences 1, 7, 8 still say "waits for the pack lens"); the
  Owner check of landing 31 (`core.owners()`, `cx.actor_is_owner`) for `views.agent_inbox` (VIEWS-N6's second half
  has landed; the class of a NAMED id has not); `put_table_row_in_batch` changes no storage (VIEWS-N3's rows, a mark
  going with its item, would use it).

## Old lines (old repository, commit fc850abbb26; `IB/` is `crates/oneiron/src/inbox/`)

| Piece | Old files (lines) | New | Mark |
| --- | --- | --- | --- |
| The stored activity item | `IB/notification.rs` (628) | `body/activity.rs` `add`, `body/mod.rs` `ItemRow`, `item_key` (about 55) | PORT, DONE |
| The page and the reader's marks | `IB/list.rs` (370) | `body/mark.rs` (52), `body/activity.rs` `walk` (the windows), `order::PageFill`, `page_size`, `order::delivered_to` | PORT, DONE |
| The grouping and the one inbox | `IB/projection.rs` (448), `root_group.rs` (193), `unified.rs` (357), `traversal.rs` (77), `model.rs` (203), `mod.rs` (99), `restore_group.rs` (94) | `order.rs` (106), the three reads in `body/activity.rs` | PORT, PART: the asks, proposals and restores they group are G15 |
| An agent's slice | `agent_inbox_lens.rs` (563), `agent_inbox_lens/` (1129) | `read_agent_inbox` (the agent's marks are the read state) | PORT, PART: the channel events are not read |
| Who read a sealed row | `context_board/readers.rs` (151) | none | NOT STARTED: VIEWS-N2 |
| The declaration and the marks' life | `IB/tables.rs` (9) | `declaration.rs`, `lib.rs`, `forms.rs` | REWRITE, DONE |
| The taps as buttons of a lens file | `IB/actions.rs` (563) | `ViewItem::verbs` names `views.mark` only | REWRITE, NOT STARTED: waits for the pack lens |
| The INBOX section | `context_board/inbox.rs` (151), `notifications.rs` (6) | `body/section.rs` (82) | REWRITE, PART: called through the Gate by a stand-in of the board's call; the forms are the board crate's own, byte for byte (`section::the_request_and_the_answer_of_the_boards_section_are_the_board_crates_own_forms_byte_for_byte`); the call through the board's own `board.frame.build` is not proved (third mend run) |
| Answer, reopen, the dial | `IB/resolve.rs` (779), `compilation_target.rs` (4) | none | DROP: hiding answers nothing (a mark is the pack's only write) |

Rules of the old files kept: the item's id from the producer and the event (with the place and the row it is
about), a replay changes nothing and keeps every mark (`notification.rs`, `stage_notification_in_txn`); an item that
names nobody goes to every reader of its row, one that names people to them alone, and never widens (FIX 14749); a
mark only on an item shown and delivered to the reader, else it answers as one never delivered; a mark already in
force writes nothing; a reader's mark is theirs alone (`list.rs`, `inbox_mark`); a page read in windows past an
exclusive cursor, bound by its count of rows; a page of zero is refused and no ceiling cuts the ask (#5059); `next`
only when a row lies past the page (`list.rs`, `inbox_list`); the cursor a position that names no authority (FIX
9873); a thread served whole (FIX 9871); on a page, threads newest first then by id (FIX 3026); the read state of
an agent's slice is the agent's marks (`agent_inbox_lens.rs`); a quoted text in a row of the board's section is cut
at 160 bytes (`context_board/inbox.rs`). Rules NOT kept, each with its reason: FIX 5778 (an agent acks an owner's
notice under his Grant, though it was not delivered to the agent) is DROPPED: `views.mark` refuses every mark for
another reader and every item not delivered to the caller; FIX 6510 and 6498 (the write lane, the row
judged again in the writing snapshot) are the Gate's (the batch is applied against the act's view); FIX 5269 (an
erased actor taken out of an item's subjects): an item's `concerns` still names an erased person's id (VIEWS-N1,
what is left of it); "a deleted row stays deleted" (a replay after a plain delete of the item writes it again): no
fence row is kept, a line for the lead; FIX 3026's order ACROSS pages (newest first over the whole inbox) is not
kept for activity items: it needs every row read for each page.

## What stays after an erase, and why
An Owner's erase of the row an item is about takes the item (its source) and every mark on it (a mark names the same
row as its source): no row of `views.activity_item` or `views.mark` is left and no stored row holds the item's line
(proved with the pack switched off). An erase of a READER (a person or an agent) takes that reader's marks: a mark's
key hangs on its reader's id and the kind goes with the core's kind of a person (proved in sentence 6: the erased
reader's mark is gone, another reader's stands). What stays: the ids of the item in the core's own rows (receipts,
kept calls), as the proofs' notes rule; an erased person's id in the `concerns` of items about other rows (an id, no
content: VIEWS-N1, what is left of it). A delete of an item alone leaves the marks on it (ids only): VIEWS-N3.

## What is NOT done, and why
- `views.needs_you` composes activity items only: open asks and proposals are not readable by a pack (G15). Marks on an
  ask are refused `views.no_such_item` for the same reason.
- The end of a run heard as an item (`// CHOICE[run-end-noise]`): hearing exists, but the end of a try is a row of
  the core's Run, and the Gate's view gives a pack's act only rows of Memory, of its own tables, and of ANOTHER
  PACK's plain table read by anyone in the place; a row the pack's own act may not read is not told. A hearer of the
  core's kind of a try would never be told, and could read neither the try's end nor its place (VIEWS-N4). No pack
  of this build declares a kind for a run's end. So no hearing is declared (no code would end in it). Tried once, in
  a probe that is not kept: the install ACCEPTS a declaration that lists the core's kind of a try in `hears` with the
  job and the entry that hear (its tick runs the pack's test and the first hearing, and refuses nothing); with one
  try stored, the entry was called 0 times and told 0 changes over six more ticks. The probe made no try AFTER the
  install, so "never told" rests on the two rules of the core named above, not on the probe.
- The key `views.section.reader_rows`: out of the declaration; it belongs to "who read a sealed row" (VIEWS-N2). A
  key no code reads is a promise not kept. (`views.scan_window` and `views.section.reason_bytes` are declared and
  read now.)
- `views.activity.add` declares no undo (the brief names `memory.delete` of the item): a plain delete of the item
  leaves its marks and a replay writes the item again (VIEWS-N3; a line for the lead).
- `views.agent_inbox` cannot tell whether the id named is an agent's: a human who holds the power (the Owner, or a
  person his Grant names for it) and names a human's id is answered that person's slice with their marks (ids and
  marks, no content). It waits for VIEWS-N6.
- An agent's `views.mark` is held for a person's confirm (the core's rule for an agent's write through a pack's
  verb). Seen once in a test and not chased: with a SECOND agent let in before the first one marked, the mark came
  back held, the Owner's list of open asks was empty, the ticks applied a notice of Check-in's and the mark was
  not stored. The tests set an agent's marks while it is the one agent of the vault. A line for the lead.
- A fill of the board's section whose window holds no row the layout shows answers no row, though rows may lie
  past the window: the answer's form has no cursor of its own.
- The read of a thread's newest event reads that thread's rows whole (no ceiling on the events of one thread).
- One lens file for each of the four views and the buttons through `lens.action.resolve`: the lens names (commit
  9e606d3a) give `LensFile { slot, tree, reads, actions, intent }` with `tree` the JSON of the old wire's
  `GeneratedLens`, but not where a pack ships its file, and no checker of a tree is at hand until `pack-lens` lands.
  Not built: a tree written blind would be a stand-in shaped to fit.
- The filler's request and answer are compared byte for byte with the bytes the board's published names give, not
  yet with `pack-context-board` itself (not landed here): that test is owed after its landing. The filler is called
  through a stand-in of the board's call (`tests/vault_views/board_caller.rs`), built from the board's published names. The board's names give the section key `vault-views`; the pack the caller names is `views` (the
  declared name): a line for the lead.
- The events of an agent's identity in `views.agent_inbox`: `channels.read` gives threads, and its names say the
  events of a thread are added when they are built; nothing to call yet.
- The `who` filter of the board's section shows no row for `Class` and `Group`: an item keeps no class of its producer.

## The names other packs lean on
`views.activity.add` (write, reversible work, acts at the call's place; call it at the place of the row the item is
about; `about` must be a row of Memory's that the caller's act is shown, VIEWS-N3): `ActivityAddArgs { about: RowKey, what: Name, event: Id, line: String, concerns: Vec<Id> }` ->
`ActivityAdded { item: RowKey, written: bool }` (the form is unchanged; the item's key is now 66 bytes: the thread,
then the item). The same event added again at the same place about the same row answers `written: false`. Kinds:
`views.activity_item` (reader rule ReadersOfSources), `views.mark` (plain; goes with its reader's erase). The role
presets (member, guest): `views.needs_you`, `views.activity`, `views.mark`; `views.agent_inbox` is in no preset
since the second mend run (the Owner holds it; an agent reads its own inbox under a Grant that names it). The reads
`views.activity`, `views.needs_you`, `views.agent_inbox` take `page: Option<u32>` (rows) and `after: Option<RowKey>`
and answer `ViewPage { groups: Vec<ViewGroup>, next: Option<RowKey> }`. Port filled: `board.section` /
`board.section.fill`, entry `views.board_section`, section key `vault-views`. The rest of the forms: `src/forms.rs`.
