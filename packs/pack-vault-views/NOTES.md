# pack-vault-views (declared name `views`): first build

- Lines of Rust, tests apart: 898 (`tools/check_budget.py`: 1,373 lines, 475 of them tests: `src/tests.rs` and
  `tests/vault_views/`).
- `cargo check -p pack-vault-views` after a one-line edit: 0.38 to 0.39 s; `cargo test -p pack-vault-views`: 2.89 to
  3.30 s (16 tests); `tools/crate_seconds.sh`, three times, on the builders' machine under load (load average about 29).
- Old lines the built pieces stand for: 4,327 (table below; 783 more dropped). The gate passes 2 sentences whole and
  proves the half the core allows of 3 more; 3 wait for the core or for the pack lens.

## The gate (the brief's section 6)

| # | Sentence | State | Test |
| --- | --- | --- | --- |
| 1 | Three asks from two rooms give two groups ...; proposals of two runs give two cards | NOT PASSED: G15 | the grouping is `order.rs`, held by `tests::exceptions_stand_first_in_a_group_and_the_order_does_not_hang_on_arrival` |
| 2 | A read writes no row; "done" hides an item; a newer event shows it again; the ask is still open in Check-in | NOT PASSED: G15 (the ask); the item half passes | `gate::a_read_writes_no_row_and_done_hides_an_item_until_a_newer_event_on_its_row` |
| 3 | One call of `views.activity.add` and the end of one run each give one item; the same end heard twice gives one; a reader outside the place does not get it | NOT PASSED: G2 (the end of a run); the add half passes | `gate::one_call_gives_one_item_the_same_event_twice_gives_one_and_a_reader_outside_its_place_does_not_get_it` |
| 4 | After a close, a reopen and a tick the marks stand; a "later" that passed shows again with no job; no item twice | PASSED | `gate::after_a_close_a_reopen_and_a_tick_the_marks_stand_a_later_that_passed_shows_again_and_no_item_exists_twice` |
| 5 | `views.agent_inbox` gives the owner's rows cut to the agent, in the same order | PASSED (activity items; the events of an agent's identity from `channels` are not read yet) | `gate::the_rows_agent_inbox_answers_for_an_agent_are_the_owners_rows_cut_to_that_agent_in_the_same_order` |
| 6 | Erasing the row an item is about removes it; erasing a reader removes their marks; a second reader gets `views.not_your_mark` | NOT PASSED: VIEWS-N1 (erasing a reader); the other two pass | `gate::erasing_the_row_an_item_is_about_removes_the_item_and_a_second_reader_gets_not_your_mark_for_another_readers_mark` |
| 7 | Every button of a "needs you" card resolves to a verb, called as the clicker; the pack writes no row but a mark | NOT PASSED: waits for the pack lens (`lens.action.resolve`), and G15 | none |
| 8 | Letting one ask of a group go leaves the others open and the group shown | NOT PASSED: G15 | none |

The four every pack owes: `owed::the_pack_is_installed_and_used_with_no_step_by_hand`;
close, reopen and tick: sentence 4; `owed::a_second_reader_who_must_not_see_does_not_see_without_the_power_or_in_another_place_or_when_not_named`;
`owed::an_erase_reaches_the_item_and_its_marks_with_the_body_switched_off` (a scan of every stored row for the line).

## Old lines (old repository, commit fc850abbb26; `IB/` is `crates/oneiron/src/inbox/`)

| Piece | Old files (lines) | New | Mark |
| --- | --- | --- | --- |
| The stored activity item | `IB/notification.rs` (628) | `body/activity.rs` `add`, `body/mod.rs` `ItemRow`, `item_key` (about 50) | PORT, DONE |
| The page and the reader's marks | `IB/list.rs` (370) | `body/mark.rs` (48), `page_size`, `order::delivered_to` | PORT, DONE |
| The grouping and the one inbox | `IB/projection.rs` (448), `root_group.rs` (193), `unified.rs` (357), `traversal.rs` (77), `model.rs` (203), `mod.rs` (99), `restore_group.rs` (94) | `order.rs` (92), the three reads in `body/activity.rs` | PORT, PART: the asks, proposals and restores they group are G15 |
| An agent's slice | `agent_inbox_lens.rs` (563), `agent_inbox_lens/` (1129) | `read_agent_inbox` | PORT, PART: the channel events are not read |
| Who read a sealed row | `context_board/readers.rs` (151) | none | NOT STARTED: VIEWS-N2 |
| The declaration and the marks' life | `IB/tables.rs` (9) | `declaration.rs`, `lib.rs`, `forms.rs` | REWRITE, DONE |
| The taps as buttons of a lens file | `IB/actions.rs` (563) | `ViewItem::verbs` names `views.mark` only | REWRITE, NOT STARTED: waits for the pack lens |
| The INBOX section | `context_board/inbox.rs` (151), `notifications.rs` (6) | `body/section.rs` (65) | REWRITE, DONE: called through the Gate by a stand-in of the board's call (`section::the_board_section_answers_the_readers_own_items_as_typed_rows_and_nothing_to_a_reader_they_do_not_name`) |
| Answer, reopen, the dial | `IB/resolve.rs` (779), `compilation_target.rs` (4) | none | DROP: hiding answers nothing (a mark is the pack's only write) |

Rules of the old files kept: the item's id from the producer and the event, a replay changes nothing and keeps every
mark (`notification.rs`, `stage_notification_in_txn`); an item that names nobody goes to every reader of its row, one
that names people to them alone, and never widens (FIX 14749); a mark only on an item shown and delivered to the
reader, else it answers as one never delivered; a mark already in force writes nothing; a reader's mark is theirs
alone (`list.rs`, `inbox_mark`); a page of zero is refused and no ceiling cuts the ask (#5059); `next` only when a
group lies past the page; groups newest first then by id, the cursor a position that names no authority (FIX 3026,
9873); a group served whole (FIX 9871). Rules NOT kept, each with its reason: FIX 5778 (an agent acks an owner's
notice under his Grant) is the Gate's judging of `views.mark`'s power; FIX 6510 and 6498 (the write lane, the row judged
again in the writing snapshot) are the Gate's (the batch is applied against the act's view); FIX 5269 (an erased actor
taken out of an item's subjects) needs the core's erase of a person (VIEWS-N1); "a deleted row stays deleted" (a
replay after a plain delete of the item writes it again): no fence row is kept, a line for the lead.

## What stays after an erase, and why
An Owner's erase of the row an item is about takes the item (its source) and every mark on it (a mark names the same
row as its source): no row of `views.activity_item` or `views.mark` is left and no stored row holds the item's line
(proved with the pack switched off). The ids of the item stay in the core's own rows (receipts, kept calls), as the
proofs-host notes rule (ph-15). An erase of a READER leaves their marks (ids, a mark and moments, no content):
VIEWS-N1. A delete of an item alone leaves the marks on it (ids only): VIEWS-N3.

## What is NOT done, and why
- `views.needs_you` composes activity items only: open asks and proposals are not readable by a pack (G15). Marks on an
  ask are refused `views.no_such_item` for the same reason.
- The end of a run heard as an item (`// CHOICE[run-end-noise]`): G2; the hearing entry and its job are taken out of
  the declaration (no code would end in them).
- The keys `views.scan_window`, `views.section.reason_bytes`, `views.section.reader_rows`: out of the declaration. The
  narrowed view gives the reader's rows alone, so no window looks past rows the reader may not see; the two section
  keys belong to "who read a sealed row" (VIEWS-N2). A key no code reads is a promise not kept.
- One lens file for each of the four views and the buttons through `lens.action.resolve`: the lens names (commit
  9e606d3a) give `LensFile { slot, tree, reads, actions, intent }` with `tree` the JSON of the old wire's
  `GeneratedLens`, but not where a pack ships its file, and no checker of a tree is at hand until `pack-lens` lands.
  Not built: a tree written blind would be a stand-in shaped to fit.
- The filler's request and answer are not yet compared byte for byte with `pack-context-board` (not landed here); the
  test calls it through a stand-in of the board's call (`tests/vault_views/board_caller.rs`), built from the board's
  published names. The board's names give the section key `vault-views`; the pack the caller names is `views` (the
  declared name): a line for the lead.
- The events of an agent's identity in `views.agent_inbox`: `channels.read` gives threads, and its names say the
  events of a thread are added when they are built; nothing to call yet.
- The `who` filter of the board's section shows no row for `Class` and `Group`: an item keeps no class of its producer.

## The names other packs lean on
`views.activity.add` (write, reversible work, acts at the call's place; call it at the place of the row the item is
about; `about` must be a row of Memory's that the caller's act is shown, VIEWS-N3): `ActivityAddArgs { about: RowKey, what: Name, event: Id, line: String, concerns: Vec<Id> }` ->
`ActivityAdded { item: RowKey, written: bool }`. Kinds: `views.activity_item` (reader rule ReadersOfSources),
`views.mark` (plain). Port filled: `board.section` / `board.section.fill`, entry `views.board_section`, section key
`vault-views`. The rest of the forms: `src/forms.rs`.
