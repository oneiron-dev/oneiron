# pack-document-editing (the pack `documents`): notes of the first build and of its mend run

## The three numbers (on the builders' machine, shared and loaded)
- Lines of Rust: 1,944 of code and 1,350 of tests (3,294 in all; budget 40,000; the mend run added 102 of code
  net, after 92 left with the two modules no verb reached). The old code it stands for: 2,439
  lines of `crates/oneiron/src/entity_doc/{verbs,forks,pins}.rs` and 922 of
  `crates/oneiron/src/edit_distance/proposal_text.rs` and `proposal_text/receipts.rs` (their tests apart).
- Check after a one-line edit (`tools/crate_seconds.sh`, three runs, each the median of three checks): 0.42 s,
  1.40 s, 1.10 s (budget 10 s); the load of the machine stood between 53 and 137 through the runs.
- Tests, build and run, by the same tool: 6.80 s, 17.32 s, 17.21 s. By `tools/test_change.py` after a warm edit:
  1.6 s on the quietest run, 50 tests; the three tests through the base host run 0.5 s together when the machine
  is quiet and took 3 s to 52 s when its load was above 100.

## What this build is
Every verb is written against the core's own text layer: a line is `document::DocumentId`, a version
`document::Version`, a place `document::TextCursor`; every text is a read of `MemoryCalls::read_at`, every change one
call of `edit`, `fork_at` or `import`. The pack keeps no text, no editor and no second store.

THE GATE'S DOOR TO THE TEXT LAYER IS NOT JOINED (need G37-DOOR). Through a body in a real vault today:
- `read_at` answers nothing (the contract's default), so every verb that reads a text ends in
  `documents.not_shown` ("the core's text layer gives this act no read of that document at that version");
- `edit`, `fork_at` and `import` are the contract's defaults and would answer `memory.move_not_made`; no verb
  reaches them, because each reads the text first.
So no version is read and no fork is opened through the base host yet, and no sentence of the gate that needs a
text or a fork's row can pass. What is proved today is in two places:
1. `tests/documents/` (through the base host, a rooted vault): what the Gate does BEFORE the body's text calls.
2. `src/bench.rs` (below the Gate): the body on the core's real store and real text layer, through Memory's own
   door for a pack's body (`core_memory::narrowed::ScopedMemory`), each answered batch applied whole. Not a
   stand-in: every read, cursor, fork and import there is the core's. It proves the body's rules; it does not
   prove the Gate (who may call, the hold, the view's cut of the pack's rows, the erase, the commit's steps).

## The gate, sentence by sentence (the brief, section 6)
| # | Sentence | Through the base host | Need | On the bench (below the Gate) |
|---|---|---|---|---|
| 1 | Two edits at two anchors both stand; a moved span is still replaced; a gone anchor is detached with its quote | NOT PASSED | G37-DOOR, DOCED-KIND | `on_the_bench_two_edits_at_two_anchors_both_stand_a_moved_span_is_still_replaced_and_a_gone_span_is_detached`; as a property over the core's cursors, `on_the_bench_an_anchor_follows_its_span_through_an_edit_beside_it_and_is_detached_by_one_inside_it` |
| 2 | Fork, edits on both sides, merge keeps both; one head move names both versions | NOT PASSED | G37-DOOR, G45, DOCED-KIND | `on_the_bench_a_merge_keeps_the_forks_edits_and_the_heads_later_edits_and_one_head_move_names_both_versions`; two forks one after the other, each head move with its true versions: `on_the_bench_an_accept_brings_one_fork_in_and_forks_accepted_one_by_one_chain_their_head_moves_and_undo_one` |
| 3 | A rewrite leaves the head; a switch on a moved head is `base_moved`, a merge then works; an unmoved switch moves the head and the undo puts it back once | NOT PASSED | G37-DOOR; the rewrite's fork also DOCED-FORK-TEXT | `on_the_bench_a_switch_on_a_moved_head_is_base_moved_a_merge_then_works_and_an_unmoved_switch_is_undone_once` (a fork opened and then edited; a rewrite in one act cannot be made on the core as it is) |
| 4 | An agent with no `documents.accept`: held, Check-in asks; the opener's own answer refused; one yes merges once; a second yes changes nothing | NOT PASSED as a whole. PASSED as far as the Gate goes before the merge: `an_agents_accept_is_held_and_check_in_asks_the_agents_own_answer_is_refused_and_one_yes_runs_it_once` (the second yes is SENT: the same yes again is the first call's kept answer, another yes is refused `checkin.already_settled`, and no accept runs after either) | DOC-POLICY (with NO power the call is refused `grant.missing_power`, not held; the test gives the agent the power, and an agent's write is held); the merge: G37-DOOR | `on_the_bench_two_settlements_made_from_one_reading_do_not_both_land` (one settlement for each fork) |
| 5 | Close with a fork open and its accept pending; after a reopen and a tick the fork, its text and the ask are there; the yes merges once | NOT PASSED as a whole. PASSED for the ask and the one run: `close_the_vault_while_an_accept_is_pending_after_a_reopen_and_a_tick_the_ask_is_there_and_the_yes_runs_it_once` | G37-DOOR (the fork and its text) | none |
| 6 | A reader who may not read the entity gets nothing: no fork's text, no proposal's reason, no version tree | NOT PASSED (nobody is given a text through the Gate yet: a test would pass for the wrong reason, so there is none) | G37-DOOR | `on_the_bench_a_reader_the_core_does_not_show_the_entity_gets_no_text_no_tree_and_no_anchor` (the texts; the cut of the pack's rows is the Gate's view) |
| 7 | Erase the entity: forks, their documents, proposal rows and head moves go in the erase's commit | NOT PASSED (no row of the pack's can be stored through the Gate yet) | G37-DOOR | none |
| 8 | Reject and withdraw archive, reopen brings the text back; after a switch the old head is readable at its version; with `documents.diff.wait` 0 a whole text is kept as a rewrite fork | NOT PASSED | G37-DOOR; the last clause DOCED-FORK-TEXT | `on_the_bench_reject_and_withdraw_archive_the_fork_and_reopen_brings_its_text_back`; the old head at its version in the test of sentence 3 |
| 9 | One accept is one commit | NOT PASSED | G37-DOOR, G45; for a proposal of several forks also DOCED-IMPORT-BATCH | the body answers ONE batch for an accept (the import, the head move's row, the fork's row); a proposal settles in one batch with one fork brought in and the others rejected (`on_the_bench_the_forks_of_one_proposal_settle_together_and_each_fork_asks_a_verdict_for_each`), and a second fork brought in is refused by name, nothing recorded (`on_the_bench_an_accept_brings_one_fork_in_and_forks_accepted_one_by_one_chain_their_head_moves_and_undo_one`) |

The four every pack owes:
- Installed and used with no step by hand: the install and the body's reach PASSED
  (`installed_with_no_step_by_hand_the_body_answers_through_the_gate_and_a_member_holds_no_power_to_settle`); a
  text read through the Gate NOT PASSED (G37-DOOR).
- Close, reopen and tick with the same result once: PASSED for the pending accept (sentence 5's test); a fork
  across a close NOT PASSED (G37-DOOR).
- A second reader who must not see: without the power in the same place PASSED (the same test: a member's
  accept, reject and reopen end in `grant.missing_power`); in another place with the power NOT PASSED (G37-DOOR).
- An erase reaches everything with the body switched off: NOT PASSED (G37-DOOR).

When the door is joined, the gate's tests are the bench's cases told through `vault.owner` and `vault.call_as`
with the test pack `pages` (`tests/documents/pages.rs`) as the entity's owner; the helper
`the_accept_ran_once_up_to_the_merge` marks the place where "ran once" becomes "merged once".

## The old code, row by row (lines, tests apart)
| Row of the brief | Old | New |
|---|---|---|
| PORT the anchored edit verbs, `entity_doc/verbs.rs` | 616 | `anchored_edit.rs` 210, `body/edit.rs` 165 |
| PORT merge, switch, reject, `entity_doc/forks.rs` lines 368 to 474 and 680 to 791 | 219 | `fork_settlement.rs` 116, `body/forks.rs` 272 |
| PORT resolving an anchor, `entity_doc/pins.rs` lines 35 to 62, 244 to 376, 476 to 480 | 166 | `anchor_resolution.rs` 66, `body/read.rs` 79 |
| REWRITE the declaration, the kinds and the fork's life, `forks.rs` lines 1 to 124, `tables.rs` | 164 | `lib.rs` 170, `declaration.rs` 109, `forms.rs` 426, `body/mod.rs` 269 |
| REWRITE recorded edits of a proposal's text, `edit_distance/proposal_text.rs`, `proposal_text/receipts.rs` | 922 | `receipt_admission.rs` 60; the earliest opening and the attribution of a change are NOT in the crate until DOCED-WRITER (below) |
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
  version and cursors decode is the form's); FIX 3464 (a version holds the anchor's operations: the core's read at
  a version, the bench's resolve at the anchor's own version); FIX 3520, 3552, 4247, 11535 (the pin tables, the
  purge door, pins carried between machines): DROP rows, the Store's.
- `proposal_text.rs`, `receipts.rs`: FIX 9810 and FIX 10930 (`receipt_admission`). FIX 10930, 10933 and 11350 (the
  attribution of a change) and the earliest opening wait for DOCED-WRITER, out of the crate. FIX 6479 (cutting a receipted commit message)
  is not carried: a stamp is the operation's own, no longer a spelling in a message.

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
took out and is declared `answer_not_kept`. NOT PROVED through the Gate (sentence 7). Known to stay: the id of a
fork's opener in the fork's and the proposal's row, and of the one who reopened it in the fork's row until its
next settlement, after an erase of that PERSON (an id, no word; the rows go with their entity).

## What is NOT done, each with its reason
- Every sentence of the gate as a whole: the table above.
- `documents.rewrite`, and `documents.write_whole` with `documents.diff.wait` 0: the calls are written (the
  fork, then one change on it, one batch) and the core refuses the change on a fork the same batch opens
  (DOCED-FORK-TEXT). No test.
- The choice "accept or fork" for a caller with no power over the head, and the hold of an accept by a caller with
  no power: the core's document policy. Today such a call is refused.
- Hearing operations that arrive for a document that is no longer the head (the brief, "also declared"): not
  declared. In the core's text layer an edit made on an older version lands beside the later ones and one fold
  joins them; nothing strands.
- Who wrote each change of a fork (`documents.read`, a fork against the head): DOCED-WRITER. Of the proposal's
  text, `receipt_admission` is in the crate (the class of a writer's own text, `class_of_writer`, is called; its
  admission rule waits for the same need).
- An insert after an anchor whose last character was taken out is detached (DOCED-CURSOR); the old cursors stood
  where they stood.
- An accept that brings MORE THAN ONE fork into the head: refused `documents.one_fork_in_an_accept`, nothing
  recorded (DOCED-IMPORT-BATCH: the core's import reads the head from the act's view, so a second import of one
  batch would not see the first). The plan itself walks any number of forks in order on the head as the accept
  moves it (`fork_settlement::plan_accept`, a property); the body lets one import through. A proposal's forks are
  accepted one by one, or one is brought in and the others rejected in one batch. The old rule this narrows: the
  forks of one proposal settle together (old `forks.rs` lines 438 to 474).
- The limit of `documents.write_whole`'s declared undo (`documents.edit`): it is the undo of the branch that
  writes the head; a text kept as a rewrite fork is taken back by `documents.withdraw`, which that answer names.
- Where a whole text landed when the head had moved since the version it was written on
  (`WholeWritten::MergedIntoHead::landed` is `None`): DOCED-LANDED. `Edited::landed` and the spans of a whole text
  are character spans at a pinned version, which `documents.anchor` turns into the core's cursors; the cursors
  themselves are not answered (the same need).
- The declared undo of `documents.accept` (`documents.undo_accept`) is of its head move: a fork that an accept of
  a proposal REJECTED is opened again by `documents.reopen` (the answer gives each fork's state and no verb's name).
- The answer of `documents.undo_accept` carries no span for ITS declared undo (`documents.edit`): the inverse is
  made from the undo's head move (`before`: the accepted version, `after`), read at both.
- The two ports with no caller are out of the crate until DOCED-WRITER: the earliest opening (old
  `crates/oneiron/src/edit_distance/proposal_text.rs` lines 308 to 317 and 485 to 531) and the attribution of a
  change (the same file, lines 364 to 381 and 411 to 439).
- A refused or lapsed ask reaches no body (G170): the fork of a refused accept stays open; a person rejects it.
  Live typing as one receipt (G190) and when a document is indexed again (G192): can wait, as the brief says.
- No call of this pack ends DONE through the Gate yet (each reads a text first). So the answer's word
  (`ends_in`), the expectation each put carries on its row, and the Gate's commit check of the pack's rows are
  exercised on the bench only; a next run proves them through the base host first.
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
  Option<Span> }, RewriteFork { fork: Forked, taken_back_by: Name }}`), `documents.fork` (`ForkArgs { entity, at,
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

## Counted
Files opened outside this folder: about 40 in the workspace (the contract, the rows, Memory's door and its tests,
the Gate's door, the set-up of `proofs-host`, four packs' tests as examples, the guide), 5 files of the old code
and 2 of the trial pack.
