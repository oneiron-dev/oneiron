# pack-span-summary: notes (the first build, two mend runs, and the run after the core gained held acts in depth)

The three numbers (on the builders' machine, load about 9): `cargo check -p pack-span-summary` after a touch of one
source file 0.31 and 0.29 s; its tests 2.89 s after a touch, 1.86 s warm (36 tests: 9 of the pure parts and the
declaration, 25 doors through the base host with the real `model-routing`, 2 of the hub's forms byte for byte, one
binary); 2,691 lines of Rust by the budget tool's count: 1,514 of code and 1,177 of tests (the second mend run: 1,480
and 984). This run: code +43 -8 lines, tests +250 -58.

## The gate (brief, section 6), sentence by sentence

| # | Sentence | State | Test |
| --- | --- | --- | --- |
| 1 | covers are exactly the turns read, a turn with no text is not a cover | PASSED against a test pack in the place of talk: the covers, each cover's version against the turn's STORED row, the summary's lineage rows naming both turns, the receipt's word `summary.landed` | `summary_request_for_one_session_with_a_purpose_and_no_text_lands_a_summary_whose_covers_are_exactly_the_turns_the_body_read` |
| 1 | a caller who passes text is refused | PASSED | `a_caller_who_passes_text_with_a_request_is_refused` |
| 2 | unchanged span and covers: `summary.unchanged`, no model call | PASSED against a test pack in the place of talk (the output and the receipt's word) | `a_second_request_with_the_span_and_its_covers_unchanged_answers_summary_unchanged_with_the_standing_summary_and_makes_no_model_call` |
| 3 | a turn edited while the writer runs: the batch is refused, nothing lands, the work reads again | NOT PASSED, need SUM-TRY-HOLD: the work cannot run its try; nested, no edit can be made while the writer runs | none |
| 3 | no writer: `summary.no_writer`, no text made up | PASSED through the REAL `model-routing` (no catalogue: the hub answers `model.no_offer`, the outside writer is never called) | `with_no_writer_the_request_ends_with_summary_no_writer_and_no_text_is_made_up` |
| 4 | after a close, a reopen and a tick, work in flight is found again and one summary stands | PART: one summary stands after a close, reopen and tick (`after_a_close_a_reopen_and_a_tick_one_summary_stands_for_the_span`); work in flight: NOT PASSED, need SUM-TRY-HOLD | |
| 4 | a cover edited after the landing marks the summary stale | PASSED against a test pack in the place of notes. Stale is WORKED OUT AT THE READ (`summary.read` compares each cover's version); nothing is stored, and the core's search gives the summary with no mark | `a_cover_edited_after_the_landing_marks_the_summary_stale` |
| 4 | (the old rule) a summary is made again when a cover changed | PASSED: the new text is read, is not stale, is found by its words | `a_request_after_a_cover_changed_makes_the_summary_again_and_it_reads_the_new_text_and_is_not_stale` |
| 5 | a reader who may not read one cover gets neither the summary nor a hit on its words; `summary.covers` shows only covers the reader may read | NOT PROVED (no core need). The one set-up tried in the mend run: a SEALED turn of the Owner's at the place and a member with the power there. No request reads a sealed turn, the Owner's own included, so the summary is composed from the open turn alone and the sealed turn is no cover: no summary is composed by anyone over a row one of its readers may not read. The door that IS proved: a sealed turn is no cover and is not shown to the writer | `a_sealed_turn_of_the_owners_is_no_cover_of_a_summary_and_only_the_open_turn_is_shown_to_the_writer` |
| 6 | an erase of one covered turn removes the summary's words in that commit | PASSED, tick by tick: at the first tick after which no stored row holds the turn's words none holds the summary's, and at every tick before both stand | `an_erase_of_one_covered_turn_removes_the_summarys_words_in_that_commit` |
| 7 | an arc reads session summaries and not its own earlier text, and does not land in part | PASSED; and an arc is refused while a session below it changed since its summary landed (a turn added), until that summary is made again | `an_arc_reads_session_summaries_and_not_its_own_earlier_text_and_does_not_land_in_part` |
| 7 | (the same rule one level up) a period does not land over a stale arc | PASSED: refused `summary.span_unknown` while a session below an arc changed, and while that session's summary was made again and the arc was not; no writer is called for a refused period; made again in order, the period lands from the new arc | `a_period_is_refused_while_an_arc_in_it_is_stale_and_is_made_again_once_the_session_and_the_arc_were_made_again` |
| 8 | a person's edit is a version stamped as that person; a later composing does not replace it; its text waits beside it as a proposal | PASSED against a test pack in the place of notes: the edit's writer is the Owner's id with class Human, the proposal's writer class is Agent, the newest composing replaces the last proposal, and an erase of the cover leaves no word of the edit or of a proposal. An edit by a machine is stamped as the machine's and sets no mark of a person's edit; an edit by an AGENT of the vault is stamped as an agent's and sets none; over a person's edit both are refused `summary.persons_edit_stands` and the person's words stay | the sentence's test, `an_edit_and_a_keep_line_by_a_machine_are_stamped_as_the_machines_and_set_no_mark_of_a_persons_edit`, `an_edit_by_a_machine_is_refused_with_summary_persons_edit_stands_while_a_persons_edit_stands_and_the_persons_words_stay`, `an_edit_by_an_agent_of_the_vault_is_stamped_as_an_agents_and_sets_no_mark_and_is_refused_while_a_persons_edit_stands` |
| 9 | money leaving: the writer's call is held before it is made | PASSED through the REAL `model-routing` (with its follow-up `fo/model-routing`, merged in this run) and an outside writer whose serve is a one-way send, under the default asking policy: a member's request waits, ONE ask stands, the writer is not called before the Owner's yes. A paid offer: NOT PASSED, MW-1 (tried: the hub answers `model.no_offer`, no ask, 0 calls) | `a_members_request_is_held_before_the_writer_is_called_and_lands_the_summary_after_the_one_call` |
| 9 | a held writer lands the summary; no money leaves for nothing | PASSED through the real hub: after the yes the writer is called ONCE, its answer (kept nowhere) is handed once and the summary lands, no ask is left; an erase or a redaction of the cover BEFORE the hand-over ends the waiting request refused, 0 calls, no ask left, nothing lands, no table starting `gate.` holds the turn's words | the same test; `a_held_request_whose_cover_is_erased_before_the_hand_over_ends_refused_and_nothing_lands_and_no_ask_stays`; `a_held_request_whose_cover_is_redacted_before_the_hand_over_ends_refused_and_nothing_lands_and_no_ask_stays` |
| 9 | a refused landing takes a new hold for its retry | NOT PASSED, SUM-TRY-HOLD (core news 13, line 7's limit: a try still cannot wait; the composing stays nested) | |
| 9 | a secret leaving: the records go to the writer only by a route that admits each | NOT PASSED: the route is model-routing's walk; this pack's tests do not check it | |
| 9 | a caller held first (landing 61, the hub's names section 0a) | PASSED: the request's call of `model.generate.unkept` names the place's fill turn (`model.fill`, keyed by the postcard bytes of the act's place) in `ActInput::binds`. A guest's request held first asks for itself; the Gate's rule R1 covers only this pack's own verbs below that yes, so the hub's call asks ONCE of its own, and that yes carries `model.bind`, the attempt and the fill: two asks, no third, the writer called once, the summary lands. Without the named row a third ask stood. A writer whose serve is a one-way send asks for itself under any yes (a stricter class) | `a_request_held_first_asks_for_itself_and_for_the_hubs_call_and_that_yes_carries_the_walk_and_the_one_call_of_the_writer` |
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
| PORT resolving a span and binding its covers (`request.rs`, `request/`, `word_sources.rs`, `derivation.rs`, `purpose.rs`) | 2,404 | `body/records.rs` 218, `body/request.rs` 84 |
| PORT an arc (`arc*.rs`) | 923 | inside `body/records.rs` (the session summaries and their check, a period's arcs) |
| PORT a session, notes, a self-model | 469 | inside `body/records.rs` (turns, notes); the self-model NOT DONE |
| PORT the status (`status.rs`, `status/arc_status.rs`) | 216 | `body/reads.rs` 52 (with read and covers); only "landed" is kept, see NOT DONE |
| PORT the composing (`scope_summary_attempt.rs` and its 22 files, `durable_labels.rs` 110 among them) | 5,837 | `compose.rs` 138, `body/compose_work.rs` 137, `model_forms.rs` 181 |
| REWRITE the declaration and verbs (`doors.rs`, `public.rs`, `public_types.rs`, `mod.rs`) | 1,856 | `lib.rs` 127, `declaration.rs` 108, `forms.rs` 171, `body/mod.rs` 282 |
| DROP the signed writer, when an arc is due | 1,182 | 0 |
| Total | 12,887 (the row's 7,657 less its tests file of 607, and the composing's 5,837) | 1,480 |

## Choices and what is NOT done
- `CHOICE[SUM-G1]`: the request composes nested in its own act (`At::composed` in `body/compose_work.rs`), and may
  answer `Answer::waiting_on` for the writer's held call. It BECOMES DECLARED WORK when a try can wait (need
  SUM-TRY-HOLD: the core answered `gate.work_entry_guarded`); nothing is declared that no code ends in.
- THE WRITER IS THE REAL `model-routing` in the tests (landed; a dev-dependency), with a stand-in only for the
  OUTSIDE writer behind it: a filler of `model.slot` (`tests/span_summary/stand_ins.rs`, module `writer`), as the hub's
  own tests' fillers are; the catalogue is put by the Owner through the hub's verbs, and a day's tick runs the hub's
  report of what the filler serves (`model.generate.unkept` walks only to a filler that said it keeps no answer). The
  pack's Grant asks `model.bind` and the two unkept attempts beside `model.generate.unkept`: the hub's walk calls them
  inside the pack's act (before, against the real hub, every request was refused `grant.missing_power`).
- A HELD WRITER: the body answers `Answer::waiting_on` at `InnerCall::Held`; through the real hub the request waits
  on the hub's held fill, and after the Owner's one yes the core hands the unkept answer once up the chain (core news
  13, line 9; core news 19) and the summary lands. `summary.writer_answer_not_kept` stays for a later run of the act
  that waited. Measured first against the hub as landed on `rebuild` (its walk answered `model.failure.route_refused`
  at a held fill and left the ask); the hub's follow-up waits, and that need (SUM-HUB-HELD-FILL) is struck.
- `model.not_confirmed` (the hub's word for a call that may have been sent): the request ends `summary.no_writer` with
  a sentence that says the call may have been made; this pack never calls the writer again by itself.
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
- An edit or a keep line is stamped as what its actor is (a human: Human; an agent of the vault and a pack: Agent; a
  machine: Machine). A person of the vault is a human or an agent: the holder's kind does not tell them apart, the
  Gate's proved writer does (`MemoryCalls::writer`). Only a HUMAN's edit sets the mark that a later composing does
  not replace (`CHOICE[SUM-4]`), and while it stands an edit by any other actor is refused
  (`summary.persons_edit_stands`). An edit's text has the span's ceiling (`passes_text_ceiling`, 4 MiB).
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
- A period reads the standing arcs of its purpose last written in it, and is refused while one of them no longer
  reads as it landed (`reads_as_landed`, the one rule an arc asks of its sessions too); a branch is read through `talk.read.span`
  (a form of this build's, marked `NAMES[talk]`).
- NOT DONE: the self-model summary; the rule of parts; the per-line citations are checked and not stored; the
  writer's own keep line is read and not stored; the vector index.
- `model_forms.rs` names the crate of model-routing's published forms (`forms-model-call`); their bytes are kept there
  (`kept_bytes.tsv`). An answer that passed over a marked offer reads with the able offer found
  (`tests/span_summary/model_forms.rs`). The pack reads no `Offer` row, so `outside_agent` has no place in its copy. Until MW-1 the hub
  refuses every paid attempt (`model.paid_not_carried`).
- AFTER AN ERASE (SUM-ERASED-KEY, tried again in this run): a request for the span of an erased cover is still
  refused `summary.withheld` with Memory's word before the writer is called (the last lines of sentence 6's test,
  green at the tip); core news 18 says an erased key stays closed for good. Nothing was built for it.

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
is an Entity with a text document (it was a Record). NEW in the second mend run: the error word
`summary.persons_edit_stands` (an edit by an actor that is no human while a person's edit stands).

## Five-Loss Guard List (break-to-prove)

One line per guarantee: the loss it stands against (strictly one of five: secret leaves, read/write beyond grant, cash leaves, sole-copy data lost, owner locked out), the guarantee, its guard test, and the smallest break of the product that undoes it (white space folded). To prove a guard, make its break, run its test (in this crate, or in the crate the line names), see it red, undo the break, see it green. Each break below was made on 2026-12-23 in the test build and turned its guard red; without it the guard was green.

- **read/write beyond grant**: While a person's edit of a summary stands, an edit by an agent, pack or machine is refused and the person's words stay. Guard: `tests/span_summary/main.rs::gate::an_edit_by_a_machine_is_refused_with_summary_persons_edit_stands_while_a_persons_edit_stands_and_the_persons_words_stay`. Break: in `src/body/request.rs`, `edit`, `if !human && s.entity.fields.contains_key(F_EDITED) {` becomes `if false && !human && s.entity.fields.contains_key(F_EDITED) {`.
- **cash leaves**: A second summary.request with the same span, purpose and covers unchanged answers summary.unchanged and calls no writer. Guard: `tests/span_summary/main.rs::gate::after_a_close_a_reopen_and_a_tick_one_summary_stands_for_the_span`. Break: in `src/body/compose_work.rs`, `composed`, `if s.state() == Some(State::Landed) && self.cover_list(s.id).as_deref() == Some(covers.as_slice()) {` becomes `if false && s.state() == Some(State::Landed) && self.cover_list(s.id).as_deref() == Some(covers.as_slice()) {`.
