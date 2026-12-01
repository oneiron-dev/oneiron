# pack-span-summary: notes (the first build, and the mend run after its second reading)

The three numbers (on the builders' machine, by hand while other builds ran, load about 17 to 26 on 30 threads):
`cargo check -p pack-span-summary` after a one-line edit 0.48, 0.34 and 0.37 s; its tests (build and run) 2.94 s
(29 tests: 9 of the pure parts and the declaration, 20 doors through the base host, one binary); 2,341 lines of Rust
by the budget tool's count: 1,450 of code and 891 of tests (the first build: 1,403 and 680).

## The gate (brief, section 6), sentence by sentence

| # | Sentence | State | Test |
| --- | --- | --- | --- |
| 1 | covers are exactly the turns read, a turn with no text is not a cover | PASSED against a test pack in the place of talk: the covers, each cover's version against the turn's STORED row, the summary's lineage rows naming both turns, the receipt's word `summary.landed` | `summary_request_for_one_session_with_a_purpose_and_no_text_lands_a_summary_whose_covers_are_exactly_the_turns_the_body_read` |
| 1 | a caller who passes text is refused | PASSED | `a_caller_who_passes_text_with_a_request_is_refused` |
| 2 | unchanged span and covers: `summary.unchanged`, no model call | PASSED against a test pack in the place of talk (the output and the receipt's word) | `a_second_request_with_the_span_and_its_covers_unchanged_answers_summary_unchanged_with_the_standing_summary_and_makes_no_model_call` |
| 3 | a turn edited while the writer runs: the batch is refused, nothing lands, the work reads again | NOT PASSED, need SUM-TRY-HOLD: the work cannot run its try; nested, no edit can be made while the writer runs | none |
| 3 | no writer: `summary.no_writer`, no text made up | PASSED (nested request; the stand-in writer answers `model.no_offer` as model-routing does) | `with_no_writer_the_request_ends_with_summary_no_writer_and_no_text_is_made_up` |
| 4 | after a close, a reopen and a tick, work in flight is found again and one summary stands | PART: one summary stands after a close, reopen and tick (`after_a_close_a_reopen_and_a_tick_one_summary_stands_for_the_span`); work in flight: NOT PASSED, need SUM-TRY-HOLD | |
| 4 | a cover edited after the landing marks the summary stale | PASSED against a test pack in the place of notes. Stale is WORKED OUT AT THE READ (`summary.read` compares each cover's version); nothing is stored, and the core's search gives the summary with no mark | `a_cover_edited_after_the_landing_marks_the_summary_stale` |
| 4 | (the old rule) a summary is made again when a cover changed | PASSED: the new text is read, is not stale, is found by its words | `a_request_after_a_cover_changed_makes_the_summary_again_and_it_reads_the_new_text_and_is_not_stale` |
| 5 | a reader who may not read one cover gets neither the summary nor a hit on its words; `summary.covers` shows only covers the reader may read | NOT PROVED (no core need). The one set-up tried in the mend run: a SEALED turn of the Owner's at the place and a member with the power there. No request reads a sealed turn, the Owner's own included, so the summary is composed from the open turn alone and the sealed turn is no cover: no summary is composed by anyone over a row one of its readers may not read. The door that IS proved: a sealed turn is no cover and is not shown to the writer | `a_sealed_turn_of_the_owners_is_no_cover_of_a_summary_and_only_the_open_turn_is_shown_to_the_writer` |
| 6 | an erase of one covered turn removes the summary's words in that commit | PASSED, tick by tick: at the first tick after which no stored row holds the turn's words none holds the summary's, and at every tick before both stand | `an_erase_of_one_covered_turn_removes_the_summarys_words_in_that_commit` |
| 7 | an arc reads session summaries and not its own earlier text, and does not land in part | PASSED; and an arc is refused while a session below it changed since its summary landed (a turn added), until that summary is made again | `an_arc_reads_session_summaries_and_not_its_own_earlier_text_and_does_not_land_in_part` |
| 8 | a person's edit is a version stamped as that person; a later composing does not replace it; its text waits beside it as a proposal | PASSED against a test pack in the place of notes: the edit's writer is the Owner's id with class Human, the proposal's writer class is Agent, the newest composing replaces the last proposal, and an erase of the cover leaves no word of the edit or of a proposal. An edit by a machine is stamped as the machine's and sets no mark of a person's edit | the sentence's test, and `an_edit_and_a_keep_line_by_a_machine_are_stamped_as_the_machines_and_set_no_mark_of_a_persons_edit` |
| 9 | money leaving: the writer's call is held before it is made | PASSED against a stand-in writer whose call asks (an outbound send): a member's request waits, the writer is not called until the Owner answers the ask, then called once. With model-routing itself: NOT PASSED, MW-1 (it serves no paid offer yet) | `a_members_request_is_held_before_the_writer_is_called_and_ends_with_summary_writer_answer_not_kept_after_the_one_call` |
| 9 | a held writer lands the summary | NOT PASSED, need SUM-HELD-UNKEPT: a held writer lands nothing. The request that waited ends with `summary.writer_answer_not_kept` after the ONE call (the same test asserts this) | |
| 9 | a refused landing takes a new hold for its retry | NOT PASSED, need SUM-TRY-HOLD (the retry is owed work's) | |
| 9 | a secret leaving: the records go to the writer only by a route that admits each | NOT PASSED: the route is model-routing's walk; no stand-in here checks it | |
| 9 | data with no copy: a withdraw archives the summary and changes no source row | PASSED: an archive mark that names the summary is stored; `summary.read`, `status` and `covers` then refuse; a request composes nothing over it and calls no writer (`summary.withheld`) | `data_with_no_copy_a_withdraw_archives_the_summary_and_changes_no_source_row_and_the_summary_stands_for_no_verb` |

The four every pack owes: installed and used with no step by hand
(`a_member_with_the_preset_asks_for_the_summary_of_a_session_and_it_lands_with_one_call_of_the_writer`); close, reopen
and tick (`after_a_close_a_reopen_and_a_tick_one_summary_stands_for_the_span`); a second reader who must not see, in
the same place without the power and in another place with it (`a_member_with_the_power_in_another_place_is_not_given_a_summary_of_this_place_by_its_id`);
an erase reaches everything with the body switched off
(`with_the_pack_switched_off_the_core_finds_a_summary_and_an_erase_of_a_cover_reaches_every_row_of_it`).

## The old lines each piece stands for

| Piece | Old lines | New lines |
| --- | --- | --- |
| PORT resolving a span and binding its covers (`request.rs`, `request/`, `word_sources.rs`, `derivation.rs`, `purpose.rs`) | 2,404 | `body/records.rs` 207, `body/request.rs` 74 |
| PORT an arc (`arc*.rs`) | 923 | inside `body/records.rs` (the session summaries and their check, a period's arcs) |
| PORT a session, notes, a self-model | 469 | inside `body/records.rs` (turns, notes); the self-model NOT DONE |
| PORT the status (`status.rs`, `status/arc_status.rs`) | 216 | `body/reads.rs` 52 (with read and covers); only "landed" is kept, see NOT DONE |
| PORT the composing (`scope_summary_attempt.rs` and its 22 files, `durable_labels.rs` 110 among them) | 5,837 | `compose.rs` 138, `body/compose_work.rs` 133, `model_forms.rs` 181 |
| REWRITE the declaration and verbs (`doors.rs`, `public.rs`, `public_types.rs`, `mod.rs`) | 1,856 | `lib.rs` 124, `declaration.rs` 108, `forms.rs` 171, `body/mod.rs` 280 |
| DROP the signed writer, when an arc is due | 1,182 | 0 |
| Total | 12,887 (the row's 7,657 less its tests file of 607, and the composing's 5,837) | 1,450 |

## Choices and what is NOT done
- `CHOICE[SUM-G1]`: the request composes nested in its own act (`At::composed` in `body/compose_work.rs`), and may
  answer `Answer::waiting_on` for the writer's held call. It BECOMES DECLARED WORK when a try can wait (need
  SUM-TRY-HOLD: the core answered `gate.work_entry_guarded`); nothing is declared that no code ends in.
- A HELD WRITER LANDS NOTHING (need SUM-HELD-UNKEPT). The writer is called as `model.generate.unkept`: a kept answer
  held the summary's words in a row of `gate.call` past an erase of a cover, and the erase rule wins. When that call
  is held for an ask, the request waits; after the ask the call is made once, and the request's second run is told
  the answer is done and not at hand. The request then ends with `summary.writer_answer_not_kept`; its sentence and
  PACK.md say that a new request would call the writer a second time and end the same way.
- A WITHDRAWN SUMMARY stands for no verb (`standing()` reads through Memory's read, which withholds an archived
  row). A request or a keep line for its span is refused `summary.withheld` BEFORE the writer is called: the Gate
  refuses a put over a row the act's view was not given (`memory.not_shown`), and it would do so after the writer was
  paid. The body sees a withheld summary by its cover list; LIMIT: a summary that only ever had a keep line and was
  archived has no cover list, and a request for it still ends refused at the landing. The way back is Memory's restore.
- AFTER AN ERASE OF A COVER the span has no summary again (need SUM-ERASED-KEY): the summary went with the cover,
  and Memory uses the keys of an erased row for no row again; the summary's id is made from the span and the purpose,
  so it is the same key. A composing therefore makes its landing ONCE WITH NO WORDS before the writer is called and
  throws it away: where Memory refuses a row of it, the request ends `summary.withheld` and the writer is not paid
  (before this, the writer was called and the landing then refused). Asserted at the end of sentence 6's test.
- The receipt's word: a done request names it with `Answer::ending_in` (`summary.landed`, `summary.unchanged`), each
  asserted on the receipt.
- The status: only `Landed` is written. Queued and failed (the old status's other two) are NOT DONE until owed work
  exists (SUM-TRY-HOLD); a refused request writes no row, so `summary.status` says landed or nothing.
- A span's records go to the writer in one call. A span whose records pass `SPAN_TEXT_CEILING` (4 MiB, a constant in
  `compose.rs`, named in the refusal) is refused `summary.over_ceiling`; the old rule of parts (pages by the writer's
  window, merged with no model) is NOT DONE, and the key `summary.page_share` is out until it is built.
- No label of the call lands (the old FIX 10359): a label a line's words write as a whole word becomes the durable
  name of its record, the bytes of its key in hex, before the text is stored. WRITER.md shows the JSON the reply is
  read as; a test reads that very reply.
- An edit or a keep line is stamped as what its actor is (a person: Human, a pack: Agent, a machine: Machine); only a
  PERSON's edit sets the mark that a later composing does not replace (`CHOICE[SUM-4]`).
- A proposal is one entity for each summary (its origin is the summary's id): the newest composing replaces the last.
- An arc reads the session summaries of the arc's OWN purpose (the old code read the one purpose `session_recap`);
  each must stand for its session as the session reads now. `summary.level`: only the default's levels are read.
- `summary.withdraw` and `summary.request` declare `Undo::Unstated`: the way back of an archive is Memory's restore,
  which an undo cannot name, and a withdraw is no undo of a request (beside a person's edit it would archive the edit).
- NOT DONE: the landing expects every cover at the version read, and NOT the thread's head: a turn ADDED while the
  writer runs does not refuse the landing (the old `request.rs` read the plan again). It waits for `talk` to answer a
  head or a count with its thread.
- G101, met: nested in a person's request, the composed text is stamped with that person's id as an Agent writer,
  source Generated; the pack's own holder as the writer is refused by the Gate (`gate.writer_mismatch`, tried).
- The brief's loss "money leaving" on `summary.request` is not declared: the core refuses a money loss with no quote
  and no payer at the install (`pack.money_without_quote`). Money leaves only in model-routing's verb.
- A period reads the standing arcs of its purpose last written in it; a branch is read through `talk.read.span`
  (a form of this build's, marked `NAMES[talk]`).
- NOT DONE: the self-model summary; the rule of parts; the per-line citations are checked and not stored; the
  writer's own keep line is read and not stored; the vector index.
- The test writer is this crate's own spelling of model-routing's forms; the byte-for-byte check against that pack
  (guide 9.15) waits until it lands. Until the core's MW-1, model-routing serves no paid offer.

## What stays after an erase, and why
An erase of a cover takes the summary (its entity, every edit of its document, a person's edit among them, its cover
list, its lineage) and its proposal with every earlier text of it, through Memory's lineage: proved by a scan of every
stored row (`an_erase_of_one_covered_turn...`, the switched-off test, and the last lines of sentence 8's test). No row
of this pack's own stays: the cover list is keyed `<summary id>/covers` and erased with the summary and with any
cover. A proposal names the covers alone as its sources (a row written from a changed cover and from the summary made
before that change is read by no one: core news 01, item 2), so an erase of the SUMMARY alone leaves its proposal, an
entity of its own that the Owner erases by its key.

## The names others lean on
In `src/lib.rs` and `src/forms.rs`: `summary.request` (`RequestAsked` -> `Requested`), `summary.read`, `summary.status`,
`summary.covers`, `summary.keep`, `summary.edit`, `summary.withdraw`; the kinds `summary.span`, `summary.cover_list`,
`summary.proposal`. CHANGED in the mend run: `Requested` is `Unchanged { summary }` (0) and `Landed { summary }` (1;
`Owed` is out until owed work exists); `State` is `Landed` alone; the error words `summary.writer_answer_not_kept` and
`summary.withheld` are new and `summary.source_moved` is out; the key `summary.page_share` is out; `summary.proposal`
is an Entity with a text document (it was a Record).
