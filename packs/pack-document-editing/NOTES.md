# pack-document-editing (the pack `documents`): notes of the first build, its mend run, the run on the text door and the mend of its reading

## The three numbers
- Lines of Rust: 1,835 of code and 1,854 of tests (budget 40,000). The run on the text door took 109 lines of
  code out net (the admission of a change's record, the whole anchor of a citing row and the twins: no caller;
  in: one walk of a read per edit call for the cursors and spans it names) and added the tests of the gate
  through the base host. The old code it stands for: 2,439 lines of
  `crates/oneiron/src/entity_doc/{verbs,forks,pins}.rs` and 922 of `crates/oneiron/src/edit_distance/proposal_text.rs`
  and `proposal_text/receipts.rs` (their tests apart).
- Check after a one-line edit: 3.4 s, 4.6 s, 3.0 s on the far build host of this run (load about 21); 0.42 s to
  1.40 s on the builders' machine in the first build (budget 10 s).
- Tests by `tools/test_change.py` after a warm edit: build 2.9 s to 9.5 s, run 1.2 s to 15.1 s (load 9 to 182),
  53 tests; the eleven tests through the base host run in about 1 s together when the host is quiet.

## What this build is
Every verb is written against the core's own text layer: a line is `document::DocumentId`, a version
`document::Version`, a place `document::TextCursor`; every text is a read of `MemoryCalls::read_at`, every change one
call of `edit`, `fork_at`, `fork_at_and_edit` or `import`. The pack keeps no text, no editor and no second store.

THE GATE'S TEXT DOOR IS JOINED (run J3, landing 126). Through a body in a real vault, on an entity whose kind's owner
admits the documents pack's writers (`KindDecl::writer_admission` naming `documents`), the body reads the text
through the Gate and writes it by the door's moves; on a kind that admits none, every write is refused
`memory.wrong_shape` and the text still reads. A declared rewrite opens its fork WITH its text in one move
(`fork_at_and_edit`). The gate's sentences are told through the base host in `tests/documents/` with the test pack
`pages` (`tests/documents/pages.rs`) as the owner of the page: `pages.page` admits `documents`,
`pages.closed_page` admits none. `src/bench.rs` (below the Gate, the core's real store and text layer through
Memory's own door for a body) stays as the ground of the properties; no sentence is reported passed on it.

## The declaration
It does not change in this run: version 0.1.0 as landed (no verb, kind, key, form, word or file changed), so no
rise and no install of a landed version is owed.

## The gate, sentence by sentence (the brief, section 6), through the base host
| # | Sentence | Through the base host | Need |
|---|---|---|---|
| 1 | Two edits at two anchors both stand; a moved span is still replaced; a gone anchor is detached with its quote | PASSED on one machine: `text_door::sentence_1_two_people_edit_at_two_anchors_a_moved_span_is_still_replaced_and_a_gone_span_is_detached_with_its_quote`; on TWO machines (brief section 9), the edits exchanged: `mend::sentence_1_on_two_machines_two_peoples_edits_meet_and_doced_cursor_marker_a_delete_just_before_a_quote_detaches_until_the_core_cursor_lands`. NOT PASSED: a replace whose quote is unchanged after the other machine deleted only the character just before it (today detached; the test pins that answer) | DOCED-CURSOR, for exactly that clause |
| 2 | Fork, edits on both sides, merge keeps both; one head move names both versions | PASSED: `text_door::sentence_2_and_9_a_merge_keeps_both_sides_one_head_move_names_both_versions_in_the_accepts_one_commit` (the head moves FIRST, the fork opens at the saved version and reads the old base) | none |
| 3 | A rewrite leaves the head; a switch on a moved head is `base_moved`, a merge then works; an unmoved switch moves the head and the undo puts it back once | PASSED for words the text door wrote: `text_door::sentence_3_a_rewrite_leaves_the_head_a_switch_on_a_moved_head_is_base_moved_an_unmoved_switch_is_undone_once`. NOT PASSED: an undo that would put back the old door's text (an entity's first text, as `put_entity` wrote it) is refused `documents.restored_text_sources_not_shown`, nothing written, since the body cannot name the rows those words were written from: `mend::the_undo_that_would_restore_an_entitys_first_text_written_from_a_source_is_refused_and_an_erase_takes_the_words` | DOCED-OP-SOURCES, for exactly that clause |
| 4 | An agent with no `documents.accept`: held, Check-in asks; the opener's own answer refused; one yes merges once; a second yes changes nothing | PART. PASSED: held, one ask, the same asker's answer refused (`checkin.own_ask`), one yes merges once, a second yes changes nothing: `gate::an_agents_accept_is_held_and_check_in_asks_the_agents_own_answer_is_refused_and_one_yes_merges_once`; the body refuses a verdict on an agent's proposal from that agent, and another agent's held accept answered by the Owner merges once: `mend::an_agent_settles_no_proposal_it_opened_another_requester_with_a_reviewers_yes_does_and_a_person_settles_his_own`. NOT PASSED: an answer from ANOTHER member of the opener's run tree; the first words (no power: refused, not held) | DOCED-OPENER-LINEAGE; DOC-POLICY |
| 5 | Close with a fork open and its accept pending; after a reopen and a tick the fork, its text and the ask are there; the yes merges once | PASSED: `gate::close_the_vault_while_an_accept_is_pending_after_a_reopen_and_a_tick_the_fork_its_text_and_the_ask_are_there_and_the_yes_merges_once` | none |
| 6 | A reader who may not read the entity gets nothing: no fork's text, no proposal's reason, no version tree | PASSED: `text_door::sentence_6_a_reader_not_shown_the_entity_gets_no_forks_text_no_reason_and_no_tree` | none |
| 7 | Erase the entity: forks, their documents, proposal rows and head moves go in the erase's own commit | PASSED: `text_door::sentence_7_an_erase_with_the_body_off_takes_forks_their_text_proposals_and_head_moves_in_its_own_commit` (body switched off; the store read right after the erase's commit, every table and the large bytes, before a reopen) | none |
| 8 | Reject and withdraw archive, reopen brings the text back; after a switch the old head is readable at its version; with `documents.diff.wait` 0 a whole text is kept as a rewrite fork | PASSED: `text_door::sentence_8_reject_and_withdraw_archive_reopen_brings_the_text_back_and_a_whole_text_with_no_wait_is_a_rewrite_fork`; the old head at its version in sentence 3's test; an archived fork's version named on the head reads, anchors and forks nothing after a reject and after a withdraw: `mend::a_version_of_another_line_is_not_read_on_the_head_after_a_reject_and_after_a_withdraw`; wait 0 takes the fork before the equal-text shortcut: `mend::with_the_wait_at_zero_a_whole_text_equal_to_its_base_is_still_a_rewrite_fork` ; a head anchor made after the fork opened edits no fork and the fork is not read at its version, while an anchor of the fork's own line and one of its base edit it: `mend::a_head_anchor_taken_after_the_fork_opened_edits_no_fork_and_an_anchor_of_the_forks_own_line_does` | NOT PASSED for one clause: a fork's version whose operation had ALL its characters taken out later still reads on the head; the marker `mend::doced_version_of_line_marker_a_wholly_deleted_fork_version_reads_on_the_head_until_the_core_refuses` pins today's answer and turns with the need. DOCED-VERSION-OF-LINE (the core's read folds any heads; the pack sees no wholly deleted operation, and refusing every head absent from the live read would hide a true old version of the head) |
| 9 | One accept is one commit | PART. PASSED for an accept of one fork: the ONE receipt names the head's new operation (a head of the version after, by its key), the head move's row and the fork's row with its state, and a refused accept leaves the head and stores no head move (sentence 2's test); one answered batch is one commit by the door's own rule (G45). NOT PASSED: "with the process stopped at each step of the commit" (the proofs' host cuts no commit: a need of the proofs' host, in the lead's lines); a proposal of several forks | the proofs' host; DOCED-IMPORT-BATCH |

The four every pack owes: installed and used with no step by hand PASSED (`gate::installed_with_no_step_by_hand_the_body_answers_through_the_gate_and_a_member_holds_no_power_to_settle`:
the Owner's whole text lands); close, reopen and tick with the same result once PASSED (sentence 5); a second reader
who must not see PASSED (sentence 6, the powers in another place; a member without them in the same place, the
install test); an erase reaches everything with the body switched off PASSED (sentence 7). The door on a kind that
admits no writer of this pack's: `text_door::on_a_page_whose_kind_admits_no_documents_writer_the_door_refuses_every_write_and_the_text_still_reads`.

## The mend of the first reading of the door run (run 4, declaration 0.2.0)
- Mended, each with a door test seen to fail first (`tests/documents/mend.rs`): a whole text changes only the runs
  that differ (a shortest edit script bounded at `DIFF_CHANGED_CHARACTERS` changed characters; past it a rewrite
  fork) and a whole text read from a version the head has left is a rewrite fork (reading 7); the zero wait first
  (20, its zero branch); the writer is Memory's proved writer and the source label follows its class (9); a named
  version is checked against its line (8, the pack's half); the undo of an accept writes the words it puts back from
  their rows (`MemoryCalls::sources_of` of each restored operation; refused `documents.restored_text_sources_not_shown`
  when one is not shown) (10); a verdict on a proposal an agent or a machine opened is refused from that same actor
  (`documents.own_proposal`) (11). The same runs serve a rewrite's fork, so no rewrite copies its unchanged text; past the diff's bound the one
  change that writes the base's span again is written from the rows of the words it copies.
- ROWS OF THE LANDED FORM (0.1.0): a proposal row without `opener_class` reads as opened by a writer of UNKNOWN
  class. A verdict on it from another actor is as before; from its own opener it is judged by the class Memory
  proves for that actor NOW (an actor's class is its own: an agent invited as one stays one): the Owner or a person
  settles his own old proposal, an agent or a machine is refused `documents.own_proposal`. (Read as "no human"
  outright, a vault of one person could never settle his own old proposal: a refusal with no way out.) Proved on the form in
  `tests::a_landed_proposal_row_reads_as_of_unknown_class_and_the_install_over_the_landed_version_waits_for_codeh_n4`;
  the install of 0.2.0 over a vault of 0.1.0 is NOT PASSED: CODEH-N4.
- `documents.diff.wait`: 0 is read (a rewrite fork at once); every other value runs the bounded diff (a body has no
  clock, CHOICE[DOCED-8]); the key's milliseconds are not a budget here.
- 21 (the declared undos that are untrue: an all-reject accept, a mixed accept, `write_whole`'s fork) is NOT mended:
  `Undo::Unstated` holds on silence (the guide), so every accept and every whole text would wait for a yes; the
  brief's `ByVerb` stays until DOCED-UNDO-BY-CASE. The true take-backs: a merge or switch, `documents.undo_accept`
  of its head move; a reject verdict, `documents.reopen`; a whole text's fork, `documents.withdraw` (named in its
  answer); a whole text on the head, the inverse edit from its answer.
- 22: the brief carries `documents.withdraw` undone by `documents.reopen` and a Member preset without
  `documents.reopen`: the opener's own take-back of a withdraw is the Admin's or the Owner's. A reopen scoped to the
  opener's own withdrawal needs a power the Gate scopes to a row (need DOCED-OWN-REOPEN); not built.
- 18 (an anchor's frontier known to the target line and above its floor before it authorises an edit, old
  `entity_doc/verbs.rs` 438 to 474): MENDED in part. Each version a call's anchors name is read on the target line
  first (after the anchor's document, before its span): an operation no line holds, or one of an unmerged fork, is
  `documents.not_shown` (`mend::an_anchor_whose_version_the_target_line_does_not_know_authorises_no_edit`). Above the
  line's history floor: the core's (need DOCED-HISTORY-FLOOR).
- OPEN, written down with their old lines, no mend (the numbers are the reading's lines): 16 (sentence 6 at home
  proves only a missing READ power; a caller in place with both verbs and no sight of the entity is not tried); 17
  (the old proposal held forks of several entities and settled the set, old `entity_doc/forks.rs` 438 to 466, 512
  to 522, 610 to 645; the new proposal is of one entity); 19 (a cursor carried past a deleted character, old
  `entity_doc/verbs.rs` 460 to 474: DOCED-CURSOR); 23 (the heard kinds of the brief's "Also declared": operations
  arriving on a settled fork, and the pack's own `documents.fork` Grant for a proposal of stranded operations). Also
  open from 18: the anchor's resolve when its origin is lost answers `documents.not_shown` (old
  `entity_doc/pins.rs` 341 to 367 answered the original anchor).

## The mend of the reading of run 5 (declaration stays 0.2.0)
- MENDED (the pack's half of the old rule, old `entity_doc/verbs.rs` 438 to 474, an origin the line does not know
  fails closed): on a fork, a version whose head stands live on the head and is not of the fork's line (its opening,
  its live read, its base) is `documents.not_shown`, for an edit's anchor and for a read or an anchor at that
  version (`mend::a_head_anchor_taken_after_the_fork_opened_edits_no_fork_and_an_anchor_of_the_forks_own_line_does`,
  seen to fail first). The marker keeps only the core's clause (a wholly deleted fork operation, DOCED-VERSION-OF-LINE).
- MENDED (the cost): a version every head of which the named line holds (its live read; for a fork also its opening
  and its base) reads no other line (`bench::on_the_bench_a_head_version_read_with_three_unrelated_forks_open_reads_no_fork`:
  0 fork reads, 3 before). THE COST THAT STAYS: a version the line does not hold (an old version of the line, or
  one of another line) still reads each unmerged fork whole, with its base: forks times text, against the old
  resolve's one cursor look-up (old `entity_doc/verbs.rs` 460). It ends when the core's `read_at` checks the line
  (DOCED-VERSION-OF-LINE): then the scan is deleted. The skip the reading named (no read of a fork whose opening is
  not among the version's heads) is not built: a version `documents.edit` answers on a fork names that edit, not the
  opening, so the skip would show an archived fork's version on the head again.

## The old code, row by row (lines, tests apart)
| Row of the brief | Old | New |
|---|---|---|
| PORT the anchored edit verbs, `entity_doc/verbs.rs` | 616 | `anchored_edit.rs` 210, `body/edit.rs` 165 |
| PORT merge, switch, reject, `entity_doc/forks.rs` lines 368 to 474 and 680 to 791 | 219 | `fork_settlement.rs` 116, `body/forks.rs` 272 |
| PORT resolving an anchor, `entity_doc/pins.rs` lines 35 to 62, 244 to 376, 476 to 480 | 166 | `anchor_resolution.rs` 66, `body/read.rs` 79 |
| REWRITE the declaration, the kinds and the fork's life, `forks.rs` lines 1 to 124, `tables.rs` | 164 | `lib.rs` 170, `declaration.rs` 109, `forms.rs` 426, `body/mod.rs` 269 |
| REWRITE recorded edits of a proposal's text, `edit_distance/proposal_text.rs`, `proposal_text/receipts.rs` | 922 | `receipt_admission.rs` 21 (`class_of_writer`); the admission of a record, the earliest opening and the attribution of a change are NOT in the crate until DOCED-WRITER (below) |
| DROP the body's own check of standing; erasing an actor from the rows; the pin tables and the purge door | 1,011 | 0 |

The numbered fixes of the kept files, and where each stands:
- `verbs.rs`: FIX 1227 (a text that says nothing new: `anchored_edit`, the bench); FIX 7790 (an operation names
  the rows its writer read: `EditArgs::sources`, the bench); FIX 9848 (the edits of one call land as one or not at
  all: the bench, with the rule the one read needs, `anchored_edit::EarlierEditsOfTheCall`: a later edit whose
  anchor an earlier edit of the call changed, by taking part of it out or by putting text inside a replaced span,
  rolls the set back); FIX 10930 (the writer's stamp: the core's writer of an
  operation; the admission rule in `receipt_admission`); FIX 9846 (a shared vault's role and scope) and the use
  restriction: judged by the Gate before the body runs; FIX 2371 and FIX 2936 (a secret's handle in a text, the
  masked reader's anchor): the core's custody, not carried.
- `forks.rs`: FIX 8822 and FIX 9844 (no count bounds a proposal: none here); line 617 (a fork joins a proposal of
  its own opener's that is not closed: `open_fork`, the bench); FIX 10931 (the opener's lineage settles nothing)
  and CK-2: Check-in's, proved through the base host (`checkin.own_ask`); FIX 3520 (an erased actor) and
  FIX 11965 (token uses): the core's erase; FIX 5132 (a switched head reaches the other machines after the commit):
  the Replica's; FIX 11967 (the delta receipt of a rework): the pack `correction-record`'s row.
- `pins.rs`: FIX 853 (an anchor is sealed by its quote and hash: `sealed` in `body/edit.rs`, the bench; that its
  version and cursors decode is the form's; the whole anchor of a CITING row has no caller: no row here stores an
  anchor); FIX 3464 (a version holds the anchor's operations: the core's read at a version, and the anchor's quote
  stood at its own version, asked by `documents.anchor`'s resolve through the Gate, as the old pin's install asked
  it, old `pins.rs` line 264; an edit, as the old verb did, old `verbs.rs` line 594, compares the live span only;
  the twins of two histories: no caller); FIX 3520, 3552, 4247, 11535 (the pin tables, the
  purge door, pins carried between machines): DROP rows, the Store's.
- `proposal_text.rs`, `receipts.rs`: FIX 9810 and FIX 10930 (`receipt_admission`). FIX 10930, 10933 and 11350 (the
  attribution of a change) and the earliest opening wait for DOCED-WRITER, out of the crate. FIX 6479 (cutting a receipted commit message)
  is not carried: a stamp is the operation's own, no longer a spelling in a message. The admission rule
  (`admit_record`) left the crate in the run on the text door: no caller until DOCED-WRITER.

## Choices built and marked
- `CHOICE[DOCED-1]` a rewrite is a fork, never refused because someone is typing. `CHOICE[DOCED-2]` one pack for
  anchors and forks. `CHOICE[DOCED-3]` a pending proposal is a held `documents.accept`; no table of bundles.
  `CHOICE[DOCED-4]` a reject archives. `CHOICE[DOCED-6]` an accept is undone once. `CHOICE[DOCED-7]`
  `documents.reopen` is a declared verb. `CHOICE[DOCED-8]` of `documents.diff.wait` only 0 is read: the one change
  of a whole text is found in two passes and always finishes; a body has no clock.
- `CHOICE[DOCED-9]` (against the brief) the three kinds are tables of the pack's own read by the readers of their
  sources (`ReaderRule::ReadersOfSources`), each row written from its entity: the entity's kind is another pack's,
  so no `erased_with` of this pack can name these rows; a row that names the entity as its source is cut by the
  view and goes with the entity's erase.
  That reach is the core's erase of rows by their source: sentence 7's test will assert the three tables empty
  under the entity after its erase, in the erase's own commit.
- `CHOICE[DOCED-10]` (against the brief) the undo of `documents.undo_accept` is `documents.edit`: the undo is one
  change that makes the head read as before, the fork's operations stay in the head, and a second accept of the
  same fork would bring nothing in. `CHOICE[DOCED-11]` the undo of `documents.reopen` is `documents.withdraw`, as
  the brief names it: the fork's row keeps who reopened it and the state it had (`ForkRow::reopened`), and a
  withdraw by that caller archives the fork again in exactly that state; the next settlement ends it.
- `CHOICE[DOCED-12]` the brief's "Also declared" names a `hears` for operations on a document that is no longer
  the head and a Grant the pack asks for itself (`documents.fork`): neither is declared. Nothing strands in the
  core's text layer (an operation made on an older version lands beside the later ones), a declared `hears` wakes
  nothing today (G2), and with nothing heard the pack opens no proposal of its own.
- The role presets are the brief's: `documents.write_whole` is in neither (the Owner holds it; a Grant gives it).
- A fork is always of the entity's HEAD (`ForkArgs::entity`): an accept brings it back into the line it left.
- The verbs act at the call's place (the brief says "place from the input"): a caller calls at the entity's place.

## What stays after an erase, and why
By design nothing of the pack's: the rows of `documents.fork`, `documents.proposal` (with the reason, words of a
person's) and `documents.head_move` are each written with the entity as their source, and a fork's text is
operations of the entity's own document, which the core's erase takes with every line. A write answers ids,
versions and states (a version names operations by their hashes, no word); `documents.edit` answers the text it
took out and is declared `answer_not_kept`. PROVED through the Gate (sentence 7). Known to stay: the core's own
receipt lines and erase marks keep the KEYS of the erased rows (ids, no word); and the id of a
fork's opener in the fork's and the proposal's row, and of the one who reopened it in the fork's row until its
next settlement, after an erase of that PERSON (an id, no word; the rows go with their entity).
A copy of historic words (the undo of an accept, a rewrite past the diff's bound) is written from the rows the
copied words were written from, or not written at all: a restored character whose operation row the act is not
given, or one of whose sources is not shown, refuses the write. PROVED with the store scanned at the erase's own
commit, every table and the large bytes (`mend::the_undo_of_an_accept_copies_no_unsourced_words_...`, and for an
entity's first text written from a source `mend::the_undo_that_would_restore_an_entitys_first_text_...` and
`mend::a_rewrite_past_the_diffs_bound_that_copies_a_first_text_...`).

## What is NOT done, each with its reason
- `EDITS_IN_ONE_CALL` (4,096) is a bound of THIS pack (the builders' rule: a ceiling in code on every size a caller
  chooses), not of the old verb, which applied any count (old `entity_doc/verbs.rs` 110 to 120, FIX 9848); the
  brief asked for none. One open line for the lead (LEAD.md): keep it, or rule it away.
- The undo of an accept, and a rewrite past the diff's bound, that would copy words of the old door (an entity's
  first text) are refused until DOCED-OP-SOURCES: the body cannot name that operation's sources.
- Sentence 4's first words (DOC-POLICY) and sentence 9 for a proposal of several forks (DOCED-IMPORT-BATCH): the
  table above.
- The choice "accept or fork" for a caller with no power over the head, and the hold of an accept by a caller with
  no power: the core's document policy. Today such a call is refused.
- Hearing operations that arrive for a document that is no longer the head (the brief, "also declared"): not
  declared. In the core's text layer an edit made on an older version lands beside the later ones and one fold
  joins them; nothing strands.
- Who wrote each change of a fork (`documents.read`, a fork against the head): DOCED-WRITER. Of the proposal's
  text only `class_of_writer` is in the crate; the admission of a change's record (old lines 71 to 150, FIX 9810,
  FIX 10930), the earliest opening and the attribution of a change come back with that need.
- An insert after an anchor whose last character was taken out is detached (DOCED-CURSOR); the old cursors stood
  where they stood.
- An accept that brings MORE THAN ONE fork into the head: refused `documents.one_fork_in_an_accept`, nothing
  recorded (DOCED-IMPORT-BATCH). The plan walks any number of forks in order (`fork_settlement::plan_accept`, a
  property); the body lets one import through. The old rule this narrows: the forks of one proposal settle together
  (old `forks.rs` lines 438 to 474). PACK.md names the limit (since the landed tree); Check-in's ask carries no
  text a pack writes (it shows the class, the effect and the rows the call binds), so a holder can still say yes
  to an accept that is then refused: DOCED-ASK-LINE.
- The declared undo of `documents.accept` is `documents.undo_accept`, also for an accept whose verdicts are all
  rejects, whose true undo is `documents.reopen` of each fork; and `documents.write_whole` declares
  `documents.edit` for both branches, while its rewrite fork is taken back by `documents.withdraw` (the answer
  names it). An undo that follows the answer's case: DOCED-UNDO-BY-CASE.
- Where a whole text landed when the head had moved since the version it was written on
  (`WholeWritten::MergedIntoHead::landed` is `None`): DOCED-LANDED. The cursors of `Edited::landed`: the same need.
- The answer of `documents.undo_accept` carries no span for ITS declared undo (`documents.edit`): the inverse is
  made from the undo's head move (`before`: the accepted version, `after`), read at both.
- A refused or lapsed ask reaches no body (G170): the fork of a refused accept stays open; a person rejects it.
  Live typing as one receipt (G190) and when a document is indexed again (G192): can wait, as the brief says.
- Two machines: no test.
- The change that undoes an accept is stamped as its caller's text.

## The names other packs lean on (`src/forms.rs` holds every form; postcard, fields in order)
- The anchor, a VALUE a citing pack stores in its own row:
  `Anchor { document: DocumentId, version: Version, from: TextCursor, to: TextCursor, quote: String, quote_hash: [u8; 32] }`
  (the core's `core_pack_api::document` types; `quote_hash` is the BLAKE3 of the quote's bytes). Make it with
  `documents.anchor` (`AnchorArgs::Make`).
- A fork's reference is its line: `DocumentId { entity, fork: Some(<the operation that opened it>) }`.
- `documents.edit` (`EditArgs { document, edits: Vec<AnchoredEdit>, sources: Vec<RowKey> }` to
  `Edited { document, before, after, taken_out, said_new, landed: Vec<Option<Span>> }`, `Span { start: u32, end: u32 }`
  the characters of the text at `after`), `documents.write_whole` (`WriteWholeArgs { entity, base, text, proposal,
  reason, sources }` to `WholeWritten::{SaysNothingNew, MergedIntoHead { before, after, took: Span, landed:
  Option<Span>, runs: Vec<RunWritten> }, RewriteFork { fork: Forked, taken_back_by: Name }}`), `documents.fork` (`ForkArgs { entity, at,
  proposal, reason }` to `Forked { fork, base, proposal }`), `documents.rewrite` (`RewriteArgs` to `Forked`),
  `documents.accept` (`AcceptArgs` to `Settled`), `documents.undo_accept`, `documents.reject`,
  `documents.withdraw`, `documents.reopen` (`ForkRef` to `Settled`), `documents.read` (`ReadArgs` to
  `DocumentSeen`), `documents.anchor` (`AnchorArgs` to `AnchorSeen`).
- Kinds: `documents.fork`, `documents.proposal`, `documents.head_move` (read through `documents.read`, `Tree`).
- Keys, both NORMAL: `documents.diff.wait` (Int, 2000), `documents.review.each_fork` (Bool, off).
- Hook points another pack binds: Before `documents.edit` (`HookPoint::args` are `EditArgs`) and Before
  `documents.write_whole` (`WriteWholeArgs`). This pack declares no hook.
- No outside service, no request, no port, no job: no stand-in of a provider. The test pack `pages` owns an
  entity with a text document, as the pack of notes does.
- Since 0.2.0 (run 4): `documents.write_whole` with a `base` the head has left answers `RewriteFork` (never a merge
  by replacement); `MergedIntoHead.landed` is always given; `took` and `landed` span every changed run. Error words
  added: `documents.own_proposal`, `documents.restored_text_sources_not_shown`, `documents.undo_too_large`. The
  stored `ProposalRow` gains `opener_class: Option<WriterClass>` (default, skipped when `None`). A version named
  on a line that names an operation of an unmerged fork is `documents.not_shown`.
- Since run 5 (still 0.2.0, one rise since the landing): `MergedIntoHead` gains `runs: Vec<RunWritten>` (the last
  field; `RunWritten { took: Span, landed: Span }`, one per changed run, in order): the inverse is one edit per run
  in one `documents.edit` call; the bounding `took`/`landed` is said to be no undo. A copy of historic words (the
  undo of an accept, a rewrite past the diff's bound) whose operation row the act is not given (the old door's
  edits: an entity's first text) is refused `documents.restored_text_sources_not_shown` (need DOCED-OP-SOURCES).

## Counted
Files opened outside this folder: about 40 in the workspace (the contract, the rows, Memory's door and its tests,
the Gate's door, the set-up of `proofs-host`, four packs' tests as examples, the guide), 5 files of the old code
and 2 of the trial pack.

## Five-Loss Guard List (break-to-prove)

One line per guarantee: the loss it stands against (strictly one of five: secret leaves, read/write beyond grant, cash leaves, sole-copy data lost, owner locked out), the guarantee, its guard test, and the smallest one-line break of the product that undoes it. Run `python3 tools/check_guards.py pack-document-editing --repeats 3` from the workspace root. The original undo break was made alone on 2026-12-23 in a throwaway copy and turned its guard red 3 times of 3; the clean tree was green.

- **sole-copy data lost**: undoing an accept copies back only words whose source rows this act is shown, so the copy still goes with an erase of its source. Guard: `tests/documents/main.rs::mend::undo_accept_refuses_when_a_restored_source_is_not_shown_and_erase_leaves_no_copy`. Break: in `src/body/forks.rs`, `sources_of_words`, `Some(of) if of.not_shown > 0 => return Err(not_named()),` becomes `Some(of) if false && of.not_shown > 0 => return Err(not_named()),`.
- **sole-copy data lost**: A settled fork stops a proposal before that fork or any later fork is imported. Guard: `fork_settlement::tests::one_stale_fork_or_one_refused_import_refuses_the_whole_set_and_nothing_after_it_is_planned`. Break: in `src/fork_settlement.rs`, `plan_fork_settlement`, `if !fork_is_pending {` becomes `if false && !fork_is_pending {`.
- **read/write beyond grant**: An anchor on another document cannot place an edit on this one even at matching offsets. Guard: `anchored_edit::tests::an_anchor_of_another_document_or_a_drifted_span_is_refused_before_the_quote`. Break: in `src/anchored_edit.rs`, `plan_anchored_edit`, `if anchor_entity != entity {` becomes `if false && anchor_entity != entity {`.
