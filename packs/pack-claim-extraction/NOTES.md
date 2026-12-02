# pack-claim-extraction (`extract`): notes of the first build and of the first mend run

Three numbers, on the builders' machine (shared with other builders; `tools/crate_seconds.sh`, the median of three),
at the mend run's last commit: `cargo check -p pack-claim-extraction` after a one-line edit 0.59 s (the workspace's
check after it 0.74 s); the pack's tests 4.20 s, build and run (73 tests: 55 in the crate, 18 through the base host);
7,929 lines of Rust in the crate, of which 6,129 are code and 1,800 tests. The mend run cut 328 lines of two modules
with no caller and added 116 lines of code (362 removed in all) and 218 of tests. (The first build: check 0.73 s,
tests 6.07 s, 7,998 lines.)

The pack reads someone's own words and answers candidates (subject, predicate, value, confidence), each bound by
code to its passage and a quote found exactly once; it stores no candidate and changes no belief. It keeps the list
of what is owed a reading (`extract.owed`) and the questions a landed claim would answer (`extract.hint`). Design:
the pack map, "Pack claim-extraction"; brief: `claim-extraction`.

## The gate, sentence by sentence (brief, section 6), through the base host with the set-up of `proofs-host`

| # | result | test (in `tests/claim_extraction/`) and what it proves or does not |
|---|---|---|
| 1 | PASSED | `saved_tags::extract_candidates_over_a_turn_with_saved_tags_and_no_model_returns_candidates_each_with_its_passage_and_a_quote_found_exactly_once`: against the landed `tagging` (held tags, no tagger call); the quote's offsets bound by code; a quote twice in its passage left out (`QuoteTwice`); bytes past the form (text with no source) refused `extract.input_unreadable`; a source moved since its version reads nothing; a room's turn read by a call at the whole world gives a candidate that names the room |
| 2 | PASSED for notes and for the caller's own turns; the counterparty half NOT PASSED: NAMES-GAP[talk] | `saved_tags::words_of_the_system_a_tool_or_injected_text_give_no_candidate_a_counterpartys_words_are_not_admitted_and_extract_speakers_is_changed_by_the_owner_only`: system, tool and injected turns give none; a member's change of the risky key is refused and leaves no entry in the vault's list of changes (`setting.change`); the Owner's is in force and stands there. Who spoke is read from PROOF (mend run): `saved_tags::a_turn_a_connector_writes_under_the_persons_side_gives_no_candidate_as_the_persons_own_words` (a machine writes a turn as itself under `side` A: `SpeakerNotAdmitted`). A turn's message is the person's only when its row's stamp names the caller's proved writer, a human; `talk` gives no proved class of any other writer, so a counterparty's words ("one marked imported") are not admitted until it does |
| 3 | PASSED, in part | `gate::after_content_lands_and_a_tick_extract_owed_lists_the_span_with_its_score` and `gate::a_turn_that_arrives_late_from_another_machine_with_an_older_time_is_listed` (a note written on a second machine with the older stamp, listed after the exchange). NOT proved by a door: that a summary and a diary entry are not listed; it holds by construction (the pack hears `notes.note` and `talk.turn` by name, nothing else) |
| 4 | PASSED | `gate::after_a_close_a_reopen_and_a_tick_a_span_scored_twice_has_one_row_and_the_floor_skips_it_and_lowering_it_makes_it_owed_again`: one row after close, reopen and tick; THE SWEEP GOES ON FROM ITS CURSOR (asserted since the mend run): after a close, a reopen, a minute and more ticks the unchanged row's `scored_at` is the first tick's (the entry hears: the core's hearing cursor, and a version already scored is left); floor 1000 skips and lists, floor 0 makes it owed; the read mark and its reopen |
| 5 | NOT PASSED: NAMES[memory-consolidation] | `consolidate.settle` is not built and that pack has no names: the two hooks are declared and enqueue nothing. Also needed then: a work kind of this pack for each hook's Enqueue (page 04: a hook enqueues WORK of its own pack, a CoreOnly entry) |
| 6 | PASSED | `gate::an_erase_of_the_claim_takes_its_hints_out_of_the_word_index_in_the_same_commit_and_an_erase_of_the_content_removes_its_owed_row`: the body switched off for both erases; the core's search and a scan of every stored row find nothing after them |
| 7 | PASSED | `gate::a_reader_who_may_not_read_a_passage_gets_no_candidate_from_it`: a member elsewhere gets no span and the turn reads `NotShown`; a person with no power is refused `grant.missing_power` |
| 8 | NOT PASSED: MW-1, G41 | the pack's half is shown: `model::money_leaving_a_reading_by_a_model_whose_call_would_be_paid_is_not_started_and_no_ask_stands` (the role bound to an offer paid by use alone: not started, no ask, `NotRead`) and `held_reading::a_held_reading_stops_the_calls_readings_and_the_rows_read_before_it_keep_their_candidates` (mend run, a stand-in core: the pack waits on no reading; the first row's candidate is answered, the held row and the rest `NotRead`, no third reading started; each call names its rows in `binds`). Not shown: a call that would ASK refused instead of held (G41: `nobody_waits` is read by no core code, so the held reading's ask stands). Under the default policy the Owner's reading at a free offer goes with no ask. Candidates from tags need no model (sentence 1) |
| 9 | PASSED, in part | data with no copy: the pack deletes hint rows only (the erase door asserts the claim stands after a drop); the sweep hears no diary (by construction). NOT PASSED, the secret half: a passage goes to whatever offer the purpose `extraction` binds, a third party's too; a route that admits a passage is G109 |

The four every pack owes: installed and used with no step by hand (`gate::installed_and_used_with_no_step_by_hand`);
close, reopen and tick with the same result once (sentence 4); a second reader who must not see does not see
(sentence 7); an erase reaches everything with the body switched off (sentence 6). Byte for byte with the landed
packs: `saved_tags::the_forms_of_tag_read_are_byte_for_byte_the_landed_tagging_packs`,
`model::the_forms_of_model_generate_are_byte_for_byte_the_landed_model_routing_packs`,
`saved_tags::the_forms_of_resolve_read_are_byte_for_byte_the_landed_entity_resolution_packs`. The reading by a model:
`model::a_row_with_no_saved_tags_is_read_by_a_model_whose_quotes_and_people_are_bound_by_code`, against the landed
`model-routing` and a stand-in provider behind its port `model.slot` (its shapes copied from that pack's own test
filler, `packs/pack-model-routing/tests/model_routing/fillers.rs`), under the Owner's row "reversible work never
asks"; no kept answer and no row of the pack holds the passage's words after it.

## What this build added, and the old lines each piece stands for

| piece | new file | new lines | old file (lines) |
|---|---|---|---|
| the declaration, names, forms | `declaration.rs`, `lib.rs`, `forms.rs` | 545 | none (trial `extraction/src/declaration.rs` for the screen's key only) |
| the owed list and the entry that hears (REWRITE) | `body/owed.rs` | 162 | `dreamer_prefilter/` screen.rs, receipts.rs, supersession.rs, mod.rs, config.rs, setting_keys.rs, tables.rs (1,043) |
| candidates from saved tags (PORT) | `body/candidates.rs`, `talk.rs`, `tag_forms.rs`, `resolve_forms.rs` | 450 | `dreamer_consolidation/relation_extraction.rs` 1 to 268 (268); the tag and link forms are `tagging`'s and `entity-resolution`'s, spelled again |
| hints (PORT) | `body/hints.rs` | 103 | `batch/lexical_query_hints.rs` (705) |
| the reading by a model: the request and the reply's binding, people (PORT) | `body/model_reading.rs`, `model_forms.rs`, `EXTRACTOR.md` | 327 | `executor/extraction.rs` (743), `executor/extraction/wire.rs` (703), `extracted_people.rs` (301): the binding rules are the ported modules' |
| the sieve's flags in the owed row | in `body/owed.rs` | 41 | `dreamer_wake/sieve/rules.rs` use (the rules are ported) |
| the screen and the phrase reading as verbs | `body/reads.rs` | 89 | the ported scorer and temporal reader (`PORTED.md`) |
| the dispatch, settings, writer | `body/mod.rs` | 170 | none |

## Rules of the old files left out, one line each
- `dreamer_prefilter/mod.rs` 27 to 29: a skip was final; now a skipped span stays listed and its state is read against the floor in force (CHOICE[EXTR-3]).
- `dreamer_prefilter/score.rs`: the novelty axis read a window of the turns before it in one batch; the sweep scores each row with an empty window, because a stretch's boundaries are the order of arrival (the same rows must give the same state), and `talk` gives no thread order to read the turns before from (NAMES-GAP[talk]). So the novelty weight's default is 0 (CHOICE[CE2-NOVELTY]; the old 250), also when `extract.screen.w` does not read: an axis every span scores the same on ranks nothing.
- `dreamer_consolidation/relation_extraction.rs`: a relation's subject was a listed entity or a person the save minted (`linked`, `minted_person_by_own_words`). Kept in the new form: the head's link in `entity-resolution` (`resolve.read`) gives the entity when it knows one and is not unsure (door `saved_tags::a_head_whose_link_knows_an_entity_names_that_entity_as_the_candidates_subject`); else the subject is the head mention's words, of the kind the label map in force gives (a label not in it names nothing), where the old code filed nothing (`no_subject`). The ported `relation_candidates.rs` was not called by the body (its inputs, `SavedMention.linked`, are the old tag rows'; the new reads give the same rule directly): cut by the mend run.
- `batch/lexical_query_hints.rs`: the silent stop at eight hints (brief); a hint's id is no longer derived from its text (Memory refuses an id made from content): it is made from the claim and the act, and a hint put twice is found by reading the claim's hints.

## What stays after an erase, and why
- `extract.owed` rows: ids, a version, a score and a moment, no text; each is written naming its source (`put_table_row`), so the source's erase takes it (proved with the body off).
- `extract.hint` records: written from their claim, so the claim's erase takes them and their index entries (proved).
- `extract.candidates` answers words and is declared `answer_not_kept`; every write answers counts only.
- Nothing else of the pack's is stored.

## What is NOT done, each with its reason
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
- Each reading names in `ActInput::binds` the rows its request is made from (the source and each text row): a yes is
  judged on them, and a named row changed between the ask and the yes ends the reading `gate.envelope_changed`.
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
- Hearing by the property "source content": kinds are heard by name (`notes.note`, `talk.turn`).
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
`extract.hint.put`, `extract.hint.drop`; the kinds `extract.owed` and `extract.hint`; the words. A caller of
`extract.candidates` needs `tag.read`, `resolve.read`, `model.generate.unkept`, `model.bind` and `model.attempt.free.unkept` too
(a nested verb needs the first caller's power).
NAMES[talk]: a turn's `side` reads `A` as the person, `B` as the agent, and counts only where the message row's
stamp names the caller's proved writer of that class; any other message is Unknown. NAMES-GAP[talk]: a message whose
words carry their proved writer's class (as a note's record does), and a turn's thread and its place in it.
The mend run changed: `LeftOutWhy::Unstated` (last), `extract.hint.drop` one way, `extract.screen.w`'s novelty 0,
`extract.candidates` waits on no reading (NAMES lines in `LEAD.md`).
