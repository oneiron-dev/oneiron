# pack-claim-extraction (`extract`): notes of the first build and of the first, second, third and fourth mend runs

The fourth mend run (the closing reading's two MED lines on the owed list's recheck): the pack's tests pass, 86
(57 in the crate, 29 through the base host). A turn whose only message is erased leaves no owed row (the reading's
LOW line on owed.rs:221): `saved_tags::an_erase_of_the_only_message_of_a_turn_leaves_no_owed_row_of_it`. Its numbers below the third run's still stand as measured then.

Three numbers, on the builders' machine (shared with other builders; the median of three), at the third mend run's
last code commit (1d448655): `cargo check -p pack-claim-extraction` after a one-line edit 0.57 s; the pack's tests
4.24 s, build and run (83 tests: 56 in the crate, 27 through the base host); 8,705 lines of Rust in the crate. The
third mend run added 211 lines of code and removed 63, and added 129 lines of tests and removed 19. (The second mend
run: check 0.80 s, tests 6.72 s, 8,447 lines; the first mend run: check 0.59 s, tests 4.20 s, 7,929 lines; the
first build: check 0.73 s, tests 6.07 s, 7,998 lines.) The second mend run added 323 lines of code and removed 145
(net 178), and added 394 lines of tests and removed 54 (one new test file, `tests/claim_extraction/tagger.rs`).

The pack reads someone's own words and answers candidates (subject, predicate, value, confidence), each bound by
code to its passage and EVERY quote it cites, each found exactly once; it stores no candidate and changes no belief.
It keeps the list of what is owed a reading (`extract.owed`) and the questions a landed claim would answer
(`extract.hint`). Design: the pack map, "Pack claim-extraction"; brief: `claim-extraction`.

## The gate, sentence by sentence (brief, section 6), through the base host with the set-up of `proofs-host`

| # | result | test (in `tests/claim_extraction/`) and EXACTLY what its door proves |
|---|---|---|
| 1 | IN PART (CHANGED, fac1a494): no door on the real `talk` | `saved_tags::seam_on_the_stand_in_talk_extract_candidates_over_a_turn_with_saved_tags_returns_candidates_each_with_its_passage_and_a_quote_found_exactly_once` is a SEAM test on the stand-in `talk` (one message, the turn's place and writer): against the landed `tagging`, the tags made by the armed tagger through `model-routing`'s slot (CHANGED, 75ac0bdf: no held tags); the quote's offsets bound by code; a quote twice left out (`QuoteTwice`); bytes past the form refused `extract.input_unreadable`; a moved source reads nothing; a room's turn gives a candidate naming the room. It passes when a door runs on the real `talk` |
| 2 | PASSED for notes and the caller's own turns; the counterparty half NOT PASSED: NAMES-GAP[talk] | `saved_tags::words_of_the_system_a_tool_or_injected_text_give_no_candidate_a_counterpartys_words_are_not_admitted_and_extract_speakers_is_changed_by_the_owner_only`: `extract.speakers` is not set by default, so system, tool, injected and counterparty turns are read, and each candidate keeps that its speaker is not proved; once the Owner names speakers (`person`, `agent`, `counterparty`) those turns give none; a member given the core's `setting.set` sets a normal key, and her set of the risky key is refused by its exact word `setting.risky_needs_owner` (CHANGED, fac1a494) and leaves no entry in `setting.change`; the Owner's change stands and is in force. Who spoke is read from PROOF: `saved_tags::a_turn_a_connector_writes_under_the_persons_side_gives_no_candidate_as_the_persons_own_words`; a note's provenance (CHANGED, de340a93): `gate::a_note_the_owner_writes_as_a_tools_output_or_as_an_import_is_not_his_own_words` (the Owner's notes put as a tool's output and as an import by `memory.put_record`: `SpeakerNotAdmitted`); a turn whose list names a message of another turn: `saved_tags::a_turn_whose_list_names_a_message_of_another_turn_gives_nothing_and_says_so` (`NotOfTheTurn`, no span) |
| 3 | PASSED, in part | `gate::after_content_lands_and_a_tick_extract_owed_lists_the_span_with_its_score` and `gate::a_turn_that_arrives_late_from_another_machine_with_an_older_time_is_listed`. NOT proved by a door: that a summary and a diary entry are not listed (by construction: the pack hears `notes.note`, `talk.turn` and `talk.message` by name) |
| 4 | PASSED (CHANGED, 1d448655; the fourth mend run adds the owed list's recheck: `saved_tags::an_edit_through_the_cores_edit_document_before_the_mark_is_scored_again_and_then_marked`, `tests::the_recheck_looks_at_every_owed_row_in_turn_and_reads_a_bounded_number_a_stretch`) | `gate::after_a_close_a_reopen_and_a_tick_a_span_scored_twice_has_one_row_and_the_floor_skips_it_and_lowering_it_makes_it_owed_again`: one row after close, reopen and tick; THE NEXT STRETCH AFTER THE REOPEN, by EVERY receipt of `extract.sweep` (not only those ending in `extract.scored`, which a stretch played again over unchanged rows would not leave): the ticks after the reopen leave none at all, the machine's arming of the job included (the stretch heard before is not played again), and a note written after it is scored by exactly one act of the pack's own; floor 1000 skips and lists, floor 0 makes it owed; the read mark and its reopen; pages best first |
| 5 | NOT PASSED: NAMES[memory-consolidation] | `consolidate.settle` is not built: the two hooks are declared and enqueue nothing |
| 6 | IN PART (CHANGED, fac1a494) | `gate::an_erase_of_the_claim_takes_its_hints_out_of_the_word_index_in_the_same_commit_and_an_erase_of_the_content_removes_its_owed_row`: with the body off, after the erases the core's search finds nothing and a scan of every stored row holds no word of the hint or the note; the owed row is gone. NOT proved: that the index entries go IN THE ERASE'S OWN COMMIT (the erase ticks eight times before the scan). An erase of ONE MESSAGE takes the owed row scored from it (CHANGED, 4653fb10): `saved_tags::an_erase_of_a_message_takes_the_owed_row_scored_from_it_with_the_pack_switched_off`; and with the pack on, the turn's OTHER message is owed again and nothing of the erased one is left in the pack's rows (CHANGED, a4f77739): `saved_tags::an_erase_of_one_message_of_a_turn_leaves_its_other_message_owed_and_nothing_of_the_erased_one` (one owed row of the turn, scored from the message left; the erased message's tie row gone; no row of `extract.owed` or `extract.turn_of` holds its key) |
| 7 | PASSED, in part (CHANGED, fac1a494) | `gate::a_reader_who_may_not_read_a_passage_gets_no_candidate_from_it`: a member elsewhere gets no span and `NotShown`; a member WITH the extraction power at the SAME place is not shown the Owner's sealed note: no candidate (`NotShown`). ITS OWED HALF IS UNPROVED (CHANGED, third mend run): no owed row is made of a sealed note at all, because the pack's own job is not shown it either, so "no span or feature of it" cannot fail; it needs a row the pack's job sees and the reader does not (a reader with a lower sight floor than the row's level); a person with no power is refused `grant.missing_power`. NOT proved: a hidden message of a visible turn; its door needs a stand-in `talk` post that writes one message above the turn's level (the stand-in writes a turn and its messages at one place and level) and a member whose Grant's sight floor lies between the two levels: the set-up of `proofs-host` gives no such floor in this run's ten minutes |
| 8 | NOT PASSED: MW-1, G41 | `model::money_leaving_a_reading_by_a_model_whose_call_would_be_paid_is_not_started_and_no_ask_stands` (a paid offer alone: not started, no ask, `NotRead`, ZERO requests handed to the provider, CHANGED a09927d8) and `held_reading::a_held_reading_stops_the_calls_readings_and_the_rows_read_before_it_keep_their_candidates` (a stand-in core: no reading waited on; each call names its rows and the hub's fill turn in `binds`). Not shown: a call that would ASK refused instead of held (G41) |
| 9 | PASSED, in part (CHANGED, a09927d8) | data with no copy: the pack deletes hint rows only, ONE named by its key a call (`extract.hint.drop`, declared of the class `checkin.class.delete_items` with the loss of data with no copy); the erase door asserts the claim stands after a drop; a hint of a WITHDRAWN claim is dropped out of the word index, and none is put on it (CHANGED, d3f99101): `gate::a_hint_of_a_withdrawn_claim_is_dropped_out_of_the_word_index_and_none_is_put_on_it`. THE SECRET HALF, FAIL CLOSED while no route is proved (G109): `model::a_private_row_is_not_handed_to_a_model_while_no_route_is_proved_and_no_request_leaves` (a private note: `RouteNotProved`, ZERO requests) and `model::a_row_with_no_saved_tags_is_read_by_a_model_whose_quotes_and_people_are_bound_by_code` (a public note: read, ONE request though named twice). NOT PASSED: a private row read on a route proved allowed (G109); a source edited before a held reading's yes (CE3-N1 for an appended edit; no door) |

The four every pack owes: installed and used with no step by hand (`gate::installed_and_used_with_no_step_by_hand`);
close, reopen and tick with the same result once (sentence 4); a second reader who must not see does not see
(sentence 7); an erase reaches everything with the body switched off (sentence 6). Byte for byte with the landed
packs: `saved_tags::the_forms_of_tag_read_are_byte_for_byte_the_landed_tagging_packs`,
`model::the_forms_of_model_generate_are_byte_for_byte_the_landed_model_routing_packs`. The candidate and the forms of
`resolve.read` are written once in `forms-claim-extraction`, whose kept bytes hold them. Fresh tags only
(CHANGED, 75ac0bdf): `saved_tags::held_tags_and_stale_tags_give_no_candidate_from_their_offsets`. The read mark
against live revisions (CHANGED, 4653fb10): `saved_tags::an_edit_of_a_message_between_the_read_and_the_mark_leaves_the_span_owed`.
What was read is known by what it SAID (CHANGED, c3635092): `saved_tags::an_edit_through_the_cores_edit_document_after_the_mark_makes_the_span_owed_again`
edits the message through the core's `memory.edit_document` (the turn's version unchanged): the next stretch of the
sweep looks again at the read span and lists it owed, and a mark against the text before a second edit is refused
`extract.source_moved`. The edit itself is heard by nobody (CE4-N1): it is found only when a stretch comes, and on a
quiet vault none comes. An edit BEFORE the mark (CHANGED, fourth mend run, 13c96656):
`saved_tags::an_edit_through_the_cores_edit_document_before_the_mark_is_scored_again_and_then_marked`: the mark is
refused, the next stretch scores the unread span again from what it says now, and a mark at it stands. Each stretch
looks again at the next 16 owed rows by key, read or not, after the last one the stretch before looked at (one row
`extract.recheck_at` keeps that key; a range read, wrapping round at the end), never the whole table: the property
`tests::the_recheck_looks_at_every_owed_row_in_turn_and_reads_a_bounded_number_a_stretch`. With N owed rows an edit
is found within N/16 stretches.
Every quote and witness carried (CHANGED, 1533527c): the reading by a model's door asserts both quotes of a candidate
and its person's witness, each with the note's version. The reading by a model:
`model::a_row_with_no_saved_tags_is_read_by_a_model_whose_quotes_and_people_are_bound_by_code`, against the landed
`model-routing` and a stand-in provider behind its port `model.slot` (its shapes copied from that pack's own test
filler, `packs/pack-model-routing/tests/model_routing/fillers.rs`), under the Owner's row "reversible work never
asks"; no kept answer and no row of the pack holds the passage's words after it.

## What this build added, and the old lines each piece stands for

| piece | new file | new lines | old file (lines) |
|---|---|---|---|
| the declaration, names, forms | `declaration.rs`, `lib.rs`, `forms.rs` | 545 | none (trial `extraction/src/declaration.rs` for the screen's key only) |
| the owed list and the entry that hears (REWRITE) | `body/owed.rs` | 162 | `dreamer_prefilter/` screen.rs, receipts.rs, supersession.rs, mod.rs, config.rs, setting_keys.rs, tables.rs (1,043) |
| candidates from saved tags (PORT) | `body/candidates.rs`, `talk.rs`, `tag_forms.rs`, `resolve_forms.rs` | 480 | `dreamer_consolidation/relation_extraction.rs` 247 to 264 for the coverage (fresh, no retag owed, the armed tagger, relations) and 301 to 447 for the relation-to-candidate mapping (CHANGED: the earlier cite pointed at the shim, 1 to 268); the tag forms are `tagging`'s (`forms-tag`); the link forms are `entity-resolution`'s (`forms-claim-extraction`) |
| hints (PORT) | `body/hints.rs` | 103 | `batch/lexical_query_hints.rs` (705) |
| the reading by a model: the request and the reply's binding, people (PORT) | `body/model_reading.rs`, `model_forms.rs`, `EXTRACTOR.md` | 327 | `executor/extraction.rs` (743), `executor/extraction/wire.rs` (703), `extracted_people.rs` (301): the binding rules are the ported modules' |
| the sieve's flags in the owed row | in `body/owed.rs` | 41 | `dreamer_wake/sieve/rules.rs` use (the rules are ported) |
| the screen and the phrase reading as verbs | `body/reads.rs` | 89 | the ported scorer and temporal reader (`PORTED.md`) |
| the dispatch, settings, writer | `body/mod.rs` | 170 | none |

## An imported conversation (`body/imported.rs`)

- An imported turn is read PART BY PART: each part the keeper indexed is one text, under the key of its own record
  (`memory.conversation.part`), and the model is shown its kind, its message and its place beside the words. So a
  candidate's `text_row` and `evidence` name the one part it was read from, and a quote is looked for there alone.
- No part is dropped for who said it (`extract.speakers` is for live talk), for the code in it or for a saved tag: the
  tags' relations are mapped AND the model reads every part. Nobody is taken for the speaker: the row's writer is
  whoever ran the import. Such a candidate is `imported`, its speaker `Unknown`, or `Tool` for what a tool gave back.
- An imported turn is owed whatever `extract.screen.floor` says (the feature `import` of its owed row).
- THE SWEEP STANDS AT THE VAULT'S OWN PLACE, where the core gives a pack's scan no message of a conversation, and an
  imported turn's words are in its messages alone. It reads those its stretch heard, by their keys, and those of an
  earlier stretch by their ties: the `extract.turn_of` row of an imported message stands at the message's own key,
  under its turn's. A live message's tie is a fingerprint, as before.
- WHO READS THEM: `dreamer.pass`, asked by the owner or whoever holds the power. The order is the caller's: the turns
  `extract.owed.page` lists whose marks `tag.read` calls current; the pass; then `extract.owed.done`. A pass that
  fails leaves them owed, and an append makes its own turn owed again.
- `extract.owed.done` also takes an owed row by its own key (`OwedSeen::row`). That key holds for the very texts it was
  scored from, so a mark by it never falls on the row made after a later message came in, which moves no turn's version.
- Tests through the real keeper, tagger and Dreamer: `packs/pack-dreamer/tests/session_claims.rs`.

## Rules of the old files left out, one line each
- `dreamer_prefilter/mod.rs` 27 to 29: a skip was final; now a skipped span stays listed and its state is read against the floor in force (CHOICE[EXTR-3]).
- `dreamer_prefilter/score.rs`: the novelty axis read a window of the turns before it in one batch; the sweep scores each row with an empty window, because a stretch's boundaries are the order of arrival (the same rows must give the same state), and `talk` gives no thread order to read the turns before from (NAMES-GAP[talk]). So the novelty weight's default is 0 (CHOICE[CE2-NOVELTY]; the old 250), also when `extract.screen.w` does not read: an axis every span scores the same on ranks nothing.
- `dreamer_consolidation/relation_extraction.rs`: a relation's subject was a listed entity or a person the save minted (`linked`, `minted_person_by_own_words`). Kept in the new form: the head's link in `entity-resolution` (`resolve.read`) gives the entity when it knows one and is not unsure (door `saved_tags::a_head_whose_link_knows_an_entity_names_that_entity_as_the_candidates_subject`); else the subject is the head mention's words, of the kind the label map in force gives (a label not in it names nothing), where the old code filed nothing (`no_subject`). The ported `relation_candidates.rs` was not called by the body (its inputs, `SavedMention.linked`, are the old tag rows'; the new reads give the same rule directly): cut by the mend run.
- `batch/lexical_query_hints.rs`: the silent stop at eight hints (brief); a hint's id is no longer derived from its text (Memory refuses an id made from content): it is made from the claim and the act, and a hint put twice is found by reading the claim's hints.

## What stays after an erase, and why
- `extract.owed` rows: ids, versions, a score, features, moments and a fingerprint of each text as read (CHANGED,
  c3635092), no text; each is written naming its source AND every text row it was scored from (CHANGED, 4653fb10: a
  turn's messages), so the erase of any of them takes it (proved with the body off, for a note and for one message of
  a turn). Its key ends in a fingerprint of the keys scored (CHANGED, a4f77739): after an erase the turn is scored
  again at a new key, as the core keeps an erased key shut.
- `extract.turn_of` rows (CHANGED, a4f77739): a fingerprint of a message's key (the row's key) and its turn's key,
  written naming the turn only: the turn's erase takes it; a message's erase leaves it until the sweep hears the erase
  and deletes it in the same commit as the turn's new owed row. That delete is a plain one: on a vault of two
  machines the row comes back from the other machine at the next exchange (the guide's limit); it holds no word. An
  imported message's row stands at the message's own key instead (three ids), and goes the same way.
- `extract.recheck_at` (CHANGED, fourth mend run): one row holding the last owed key a stretch looked at (that key
  holds the stored key of the owed row's source, no word), written naming that source: its erase takes the row, and
  the row's key (a fingerprint of the owed key) is closed alone; the next stretch starts at the table's start.
- `extract.hint` records: written from their claim, so the claim's erase takes them and their index entries (proved).
- `extract.candidates` answers words and is declared `answer_not_kept`; every write answers counts only.
- Nothing else of the pack's is stored.

## What is NOT done, each with its reason
- THE FOURTH MEND RUN: the reading's LOW lines are not mended (no minutes left): owed.rs:278 (a page cursor that
  names an owed key moved by a rescore ends the paging early) and the twin of the full-table read in `extract.owed.page` (it reads every owed row to
  sort by score: a bounded page needs an index by score).
- THE THIRD MEND RUN: an edit by `memory.edit_document` is heard by nobody (CE4-N1, NEED-NOW): a span is scored
  again only when a later stretch of the sweep looks at it; the sentence 7 owed half and the hidden message of a
  visible turn stay without a door (row 7 says what each needs).
- THE SECOND MEND RUN's doors not built: two reader levels over one owed row (a reader shown the turn and not one
  message); mixed places of a candidate's evidence (the code leaves it out `MixedPlaces`; talk turns are private, so
  no model reads one while G109 holds); a source edited before a held reading's yes; a hidden message of a visible
  turn (sentence 7). A relation spanning two messages is still left out `Unplaced` (MED of the reading).
- FAIL CLOSED (CHANGED, a09927d8): no row above the public level is handed to a model until a route is proved
  allowed for those rows (G109); talk turns and notes put by `notes` are private, so today they are read from fresh
  saved tags only, or answered `RouteNotProved`.
- The request of the old executor showed the model the people and heads already known at the place, in stable
  pages (`neighbourhood.rs`, `resources/`): not ported, those reads go through Memory and entity resolution. Today a
  reading shows the row's own pieces only, and every subject is a person the reply declares (`new:P<n>`), bound to
  served words of an admitted speaker (#8770). Listed subjects (`P<n>`) and claims as evidence (`C<n>`) wait for it.
- Conversations an owner set aside (`excluded_conversations.rs`): not carried; there is no such row in the new form
  yet (one line for the lead when one is named).
- A call that does not wait (G41); the route and payer of the call (G109); a paid call (MW-1).
- Several rows with no tags in ONE call: each is one reading. The pack does not wait: at the first held reading no
  further reading starts in the call; the rows read before it are answered with their candidates, the held row and
  every row after it are `NotRead`. THE ASK LEFT OPEN: the held reading's ask stands until the Owner answers it; a yes
  given later serves a reading whose answer nobody takes (the call is `model.generate.unkept`: the answer is kept
  nowhere, and the act that called it has ended), so it spends one reading, and money once a paid one is carried
  (MW-1), for nothing; a no ends it. The caller asks the held row again. G41 as the brief files it (a nested call
  marked "do not wait" refused where the Gate would hold it, no act kept, no ask) ends this: no new need is filed.
- Each reading names in `ActInput::binds` the rows its request is made from (the source and each text row) and the
  hub's fill turn at the call's place (CHANGED, a09927d8; `model-routing`'s page, section 0a): a yes is judged on
  them, and a named row changed between the ask and the yes ends the reading `gate.envelope_changed`. An edit
  appended to a message's document is no row version the Gate checks (CE3-N1, filed).
- Candidates from a document's segments: no document kind is heard or named (`source-import` brings documents in,
  no names); the ported `document_segments` was cut by the mend run (no caller) and comes back with a document kind,
  and `extract.docs.segments_per_read` with it.
- The sieve's thirteen policy numbers (`dreamer_wake/sieve/policy.rs`, interests and confidences) are not ported:
  the rules' flags are counted as features and do not change the score (brief section 9 leaves the join open).
- `extract.prior.project` (the projector and its key `extract.prior.every`): NOT STARTED. The claim it writes is
  "Memory's `learning.reliability`", a family the core does not declare (CE1-N3; who may write it is G132), and
  the old `provider_confidence.rs` keys priors by a provider actor that has no form here yet.
- The reading by a model reaches a request that leaves the vault, and money once a paid offer is carried, ONLY
  through `model-routing`'s nested call; the pack shapes no request and holds no money (said first to the lead).
- `extract.read_when_empty`: not declared (CE1-N1). `extract.model.effort`: not declared: `model.generate` takes no
  effort in its form; it comes back when the serving pack takes one.
- `extract.sweep.every`: not declared: G2 is built, the entry that hears keeps the list.
- Hearing by the property "source content": kinds are heard by name (`notes.note`, `talk.turn`, and since 4653fb10
  `talk.message`, so an edit of a message makes its turn owed again).
- A hint put twice by two callers of whom one is not shown the other's hint row gets two rows (CE2-N1): its origin is
  the claim and the act, because Memory refuses a key made from content or a hash of it (an erase mark would be a
  fingerprint of the words, and the same hint could never be put again after an erase).
- The entity-density axis is scored with an empty set of known heads (the old screen's came from the place's known
  entities); a read of them waits for entity-resolution to publish one.
- The two hooks after `consolidate.settle` enqueue nothing (NAMES[memory-consolidation]).
- CHOICES of the mend run: `extract.sweep` keeps the class `checkin.class.standing_grant_work`, not the brief's
  `reversible_work` (CHOICE[CE2-SWEEP-CLASS]: the core opens no vault whose entry that hears and writes has another,
  `pack.hearing_entry`). The member preset holds `extract.phrase.read` too, which the brief's list for members leaves
  out (CHOICE[CE2-MEMBER-PHRASE]): a read of one phrase against a reference the caller hands in, reaching no row; a
  member who may read the owed list may read what a phrase in it means.

## The names other packs lean on
`NAMES.md` in the job folder is the whole page: the verbs `extract.candidates`, `extract.screen`, `extract.phrase.read`
(the workspace's one temporal phrase reader), `extract.owed.page`, `extract.owed.done`, `extract.owed.reopen`,
`extract.hint.put`, `extract.hint.drop`; the kinds `extract.owed`, `extract.hint` and (internal) `extract.turn_of`; the words. A caller of
`extract.candidates` needs `tag.read`, `resolve.read`, `model.generate.unkept`, `model.bind` and `model.attempt.free.unkept` too
(a nested verb needs the first caller's power).
NAMES[talk]: a turn's `side` reads `A` as the person, `B` as the agent, and counts only where the message row's
stamp names the caller's proved writer of that class; any other message is Unknown. NAMES-GAP[talk]: a message whose
words carry their proved writer's class (as a note's record does), and a turn's thread and its place in it.
The mend run changed: `LeftOutWhy::Unstated` (last), `extract.hint.drop` one way, `extract.screen.w`'s novelty 0,
`extract.candidates` waits on no reading (NAMES lines in `LEAD.md`). The SECOND mend run changed (NAMES line in
`LEAD.md`): `UnreadWhy::NotOfTheTurn` and `UnreadWhy::RouteNotProved` (last); `LeftOutWhy::MixedPlaces` (last);
`Candidate.evidence` and `Candidate.witnesses` (last) with the form `Cited`; `extract.hint.drop` takes `HintNamed`
(one hint by its key), is of the class `checkin.class.delete_items` with the loss of data with no copy, and ends in
the receipt word `extract.hint_dropped`; `extract.hint.put` states no undo and answers `HintsChanged.made`; the stored
`OwedRow.scored_from`; `talk.message` is heard. The THIRD mend run changed (NAMES line in `LEAD.md`, the page
WHOLE in the job folder): the stored `OwedRow.scored_from` is `Vec<TextRead>` (a fingerprint of each text as read)
and `OwedRow.checked_at`; the owed row's key ends in a fingerprint of the scored keys; the kind `extract.turn_of`
(`TurnOf`); `extract.owed.done` checks each text's fingerprint; `extract.hint.drop` takes a hint of a claim in any
state. The FOURTH mend run changed (13c96656; NAMES line in `LEAD.md`, the page WHOLE in the job folder): the stored
`OwedRow.checked_at` is no longer written (kept so that a row which holds it still reads canonically); a new kind `extract.recheck_at` (form `RecheckAt { after: Vec<u8> }`), the pack's own.
Row one-reader-of-time-phrases changed: `extract.phrase.read` reads through `leaf-temporal` (`core_pack_api::temporal`;
the pack's own copy is gone), and a phrase wholly before 1970 (`60 years ago`) is refused
`extract.reference_out_of_range`, where it was answered the one second 0 to 0.

## Version 0.7.0: the policy in force for a note (`src/note_policy.rs`)

- A note is read only where the pack `notes` allows it now: the kind's defaults (shipped, or its registered row), the
  Setting `notes.kind.extraction` at the kind's row and then the vault's, then the note's own override. A kind of
  `after_seal` is read once its seal stands. A word nobody knows, a kind nobody registered and a Setting that is not
  shown keep the note out. The answer is `ExcludedByNotePolicy`, and nothing is owed.
- One policy for the list, for the candidates and for the re-check, whether the note is an entity or an old record. A
  record with no field at all is from before notes had a policy and is read.
- `notes.seal` is heard because a seal leaves the note's row as it was: without it no such note would become owed.
  `notes.kind` is heard only to be shown: a changed kind makes no note owed until the note is next written or sealed.
- A sealed pad's scratch lines are blanked, byte for byte, before the text is read.

## Five-Loss Guard List (break-to-prove)

One line per guarantee: the loss it stands against (strictly one of five: secret leaves, read/write beyond grant, cash leaves, sole-copy data lost, owner locked out), the guarantee, its guard test, and the smallest break of the product that undoes it (white space folded). To prove a guard, make its break, run its test (in this crate, or in the crate the line names), see it red, undo the break, see it green. Each break below was made on 2026-12-23 in the test build and turned its guard red; without it the guard was green.

- **read/write beyond grant**: A note the owner figure saved as a tool's output is not the owner's own words. Guard: `tests/claim_extraction/main.rs::gate::a_note_the_owner_writes_as_a_tools_output_is_not_his_own_words`. Break: in `src/talk.rs`, `note_speaker`, `(_, Source::ToolOutput) => Speaker::Tool,` becomes `(WriterClass::Human, Source::ToolOutput) => Speaker::Person, (_, Source::ToolOutput) => Speaker::Tool,`.
