# pack-claim-extraction (`extract`): notes of the first build

Three numbers, on the builders' machine (shared with other builders; `tools/crate_seconds.sh`, the median of three):
`cargo check -p pack-claim-extraction` after a one-line edit 0.47 s (the workspace's check after it 0.57 s); the
pack's tests 2.55 s, build and run (68 tests: 58 in the crate, 10 through the base host); 7,219 lines of Rust in the
crate, of which 5,886 are code (1,416 of them this build's spine, the rest the pure modules ported before it,
`PORTED.md`) and 1,333 tests (574 of them this build's).

The pack reads someone's own words and answers candidates (subject, predicate, value, confidence), each bound by
code to its passage and a quote found exactly once; it stores no candidate and changes no belief. It keeps the list
of what is owed a reading (`extract.owed`) and the questions a landed claim would answer (`extract.hint`). Design:
the pack map, "Pack claim-extraction"; brief: `claim-extraction`.

## The gate, sentence by sentence (brief, section 6), through the base host with the set-up of `proofs-host`

| # | result | test (in `tests/claim_extraction/`) and what it proves or does not |
|---|---|---|
| 1 | PASSED | `saved_tags::extract_candidates_over_a_turn_with_saved_tags_and_no_model_returns_candidates_each_with_its_passage_and_a_quote_found_exactly_once`: against the landed `tagging` (held tags, no tagger call); the quote's offsets bound by code; a quote twice in its passage left out (`QuoteTwice`); bytes past the form (text with no source) refused `extract.input_unreadable`; a source moved since its version reads nothing; the candidate names the turn's own place (tried at the vault's world, not in a narrower room) |
| 2 | PASSED, in part | `saved_tags::words_of_the_system_a_tool_or_injected_text_give_no_candidate_...`: system, tool and injected turns give none; a counterparty's gives one marked imported; a member's change of the risky key is refused, the Owner's is in force. NOT checked: that the change stands in the list of changes (the signed log is not read by the test) |
| 3 | PASSED, in part | `gate::after_content_lands_and_a_tick_extract_owed_lists_the_span_with_its_score` and `gate::a_turn_that_arrives_late_from_another_machine_with_an_older_time_is_listed` (a note written on a second machine with the older stamp, listed after the exchange). NOT proved by a door: that a summary and a diary entry are not listed; it holds by construction (the pack hears `notes.note` and `talk.turn` by name, nothing else) |
| 4 | PASSED | `gate::after_a_close_a_reopen_and_a_tick_a_span_scored_twice_has_one_row_and_the_floor_skips_it_and_lowering_it_makes_it_owed_again`: one row after close, reopen and tick (the core's hearing cursor goes on); floor 1000 skips and lists, floor 0 makes it owed; the read mark and its reopen |
| 5 | NOT PASSED: NAMES[memory-consolidation] | `consolidate.settle` is not built and that pack has no names: the two hooks are declared and enqueue nothing. Also needed then: a work kind of this pack for each hook's Enqueue (page 04: a hook enqueues WORK of its own pack, a CoreOnly entry) |
| 6 | PASSED | `gate::an_erase_of_the_claim_takes_its_hints_out_of_the_word_index_in_the_same_commit_and_an_erase_of_the_content_removes_its_owed_row`: the body switched off for both erases; the core's search and a scan of every stored row find nothing after them |
| 7 | PASSED | `gate::a_reader_who_may_not_read_a_passage_gets_no_candidate_from_it`: a member elsewhere gets no span and the turn reads `NotShown`; a person with no power is refused `grant.missing_power` |
| 8 | NOT PASSED: G41, MW-1 | no reading by a model is built (below). Candidates from tags are returned with no model call (sentence 1) |
| 9 | PASSED, in part | data with no copy: the pack deletes hint rows only (the erase door asserts the claim stands after a drop); the sweep hears no diary (by construction). NOT PASSED, the secret half: no passage goes to any model (G109) |

The four every pack owes: installed and used with no step by hand (`gate::installed_and_used_with_no_step_by_hand`);
close, reopen and tick with the same result once (sentence 4); a second reader who must not see does not see
(sentence 7); an erase reaches everything with the body switched off (sentence 6). Byte for byte with the landed
`tagging` pack: `saved_tags::the_forms_of_tag_read_are_byte_for_byte_the_landed_tagging_packs`.

## What this build added, and the old lines each piece stands for

| piece | new file | new lines | old file (lines) |
|---|---|---|---|
| the declaration, names, forms | `declaration.rs`, `lib.rs`, `forms.rs` | 545 | none (trial `extraction/src/declaration.rs` for the screen's key only) |
| the owed list and the entry that hears (REWRITE) | `body/owed.rs` | 162 | `dreamer_prefilter/` screen.rs, receipts.rs, supersession.rs, mod.rs, config.rs, setting_keys.rs, tables.rs (1,043) |
| candidates from saved tags (PORT) | `body/candidates.rs`, `talk.rs`, `tag_forms.rs` | 347 | `dreamer_consolidation/relation_extraction.rs` 1 to 268 (268); the tag forms are `tagging`'s, spelled again |
| hints (PORT) | `body/hints.rs` | 103 | `batch/lexical_query_hints.rs` (705) |
| the screen and the phrase reading as verbs | `body/reads.rs` | 89 | the ported scorer and temporal reader (`PORTED.md`) |
| the dispatch, settings, writer | `body/mod.rs` | 170 | none |

## Rules of the old files left out, one line each
- `dreamer_prefilter/mod.rs` 27 to 29: a skip was final; now a skipped span stays listed and its state is read against the floor in force (CHOICE[EXTR-3]).
- `dreamer_prefilter/score.rs`: the novelty axis read a window of the turns before it in one batch; the sweep scores each row with an empty window, because a stretch's boundaries are the order of arrival (the same rows must give the same state).
- `dreamer_consolidation/relation_extraction.rs`: a relation's subject was a listed entity or a person the save minted (`linked`, `minted_person_by_own_words`); `tagging`'s observation carries no links, so the subject is the head mention's words, of the kind the label map in force gives; a label not in it names nothing. The ported `relation_candidates.rs` is therefore not called by the body; it waits for links (entity resolution).
- `batch/lexical_query_hints.rs`: the silent stop at eight hints (brief); a hint's id is no longer derived from its text (Memory refuses an id made from content): it is made from the claim and the act, and a hint put twice is found by reading the claim's hints.

## What stays after an erase, and why
- `extract.owed` rows: ids, a version, a score and a moment, no text; each is written naming its source (`put_table_row`), so the source's erase takes it (proved with the body off).
- `extract.hint` records: written from their claim, so the claim's erase takes them and their index entries (proved).
- `extract.candidates` answers words and is declared `answer_not_kept`; every write answers counts only.
- Nothing else of the pack's is stored.

## What is NOT done, each with its reason
- THE READING BY A MODEL (the brief's PORT rows "the request" and "binding the reply", "people a reply declares", "candidates from a document's segments"): the pure modules are ported (`call_labels`, `turn_projection`, `reply_wire`, `quote_binding`, `declared_people`, `document_segments`) and NOT wired. A held `model.generate` cannot be refused instead of waited on (G41: `nobody_waits` is read by no code), so a reading would leave a held act behind a done read and sentence 8 could not hold; a paid call is MW-1. The next run wires `model.generate` (a dev-dependency, bytes compared) with the extractor's prompt as a declared file, `extract.model.effort`, `extract.docs.segments_per_read`, and the prospective queries as hints.
- The sieve's rules (ported) do not feed the owed score: the thirteen numbers of the policy row (`dreamer_wake/sieve/policy.rs`) are not ported and the brief's section 9 leaves the joining of the two screens open. The R1 keys are not declared until code reads them.
- `extract.prior.project` (the projector and its key `extract.prior.every`): NOT STARTED; G132 can wait; `provider_confidence.rs` is its list of cases.
- `extract.read_when_empty`: not declared (CE1-N1).
- `extract.sweep.every`: not declared: G2 is built, the entry that hears keeps the list; a cadence job is not needed.
- Hearing by the property "source content": kinds are heard by name (`notes.note`, `talk.turn`).

## The names other packs lean on
`NAMES.md` in the job folder is the whole page: the verbs `extract.candidates`, `extract.screen`, `extract.phrase.read`
(the workspace's one temporal phrase reader), `extract.owed.page`, `extract.owed.done`, `extract.owed.reopen`,
`extract.hint.put`, `extract.hint.drop`; the kinds `extract.owed` and `extract.hint`; the words. A caller of
`extract.candidates` needs `tag.read` too (a nested verb needs the first caller's power).
NAMES[talk]: a turn's `side` reads `A` as the person, `B` as the agent, a word of `extract.speakers` as that speaker.
