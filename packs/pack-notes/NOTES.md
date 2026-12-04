# pack-notes: notes of the first build

**Lines of Rust: 4,086, of which 1,046 are tests (3,040 of code; `tools/check_budget.py`), for 6,693 old lines of the pieces carried.**
**`tools/crate_seconds.sh pack-notes`, ONE run on the builders' machine while other builds ran: check 4.19 s after a
one-line edit, tests 15.53 s. By hand: check 2.1 s; `tools/test_change.py pack-notes` (41 tests) 5.0 s, 5.3 s, 8.6 s,
12.5 s and 39.4 s under a load of 25 to 106. The three runs with their spread that the guide asks for were not made.**
**Files opened outside the crate: about 61** (the guide, the brief, 6 pages of the core's news, 8 names files, the
test client and the example packs, the contract's own files for each form, the two packs whose ports are filled, 3 old files).

The pack is the REAL notes pack, built from nothing but its nine pure modules (`PORTED.md`). The small test client that
stood in this folder lives under `proofs/` and keeps the pack name for other packs' tests; no test here installs it.

## 1. The gate, sentence by sentence (the brief, section 6)

Tests are in `tests/notes/` (one binary, a rooted vault through the base host and the real Gate) and `src/tests.rs`.

| # | Sentence | State | Test, or the need |
| --- | --- | --- | --- |
| 1 | `notes.create` writes one `notes.note` with its text as the first text of its document, no model, no other pack; `notes.find` by a word of its body; a second and a third note in the same place | PASSED | `gate::notes_create_writes_one_note_with_its_text_as_the_first_version_of_its_document_and_notes_find_finds_it_by_a_word_of_its_body_and_a_second_and_a_third_note_in_the_same_place_land_too` |
| 2 | After `notes.seal` a `documents.edit` lands on a new fork; after `documents.accept` the head has moved | NOT PASSED | G37 (its door for a body is not joined: `G37-DOOR`) and `document-editing`, which is not in this tree. The hook `notes.sealed_head` is declared and its rule proved on the forms of `document-editing` (`tests::fix_2401_an_edit_of_a_sealed_notes_head_is_stopped_and_an_edit_of_its_fork_and_of_an_unsealed_note_continue`); it STOPS an edit of a sealed head and names the fork verbs: a hook cannot open a fork (section 5) |
| 3 | A pad: open, three lines (keep, scratch, unmarked); `notes.review.next` gives the keep and the unmarked line, not the scratch line; the filler of `board.section` answers the newest lines whole | PASSED without the seal at the try's end | `gate::a_pad_takes_a_keep_a_scratch_and_an_unmarked_line_and_the_filler_of_board_section_answers_the_newest_lines_whole_and_after_its_seal_notes_review_next_gives_the_keep_line_and_the_unmarked_line_and_not_the_scratch_line` (the frame is built by the board's own `board.frame.peek`) |
| 3 | ... the pad is sealed in the commit that ends the try | NOT PASSED | G89. The test seals the pad with its writer's own `notes.seal` |
| 4 | A diary: nobody but its writer is given it by the lists, the search and the view; with the Grant of `notes.diary.read` and a reason the read lands and the author reads the record; without a reason `notes.reason_missing` | PASSED | `gate::a_diary_is_given_to_nobody_but_its_writer_and_with_the_grant_notes_diary_read_and_a_reason_the_read_lands_and_the_author_reads_the_notes_read_record_and_without_a_reason_it_ends_in_notes_reason_missing` |
| 4 | ... the vault's Owner with no Grant reads nothing | NOT PASSED for `notes.diary.read` itself | NOTE-N6: the Owner's role holds every power, so his own read with a reason lands with no Grant that names the verb. It is recorded and the author reads it (asserted in the same test). The lists, the search and the view give him nothing |
| 4 | ... with `notes.diary.read_review` on, the author is asked first | NOT PASSED | NOTE-N4: a read never waits, no ask is addressed to one named person, and another person's value of a key is not read from the reader's act. The key is not declared |
| 5 | A brief cites a claim; the claim is superseded: stale; a narrower reader: hidden; an edit across the cited span: a claim proposal, the text unchanged | NOT PASSED | `G37-DOOR` (`notes.cite` makes the real call, `read_at` at the pinned version, and is refused today: a body is given no read at a version), G45, NOTE-N8. Built and unproved through the host: `notes.cite`, `notes.uncite`, the resolution in `notes.brief.view` over the pure rule `brief_citation::citation_shown`; the span rule is `brief_citation::edit_crosses_cited_span` |
| 6 | Close, reopen and tick: `notes.age` archives a handoff past 60 days once; it is out of `notes.find`; `notes.tombstone.review` deletes nothing | PASSED on ONE machine | `gate::after_a_close_a_reopen_and_a_tick_notes_age_archives_a_handoff_past_60_days_once_and_it_is_out_of_notes_find_and_back_in_the_lists_after_notes_restore_and_notes_tombstone_review_marks_its_proposal_once_and_deletes_nothing` |
| 6 | ... and back after `notes.restore` | PASSED for `notes.list` and `notes.brief.view`; NOT PASSED for `notes.find` | Memory's restore owes the index entries (the core's needs ENTRES-N5, LENS-N5) |
| 6 | ... `notes.tombstone.review` leaves an ask with the owner | NOT PASSED as an ask of Check-in | NOTE-N7. The proposal is a mark on the note's aged row, made once for one archive, and the Owner reads it with `notes.tombstone.proposed` (asserted) |
| 6 | (two machines) | NOT PASSED | Memory's archive mark stays on the machine that set it (the brief, section 5, "NEW"): two machines do not agree that a note is archived |
| 7 | A second reader who may not see the note's place gets nothing from `notes.list`, `notes.find`, `notes.brief.view`; a note with no usable placement matches no selection | PASSED | `gate::a_second_reader_who_may_not_see_the_notes_place_gets_nothing_from_notes_list_notes_find_and_notes_brief_view_and_a_note_with_no_usable_placement_matches_no_selection` |
| 8 | Erase a note: its reviews (and its seal) are gone in the erase's commit, and no kept answer of a read holds its words | PASSED, with the body switched off | `owed::with_the_body_switched_off_an_erase_of_a_note_takes_its_words_its_seal_and_its_review_from_every_stored_row_and_no_kept_answer_of_a_read_holds_its_words` |
| 8 | ... its citations | NOT PASSED | No citation can be written today (`G37-DOOR`). The kind is in the note's `erased_with` and keyed under the note's id, as the seal and the review are |
| 8 | ... its read records | NOT PASSED | NOTE-N5: the record is the Gate's own row, keyed by the act. It stays (section 3) |
| 8 | ... its forks | NOT PASSED | G37, `document-editing` |
| 9 | `notes.share` to a contact is held as an outbound send; after `notes.unshare` the next view shows nothing | NOT PASSED | NOTE-N2: a Grant reaches a place, not one note. Neither verb is declared |
| 9 | No job deletes | PASSED | the test of sentence 6 (the note stands, archived, after both jobs), and `tests::the_declaration_pins_the_same_twice_and_every_undo_and_every_job_names_a_declared_verb` (the pack asks for no power to delete or erase) |
| 9 | ... only the owner's yes on the monthly proposal reaches Memory's delete | NOT PASSED | NOTE-N7: the delete of a proposed note is the Owner's own call of the core's verb |

Beside the gate: the kinds registry and the three keys at a kind's row
(`gate::a_person_registers_a_kind_once_and_its_three_keys_are_set_at_its_row_and_an_agent_registers_none_and_an_archived_kind_takes_no_new_note`),
the cheap write gate (`gate::an_agents_own_note_under_notes_auto_min_chars_is_refused_at_its_birth_and_a_persons_note_and_an_agents_diary_are_not`),
archive, restore and the one seal (`gate::an_archived_note_is_out_of_the_lists_and_the_search_and_back_after_notes_restore_and_a_seal_is_set_once`),
the filler of `artifacts.kind` asked by the artifacts pack's own verbs
(`gate::the_artifacts_pack_reads_a_note_as_an_artifact_through_this_packs_entries_its_one_version_and_its_lines_as_units`).

The four every pack owes: installed and used with no step by hand
(`owed::the_pack_is_installed_and_a_note_is_written_and_listed_with_no_step_by_hand`); close, reopen and tick
(`owed::after_a_close_a_reopen_and_a_tick_the_notes_stand_once_and_a_landing_named_again_writes_no_second_note`); the
second reader (sentence 7); the erase with the body switched off (sentence 8).

## 2. The old lines each piece stands for

Old paths are in the old repository at fc850abbb26. New lines are of this crate, tests inside a module counted with it.

| Piece (the brief, section 3) | Old lines | Where it is now | New lines |
| --- | --- | --- | --- |
| Kinds as descriptor rows (PORT) | 705 | `note_kinds.rs`, `body/kinds.rs` | 247 + 132 |
| The cheap write gate (PORT) | 119 | `note_write_floor.rs`; read in `body/writes.rs` (`create`) | 63 |
| The seal (PORT) | 223 | `note_lifecycle.rs`, `body/hooks.rs`, `seal` in `body/writes.rs` | 69 + 79 |
| A brief drawn for its reader (PORT) | 716 | `brief_citation.rs`; `brief_view` in `body/reads.rs`; `cite`, `uncite` in `body/writes.rs` | 73, and about 90 |
| The scratchpad (PORT) | 982 | `pad_lines.rs`, `body/pad.rs` (with the forms of `board.section`) | 324 + 250 |
| A diary read with a reason (PORT) | 416 | `diary_read_reason.rs`; `diary_read`, `diary_reads` in `body/reads.rs` | 31, and about 30 |
| Aging and the monthly proposal (PORT) | 267 | `note_aging.rs`, `body/jobs.rs` | 98 + 144 |
| A found value put back (PORT) | 353 | `found_value_restore.rs` (the rule only: section 4) | 127 |
| The text as the Dreamer may read it (PORT) | 124 | `dreamer_note_text.rs`; `review_next` in `body/reads.rs` | 115, and about 35 |
| The declaration and the rows (REWRITE) | 643 | `lib.rs`, `declaration.rs`, `forms.rs` | 190 + 156 + 404 |
| Create and the other writes (REWRITE) | 1,091 | `body/writes.rs`, `body/note.rs`, `body/mod.rs` | 220 + 176 + 169 |
| The reads (REWRITE) | 915 | `body/reads.rs` | 183 |
| A share by link (REWRITE) | 139 | not built (G8) | 0 |
| The filler of `artifacts.kind` (the brief, section 8) | none | `body/fills.rs` | 139 |

Rules of the old files that the spine keeps, beyond `PORTED.md`: a kind is blessed by a person, never by an agent, and
the first registration stands (`kind_contract.rs`); a kind with no row is unknown (`kinds.rs`); a landing named again
writes no second note (the old title reservation is dropped: two notes may carry one title); one pad for each run of one
writer (FIX 9748); a pinned line is the section's floor (FIX 8146); a seal is set once (FIX 2401) and names no one
(FIX 3520); a write answers no words.

## 3. What stays after an erase of a note, and why

- No word of the note, its title or its tags, in any stored row (proved by the scan of every stored row).
- The Gate's row of each recorded read of it (`notes.read_record`): the reader, the moment, and what was asked: the
  note's id and the READER's own reason. It is the Gate's row, keyed by the act; a pack cannot key it under the note
  or delete it in the erase's commit (NOTE-N5).
- The row of a registered kind (`notes.kind`: the kind's name, the name shown to people, its defaults): it hangs on no
  note and holds no note's content.
- Ids of the note in rows of the core's own (receipts, calls), as for every pack.

## 4. What is NOT done, each with its reason

- `notes.share`, `notes.unshare`, the kind `notes.link`: not declared. A share of ONE note cannot be a Grant today
  (a Grant reaches the vault or a place: NOTE-N2); the link's audience is G8.
- `notes.unmask`: not declared. The core names no kind a pack can hear for Secret's ruling on a found value (NOTE-N3).
  The rule is ported and waits in `found_value_restore`, called by nothing.
- The hook `notes.cited_span`: not declared (NOTE-N8). Its rule is `brief_citation::edit_crosses_cited_span`.
- The key `notes.diary.read_review`: not declared; no code could apply it (NOTE-N4).
- The seal of a pad at the end of its try (G89); forks (G37, `document-editing`); a citation beside an edit in one batch (G45).
- The version in a seal's row and in `BriefView::version` is `None` today: a body is given no read at a version
  (`G37-DOOR`). The fields are there and fill by themselves when the door is joined.
- A note as an artifact has ONE version, number 1, its text as it stands: the versions of a document are the core's
  (`G37-DOOR`). For a note whose text changes (a pad) that number names changing bytes: publish only a sealed note.
- No graph edge to each target (`about` is kept in the note's fields and filtered by `notes.list`); no vector index.
- No list of a claim's briefs ("a changed claim finds its briefs"): citations are keyed under their note.
- An override of a note's defaults is set at its birth only (FIX 2418's "who may" then needs no rule).
- The receipt words of the brief (`created`, `sealed`, ...) are not declared: no code ends in one.
- `notes.kind.level`: `writer_only` cuts the lists, the search and the view to the writer; `explicit_only` is given
  only when the kind is named; `relationship` and `vault` differ in nothing here (the place of a note is the call's).
- A kind is a row at the place it was registered at: a reader outside that place does not know it.
- Two machines: the archive mark, a value at a kind's row and a job on the home machine stay on one machine.
- The byte-for-byte check of the port's forms is the real call in a real vault (the board's frame, the artifacts
  pack's `versions` and `units`); `carry`, `file` and `pin` of `artifacts.kind` are built and not called by a test.
- READ LATE AND ONLY BY THEIR COMMENTS (the last minutes of a 90 minute run): the numbered cases of the REWRITE rows in
  `crates/oneiron/src/note/verbs.rs`, `birth.rs`, `saved.rs`, `reads.rs`. Held and asserted: no body length refuses a
  birth (FIX 10345); the text lives in the document alone, never in the row (FIX 7783); a note written as a step's
  result lands in one commit (FIX 1334: the batch); another writer's private note is no source without the read that
  states a reason (FIX 9953); a note whose text is not here reads as a note that is not there, and a read with a
  reason then leaves no record (the old replica read). Not this pack's any more: FIX 3677, 10930, 11964 (forks and
  the history of operations: the core's and `document-editing`'s), FIX 4280 (a room's view: the Gate's view), FIX 6072
  (the author of the first text: Memory's stamp). FIX 22223 (a narrowed writer's note is born where its writer reads)
  is the call's place, which the Gate judged. NOT LOOKED AT: the body of those files beyond the comments, the old test files the brief lists as cases, and of the PORT rows what `PORTED.md` leaves for the spine:
  the brief's sources the viewer reads (FIX 6054, 6310), masked keys for a reader who is not the Owner (FIX 2967), the
  renderer's framing of a long line (FIX 9984), the ruling person's stamp (FIX 10930), the pad's readers' line, the
  board's quoting and shed rank. A next run reads each old file beside its new one and writes each case as a property
  or a door; until then a second reader should expect dropped rules there.
- Three runs of `tools/crate_seconds.sh` with their spread (one was made); a second machine in any test.
- The stand-in: none. This pack has no wire and sends nothing.

## 5. Points for the lead (`id | kind | weight | one line`)

notes-b1 | DESIGN | medium | A hook BEFORE `documents.edit` cannot do the brief's "Rewrite: the same edit on a new fork": a hook writes nothing and a fork is opened by a write. `notes.sealed_head` answers Skip with the fork verbs' names; outcomes declared: Continue, Skip.
notes-b2 | SILENT | medium | An agent's write (`notes.create`, `notes.kind.register`) is held for the Owner's yes before the body runs, with the row "reversible work never asks" in force: the body's refusal (`notes.too_short`) arrives at the tick after his confirm.
notes-b3 | SILENT | light | Memory refuses an agent's note labelled `UserStated` (`memory.source_not_the_writers`): a caller that writes for an agent hands `Generated`. Said in the names.
notes-b4 | SILENT | light | After Memory's `restore` the note is listed and read, and the plain search does not find it (index entries owed).
notes-b5 | CHOICE | light | "Writer only" is this pack's cut on its own reads, by the row's stamp; the core's own reads (`memory.read_row`, `memory.search`) still give the Owner and a member of the place the entity. A private level of Memory's would make it hold everywhere.
notes-b6 | CHOICE | light | The monthly review's cadence is 30 days (a period), where the old review ran once a calendar month.

## 6. The names other packs lean on

`NAMES.md` of this build (in the builder's job folder, published by the lead) holds every form. In short: the kind
`notes.note` (an Entity with a text document in `memory.entity`; its `fields`: `kind`, `tags`, `about`, `run`, and the
note's own overrides); `notes.create` (a brief is the registered kind `brief`), `notes.find`, `notes.list`,
`notes.brief.view` (the read of any note's text), `notes.cite`, `notes.uncite`, `notes.seal`, `notes.archive`,
`notes.restore`, `notes.kind.register`; for the Dreamer `notes.review.next` and `notes.review.record` (in no role
preset: the calling pack asks for both in its own Grant). The entries that fill `board.section` and `artifacts.kind`
are named by the pack name `notes` (the board's `BuildArgs::filler`; the artifacts pack's key `artifacts.kind.fillers`,
entry `"notes.note": notes`).
